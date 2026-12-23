use zgx::compose::prelude::*;
use zgx_desktop::{Application, WindowOptions};

fn shell() -> View {
    component(|_cx| {
        column().w_full().h_full().p(20.).gap(12.)
            .child(row().items_center().gap(10.)
                .child(text("RIDGE NEXT"))
                .child(text("Native workspace foundation")))
            .child(row().w_full().h_full().gap(12.)
                .child(column().w(220.).h_full().p(12.).gap(8.)
                    .child(text("WORKSPACE"))
                    .child(text("Explorer"))
                    .child(text("Search"))
                    .child(text("Communion")))
                .child(column().flex_grow(1.).h_full().p(12.).gap(8.)
                    .child(text("Welcome to Ridge Next"))
                    .child(text("Native shell is running. Runtime and terminal integrations are not wired yet."))))
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    Application::new()
        .window(WindowOptions {
            title: "Ridge Next".into(),
            width: 1280.,
            height: 800.,
            ..Default::default()
        })
        .run(|cx| {
            cx.render(shell());
        })
}
