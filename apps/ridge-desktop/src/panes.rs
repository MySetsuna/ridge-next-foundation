//! Pane framework (`product-ux.md` §3.3/§3.7, settled CHG-019): floating
//! rounded tab strips over unified view-stack leaves, real terminal sessions,
//! view placeholders.
//!
//! The strip is custom rather than `zgx_components::tabs_with` because the
//! settled visual language demands floating pills (radius, margins, no strip
//! dividers, selected = background pill); drag reorder reuses the spike-proven
//! `on_drag` / `on_drop` payload pattern.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use ridge_core::layout::TabKind;
use ridge_ui::tokens as tok;
use zgx::{
    compose::{Context, prelude::*},
    reactive::Signal,
    terminal::{Terminal, TerminalOptions, terminal},
};

pub type SelectTab = Rc<dyn Fn(String)>;
pub type CloseTabFn = Rc<dyn Fn(String)>;
/// Live terminal sessions keyed by tab id; dropping a session ends its PTY
/// (plain shell close = kill, `product-ux.md` §3.3).
pub type Terminals = Rc<RefCell<HashMap<String, Terminal>>>;

/// One view-stack entry the UI shows (persisted as `TabRef`: id + kind).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiTab {
    pub id: String,
    pub kind: TabKind,
}

impl UiTab {
    pub fn terminal(id: impl Into<String>) -> Self {
        Self { id: id.into(), kind: TabKind::Terminal }
    }
    pub fn file(id: impl Into<String>) -> Self {
        Self { id: id.into(), kind: TabKind::File }
    }
}

/// The visible label for a persisted tab — `TabRef` stores no label, so it is
/// derived from id + kind the same way on save and restore.
pub fn label_for(tab: &UiTab) -> String {
    match (tab.kind, tab.id.as_str()) {
        (TabKind::Terminal, id) => match id.strip_prefix("terminal-") {
            Some("1") => "pwsh".to_string(),
            Some(n) => format!("pwsh {n}"),
            None => id.to_string(),
        },
        (TabKind::File, "settings") => "设置".to_string(),
        (TabKind::File, "files") => "Files".to_string(),
        (_, id) => id.to_string(),
    }
}

fn selected_bg(selected: Signal<String>, id: String) -> impl Fn() -> Styles {
    move || {
        if selected.get() == id {
            Styles::new().bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
        } else {
            Styles::new().bg(rgba(0x00000000))
        }
    }
}

/// `rgba(r,g,b,a)` token string → `0xRRGGBBAA`.
pub fn tok_rgb_alpha(token: &str) -> u32 {
    let inner = token.trim_start_matches("rgba(").trim_end_matches(')');
    let mut parts = inner.split(',').map(str::trim);
    let r = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let g = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let b = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let a = parts
        .next()
        .and_then(|v| v.parse::<f32>().ok())
        .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u32)
        .unwrap_or(255);
    (r << 24) | (g << 16) | (b << 8) | a
}

/// `#rrggbb` token string → `0xRRGGBB`.
pub fn tok_rgb(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0)
}

