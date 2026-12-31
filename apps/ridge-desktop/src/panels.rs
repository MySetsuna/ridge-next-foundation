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

use crate::panes::{
    UiTab, active_wash, disabled_wash, focus_ring, has_tab_kind, hover_wash, key_activate, tok_rgb,
    tok_rgb_alpha,
};
use ridge_core::layout::TabKind;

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
    seg_state(title, active, false, on_click)
}

/// A segmented button that can be disabled (CHG-057): a yielded page's
/// entry takes the shared disabled wash (CHG-042) and answers neither
/// pointer nor keyboard.
fn seg_state(title: &str, active: bool, disabled: bool, on_click: impl Fn() + 'static) -> View {
    let activate: Rc<dyn Fn()> = Rc::new(on_click);
    let key = activate.clone();
    let base = div()
        .px(tok::space::S4 as f32)
        .py(tok::space::S2 as f32)
        .rounded(tok::radius::SM as f32)
        .bg(if active && !disabled {
            rgba(tok_rgb_alpha(tok::state::SELECTED))
        } else {
            rgba(0x00000000)
        })
        .child(text(title).text_size(tok::font::UI_SIZE_XS as f32).text_color(rgb(tok_rgb(
            if disabled {
                tok::color::FG_FAINT
            } else if active {
                tok::color::FG_DEFAULT
            } else {
                tok::color::FG_MUTED
            },
        ))));
    if disabled {
        return base
            .disabled(true)
            .disabled_style(disabled_wash)
            .pointer_events(false)
            .focusable(false);
    }
    key_activate(base.hover(hover_wash).active(active_wash).focusable(true).focus(focus_ring), key)
        .on_click(move || activate())
}

/// Which page the Commune panel renders (CHG-057): the member/history
/// pages are singletons — while the matching independent pane is open it
/// owns the only instance, so the panel yields (renders no page content,
/// entry disabled) instead of showing a second copy. Closing the pane
/// flips the occupancy back and the panel page returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPage {
    Member,
    History,
    MemberYielded,
    HistoryYielded,
}

/// Pure yield decision: the selected page renders only when its pane is
/// closed; an open pane yields that page regardless of the other page.
pub fn panel_page(
    showing_members: bool,
    member_pane_open: bool,
    history_pane_open: bool,
) -> PanelPage {
    match (showing_members, member_pane_open, history_pane_open) {
        (true, true, _) => PanelPage::MemberYielded,
        (true, false, _) => PanelPage::Member,
        (false, _, true) => PanelPage::HistoryYielded,
        (false, _, false) => PanelPage::History,
    }
}

/// The roster page (§7.4 成员页): group clusters with the group-color dot
/// header are reserved for real data — with an empty registry each region
/// states its empty truth.
pub fn commune_member_page() -> View {
    crate::panes::scrollable_y(
        column()
            .w_full()
            .gap(tok::space::S4 as f32)
            .child(label("名单 · 按组分簇"))
            .child(empty_row("暂无 agent 会话 · registry 随 E 系列接入（§7.1）"))
            .child(label("编组区"))
            .child(empty_row("尚无编组 · 编组后可下发（lead 钉底 + 组底栏就位，§7.7）"))
            .child(label("未分组"))
            .child(empty_row("暂无未分组成员")),
    )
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
                crate::panes::scrollable_y(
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
                        .child(empty_row("暂无历史记录 · exited 会话与导入随 E 系列出现（§7.3）")),
                )
            }
        },
    )
}

