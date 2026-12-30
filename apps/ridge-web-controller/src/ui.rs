//! M2 zgx-dom mount + M5 DOM terminal view. Narrow (<640px) shell:
//! single column, status first, terminal fills remaining height.
#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use zgx::compose::{button, column, row, text, text_signal};
use zgx::reactive::Runtime;
use zgx::scene::Color;
use zgx::style::Styled;

use crate::net::browser::connect;
use crate::terminal::TerminalBuffer;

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
    let status = runtime.signal("Idle · DOM terminal (no GPU needed)".to_string());
    let term = runtime.signal(
        "Ridge Next web controller\nDOM/canvas terminal ready. Connect sends relay-open over WSS.\n"
            .to_string(),
    );
    let buffer = Rc::new(RefCell::new(TerminalBuffer::default()));
    buffer.borrow_mut().push_str(&term.get());

    let (status_c, term_c, buffer_c) = (status.clone(), term.clone(), buffer.clone());
    let connect_btn = button()
        .id("connect")
        .px(12.).py(8.).rounded(6.)
        .bg(Color(40, 90, 160, 255))
        .child(text("Connect (WSS relay)"))
        .on_click(move || {
            let (host, token) = host_and_token();
            let (s1, s2) = (status_c.clone(), status_c.clone());
            let (t1, b1) = (term_c.clone(), buffer_c.clone());
            match connect(&host, &token,
                move |msg| { s1.set(msg); },
                move |frame| {
                    let kind = crate::net::frame_kind(&frame);
                    b1.borrow_mut().push_str(&format!("[{kind}] {frame}\n"));
                    t1.set(b1.borrow().text().to_string());
                }) {
                Ok(conn) => {
                    s2.set(format!("Connecting wss://{host}/ws ..."));
                    std::mem::forget(conn);
                }
                Err(_) => { s2.set("Connect failed: WebSocket constructor error".into()); }
            }
        });

    let (term_e, buffer_e) = (term.clone(), buffer.clone());
    let echo_btn = button()
        .id("echo")
        .px(12.).py(8.).rounded(6.)
        .bg(Color(50, 110, 70, 255))
        .child(text("Echo test (offline UI)"))
        .on_click(move || {
            buffer_e.borrow_mut()
                .push_str("$ echo RIDGE_REMOTE_OK\nRIDGE_REMOTE_OK\n");
            term_e.set(buffer_e.borrow().text().to_string());
        });

    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(1280.0) as u32;
    let layout = match crate::layout_for_width(width) {
        crate::Layout::Narrow => "narrow",
        crate::Layout::Wide => "wide",
    };

    let view = column()
        .p(12.).gap(10.)
        .child(text("Ridge Next · web controller").id("title"))
        .child(text_signal(move || status.get()).id("status"))
        .child(text(format!("layout: {layout} ({width}px) · render: DOM")))
        .child(row().gap(8.).children([connect_btn, echo_btn]))
        .child(text_signal(move || term.get()).id("terminal").grow());

    let mounted = zgx_dom::mount_in_body(&runtime, view);
    zgx_dom::flush();
    std::mem::forget((runtime, mounted));
}
