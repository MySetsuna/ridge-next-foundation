//! Header chrome parts (`product-ux.md` §3.1/§2.2, settled CHG-019): the
//! account avatar with its permission menu, workspace tabs with the management
//! dropdown, singleton agent pills, status and the palette hint.
//!
//! Color helpers parse `ridge-ui::tokens` strings into zgx `rgb`/`rgba`
//! values so no view hardcodes a style value (design-system §0).

use std::rc::Rc;

use ridge_core::workspace::WorkspaceEntry;
use ridge_ui::tokens as tok;
use zgx::{
    compose::{Placement, PlacementEdge, PlacementSide, prelude::*},
    reactive::Signal,
    scene::Rect,
};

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
                .max_w(200.)
                .min_w(56.)
                .flex_shrink(1.)
                .flex_nowrap()
                .overflow_hidden()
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
                .child(text(name).truncate().text_size(tok::font::UI_SIZE_XS as f32).text_color(
                    rgb(tok_rgb(if active {
                        tok::color::FG_DEFAULT
                    } else {
                        tok::color::FG_MUTED
                    })),
                ))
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
                .min_w(0.)
                .flex_shrink(1.)
                .overflow_hidden()
                .px(tok::space::S5 as f32)
                .gap(tok::space::S3 as f32)
                .rounded(tok::radius::FULL as f32)
                .items_center()
                .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                .border(1.)
                .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
                .child(
                    text(label)
                        .truncate()
                        .min_w(0.)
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

/// Real account projection for the avatar (never a hardcoded person):
/// initial from the username/email, green dot only when logged in, and a
/// menu label carrying username + plan, or an honest not-logged-in state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountView {
    pub initial: String,
    pub label: String,
    pub logged_in: bool,
}

pub fn account_view(
    display: Option<&str>,
    plan: Option<&str>,
    logged_in: bool,
    note: &str,
) -> AccountView {
    let display = display.map(str::trim).filter(|name| !name.is_empty());
    // Not logged in: the default little-crab character avatar, whatever
    // stale name an expired session still carries.
    let initial = if logged_in {
        display
            .and_then(|name| name.chars().next())
            .map(|ch| ch.to_uppercase().collect::<String>())
            .unwrap_or_else(|| "🦀".to_string())
    } else {
        "🦀".to_string()
    };
    let label = if logged_in {
        let plan = plan
            .map(str::trim)
            .filter(|plan| !plan.is_empty())
            .map(|plan| format!(" · {plan}"))
            .unwrap_or_default();
        format!("{} · 已登录{plan}", display.unwrap_or("未命名"))
    } else {
        match display {
            Some(name) => format!("{name} · {note}"),
            None => note.to_string(),
        }
    };
    AccountView { initial, label, logged_in }
}

/// A remote menu entry: disabled with a hover explanation until logged in.
fn remote_item(label: &str, action: Rc<dyn Fn()>, logged_in: bool) -> View {
    let view = menu_item(label.to_string()).on_click(move || action());
    if logged_in { view } else { view.disabled(true).tooltip("需要登录后才能使用远程功能") }
}

/// The account avatar: circle initial + login dot, anchoring the permission
/// menu (remote connect / accept, settings, sign-out ? ?3.1). Rebuilds when
/// the real session projection changes (login, expiry, sign-out).
pub fn avatar_menu(
    open: Signal<bool>,
    account: Signal<AccountView>,
    on_login: Rc<dyn Fn()>,
    on_connect: Rc<dyn Fn()>,
    on_accept: Rc<dyn Fn()>,
    on_settings: Rc<dyn Fn()>,
    on_signout: Rc<dyn Fn()>,
) -> View {
    switch(
        move || account.get(),
        move |account: AccountView, _cx: &mut Context| {
            let dot = if account.logged_in {
                tok::color::STATUS_SUCCESS_FG
            } else {
                tok::color::FG_FAINT
            };
            let anchor = button()
                .id("avatar")
                .items_end()
                .gap(tok::space::S1 as f32)
                .child(
                    div()
                        .w(24.)
                        .h(24.)
                        .rounded(tok::radius::FULL as f32)
                        .items_center()
                        .justify_center()
                        .bg(rgb(tok_rgb(tok::color::ACCENT_SUBTLE)))
                        .hover(hover_wash)
                        .active(active_wash)
                        .border(1.)
                        .border_color(rgb(tok_rgb(tok::color::ACCENT_HOVER)))
                        .child(
                            text(account.initial.clone())
                                .text_size(tok::font::UI_SIZE_XS as f32)
                                .text_color(rgb(tok_rgb(tok::color::FG_ON_ACCENT))),
                        ),
                )
                .child(div().w(7.).h(7.).rounded(tok::radius::FULL as f32).bg(rgb(tok_rgb(dot))))
                .tooltip(if account.logged_in {
                    account.label.clone()
                } else {
                    "未登录 · 点击登录".to_string()
                });
            let item = |label: &str, action: Rc<dyn Fn()>| {
                let action = action.clone();
                menu_item(label.to_string()).on_click(move || action())
            };
            let signout_label = if account.logged_in { "退出登录" } else { "未登录" };
            let on_signout = on_signout.clone();
            // 头像在右上角：菜单右对齐展开，否则会被窗口右边缘裁掉。
            menu("账号", open.clone(), anchor)
                .placement(Placement {
                    side: PlacementSide::Bottom,
                    align: PlacementEdge::End,
                    offset: 4.,
                })
                .child(
                    div().px(tok::space::S4 as f32).py(tok::space::S3 as f32).child(
                        text(account.label.clone())
                            .text_size(tok::font::UI_SIZE_XS as f32)
                            .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
                    ),
                )
                .child(menu_sep())
                .child(if account.logged_in { div() } else { item("登录", on_login.clone()) })
                .child(remote_item("远程 · 接入设备", on_connect.clone(), account.logged_in))
                .child(remote_item("远程 · 被接入", on_accept.clone(), account.logged_in))
                .child(menu_sep())
                .child(item("设置", on_settings.clone()))
                .child(menu_sep())
                .child(
                    menu_item(signout_label.to_string())
                        .text_color(rgb(tok_rgb(tok::color::STATUS_DANGER_FG)))
                        .disabled(!account.logged_in)
                        .on_click(move || on_signout()),
                )
        },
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
    let anchor = button()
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

#[cfg(test)]
mod tests {
    use super::account_view;

    #[test]
    fn account_view_uses_real_username_and_plan() {
        let view = account_view(Some("jiang"), Some("free"), true, "已登录");
        assert_eq!(view.initial, "J");
        assert_eq!(view.label, "jiang · 已登录 · free");
        assert!(view.logged_in);
    }

    #[test]
    fn account_view_honest_when_logged_out_or_expired() {
        let out = account_view(None, None, false, "未登录");
        assert_eq!(out.initial, "🦀");
        assert_eq!(out.label, "未登录");
        assert!(!out.logged_in);
        let expired = account_view(Some("jiang"), Some("free"), false, "登录已过期");
        assert_eq!(expired.initial, "🦀");
        assert_eq!(expired.label, "jiang · 登录已过期");
        assert!(!expired.logged_in);
    }
}