/// The Commune panel (§7.4): header + member|history tabs over the pages.
/// The pages are the same functions the dual-form independent panes use.
/// Rebuilds on the tab/mode signals so the active segment follows each click.
pub fn commune_panel_view(
    member_tab: Signal<bool>,
    history_mode: Signal<HistoryMode>,
    pane1_tabs: Signal<Vec<UiTab>>,
    pane2_tabs: Signal<Vec<UiTab>>,
) -> View {
    // Singleton occupancy (CHG-057): tracked reads of both panes' tab
    // lists, so opening the member/history pane rebuilds the panel into
    // its yielded form and closing the pane restores the page.
    let occupancy = {
        let pane1_tabs = pane1_tabs.clone();
        let pane2_tabs = pane2_tabs.clone();
        move || {
            (
                has_tab_kind(
                    [pane1_tabs.get().as_slice(), pane2_tabs.get().as_slice()],
                    TabKind::Member,
                ),
                has_tab_kind(
                    [pane1_tabs.get().as_slice(), pane2_tabs.get().as_slice()],
                    TabKind::History,
                ),
            )
        }
    };
    switch(
        {
            let tab = member_tab.clone();
            let mode = history_mode.clone();
            let occupancy = occupancy.clone();
            move || (tab.get(), mode.get(), occupancy())
        },
        {
            let member_tab = member_tab.clone();
            let history_mode = history_mode.clone();
            move |key: (bool, HistoryMode, (bool, bool)), _cx: &mut Context| {
                let (member_pane_open, history_pane_open) = key.2;
                let members = member_tab.clone();
                let history = member_tab.clone();
                let showing = member_tab.clone();
                let key_tab = member_tab.clone();
                let page_mode = history_mode.clone();
                column()
                    .w_full()
                    .h_full()
                    .min_h(0.)
                    .overflow_hidden()
                    .p(tok::space::S5 as f32)
                    .gap(tok::space::S4 as f32)
                    .child(label("COMMUNE · 公社"))
                    .child(
                        row()
                            .gap(tok::space::S3 as f32)
                            .p(tok::space::S1 as f32)
                            .rounded(tok::radius::MD as f32)
                            .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                            .child(seg_state(
                                "成员",
                                showing.with_untracked(|m| *m),
                                member_pane_open,
                                move || {
                                    members.set(true);
                                },
                            ))
                            .child(seg_state(
                                "历史",
                                !showing.with_untracked(|m| *m),
                                history_pane_open,
                                move || {
                                    history.set(false);
                                },
                            )),
                    )
                    .child(switch(
                        move || key_tab.get(),
                        move |showing_members: bool, _cx: &mut Context| {
                            // Yielded pages render no page content at all —
                            // the open pane owns the only instance; the
                            // note says where it went and how it returns.
                            let page = match panel_page(
                                showing_members,
                                member_pane_open,
                                history_pane_open,
                            ) {
                                PanelPage::Member => commune_member_page(),
                                PanelPage::History => commune_history_page(page_mode.clone()),
                                PanelPage::MemberYielded => {
                                    column().w_full().gap(tok::space::S4 as f32).child(empty_row(
                                        "成员页已在独立 pane 中打开 · 关闭该 pane 后此处恢复",
                                    ))
                                }
                                PanelPage::HistoryYielded => {
                                    column().w_full().gap(tok::space::S4 as f32).child(empty_row(
                                        "历史页已在独立 pane 中打开 · 关闭该 pane 后此处恢复",
                                    ))
                                }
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
    crate::panes::scrollable_y(
        column()
            .w_full()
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
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_renders_selected_page_when_no_pane_is_open() {
        assert_eq!(panel_page(true, false, false), PanelPage::Member);
        assert_eq!(panel_page(false, false, false), PanelPage::History);
    }

    #[test]
    fn open_pane_yields_only_its_own_page() {
        // Member pane open: member page yields, history still renders.
        assert_eq!(panel_page(true, true, false), PanelPage::MemberYielded);
        assert_eq!(panel_page(false, true, false), PanelPage::History);
        // History pane open: symmetric.
        assert_eq!(panel_page(false, false, true), PanelPage::HistoryYielded);
        assert_eq!(panel_page(true, false, true), PanelPage::Member);
    }

    #[test]
    fn both_panes_open_yield_both_pages_and_close_restores() {
        assert_eq!(panel_page(true, true, true), PanelPage::MemberYielded);
        assert_eq!(panel_page(false, true, true), PanelPage::HistoryYielded);
        // Closing the panes flips occupancy back — the page returns.
        assert_eq!(panel_page(true, false, true), PanelPage::Member);
        assert_eq!(panel_page(false, false, false), PanelPage::History);
    }
}
