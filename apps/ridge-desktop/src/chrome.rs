//! Header chrome parts (`product-ux.md` §3.1/§2.2, settled CHG-019): the
//! account avatar with its permission menu, workspace tabs with the management
//! dropdown, singleton agent pills, status and the palette hint.
//!
//! Color helpers parse `ridge-ui::tokens` strings into zgx `rgb`/`rgba`
//! values so no view hardcodes a style value (design-system §0).

use std::rc::Rc;

use ridge_core::workspace::WorkspaceEntry;
use ridge_ui::tokens as tok;
use zgx::{compose::prelude::*, reactive::Signal};

use crate::panes::{tok_rgb, tok_rgb_alpha};

/// Window-control dots are OS chrome, outside the product token surface.
const LIGHT_CLOSE: u32 = 0xff5f57;
const LIGHT_MINIMIZE: u32 = 0xfebc2e;
const LIGHT_MAXIMIZE: u32 = 0x28c840;
/// Avatar surface: accent-subtle with a lit edge; the dot is status success.
const AVATAR_BG: u32 = 0x16233a;
const AVATAR_EDGE: u32 = 0x78a0ff;

/// The three window controls, pinned at the top-left corner.
pub fn lights() -> View {
    row()
        .gap(8.)
        .items_center()
        .child(dot(LIGHT_CLOSE))
        .child(dot(LIGHT_MINIMIZE))
        .child(dot(LIGHT_MAXIMIZE))
}

fn dot(color: u32) -> View {
    div().w(11.).h(11.).rounded(999.).bg(rgb(color))
}

/// Status pill dot (logged-in / online).
pub fn status_dot() -> View {
    div().w(7.).h(7.).rounded(999.).bg(rgb(tok_rgb(tok::color::STATUS_SUCCESS_FG)))
}

