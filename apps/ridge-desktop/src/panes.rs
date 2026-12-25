//! Pane framework (`product-ux.md` §3.3/§3.7, settled CHG-019): floating
//! rounded tab strips over unified view-stack leaves, real terminal sessions,
//! view placeholders.
//!
//! The strip is custom rather than `zgx_components::tabs_with` because the
//! settled visual language demands floating pills (radius, margins, no strip
//! dividers, selected = background pill); drag reorder reuses the spike-proven
//! `on_drag` / `on_drop` payload pattern.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
};

use ridge_core::layout::{HistoryMode, TabKind};
use ridge_ui::tokens as tok;
use zgx::{
    compose::{Context, prelude::*},
    reactive::Signal,
    terminal::{Terminal, TerminalOptions, terminal},
};
use zgx_desktop::WindowBounds;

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
        (TabKind::Member, _) => "成员".to_string(),
        (TabKind::History, _) => "历史".to_string(),
        (TabKind::Terminal, id) => match id.strip_prefix("terminal-") {
            Some("1") => "pwsh".to_string(),
            Some(n) => format!("pwsh {n}"),
            None => id.to_string(),
        },
        (TabKind::File, "settings") => "设置".to_string(),
        (TabKind::File, "files") => "Files".to_string(),
        (TabKind::File, "search") => "搜索".to_string(),
        (TabKind::File, id) => std::path::Path::new(id)
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| id.to_string()),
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

/// Ellipsize a cwd to its tail — the header shows a collapsed path.
fn collapse_pwd(pwd: &str) -> String {
    if pwd.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = pwd.chars().collect();
    if chars.len() <= 30 {
        return pwd.to_string();
    }
    let tail: String = chars[chars.len() - 24..].iter().collect();
    format!("…{tail}")
}

/// The pane-header title row (`design-system.md` §7-2, CHG-019): bound to the
/// active pane's `TerminalState` — wide windows show `title · cwd` (the title
/// is the real OSC title, falling back to the foreground process name); at
/// narrow widths (≤ 1180px) a real OSC title wins, otherwise the process name
/// yields and the cwd stays. An empty state renders nothing — never a fake
/// label. The agent-running badge is honestly deferred to the E-series
/// registry (state honesty, invariant 7).
pub fn pane_title_row(
    selected: Signal<String>,
    terminals: Terminals,
    window_bounds: Signal<WindowBounds>,
) -> View {
    text_signal(move || {
        let id = selected.get();
        if id.is_empty() {
            return String::new();
        }
        let Some(term) = terminals.borrow().get(&id).cloned() else {
            return String::new();
        };
        let state = term.state();
        let snapshot = state.get();
        let has_osc = !snapshot.title.is_empty();
        let title = if has_osc { snapshot.title.clone() } else { snapshot.process.clone() };
        let pwd = collapse_pwd(&snapshot.pwd);
        let narrow = window_bounds.get().size.0 <= 1180;
        if narrow {
            if has_osc { title } else { pwd }
        } else {
            match (title.is_empty(), pwd.is_empty()) {
                (true, true) => String::new(),
                (true, false) => pwd,
                (false, true) => title,
                (false, false) => format!("{title} · {pwd}"),
            }
        }
    })
    .text_size(10.)
    .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
}

