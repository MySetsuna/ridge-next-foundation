//! Header chrome parts (`product-ux.md` §3.1/§2.2, settled CHG-019): the
//! account avatar with its permission menu, workspace tabs with the management
//! dropdown, singleton agent pills, status and the palette hint.
//!
//! Color helpers parse `ridge-ui::tokens` strings into zgx `rgb`/`rgba`
//! values so no view hardcodes a style value (design-system §0).

use std::rc::Rc;

use ridge_core::workspace::WorkspaceEntry;
use ridge_ui::tokens as tok;
use zgx::{compose::prelude::*, reactive::Signal, scene::Rect};

use crate::panes::{
    MenuActionFn, active_wash, focus_control, focus_ring, hover_wash, menu_action_item, tok_rgb,
    tok_rgb_alpha,
};

/// CHG-059 decision (option A): keep the frameless self-drawn header and
/// let zgx supply the OS window behaviour instead of restoring a native
/// title bar (option B). Verified in the adjacent zgx checkout:
/// `Titlebar::Inset` draws Windows 11 caption buttons over the content and
/// reports them through `WM_NCHITTEST`, so Snap Layouts, tooltips and the
/// system menu work; macOS keeps its native traffic lights inset over the
/// header; Linux draws libadwaita-style buttons in the desktop's order.
/// The old self-drawn lights are gone — the platform controls are the only
/// close / minimize / maximize affordance now.
///
/// Reserve the strip the platform controls occupy on `left` or right, so
/// header content never slides under them. Width follows the live
/// `WindowInfo::controls` rect (fullscreen reports `None`, reserving
/// nothing); the header's own horizontal padding is already inside it.
pub fn caption_inset(controls: Signal<Option<Rect>>, left: bool) -> View {
    switch(
        move || {
            controls.get().and_then(|rect| {
                let on_left = rect.x < 200.;
                if on_left == left {
                    // Whole points are enough for a spacer; bucketing keeps
                    // resize from rebuilding it every pixel on the right.
                    let width = if left { rect.x + rect.width } else { rect.width };
                    Some(width.round() as i32)
                } else {
                    None
                }
            })
        },
        move |width: Option<i32>, _cx: &mut Context| match width {
            Some(width) => {
                div().w((width as f32 - tok::space::S5 as f32).max(0.)).h_full().shrink_0()
            }
            None => div().w(0.).h_full().shrink_0(),
        },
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
/// Right-click opens the workspace menu (CHG-043 R-001): rename, split
/// right/down and close, all dispatched by command id for this workspace;
/// closing the last workspace is disabled, matching `WorkspaceBook`.
pub fn ws_tab(
    id: String,
    name: String,
    active: bool,
    can_close: bool,
    on_click: impl Fn() + 'static,
    on_menu: MenuActionFn,
) -> View {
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
    .context_menu(move |_: &zgx::compose::ContextMenuEvent| {
        vec![
            menu_action_item("重命名", "rename-workspace", id.clone(), on_menu.clone()),
            menu_action_item("在右侧分割", "split-right", id.clone(), on_menu.clone()),
            menu_action_item("在下侧分割", "split-down", id.clone(), on_menu.clone()),
            menu_action_item("关闭工作区", "close-workspace", id.clone(), on_menu.clone())
                .disabled(!can_close),
        ]
    })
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
