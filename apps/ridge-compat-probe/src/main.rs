//! M00.2 Windows zgx compatibility probe.
//!
//! This development-only app exercises the local zgx `main` path dependencies
//! with labelled editors, focus tracking, shortcut dispatch and native IME
//! events. It prints machine-readable event lines consumed by
//! `scripts/windows-zgx-compat.ps1`.
use std::time::Duration;

use zgx::{
    compose::prelude::*,
    input::{EventPhase, InputEvent},
    scene::Color,
};
use zgx_desktop::{Application, WindowOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    Application::new()
        .window(WindowOptions {
            title: "Ridge compatibility probe".into(),
            width: 640.,
            height: 340.,
            ..Default::default()
        })
        .run(|cx| {
            let first = cx.ui.signal(String::new());
            let second = cx.ui.signal(String::new());
            let editor = |label: &'static str, model: zgx::reactive::Signal<String>| {
                let typed = model.clone();
                text_input(label, model)
                    .id(label)
                    .size(560., 44.)
                    .p(10.)
                    .text_size(22.)
                    .bg(Color(38, 51, 72, 255))
                    .focus(|s| {
                        s.border(2.).border_over(true).border_color(Color(121, 184, 255, 255))
                    })
                    .on_event(move |event| {
                        if event.phase == EventPhase::Target {
                            match &event.event {
                                InputEvent::ImePreedit { text, cursor } => {
                                    println!("PREEDIT {label} {text:?} {cursor:?}")
                                }
                                InputEvent::ImeCommit(text) => {
                                    println!("COMMIT {label} {text:?}")
                                }
                                InputEvent::Focus => println!("FOCUS {label}"),
                                InputEvent::KeyDown {
                                    key: zgx::input::Key::Character(c),
                                    modifiers,
                                    ..
                                } if modifiers.control && c == "k" => {
                                    println!("SHORTCUT {label} after {:?}", typed.get())
                                }
                                InputEvent::Blur => println!("BLUR {label}"),
                                _ => {}
                            }
                        }
                    })
            };
            cx.render(
                column()
                    .p(24.)
                    .gap(12.)
                    .text_color(Color(231, 236, 246, 255))
                    .child(
                        row()
                            .items_center()
                            .gap(10.)
                            .child(text("Ridge compatibility probe"))
                            .child(text("M00.2 Windows zgx validation")),
                    )
                    .child(editor("first", first.clone()))
                    .child(editor("second", second.clone())),
            );
            let close_first = first.clone();
            let close_second = second.clone();
            let viewport = cx.viewport.clone();
            let semantics = cx.ui.semantics.clone();
            cx.on_closed(move || {
                println!("VIEWPORT {:?}", viewport.get());
                for (_, node) in semantics.borrow().iter() {
                    println!("SEMANTIC {:?} {:?}", node.label, node.value);
                }
                println!("FINAL first={:?} second={:?}", close_first.get(), close_second.get())
            });
            let window = cx.window.clone();
            let tick_first = first.clone();
            let tick_second = second.clone();
            let input = cx.ui.input.clone();
            let tick_viewport = cx.viewport.clone();
            println!("READY");
            cx.tasks.spawn(async move {
                let ticks = zgx::env::var("ZGX_SECONDS")
                    .ok()
                    .and_then(|s| s.parse::<usize>().ok())
                    .map_or(300, |s| s * 2);
                for tick in 0..ticks {
                    zgx::timer::sleep(Duration::from_millis(500)).await;
                    println!(
                        "MODEL {tick} first={:?} second={:?} focus={:?} viewport={:?}",
                        tick_first.get(),
                        tick_second.get(),
                        input.focused(),
                        tick_viewport.get()
                    );
                }
                window.close();
            });
        })
}
