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

use crate::panes::{active_wash, focus_control, focus_ring, hover_wash, tok_rgb, tok_rgb_alpha};

/// Window-control dots are OS chrome, outside the product token surface.
const LIGHT_CLOSE: u32 = 0xff5f57;
const LIGHT_MINIMIZE: u32 = 0xfebc2e;
const LIGHT_MAXIMIZE: u32 = 0x28c840;
/// The three window controls, pinned at the top-left corner. With no native
/// title bar (CHG-032) these dots are the window's only close / minimize /
/// maximize affordance: each is a 24px hit target with the state hover wash.
pub fn lights(
    on_minimize: Rc<dyn Fn()>,
    on_maximize: Rc<dyn Fn()>,
    on_close: Rc<dyn Fn()>,
) -> View {
    // Window controls sit at the top-left on every platform (CHG-049); macOS
    // keeps the traffic-light order (close, minimize, maximize), Windows and
    // Linux show the window function keys (minimize, maximize, close).
    let row = row().gap(tok::space::S2 as f32).items_center();
    if cfg!(target_os = "macos") {
        row.child(light(LIGHT_CLOSE, "关闭窗口", on_close))
            .child(light(LIGHT_MINIMIZE, "最小化", on_minimize))
            .child(light(LIGHT_MAXIMIZE, "最大化 / 还原", on_maximize))
    } else {
        row.child(light(LIGHT_MINIMIZE, "最小化", on_minimize))
            .child(light(LIGHT_MAXIMIZE, "最大化 / 还原", on_maximize))
            .child(light(LIGHT_CLOSE, "关闭窗口", on_close))
    }
}

fn light(color: u32, label: &'static str, on_click: Rc<dyn Fn()>) -> View {
    let action = on_click.clone();
    focus_control(
        move || {
            div()
                .w(24.)
                .h(24.)
                .rounded(tok::radius::FULL as f32)
                .items_center()
                .justify_center()
                .hover(hover_wash)
                .active(active_wash)
                .child(div().w(11.).h(11.).rounded(tok::radius::FULL as f32).bg(rgb(color)))
                .tooltip(label)
        },
        action,
    )
}

/// Status pill dot (logged-in / online).
pub fn status_dot() -> View {
    div()
        .w(7.)
        .h(7.)
        .rounded(tok::radius::FULL as f32)
        .bg(rgb(tok_rgb(tok::color::STATUS_SUCCESS_FG)))
}

/// `Ctrl+Shift+P`-style key hint.
pub fn kbd(label: &str) -> View {
    div()
        .px(tok::space::S4 as f32)
        .py(tok::space::S1 as f32)
        .rounded(tok::radius::SM as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .child(
            text(label)
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
        )
}

/// A header workspace tab: rounded pill, selected = state background.
pub fn ws_tab(name: String, active: bool, on_click: impl Fn() + 'static) -> View {
    let action: Rc<dyn Fn()> = Rc::new(on_click);
    focus_control(
        move || {
            div()
                .h(24.)
                .px(tok::space::S5 as f32)
                .rounded(tok::radius::MD as f32)
                .items_center()
                .border(1.)
                .border_color(rgb(0))
                .bg(if active {
                    rgba(tok_rgb_alpha(tok::state::SELECTED))
                } else {
                    rgba(0x00000000)
                })
                .child(text(name).text_size(tok::font::UI_SIZE_XS as f32).text_color(rgb(tok_rgb(
                    if active { tok::color::FG_DEFAULT } else { tok::color::FG_MUTED },
                ))))
                .hover(hover_wash)
                .active(active_wash)
        },
        action,
    )
}

/// A singleton agent pill (`Commune ▾` / `Communion ▾`): click toggles the
/// panel (§3.9), the chevron is decorative in v1.
pub fn agent_pill(label: &'static str, on_click: impl Fn() + 'static) -> View {
    let action: Rc<dyn Fn()> = Rc::new(on_click);
    focus_control(
        move || {
            row()
                .h(24.)
                .px(tok::space::S5 as f32)
                .gap(tok::space::S3 as f32)
                .rounded(tok::radius::FULL as f32)
                .items_center()
                .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                .border(1.)
                .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
                .child(
                    text(label)
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
                )
                .child(crate::ui::icon(
                    crate::ui::ICON_CHEVRON_DOWN,
                    10.0,
                    tok_rgb(tok::color::FG_FAINT),
                ))
                .hover(hover_wash)
                .active(active_wash)
        },
        action,
    )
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
        .gap(tok::space::S1 as f32)
        .child(
            div()
                .w(24.)
                .h(24.)
                .rounded(tok::radius::FULL as f32)
                .items_center()
                .bg(rgb(tok_rgb(tok::color::ACCENT_SUBTLE)))
                .hover(hover_wash)
                .active(active_wash)
                .border(1.)
                .border_color(rgb(tok_rgb(tok::color::ACCENT_HOVER)))
                .child(
                    text("Z")
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_ON_ACCENT))),
                ),
        )
        .child(
            div()
                .w(7.)
                .h(7.)
                .rounded(tok::radius::FULL as f32)
                .bg(rgb(tok_rgb(tok::color::STATUS_SUCCESS_FG))),
        );
    let item = |label: &str, action: Rc<dyn Fn()>| {
        let action = action.clone();
        menu_item(label.to_string()).on_click(move || action())
    };
    menu("账号", open, anchor)
        .child(
            div().px(tok::space::S4 as f32).py(tok::space::S3 as f32).child(
                text("zengziyu · 已登录")
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
            ),
        )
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
        .w(24.)
        .h(24.)
        .rounded(tok::radius::MD as f32)
        .items_center()
        .justify_center()
        .hover(hover_wash)
        .active(active_wash)
        .focusable(true)
        .focus(focus_ring)
        .child(crate::ui::icon(crate::ui::ICON_CHEVRON_DOWN, 10.0, tok_rgb(tok::color::FG_MUTED)));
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
                    .gap(tok::space::S3 as f32)
                    .px(tok::space::S4 as f32)
                    .py(tok::space::S2 as f32)
                    .items_center()
                    .child(
                        text_input("工作区名", input_signal)
                            .w(150.)
                            .h(tok::density::CONTROL_HEIGHT as f32),
                    )
                    .child(
                        button()
                            .h(tok::density::CONTROL_HEIGHT as f32)
                            .px(tok::space::S4 as f32)
                            .rounded(tok::radius::SM as f32)
                            .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                            .child(text_span_ok())
                            .on_click(move || confirm(value.with_untracked(|v| v.clone()))),
                    )
            },
        ))
}

fn text_span_ok() -> View {
    text("↵ 确认")
        .text_size(tok::font::UI_SIZE_XS as f32)
        .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT)))
}

fn menu_sep() -> View {
    div().h(1.).w_full().bg(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
}
