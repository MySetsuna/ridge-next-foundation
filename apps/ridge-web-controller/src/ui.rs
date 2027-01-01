//! M2 zgx-dom mount + M5 DOM terminal. M3: real E2EE echo.
//! Opening the page connects by itself: token from URL / saved login /
//! parent-domain session cookie, then WSS relay + E2EE. A dropped
//! socket (e.g. close code 1006) refreshes the token and retries with
//! backoff; the user never picks a transport.
#![cfg(target_arch = "wasm32")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use zgx::compose::{button, column, row, text, text_input, text_signal};
use zgx::input::{EventPhase, InputEvent, Key};
use zgx::reactive::Runtime;
use zgx::scene::Color;
use zgx::style::Styled;

use crate::net::browser::{Connection, connect};
use crate::net::{login_redirect_url, parse_session_token, reconnect_delay_ms, session_url};
use crate::terminal::TerminalBuffer;

/// Grid size for the current window: the terminal text is 13px, so a
/// cell is about 8x18px; the chrome above/below it takes ~220px. The
/// host clamps to its supported range, so an estimate here only needs
/// to track the pane, not match it pixel for pixel.
fn pane_grid() -> (u16, u16) {
    let window = web_sys::window();
    let width = window
        .as_ref()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(1280.0);
    let height =
        window.and_then(|w| w.inner_height().ok()).and_then(|v| v.as_f64()).unwrap_or(800.0);
    let cols = (((width - 24.0) / 8.0) as i64).clamp(10, 500) as u16;
    let rows = (((height - 220.0) / 18.0) as i64).clamp(3, 200) as u16;
    (cols, rows)
}

fn host_and_token() -> (String, String) {
    let window = web_sys::window().expect("window");
    let loc = window.location();
    let host = loc.host().unwrap_or_default();
    let search = loc.search().unwrap_or_default();
    let mut token = String::new();
    for pair in search.trim_start_matches('?').split('&') {
        if let Some(v) = pair.strip_prefix("token=") {
            token = v.to_string();
        }
    }
    if token.is_empty() {
        if let Ok(Some(store)) = window.local_storage() {
            // Same key the previous web client saves its login under,
            // then the early next-controller key.
            for key in ["ridge.cloud.userToken", "ridge_token"] {
                if let Ok(Some(v)) = store.get_item(key) {
                    if !v.is_empty() {
                        token = v;
                        break;
                    }
                }
            }
        }
    }
    (host, token)
}

fn save_token(token: &str) {
    if let Some(window) = web_sys::window() {
        if let Ok(Some(store)) = window.local_storage() {
            let _ = store.set_item("ridge.cloud.userToken", token);
        }
    }
}

/// Ask the parent domain to turn the SSO cookie into a fresh token
/// (same bootstrap the previous web client does). Calls back with
/// Some(token) or None when there is no usable login session.
fn fetch_session_token(host: &str, done: impl Fn(Option<String>) + 'static) {
    let done = Rc::new(done);
    let Ok(xhr) = web_sys::XmlHttpRequest::new() else {
        done(None);
        return;
    };
    if xhr.open_with_async("GET", &session_url(host), true).is_err() {
        done(None);
        return;
    }
    xhr.set_with_credentials(true);
    let xhr2 = xhr.clone();
    let onload = Closure::<dyn FnMut()>::new(move || {
        let token = if xhr2.status().unwrap_or(0) == 200 {
            xhr2.response_text().ok().flatten().and_then(|body| parse_session_token(&body))
        } else {
            None
        };
        done(token);
    });
    xhr.set_onload(Some(onload.as_ref().unchecked_ref()));
    onload.forget();
    if xhr.send().is_err() {
        // onload will not fire; nothing else to do here, the caller
        // already showed a connecting status and a refresh retries.
    }
}

fn set_timeout(ms: u32, f: impl FnOnce() + 'static) {
    let cb = Closure::<dyn FnMut()>::once(f);
    if let Some(window) = web_sys::window() {
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            cb.as_ref().unchecked_ref(),
            ms as i32,
        );
    }
    cb.forget();
}