/// The floating tab strip: pill tabs with margins over the 28px pane header
/// (CHG-019: no strip dividers, no active underline — selection is a
/// background pill; tabs drag along the strip to reorder).
pub fn tab_strip(
    tabs: Signal<Vec<UiTab>>,
    selected: Signal<String>,
    on_select: SelectTab,
    on_close: CloseTabFn,
    trailing: Option<View>,
) -> View {
    let key_tabs = tabs.clone();
    let item_tabs = tabs.clone();
    let strip = row()
        .w_full()
        .h(tok::chrome::TAB_HEIGHT as f32)
        .px(6.)
        .gap(4.)
        .items_center()
        .child(keyed(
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
                                text("✕")
                                    .text_size(9.)
                                    .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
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
        ));
    match trailing {
        Some(view) => strip.child(div().grow()).child(view),
        None => strip,
    }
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

/// Everything `leaf_content` needs beyond the tab signals: view state that
/// lives in the shell (created once, cloned per render).
#[derive(Clone)]
pub struct ViewSlots {
    pub root: PathBuf,
    pub expanded: Signal<HashSet<String>>,
    pub files_offset: Signal<f32>,
    pub search_offset: Signal<f32>,
    pub search_query: Signal<String>,
    pub search_hits: Signal<Vec<crate::views::SearchHit>>,
    pub search_submitted: Signal<String>,
    pub contents: Rc<RefCell<HashMap<String, Signal<String>>>>,
    pub on_open: Rc<dyn Fn(String)>,
    pub font_size: Signal<String>,
    pub scrollback: Signal<String>,
    pub font_family: Signal<String>,
    pub default_shell: Signal<String>,
    pub default_cwd: Signal<String>,
    /// Reactive window bounds — drives the narrow-width title rule (§7-2).
    pub window_bounds: Signal<WindowBounds>,
    /// The history three-mode choice (§7.4), shared by the panel page and
    /// the independent history pane so the two presentations stay one source.
    pub history_mode: Signal<HistoryMode>,
}

/// The active tab's content: a real PTY for terminal tabs, the IA v3 tool
/// views (files / search / settings), file contents and honest placeholders.
/// A terminal session is created on first show — honoring the persisted font
/// size and default shell (§4.3) — and lives in `terminals` until its tab
/// closes (drop = kill, §3.3).
pub fn leaf_content(
    tabs: Signal<Vec<UiTab>>,
    selected: Signal<String>,
    terminals: Terminals,
    slots: ViewSlots,
) -> View {
    switch(
        move || selected.get(),
        move |id: String, cx: &mut Context| {
            if id.is_empty() {
                return placeholder("空 pane", "命令面板：新建终端 / 打开 Files 视图");
            }
            let kind = tabs
                .with_untracked(|list| list.iter().find(|tab| tab.id == id).map(|tab| tab.kind))
                .unwrap_or(TabKind::Terminal);
            match kind {
                TabKind::Terminal => {
                    let font_size = slots
                        .font_size
                        .with_untracked(|value| value.parse::<f32>().ok())
                        .map(|size| size.clamp(8., 32.));
                    let command = slots.default_shell.with_untracked(|value| {
                        let text = value.trim();
                        if text.is_empty() { None } else { Some(text.to_string()) }
                    });
                    let working_directory = slots.default_cwd.with_untracked(|value| {
                        let text = value.trim();
                        if text.is_empty() { None } else { Some(PathBuf::from(text)) }
                    });
                    let term = {
                        let mut map = terminals.borrow_mut();
                        if !map.contains_key(&id) {
                            let created = Terminal::new(
                                &cx.runtime(),
                                TerminalOptions {
                                    command,
                                    working_directory,
                                    font_size,
                                    ..Default::default()
                                },
                            );
                            map.insert(id.clone(), created);
                        }
                        map.get(&id).expect("just inserted").clone()
                    };
                    term.focus();
                    terminal(&term).w_full().grow().rounded(tok::radius::MD as f32)
                }
                TabKind::File if id == "settings" => crate::views::settings_view(
                    slots.font_size.clone(),
                    slots.scrollback.clone(),
                    slots.font_family.clone(),
                    slots.default_shell.clone(),
                    slots.default_cwd.clone(),
                ),
                TabKind::File if id == "files" => crate::views::files_view(
                    slots.root.clone(),
                    slots.expanded.clone(),
                    slots.files_offset.clone(),
                    slots.on_open.clone(),
                ),
                TabKind::File if id == "search" => crate::views::search_view(
                    slots.root.clone(),
                    slots.search_offset.clone(),
                    slots.search_query.clone(),
                    slots.search_hits.clone(),
                    slots.search_submitted.clone(),
                    slots.on_open.clone(),
                ),
                TabKind::File => match slots.contents.borrow().get(&id).cloned() {
                    Some(content) => file_content(&id, content),
                    None => placeholder("文件不可用", "已从磁盘消失或从未读取（§4.4 诚实缺失）"),
                },
                // Dual-form independent panes share the panel's view sources.
                TabKind::Member => crate::panels::commune_member_page(),
                TabKind::History => crate::panels::commune_history_page(slots.history_mode.clone()),
                TabKind::Chat => placeholder("成员聊天", "M03 · 嵌入 Commune 成员卡片（§5）"),
                TabKind::Communion => crate::panels::communion_panel_view(),
            }
        },
    )
}

/// A file's contents on a multiline surface. Edits are session drafts
/// (§2.1: drafts are session-scoped); write-back is a later increment.
fn file_content(path: &str, content: Signal<String>) -> View {
    let name = std::path::Path::new(path)
        .file_name()
        .map(|file| file.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    column()
        .w_full()
        .h_full()
        .p(12.)
        .gap(6.)
        .child(
            row()
                .gap(8.)
                .items_center()
                .child(
                    text(name.clone())
                        .text_size(tok::font::UI_SIZE_SM as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
                )
                .child(text(path).text_size(9.).text_color(rgb(tok_rgb(tok::color::FG_FAINT)))),
        )
        .child(text_area(name, content).w_full().grow())
}