/// `Ctrl+Shift+P`-style key hint.
pub fn kbd(label: &str) -> View {
    div()
        .px(7.)
        .py(3.)
        .rounded(tok::radius::SM as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .child(text(label).text_size(10.).text_color(rgb(tok_rgb(tok::color::FG_FAINT))))
}

/// A header workspace tab: rounded pill, selected = state background.
pub fn ws_tab(name: String, active: bool, on_click: impl Fn() + 'static) -> View {
    div()
        .h(24.)
        .px(10.)
        .rounded(tok::radius::MD as f32)
        .items_center()
        .bg(if active { rgba(tok_rgb_alpha(tok::state::SELECTED)) } else { rgba(0x00000000) })
        .child(text(name).text_size(tok::font::UI_SIZE_XS as f32).text_color(rgb(tok_rgb(
            if active { tok::color::FG_DEFAULT } else { tok::color::FG_MUTED },
        ))))
        .on_click(on_click)
}

/// A singleton agent pill (`Commune ▾` / `Communion ▾`): click toggles the
/// panel (§3.9), the chevron is decorative in v1.
pub fn agent_pill(label: &'static str, on_click: impl Fn() + 'static) -> View {
    div()
        .h(24.)
        .px(12.)
        .gap(6.)
        .rounded(999.)
        .items_center()
        .bg(rgba(0x12ffffff))
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .child(
            text(label)
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
        )
        .child(text("▼").text_size(8.).text_color(rgb(tok_rgb(tok::color::FG_FAINT))))
        .on_click(on_click)
}

/// The account avatar: circle initial + login dot, anchoring the permission
/// menu (remote connect / accept, settings, sign-out — §3.1).
pub fn avatar_menu(
    open: Signal<bool>,
    on_connect: Rc<dyn Fn()>,
    on_accept: Rc<dyn Fn()>,
    on_settings: Rc<dyn Fn()>,
    on_signout: Rc<dyn Fn()>,
) -> View {
    let anchor = row()
        .id("avatar")
        .items_end()
        .gap(1.)
        .child(
            div()
                .w(24.)
                .h(24.)
                .rounded(999.)
                .items_center()
                .bg(rgb(AVATAR_BG))
                .border(1.)
                .border_color(rgb(AVATAR_EDGE))
                .child(text("Z").text_size(11.).text_color(rgb(0x9db8e8))),
        )
        .child(div().w(7.).h(7.).rounded(999.).bg(rgb(tok_rgb(tok::color::STATUS_SUCCESS_FG))));
    let item = |label: &str, action: Rc<dyn Fn()>| {
        let action = action.clone();
        menu_item(label.to_string()).on_click(move || action())
    };
    menu("账号", open, anchor)
        .child(div().px(10.).py(6.).child(
            text("zengziyu · 已登录").text_size(10.).text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
        ))
        .child(menu_sep())
        .child(item("远程 · 接入（出站）", on_connect))
        .child(item("远程 · 被接入（入站）", on_accept))
        .child(menu_sep())
        .child(item("设置", on_settings))
        .child(menu_sep())
        .child(
            menu_item("退出登录".to_string())
                .text_color(rgb(tok_rgb(tok::color::STATUS_DANGER_FG)))
                .on_click(move || on_signout()),
        )
}

/// The workspace dropdown: list, inline rename row for a fresh untitled
/// workspace, then new-untitled and duplicate (§2.2 — no dialogs, no layout
/// commands anywhere).
#[allow(clippy::too_many_arguments)] // the §2.2 management surface is one cohesive action set
pub fn ws_dropdown(
    open: Signal<bool>,
    entries: Signal<Vec<WorkspaceEntry>>,
    current: Signal<String>,
    on_pick: Rc<dyn Fn(String)>,
    on_new: Rc<dyn Fn()>,
    on_dup: Rc<dyn Fn()>,
    renaming: Signal<bool>,
    rename_name: Signal<String>,
    on_rename: Rc<dyn Fn(String)>,
) -> View {
    let anchor = div()
        .id("ws-more")
        .h(24.)
        .px(8.)
        .rounded(tok::radius::MD as f32)
        .items_center()
        .bg(rgba(0x0a000000))
        .child(text("▾").text_size(10.).text_color(rgb(tok_rgb(tok::color::FG_MUTED))));
    let key_entries = entries.clone();
    let item_entries = entries.clone();
    let pick_current = current.clone();
    let list = keyed(
        move || key_entries.get().iter().map(|entry| entry.id.clone()).collect::<Vec<_>>(),
        move |id: String, _cx: &mut zgx::compose::Context| {
            let entries = item_entries.clone();
            let current = pick_current.clone();
            let on_pick = on_pick.clone();
            let name = entries
                .with_untracked(|list| {
                    list.iter().find(|entry| entry.id == id).map(|entry| entry.name.clone())
                })
                .unwrap_or_else(|| id.clone());
            let label = if current.with_untracked(|c| *c == id) {
                format!("{name} · 当前")
            } else {
                name
            };
            menu_item(label).on_click(move || on_pick(id.clone()))
        },
    );
    let rename_state = renaming.clone();
    let rename_text = rename_name.clone();
    let confirm = on_rename.clone();
    menu("工作区", open, anchor)
        .child(list)
        .child(menu_sep())
        .child(menu_item("新建未命名工作区".to_string()).on_click({
            let on_new = on_new.clone();
            move || on_new()
        }))
        .child(menu_item("复制当前为新工作区".to_string()).on_click({
            let on_dup = on_dup.clone();
            move || on_dup()
        }))
        .child(switch(
            move || rename_state.get(),
            move |on: bool, _cx: &mut Context| {
                if !on {
                    return div();
                }
                let confirm = confirm.clone();
                let input_signal = rename_text.clone();
                let value = rename_text.clone();
                row()
                    .gap(6.)
                    .px(8.)
                    .py(4.)
                    .items_center()
                    .child(text_input("工作区名", input_signal).w(150.).h(26.))
                    .child(
                        button()
                            .h(26.)
                            .px(8.)
                            .rounded(tok::radius::SM as f32)
                            .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                            .child(text_span_ok())
                            .on_click(move || confirm(value.with_untracked(|v| v.clone()))),
                    )
            },
        ))
}

fn text_span_ok() -> View {
    text("↵ 确认").text_size(10.).text_color(rgb(tok_rgb(tok::color::FG_DEFAULT)))
}

fn menu_sep() -> View {
    div().h(1.).w_full().bg(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
}
