//! M2 zgx-dom mount + M5 DOM terminal. M3: real E2EE echo.
#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use zgx::compose::{button, column, row, text, text_input, text_signal};
use zgx::input::{EventPhase, InputEvent, Key};
use zgx::reactive::Runtime;
use zgx::scene::Color;
use zgx::style::Styled;

use crate::net::browser::{connect, Connection};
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
    let height = window
        .and_then(|w| w.inner_height().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(800.0);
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
        if let Some(v) = pair.strip_prefix("token=") { token = v.to_string(); }
    }
    if token.is_empty() {
        if let Ok(Some(store)) = window.local_storage() {
            if let Ok(Some(v)) = store.get_item("ridge_token") { token = v; }
        }
    }
    (host, token)
}

#[wasm_bindgen(start)]
pub fn start() {
    let runtime = Runtime::new();
    let status = runtime.signal("Idle · DOM terminal".to_string());
    let term = runtime.signal(
        "Ridge Next web controller\nConnect, then Echo sends real E2EE input.\n".to_string());
    let buffer = Rc::new(RefCell::new(TerminalBuffer::default()));
    buffer.borrow_mut().push_str(&term.get());
    let conn: Rc<RefCell<Option<Connection>>> = Rc::new(RefCell::new(None));

    let (status_c, term_c, buffer_c, conn_c) =
        (status.clone(), term.clone(), buffer.clone(), conn.clone());
    let connect_btn = button()
        .id("connect").px(12.).py(8.).rounded(6.)
        .bg(Color(40, 90, 160, 255))
        .child(text("Connect (WSS relay)"))
        .on_click(move || {
            let (host, token) = host_and_token();
            let (s1, s2) = (status_c.clone(), status_c.clone());
            let (t1, b1) = (term_c.clone(), buffer_c.clone());
            match connect(&host, &token,
                move |msg| { s1.set(msg); },
                move |plain| {
                    b1.borrow_mut().push_str(&String::from_utf8_lossy(&plain));
                    t1.set(b1.borrow().text().to_string());
                }) {
                Ok(c) => {
                    // Report the pane size up front (queued until the
                    // E2EE handshake lands) so the remote shell starts
                    // at this window's grid, not the 120x32 default.
                    let (cols, rows) = pane_grid();
                    c.send_resize(cols, rows);
                    s2.set(format!("Connecting wss://{host}/ws ..."));
                    *conn_c.borrow_mut() = Some(c);
                }
                Err(_) => { s2.set("Connect failed".into()); }
            }
        });

    let (term_e, buffer_e, conn_e, status_e) =
        (term.clone(), buffer.clone(), conn.clone(), status.clone());
    let echo_btn = button()
        .id("echo").px(12.).py(8.).rounded(6.)
        .bg(Color(50, 110, 70, 255))
        .child(text("Echo test (E2EE)"))
        .on_click(move || {
            match &*conn_e.borrow() {
                Some(c) if c.is_connected() => {
                    buffer_e.borrow_mut().push_str("$ echo RIDGE_E2EE_OK\n");
                    term_e.set(buffer_e.borrow().text().to_string());
                    c.send_input(b"echo RIDGE_E2EE_OK\r");
                }
                _ => { status_e.set("Echo needs E2EE established first".into()); }
            }
        });

    // Real typing: one line at a time into the remote shell (Enter or
    // the Send button). Chinese IME composes in this field natively in
    // the browser, then the committed line goes over E2EE as-is.
    let input = runtime.signal(String::new());
    let send_line: Rc<dyn Fn()> = {
        let (input, conn, status, term, buffer) = (
            input.clone(),
            conn.clone(),
            status.clone(),
            term.clone(),
            buffer.clone(),
        );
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
                    status.set("Connect and wait for E2EE first".into());
                }
            }
        })
    };
    let send_btn = {
        let send_line = send_line.clone();
        button()
            .id("send").px(12.).py(8.).rounded(6.)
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
            let _ = window.add_event_listener_with_callback(
                "resize",
                on_resize.as_ref().unchecked_ref(),
            );
        }
        on_resize.forget();
    }

    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64()).unwrap_or(1280.0) as u32;
    let layout = match crate::layout_for_width(width) {
        crate::Layout::Narrow => "narrow",
        crate::Layout::Wide => "wide",
    };
    let view = column().p(12.).gap(10.)
        .child(text("Ridge Next · web controller").id("title"))
        .child(text_signal(move || status.get()).id("status"))
        .child(text(format!("layout: {layout} ({width}px) · render: DOM")))
        .child(row().gap(8.).children([connect_btn, echo_btn]))
        .child(
            text_signal(move || term.get())
                .id("terminal")
                .text_size(13.)
                .grow(),
        )
        .child(row().gap(8.).child(input_field).child(send_btn));
    let mounted = zgx_dom::mount_in_body(&runtime, view);
    zgx_dom::flush();
    std::mem::forget((runtime, mounted));
}