/// The floating tab strip: pill tabs with margins over the 28px pane header
/// (CHG-019: no strip dividers, no active underline — selection is a
/// background pill; tabs drag along the strip to reorder).
pub fn tab_strip(
    tabs: Signal<Vec<UiTab>>,
    selected: Signal<String>,
    on_select: SelectTab,
    on_close: CloseTabFn,
) -> View {
    let key_tabs = tabs.clone();
    let item_tabs = tabs.clone();
    row().w_full().h(tok::chrome::TAB_HEIGHT as f32).px(6.).gap(4.).items_center().child(keyed(
        move || key_tabs.get().iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
        move |id: String, _cx: &mut Context| {
            let lookup_tabs = item_tabs.clone();
            let select_tabs = item_tabs.clone();
            let drop_tabs = item_tabs.clone();
            let style_selected = selected.clone();
            let click_selected = selected.clone();
            let close_selected = selected.clone();
            let close_fn = on_close.clone();
            let select_fn = on_select.clone();
            let label = lookup_tabs
                .with_untracked(|list| list.iter().find(|tab| tab.id == id).map(label_for))
                .unwrap_or_else(|| id.clone());
            let drag_id = id.clone();
            let drop_id = id.clone();
            let close_id = id.clone();
            let select_id = id.clone();
            div()
                .id(format!("tab-{id}"))
                .h(22.)
                .px(10.)
                .gap(7.)
                .items_center()
                .rounded(tok::radius::MD as f32)
                .reactive_style(selected_bg(style_selected, id.clone()))
                .child(text(label).text_size(tok::font::UI_SIZE_XS as f32))
                .child(
                    div()
                        .id(format!("close-{close_id}"))
                        .w(14.)
                        .h(14.)
                        .rounded(tok::radius::SM as f32)
                        .items_center()
                        .child(
                            text("✕").text_size(9.).text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
                        )
                        .on_click({
                            let on_close = close_fn.clone();
                            let tabs_for_check = select_tabs.clone();
                            let selected = close_selected.clone();
                            let id = close_id.clone();
                            move || {
                                on_close(id.clone());
                                // If the closed tab was selected, fall back
                                // to a neighbour (target runs before bubble).
                                let still = tabs_for_check
                                    .with_untracked(|list| list.iter().any(|tab| tab.id == id));
                                if !still && selected.with_untracked(|s| *s == id) {
                                    let neighbour = tabs_for_check.with_untracked(|list| {
                                        list.first().map(|tab| tab.id.clone())
                                    });
                                    if let Some(next) = neighbour {
                                        selected.set(next);
                                    }
                                }
                            }
                        }),
                )
                .on_click({
                    let on_select = select_fn.clone();
                    let tabs = select_tabs.clone();
                    let selected = click_selected.clone();
                    let id = select_id.clone();
                    move || {
                        // A bubbled click after close must not reselect a
                        // tab that no longer exists.
                        if tabs.with_untracked(|list| list.iter().any(|tab| tab.id == id)) {
                            selected.set(id.clone());
                            on_select(id.clone());
                        }
                    }
                })
                .on_drag(move || drag_id.clone())
                .drag_preview(|dragged: &String| {
                    div()
                        .px(8.)
                        .py(4.)
                        .rounded(tok::radius::MD as f32)
                        .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                        .child(text(dragged.clone()).text_size(tok::font::UI_SIZE_XS as f32))
                })
                .on_drop(move |dragged: &String, _| {
                    if dragged == &drop_id {
                        return;
                    }
                    drop_tabs.update(|list| {
                        let Some(from) = list.iter().position(|tab| tab.id == *dragged) else {
                            return;
                        };
                        let moved = list.remove(from);
                        let to =
                            list.iter().position(|tab| tab.id == drop_id).unwrap_or(list.len());
                        list.insert(to, moved);
                    });
                })
        },
    ))
}

fn placeholder(title: &str, note: &str) -> View {
    column()
        .w_full()
        .h_full()
        .gap(8.)
        .justify_center()
        .items_center()
        .child(
            text(title)
                .text_size(tok::font::UI_SIZE_LG as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
        )
        .child(
            text(note)
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
        )
}

fn settings_view() -> View {
    column()
        .w_full()
        .h_full()
        .p(24.)
        .gap(14.)
        .child(
            text("设置")
                .text_size(tok::font::UI_SIZE_XL as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
        )
        .child(
            text("视图 · 命令面板 Ctrl+Shift+P 亦可打开（设置=视图，IA v3）")
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
        )
        .child(setting_row("字号", "8–32 · Ctrl+= / Ctrl+- / Ctrl+0"))
        .child(setting_row("scrollback", "100–10000 · 默认 2000"))
        .child(setting_row("终端字体族", "font.code.family"))
        .child(setting_row("默认 shell / cwd", "每 pane 可切换"))
}

fn setting_row(label: &str, value: &str) -> View {
    row()
        .w_full()
        .h(38.)
        .px(14.)
        .rounded(tok::radius::MD as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
        .items_center()
        .child(
            text(label)
                .text_size(tok::font::UI_SIZE_SM as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
        )
        .child(
            text(value)
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
        )
}

fn files_view() -> View {
    column().w_full().h_full().p(16.).gap(8.).child(
        text("Files 视图 · M01 后续增量")
            .text_size(tok::font::UI_SIZE_SM as f32)
            .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
    )
}

/// The active tab's content: a real PTY for terminal tabs, placeholders for
/// the view kinds. A terminal session is created on first show and lives in
/// `terminals` until its tab closes (drop = kill).
pub fn leaf_content(
    tabs: Signal<Vec<UiTab>>,
    selected: Signal<String>,
    terminals: Terminals,
) -> View {
    switch(
        move || selected.get(),
        move |id: String, cx: &mut Context| {
            let kind = tabs
                .with_untracked(|list| list.iter().find(|tab| tab.id == id).map(|tab| tab.kind))
                .unwrap_or(TabKind::Terminal);
            match kind {
                TabKind::Terminal => {
                    let term = {
                        let mut map = terminals.borrow_mut();
                        if !map.contains_key(&id) {
                            let created = Terminal::new(&cx.runtime(), TerminalOptions::default());
                            map.insert(id.clone(), created);
                        }
                        map.get(&id).expect("just inserted").clone()
                    };
                    term.focus();
                    terminal(&term).w_full().grow().rounded(tok::radius::MD as f32)
                }
                TabKind::File if id == "settings" => settings_view(),
                TabKind::File => files_view(),
                TabKind::Chat => placeholder("成员聊天", "M03 · 嵌入 Commune 成员卡片（§5）"),
                TabKind::Communion => placeholder("Communion", "M03 · 组事件流（§6）"),
            }
        },
    )
}
