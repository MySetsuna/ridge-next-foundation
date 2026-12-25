//! The singleton agent panels (`product-ux.md` §7.4 / §6, settled CHG-019,
//! structure landed CHG-025): the settled panel structures rendered over
//! honest empty states — the E-series registry does not exist yet, so every
//! region states its empty truth instead of fabricating agents, groups or
//! events (invariants 3/7).
//!
//! Visual language (CHG-019): borderless rows separated by background
//! layering, group-color dots when groups exist, no accent bars, no full
//! bleed divider lines.
//!
//! The member and history pages are single view sources: the panel's tabs and
//! the independent panes (dual-form `TabKind::Member` / `TabKind::History`)
//! call the same functions, so the two presentations can never drift apart.

use ridge_core::layout::HistoryMode;
use std::rc::Rc;

use ridge_ui::tokens as tok;
use zgx::{compose::prelude::*, reactive::Signal};

use crate::panes::{active_wash, focus_ring, hover_wash, key_activate, tok_rgb, tok_rgb_alpha};

fn label(content: &str) -> View {
    text(content)
        .text_size(tok::font::UI_SIZE_XS as f32)
        .letter_spacing(1.4)
        .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
}

fn empty_row(content: &str) -> View {
    row()
        .w_full()
        .px(tok::space::S5 as f32)
        .py(tok::space::S4 as f32)
        .rounded(tok::radius::MD as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
        .child(
            text(content)
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_FAINT)))
                .truncate(),
        )
}

/// A segmented choice button (same family as the remote panel tabs). The
/// caller rebuilds on the backing signal's change (switch key), so `active`
/// is evaluated per build.
fn seg(title: &str, active: bool, on_click: impl Fn() + 'static) -> View {
    let activate: Rc<dyn Fn()> = Rc::new(on_click);
    let key = activate.clone();
    key_activate(
        div()
            .px(tok::space::S4 as f32)
            .py(tok::space::S2 as f32)
            .rounded(tok::radius::SM as f32)
            .bg(if active { rgba(tok_rgb_alpha(tok::state::SELECTED)) } else { rgba(0x00000000) })
            .child(text(title).text_size(tok::font::UI_SIZE_XS as f32).text_color(rgb(tok_rgb(
                if active { tok::color::FG_DEFAULT } else { tok::color::FG_MUTED },
            ))))
            .hover(hover_wash)
            .active(active_wash)
            .focusable(true)
            .focus(focus_ring),
        key,
    )
    .on_click(move || activate())
}

/// The roster page (§7.4 成员页): group clusters with the group-color dot
/// header are reserved for real data — with an empty registry each region
/// states its empty truth.
pub fn commune_member_page() -> View {
    column()
        .w_full()
        .gap(tok::space::S4 as f32)
        .child(label("名单 · 按组分簇"))
        .child(empty_row("暂无 agent 会话 · registry 随 E 系列接入（§7.1）"))
        .child(label("编组区"))
        .child(empty_row("尚无编组 · 编组后可下发（lead 钉底 + 组底栏就位，§7.7）"))
        .child(label("未分组"))
        .child(empty_row("暂无未分组成员"))
}

/// The history page (§7.4 历史页) with the settled three-mode toggle; the
/// choice is panel view state (persisted per-workspace, §3.7). Rebuilds on
/// the mode signal so the active segment follows each click.
pub fn commune_history_page(history_mode: Signal<HistoryMode>) -> View {
    switch(
        {
            let mode = history_mode.clone();
            move || mode.get()
        },
        {
            let history_mode = history_mode.clone();
            move |_mode: HistoryMode, _cx: &mut Context| {
                let flat = history_mode.clone();
                let cwd = history_mode.clone();
                let agent = history_mode.clone();
                let current = history_mode.clone();
                column()
                    .w_full()
                    .gap(tok::space::S4 as f32)
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(tok::space::S3 as f32)
                            .child(label("历史"))
                            .child(div().grow())
                            .child(seg(
                                "平铺",
                                current.with_untracked(|m| *m == HistoryMode::Flat),
                                move || {
                                    flat.set(HistoryMode::Flat);
                                },
                            ))
                            .child(seg(
                                "cwd 分组",
                                current.with_untracked(|m| *m == HistoryMode::GroupedByCwd),
                                move || {
                                    cwd.set(HistoryMode::GroupedByCwd);
                                },
                            ))
                            .child(seg(
                                "agent 分组",
                                current.with_untracked(|m| *m == HistoryMode::GroupedByAgent),
                                move || {
                                    agent.set(HistoryMode::GroupedByAgent);
                                },
                            )),
                    )
                    .child(empty_row("暂无历史记录 · exited 会话与导入随 E 系列出现（§7.3）"))
            }
        },
    )
}

/// The Commune panel (§7.4): header + member|history tabs over the pages.
/// The pages are the same functions the dual-form independent panes use.
/// Rebuilds on the tab/mode signals so the active segment follows each click.
pub fn commune_panel_view(member_tab: Signal<bool>, history_mode: Signal<HistoryMode>) -> View {
    switch(
        {
            let tab = member_tab.clone();
            let mode = history_mode.clone();
            move || (tab.get(), mode.get())
        },
        {
            let member_tab = member_tab.clone();
            let history_mode = history_mode.clone();
            move |_key: (bool, HistoryMode), _cx: &mut Context| {
                let members = member_tab.clone();
                let history = member_tab.clone();
                let showing = member_tab.clone();
                let key_tab = member_tab.clone();
                let page_mode = history_mode.clone();
                column()
                    .w_full()
                    .h_full()
                    .p(tok::space::S5 as f32)
                    .gap(tok::space::S4 as f32)
                    .child(label("COMMUNE · 公社"))
                    .child(
                        row()
                            .gap(tok::space::S3 as f32)
                            .p(tok::space::S1 as f32)
                            .rounded(tok::radius::MD as f32)
                            .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                            .child(seg("成员", showing.with_untracked(|m| *m), move || {
                                members.set(true);
                            }))
                            .child(seg("历史", !showing.with_untracked(|m| *m), move || {
                                history.set(false);
                            })),
                    )
                    .child(switch(
                        move || key_tab.get(),
                        move |showing_members: bool, _cx: &mut Context| {
                            let page = if showing_members {
                                commune_member_page()
                            } else {
                                commune_history_page(page_mode.clone())
                            };
                            page.grow().w_full()
                        },
                    ))
            }
        },
    )
}

/// The Communion panel (§6 两层): group list + event stream, both stating
/// their empty truth until groups exist.
pub fn communion_panel_view() -> View {
    column()
        .w_full()
        .h_full()
        .p(tok::space::S5 as f32)
        .gap(tok::space::S4 as f32)
        .child(label("COMMUNION · 协作"))
        .child(label("层1 · 组列表"))
        .child(empty_row("尚无组会话 · 向组下发后出现（§6 时序①）"))
        .child(label("层2 · 事件流"))
        .child(empty_row("选择组后显示事件流 · Auto-Run 默认关"))
        .child(
            text("下发 ≠ 编排 · lead 离线禁用不静默改投（不变量 9）")
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_FAINT)))
                .truncate(),
        )
}