/// No login session at all: go to the main-domain login once, with a
/// per-tab bounce guard so a broken session cannot loop forever.
fn redirect_to_login(host: &str) -> bool {
    let Some(window) = web_sys::window() else { return false };
    if let Ok(Some(store)) = window.session_storage() {
        let bounced = store
            .get_item("ridge_tenant_login_bounce")
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        if bounced >= 1 {
            let _ = store.remove_item("ridge_tenant_login_bounce");
            return false;
        }
        let _ = store.set_item("ridge_tenant_login_bounce", &(bounced + 1).to_string());
    }
    let href = window.location().href().unwrap_or_default();
    window.location().set_href(&login_redirect_url(host, &href)).is_ok()
}

#[wasm_bindgen(start)]
pub fn start() {
    let runtime = Runtime::new();
    let status = runtime.signal("Connecting to your PC...".to_string());
    let term = runtime.signal("Connecting to your PC...\n".to_string());
    let buffer = Rc::new(RefCell::new(TerminalBuffer::default()));
    buffer.borrow_mut().push_str(&term.get());
    let conn: Rc<RefCell<Option<Connection>>> = Rc::new(RefCell::new(None));
    let attempt = Rc::new(Cell::new(0u32));

    // One connect attempt with a known token. On close (1006 included)
    // or a 12s no-handshake probe timeout, refresh the token from the
    // session cookie and retry with backoff, automatically.
    let connect_with: Rc<dyn Fn(String)> = {
        let (status, term, buffer, conn, attempt) =
            (status.clone(), term.clone(), buffer.clone(), conn.clone(), attempt.clone());
        let slot: Rc<RefCell<Option<Rc<dyn Fn(String)>>>> = Rc::new(RefCell::new(None));
        let slot2 = slot.clone();
        let f: Rc<dyn Fn(String)> = Rc::new(move |token: String| {
            if conn.borrow().is_some() {
                return;
            }
            let (host, _) = host_and_token();
            let (s1, t1, b1) = (status.clone(), term.clone(), buffer.clone());
            let (conn_c, attempt_c, status_c, slot_c) =
                (conn.clone(), attempt.clone(), status.clone(), slot2.clone());
            let on_close = move |code: u16| {
                *conn_c.borrow_mut() = None;
                let n = attempt_c.get() + 1;
                attempt_c.set(n);
                status_c.set(format!("Connection dropped (code {code}), reconnecting..."));
                let (conn_r, status_r, slot_r) = (conn_c.clone(), status_c.clone(), slot_c.clone());
                set_timeout(reconnect_delay_ms(n) as u32, move || {
                    if conn_r.borrow().is_some() {
                        return;
                    }
                    let (host, saved) = host_and_token();
                    let host2 = host.clone();
                    fetch_session_token(&host, move |fresh| {
                        let next = fresh
                            .or_else(|| if saved.is_empty() { None } else { Some(saved.clone()) });
                        match next {
                            Some(t) => {
                                save_token(&t);
                                if let Some(f) = slot_r.borrow().clone() {
                                    f(t);
                                }
                            }
                            None => {
                                if !redirect_to_login(&host2) {
                                    status_r.set(
                                        "Not logged in. Open the main site, log in, then refresh."
                                            .into(),
                                    );
                                }
                            }
                        }
                    });
                });
            };
            match connect(
                &host,
                &token,
                move |msg| {
                    s1.set(msg);
                },
                move |plain| {
                    b1.borrow_mut().push_str(&String::from_utf8_lossy(&plain));
                    t1.set(b1.borrow().text().to_string());
                },
                on_close,
            ) {
                Ok(c) => {
                    let (cols, rows) = pane_grid();
                    c.send_resize(cols, rows);
                    status.set("Connecting...".into());
                    *conn.borrow_mut() = Some(c);
                    // Probe: no E2EE handshake in 12s means this path is
                    // not working; close it so the retry chain above
                    // refreshes the token and tries again.
                    let conn_p = conn.clone();
                    set_timeout(12_000, move || {
                        let stale = matches!(&*conn_p.borrow(),
                            Some(c) if !c.is_connected());
                        if stale {
                            if let Some(c) = conn_p.borrow().as_ref() {
                                c.close();
                            }
                        }
                    });
                }
                Err(_) => {
                    status.set("Connection failed, retrying...".into());
                    let n = attempt.get() + 1;
                    attempt.set(n);
                    let slot_r = slot2.clone();
                    set_timeout(reconnect_delay_ms(n) as u32, move || {
                        if let Some(f) = slot_r.borrow().clone() {
                            f(token.clone());
                        }
                    });
                }
            }
        });
        *slot.borrow_mut() = Some(f.clone());
        f
    };

    // First attempt: saved token if we have one, else cookie bootstrap,
    // else main-domain login. Never connect token-less: the signaling
    // server rejects that handshake and the browser reports code 1006.
    {
        let (host, token) = host_and_token();
        if !token.is_empty() {
            connect_with(token);
        } else {
            let (connect_with, status) = (connect_with.clone(), status.clone());
            let host2 = host.clone();
            fetch_session_token(&host, move |fresh| match fresh {
                Some(t) => {
                    save_token(&t);
                    connect_with(t);
                }
                None => {
                    if !redirect_to_login(&host2) {
                        status
                            .set("Not logged in. Open the main site, log in, then refresh.".into());
                    }
                }
            });
        }
    }

    // Real typing: one line at a time into the remote shell (Enter or
    // the Send button). Chinese IME composes in this field natively in
    // the browser, then the committed line goes over E2EE as-is.
    let input = runtime.signal(String::new());
    let send_line: Rc<dyn Fn()> = {
        let (input, conn, status, term, buffer) =
            (input.clone(), conn.clone(), status.clone(), term.clone(), buffer.clone());
        Rc::new(move || {
            let line = input.get();
            match &*conn.borrow() {
                Some(c) if c.is_connected() => {
                    buffer.borrow_mut().push_str(&format!("$ {line}\n"));
                    term.set(buffer.borrow().text().to_string());
                    c.send_input(format!("{line}\r").as_bytes());
                    input.set(String::new());
                }
                _ => {
                    status.set("Still connecting, wait a moment.".into());
                }
            }
        })
    };
    let send_btn = {
        let send_line = send_line.clone();
        button()
            .id("send")
            .px(12.)
            .py(8.)
            .rounded(6.)
            .bg(Color(40, 90, 160, 255))
            .child(text("Send"))
            .on_click(move || send_line())
    };
    let input_field = {
        let send_line = send_line.clone();
        text_input("Type a command, Enter to send", input.clone())
            .id("terminal-input")
            .grow()
            .on_event(move |cx| {
                if cx.phase == EventPhase::Bubble {
                    return;
                }
                if let InputEvent::KeyDown { key: Key::Enter, .. } = &cx.event {
                    send_line();
                    cx.prevent_default();
                    cx.stop_propagation();
                }
            })
    };
    // Follow the window: every resize re-reports the grid so the remote
    // shell reflows with the pane instead of staying at the first size.
    {
        let conn = conn.clone();
        let on_resize = Closure::<dyn FnMut()>::new(move || {
            if let Some(c) = &*conn.borrow() {
                let (cols, rows) = pane_grid();
                c.send_resize(cols, rows);
            }
        });
        if let Some(window) = web_sys::window() {
            let _ = window
                .add_event_listener_with_callback("resize", on_resize.as_ref().unchecked_ref());
        }
        on_resize.forget();
    }

    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(1280.0) as u32;
    let layout = match crate::layout_for_width(width) {
        crate::Layout::Narrow => "narrow",
        crate::Layout::Wide => "wide",
    };
    let view = column()
        .p(12.)
        .gap(10.)
        .child(text("Ridge Next - web controller").id("title"))
        .child(text_signal(move || status.get()).id("status"))
        .child(text(format!("layout: {layout} ({width}px) - render: DOM")))
        .child(text_signal(move || term.get()).id("terminal").text_size(13.).grow())
        .child(row().gap(8.).child(input_field).child(send_btn));
    let mounted = zgx_dom::mount_in_body(&runtime, view);
    zgx_dom::flush();
    std::mem::forget((runtime, mounted));
}
