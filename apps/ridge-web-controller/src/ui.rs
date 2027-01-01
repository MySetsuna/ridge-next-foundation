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
    let rows = (((height - 360.0) / 18.0) as i64).clamp(3, 200) as u16;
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

/// What the user actually sees in the input box. Read at send time so a
/// line still composing (Chinese IME) or not yet synced into the signal
/// is sent as shown, never as an empty line.
fn dom_input_value() -> Option<String> {
    let el = web_sys::window()?.document()?.get_element_by_id("terminal-input")?;
    js_sys::Reflect::get(&el, &"value".into()).ok()?.as_string()
}

fn clear_dom_input() {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("terminal-input"))
    {
        let _ = js_sys::Reflect::set(&el, &"value".into(), &"".into());
    }
}

fn scroll_terminal() {
    if let Some(el) =
        web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("terminal"))
    {
        el.set_scroll_top(el.scroll_height());
    }
}

fn copy_text(text: &str) {
    if let Some(w) = web_sys::window() {
        let _ = w.navigator().clipboard().write_text(text);
    }
}

#[wasm_bindgen(start)]
pub fn start() {
    let runtime = Runtime::new();
    let status = runtime.signal("正在连接你的电脑…".to_string());
    let term = runtime.signal("正在连接你的电脑，连上后就能直接打命令。\n".to_string());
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
                status_c.set(format!("连接断了（{code}），正在自动重连…"));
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
                                    status_r.set("还没登录。先打开主站登录，再刷新这一页。".into());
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
                    s1.set(match msg.as_str() {
                        "Connected" => "已连接，可以直接操作".to_string(),
                        "Connecting..." => "正在连接…".to_string(),
                        _ if msg.starts_with("WebSocket error") => {
                            "连接出错，正在自动重试…".to_string()
                        }
                        _ => msg,
                    });
                },
                move |plain| {
                    b1.borrow_mut().push_str(&String::from_utf8_lossy(&plain));
                    t1.set(b1.borrow().text().to_string());
                    scroll_terminal();
                },
                on_close,
            ) {
                Ok(c) => {
                    let (cols, rows) = pane_grid();
                    c.send_resize(cols, rows);
                    status.set("正在连接…".into());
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
                    status.set("连接失败，正在重试…".into());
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
                            .set("还没登录。先打开主站登录，再刷新这一页。".into());
                    }
                }
            });
        }
    }

    // Real typing: one line at a time into the remote shell (Enter or
    // the Send button). Chinese IME composes in this field natively in
    // the browser, then the committed line goes over E2EE as-is.
    let history: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let hist_idx = Rc::new(Cell::new(0usize));
    let input = runtime.signal(String::new());
    let send_line: Rc<dyn Fn()> = {
        let (input, conn, status, term, buffer, history, hist_idx) = (
            input.clone(),
            conn.clone(),
            status.clone(),
            term.clone(),
            buffer.clone(),
            history.clone(),
            hist_idx.clone(),
        );
        Rc::new(move || {
            let line = match dom_input_value() {
                Some(v) if !v.is_empty() => v,
                _ => input.get(),
            };
            match &*conn.borrow() {
                Some(c) if c.is_connected() => {
                    buffer.borrow_mut().push_str(&format!("$ {line}\n"));
                    term.set(buffer.borrow().text().to_string());
                    c.send_input(format!("{line}\r").as_bytes());
                    if !line.trim().is_empty() {
                        history.borrow_mut().push(line);
                        hist_idx.set(history.borrow().len());
                    }
                    input.set(String::new());
                    clear_dom_input();
                    scroll_terminal();
                }
                _ => {
                    status.set("还没连上，等一下再发。".into());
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
            .child(text("发送"))
            .on_click(move || send_line())
    };
    // No on_event here: zgx-dom marks a listened element with the
    // same slot its contenteditable editor uses, so typing into this
    // plain input gets preventDefaulted and never reaches the signal
    // (send then echoes only "$ " + newline). Enter is in index.html.
    let input_field = text_input("输入命令，点发送或按回车", input.clone()).id("terminal-input").grow();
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

    // Phone quick keys, borrowed from the old Ridge mobile virtual
    // keyboard: the keys a phone keyboard cannot produce, sent as the
    // exact bytes a real keyboard sends.
    macro_rules! key_btn {
        ($label:expr, $key:expr) => {{
            let (conn, status) = (conn.clone(), status.clone());
            button()
                .px(6.)
                .py(11.)
                .rounded(8.)
                .grow()
                .bg(Color(30, 41, 59, 255))
                .child(text($label))
                .on_click(move || match &*conn.borrow() {
                    Some(c) if c.is_connected() => {
                        c.send_input(crate::terminal::key_bytes($key).unwrap_or(b""));
                    }
                    _ => {
                        status.set("还没连上，等一下再点。".into());
                    }
                })
        }};
    }
    macro_rules! chip_btn {
        ($label:expr, $cmd:expr) => {{
            let input = input.clone();
            button()
                .px(6.)
                .py(11.)
                .rounded(8.)
                .grow()
                .bg(Color(15, 23, 42, 255))
                .child(text($label))
                .on_click(move || {
                    input.set($cmd.to_string());
                })
        }};
    }
    let keys1 = row()
        .gap(6.)
        .child(key_btn!("Esc", "esc"))
        .child(key_btn!("Tab", "tab"))
        .child(key_btn!("^C", "ctrl-c"))
        .child(key_btn!("^D", "ctrl-d"))
        .child(key_btn!("↑", "up"))
        .child(key_btn!("↓", "down"))
        .child(key_btn!("←", "left"))
        .child(key_btn!("→", "right"));
    let keys2 = row()
        .gap(6.)
        .child(key_btn!("^Z", "ctrl-z"))
        .child(key_btn!("^L", "ctrl-l"))
        .child(key_btn!("^R", "ctrl-r"))
        .child(key_btn!("Home", "home"))
        .child(key_btn!("End", "end"))
        .child(key_btn!("PgUp", "pgup"))
        .child(key_btn!("PgDn", "pgdn"))
        .child(key_btn!("⌫", "backspace"));
    let clear_btn = {
        let (buffer, term) = (buffer.clone(), term.clone());
        button()
            .px(6.)
            .py(11.)
            .rounded(8.)
            .grow()
            .bg(Color(15, 23, 42, 255))
            .child(text("清屏"))
            .on_click(move || {
                buffer.borrow_mut().clear();
                term.set(String::new());
            })
    };
    let copy_btn = {
        let (buffer, status) = (buffer.clone(), status.clone());
        button()
            .px(6.)
            .py(11.)
            .rounded(8.)
            .grow()
            .bg(Color(15, 23, 42, 255))
            .child(text("复制输出"))
            .on_click(move || {
                copy_text(&buffer.borrow().text().to_string());
                status.set("输出已复制".into());
            })
    };
    macro_rules! hist_btn {
        ($label:expr, $back:expr) => {{
            let (history, hist_idx, input) = (history.clone(), hist_idx.clone(), input.clone());
            button()
                .px(6.)
                .py(11.)
                .rounded(8.)
                .grow()
                .bg(Color(15, 23, 42, 255))
                .child(text($label))
                .on_click(move || {
                    let h = history.borrow();
                    if h.is_empty() {
                        return;
                    }
                    let next = if $back {
                        hist_idx.get().saturating_sub(1)
                    } else {
                        (hist_idx.get() + 1).min(h.len())
                    };
                    hist_idx.set(next);
                    input.set(h.get(next).cloned().unwrap_or_default());
                })
        }};
    }
    let chips = row()
        .gap(6.)
        .child(chip_btn!("ls", "ls"))
        .child(chip_btn!("git status", "git status"))
        .child(hist_btn!("历史↑", true))
        .child(hist_btn!("历史↓", false))
        .child(clear_btn)
        .child(copy_btn);

    let view = column()
        .p(10.)
        .gap(8.)
        .child(
            row()
                .gap(10.)
                .child(text("Ridge 手机终端").id("title"))
                .child(text_signal(move || status.get()).id("status").grow()),
        )
        .child(text_signal(move || term.get()).id("terminal").text_size(13.).grow())
        .child(keys1)
        .child(keys2)
        .child(chips)
        .child(row().gap(8.).child(input_field).child(send_btn));
    let mounted = zgx_dom::mount_in_body(&runtime, view);
    zgx_dom::flush();
    std::mem::forget((runtime, mounted));
}
