//! M00.4 terminal spike.
//!
//! Connects a real ConPTY session through zgx's public terminal API: the
//! `Terminal` controller owns the session and the zgx `terminal` backend owns
//! the PTY; this app only mounts the view and reports state/events as
//! machine-readable lines consumed by `scripts/windows-terminal-spike.ps1`.
//!
//! `RIDGE_TERM_COMMAND` overrides the command line (the default is the login
//! shell); `ZGX_SECONDS` closes the window after that many seconds.
use std::{cell::RefCell, rc::Rc, time::Duration};

use zgx::{
    compose::prelude::*,
    terminal::{Terminal, TerminalOptions, terminal},
};
use zgx_desktop::{Application, WindowOptions};

fn build(cx: &mut zgx_desktop::WindowContext) {
    let command = std::env::var("RIDGE_TERM_COMMAND").ok().filter(|value| !value.is_empty());
    let working_directory =
        std::env::var("RIDGE_TERM_CWD").ok().filter(|value| !value.is_empty()).map(Into::into);
    println!("TERM options command={:?} cwd={:?}", command, working_directory);
    let options = TerminalOptions { command, working_directory, ..Default::default() };

    let term = Terminal::new(&cx.ui.runtime, options);
    // Keep the subscription alive until the window closes.
    let events = Rc::new(RefCell::new(Some(term.on_event(|event| {
        println!("TERM event {event:?}");
    }))));

    let state = term.state();
    let header = row()
        .w_full()
        .h(32.)
        .items_center()
        .gap(12.)
        .child(text("Ridge terminal spike").text_size(16.))
        .child(text_signal({
            let state = state.clone();
            move || {
                let snapshot = state.get();
                format!(
                    "columns={} rows={} focused={} exited={:?} process={}",
                    snapshot.columns,
                    snapshot.rows,
                    snapshot.focused,
                    snapshot.exited,
                    snapshot.process
                )
            }
        }));

    let view = cx.render(
        column()
            .w_full()
            .h_full()
            .p(8.)
            .gap(8.)
            .child(header)
            .child(terminal(&term).grow().w_full().rounded(8.)),
    );

    // A state line whenever the grid, focus, process or exit changes.
    {
        let state = state.clone();
        let node = view.node();
        cx.ui.bind(node, move || {
            let snapshot = state.get();
            println!(
                "TERM state columns={} rows={} focused={} exited={:?} process={}",
                snapshot.columns,
                snapshot.rows,
                snapshot.focused,
                snapshot.exited,
                snapshot.process
            );
        });
    }

    term.focus();
    // Focus is posted to the next safe point; re-assert it once the view is
    // up, so the terminal node holds scene focus for keyboard input.
    let refocus = term.clone();
    cx.tasks.spawn(async move {
        zgx::timer::sleep(Duration::from_millis(300)).await;
        refocus.focus();
    });
    // Diagnostic hook (M00 matrix): write text into the session as if typed,
    // to attribute a UI-keys-vs-PTY-path failure. `RIDGE_TERM_INPUT` may use
    // `\r`, `\n` and `\e` (ESC) escapes.
    if let Some(text) = std::env::var("RIDGE_TERM_INPUT").ok().filter(|value| !value.is_empty()) {
        let text = text.replace("\\r", "\r").replace("\\n", "\n").replace("\\e", "\x1b");
        let injected = term.clone();
        cx.tasks.spawn(async move {
            zgx::timer::sleep(Duration::from_millis(1500)).await;
            injected.input(text);
        });
    }

    let closing_term = term.clone();
    cx.on_closed(move || {
        drop(events.borrow_mut().take());
        let snapshot = closing_term.state().with_untracked(|state| state.clone());
        println!(
            "TERM closed columns={} rows={} exited={:?}",
            snapshot.columns, snapshot.rows, snapshot.exited
        );
    });

    println!("READY");
    if let Some(seconds) =
        zgx::env::var("ZGX_SECONDS").ok().and_then(|value| value.parse::<f64>().ok())
        && seconds > 0.0
    {
        let window = cx.window.clone();
        cx.tasks.spawn(async move {
            zgx::timer::sleep(Duration::from_secs_f64(seconds)).await;
            window.close();
        });
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    Application::new()
        .window(WindowOptions {
            title: "Ridge terminal spike".into(),
            width: 900.,
            height: 560.,
            ..Default::default()
        })
        .run(build)
}
