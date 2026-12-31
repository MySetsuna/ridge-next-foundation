//! The IA v3 tool views (`product-ux.md` §2.3/§3.2/§4.3, settled CHG-022):
//! Files browses the real directory tree, Search runs a real content search,
//! Settings binds the persisted store. All data is local and truthful —
//! missing files and empty results are honest states, never fabrications
//! (invariants 3/7).

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
};

use ridge_ui::tokens as tok;
use zgx::{compose::prelude::*, reactive::Signal};

/// Directories skipped by both the tree walk and the search.
fn is_skipped(name: &str) -> bool {
    name.starts_with('.') || name == "target"
}

/// One visible row of the flattened Files tree (a `keyed` key: Hash + Eq).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TreeRow {
    pub depth: usize,
    pub path: String,
    pub is_dir: bool,
    pub name: String,
}

/// Depth-first flatten of `root`'s visible rows: directories first (sorted),
/// recursing only into expanded ones. Pure — unit-tested against a fixture.
pub fn flatten(root: &Path, expanded: &HashSet<String>) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    walk(root, 0, expanded, &mut rows);
    rows
}

fn walk(dir: &Path, depth: usize, expanded: &HashSet<String>, rows: &mut Vec<TreeRow>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| {
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        (!is_dir, entry.file_name().to_string_lossy().to_lowercase())
    });
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if is_skipped(&name) {
            continue;
        }
        let path = entry.path();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let key = path.to_string_lossy().to_string();
        rows.push(TreeRow { depth, path: key.clone(), is_dir, name });
        if is_dir && expanded.contains(&key) {
            walk(&path, depth + 1, expanded, rows);
        }
    }
}

/// One search hit (path + 1-based line number + the line itself); a `keyed`
/// key so rows react to new results.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SearchHit {
    pub path: String,
    pub line_no: usize,
    pub line: String,
}

/// Substring search over the visible tree; skips binary-looking files and
/// caps both per-file size and total hits so a walk can never storm.
pub fn search(root: &Path, query: &str, cap: usize) -> Vec<SearchHit> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let query = query.to_lowercase();
    let mut hits = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if hits.len() >= cap {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut subdirs = Vec::new();
        let mut files: Vec<_> = entries.flatten().collect();
        files.sort_by_key(|entry| entry.file_name().to_string_lossy().to_lowercase());
        for entry in files {
            let name = entry.file_name().to_string_lossy().to_string();
            if is_skipped(&name) {
                continue;
            }
            let path = entry.path();
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                subdirs.push(path);
                continue;
            }
            if hits.len() >= cap {
                break;
            }
            let Ok(bytes) = std::fs::read(&path) else { continue };
            if bytes.len() > 512 * 1024 || bytes.contains(&0) {
                continue;
            }
            let Ok(text) = String::from_utf8(bytes) else { continue };
            for (index, line) in text.lines().enumerate() {
                if line.to_lowercase().contains(&query) {
                    hits.push(SearchHit {
                        path: path.to_string_lossy().to_string(),
                        line_no: index + 1,
                        line: line.chars().take(200).collect(),
                    });
                    if hits.len() >= cap {
                        break;
                    }
                }
            }
        }
        subdirs.reverse();
        stack.extend(subdirs);
    }
    hits
}

fn small_label(content: &str) -> View {
    text(content)
        .text_size(tok::font::UI_SIZE_XS as f32)
        .letter_spacing(1.4)
        .text_color(rgb(crate::panes::tok_rgb(tok::color::FG_MUTED)))
}

fn fg(kind: &str) -> u32 {
    crate::panes::tok_rgb(kind)
}

/// The Files view: a real tree; directories toggle, files open (§2.3).
pub fn files_view(
    root: PathBuf,
    expanded: Signal<HashSet<String>>,
    offset: Signal<f32>,
    on_open: Rc<dyn Fn(String)>,
) -> View {
    let root_label = root.to_string_lossy().to_string();
    let key_root = root.clone();
    let getter_expanded = expanded.clone();
    column()
        .w_full()
        .h_full()
        .p(tok::space::S5 as f32)
        .gap(tok::space::S3 as f32)
        .child(
            row().gap(tok::space::S4 as f32).items_center().child(small_label("FILES")).child(
                text(root_label)
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(fg(tok::color::FG_FAINT))),
            ),
        )
        .child(crate::panes::ridge_scroll(offset).grow().min_h(0.).w_full().child(
            column().w_full().gap(tok::space::S1 as f32).child(keyed(
                move || {
                    let set = getter_expanded.get();
                    flatten(&key_root, &set)
                },
                move |row_data: TreeRow, _cx: &mut Context| {
                    let expanded = expanded.clone();
                    let on_open = on_open.clone();
                    let path = row_data.path.clone();
                    let name = row_data.name.clone();
                    let indent = (row_data.depth as f32) * 14. + 4.;
                    let is_dir = row_data.is_dir;
                    let toggle_path = row_data.path.clone();
                    let activate: Rc<dyn Fn()> = {
                        let expanded = expanded.clone();
                        let on_open = on_open.clone();
                        let toggle_path = toggle_path.clone();
                        let path = path.clone();
                        Rc::new(move || {
                            if is_dir {
                                expanded.update(|set| {
                                    if !set.remove(&toggle_path) {
                                        set.insert(toggle_path.clone());
                                    }
                                });
                            } else {
                                on_open(path.clone());
                            }
                        })
                    };
                    let key = activate.clone();
                    let row_view = row()
                        .w_full()
                        .h(24.)
                        .px(tok::space::S3 as f32)
                        .gap(tok::space::S3 as f32)
                        .items_center()
                        .rounded(tok::radius::SM as f32)
                        .pl(indent + 6.)
                        .child(
                            text(if is_dir {
                                if expanded.with_untracked(|set| set.contains(&toggle_path)) {
                                    "▾"
                                } else {
                                    "▸"
                                }
                            } else {
                                "·"
                            })
                            .text_size(tok::font::UI_SIZE_XS as f32)
                            .text_color(rgb(fg(tok::color::FG_FAINT))),
                        )
                        .child(
                            text(name)
                                .truncate()
                                .min_w(0.)
                                .text_size(tok::font::UI_SIZE_SM as f32)
                                .text_color(rgb(fg(if is_dir {
                                    tok::color::FG_DEFAULT
                                } else {
                                    tok::color::FG_MUTED
                                }))),
                        )
                        .hover(crate::panes::hover_wash)
                        .focusable(true)
                        .focus(crate::panes::focus_ring)
                        .on_click(move || activate());
                    crate::panes::key_activate(row_view, key)
                },
            )),
        ))
}

/// The Search view: honest empty / no-results states; hits open files (§3.2).
/// The query/hits/submitted signals live in the shell so state survives
/// switching away and back.
pub fn search_view(
    root: PathBuf,
    offset: Signal<f32>,
    query: Signal<String>,
    hits: Signal<Vec<SearchHit>>,
    submitted: Signal<String>,
    on_open: Rc<dyn Fn(String)>,
) -> View {
    let root_for_run = root.clone();
    let run_query = query.clone();
    let run_hits = hits.clone();
    let run_submitted = submitted.clone();
    let run = move || {
        let text = run_query.with_untracked(|q| q.clone());
        let results = search(&root_for_run, &text, 500);
        run_submitted.set(text);
        run_hits.set(results);
    };
    let status_hits = hits.clone();
    column()
        .w_full()
        .h_full()
        .p(tok::space::S5 as f32)
        .gap(tok::space::S4 as f32)
        .child(small_label("SEARCH"))
        .child(
            row()
                .gap(tok::space::S3 as f32)
                .items_center()
                .child(text_input("搜索内容…", query).h(30.).grow())
                .child(
                    button()
                        .h(30.)
                        .px(tok::space::S5 as f32)
                        .rounded(tok::radius::MD as f32)
                        .bg(rgba(crate::panes::tok_rgb_alpha(tok::state::SELECTED)))
                        .child(text("搜索").text_size(tok::font::UI_SIZE_SM as f32))
                        .on_click({
                            let run = run.clone();
                            move || run()
                        }),
                ),
        )
        .child(
            crate::panes::ridge_scroll(offset)
                .child(column().w_full().gap(tok::space::S1 as f32).child(keyed(
                    move || hits.get(),
                    move |hit: SearchHit, _cx: &mut Context| {
                        let on_open = on_open.clone();
                        let path = hit.path.clone();
                        let shown = hit.path.clone();
                        row()
                            .w_full()
                            .px(tok::space::S4 as f32)
                            .py(tok::space::S3 as f32)
                            .gap(tok::space::S4 as f32)
                            .rounded(tok::radius::SM as f32)
                            .items_center()
                            .child(
                                text(format!("{}:{}", hit.line_no, hit.line))
                                    .text_size(tok::font::UI_SIZE_XS as f32)
                                    .text_color(rgb(fg(tok::color::FG_DEFAULT))),
                            )
                            .child(
                                text(shown)
                                    .text_size(tok::font::UI_SIZE_XS as f32)
                                    .text_color(rgb(fg(tok::color::FG_FAINT))),
                            )
                            .on_click(move || on_open(path.clone()))
                    },
                )))
                .grow(),
        )
        .child(
            text_signal(move || {
                let query = submitted.get();
                if query.is_empty() {
                    "输入关键字搜索当前工作区".to_string()
                } else if status_hits.get().is_empty() {
                    format!("「{query}」无结果")
                } else {
                    format!("「{query}」· {} 处", status_hits.get().len())
                }
            })
            .text_size(tok::font::UI_SIZE_XS as f32)
            .text_color(rgb(fg(tok::color::FG_FAINT))),
        )
}

/// The theme picker's state (design-system §2.1, CHG-038): the active id,
/// the registered choices (`id`, `label`), the switch action and any surfaced
/// file-load note.
#[derive(Clone)]
pub struct ThemeSlots {
    pub active: Signal<String>,
    pub list: Vec<(String, String)>,
    pub on_switch: Rc<dyn Fn(String)>,
    pub note: String,
}

/// Settings sections (CHG-041, prototype ⑩): 终端 / 主题.
const SECTION_TERMINAL: usize = 0;
const SECTION_THEME: usize = 1;

/// Parse a persisted numeric setting into the slider's value, clamped to
/// the approved range; an unparseable store value falls back honestly to
/// `fallback` instead of fabricating a position.
fn range_value(raw: &str, min: f32, max: f32, fallback: f32) -> f32 {
    raw.trim().parse::<f32>().map(|value| value.clamp(min, max)).unwrap_or(fallback)
}

/// The Settings view bound to the live store (§4.3, CHG-041): a 190px
/// section nav （终端 / 主题， `state.selected` on the active entry) beside
/// tokenised content. Font size / scrollback are 28px
/// (`density.control.height`) zgx `slider` range controls whose numeric
/// value echoes live and writes back into the persisted string signals, so
/// the existing close-time save in `main.rs` lands them in settings.json;
/// `ridge_core::settings` still clamps on save. The signature is unchanged:
/// `panes::leaf_content` (outside CHG-041's allowed paths) is the caller.
pub fn settings_view(
    font_size: Signal<String>,
    scrollback: Signal<String>,
    font_family: Signal<String>,
    default_shell: Signal<String>,
    default_cwd: Signal<String>,
    themes: ThemeSlots,
) -> View {
    component(move |cx| {
        let runtime = cx.runtime();
        let section = cx.state(SECTION_TERMINAL);
        // Slider values bridge the persisted String signals (§4.3 ranges:
        // font 8–32, scrollback 100–10000; defaults match ridge-core).
        let font_num =
            cx.state(range_value(&font_size.with_untracked(|value| value.clone()), 8., 32., 13.));
        let scroll_num = cx.state(range_value(
            &scrollback.with_untracked(|value| value.clone()),
            100.,
            10_000.,
            2_000.,
        ));
        for (num, store) in
            [(font_num.clone(), font_size.clone()), (scroll_num.clone(), scrollback.clone())]
        {
            cx.retain(runtime.effect(move || {
                store.set(format!("{}", num.get().round() as i64));
            }));
        }
        let settings_y = cx.state(0f32);
        let settings_x = cx.state(0f32);
        let nav = column()
            .w(190.)
            .shrink_0()
            .gap(tok::space::S2 as f32)
            .child(settings_nav_item("终端", SECTION_TERMINAL, section.clone()))
            .child(settings_nav_item("主题", SECTION_THEME, section.clone()));
        let content = switch(
            {
                let section = section.clone();
                move || section.get()
            },
            move |active: usize, _cx: &mut Context| {
                if active == SECTION_THEME {
                    column()
                        .w_full()
                        .gap(tok::space::S5 as f32)
                        .child(theme_row(themes.clone()))
                        .child(ansi_swatches())
                } else {
                    column()
                        .w_full()
                        .gap(tok::space::S5 as f32)
                        .child(range_row("字号", font_num.clone(), 8., 32., 1., "pt", false))
                        // Honest labels (CHG-033): zgx's terminal API has no
                        // scrollback field yet, and the font family reaches
                        // the terminal through the theme's FONT_MONO token
                        // (CHG-040), not through TerminalOptions.
                        // Disabled until zgx exposes scrollback (CHG-042):
                        // honest label plus the unified disabled style and
                        // no pointer/keyboard response.
                        .child(range_row(
                            "scrollback · 待 zgx 接口，当前不生效",
                            scroll_num.clone(),
                            100.,
                            10_000.,
                            100.,
                            "行",
                            true,
                        ))
                        .child(setting_row(
                            "终端字体族（空 = 默认）· 主题桥接后生效",
                            font_family.clone(),
                        ))
                        .child(setting_row("默认 shell（空 = 登录 shell）", default_shell.clone()))
                        .child(setting_row("默认 cwd（空 = home）", default_cwd.clone()))
                }
            },
        );
        column()
            .w_full()
            .h_full()
            .p(tok::space::S7 as f32)
            .gap(tok::space::S5 as f32)
            .child(
                text("设置")
                    .text_size(tok::font::UI_SIZE_XL as f32)
                    .text_color(rgb(fg(tok::color::FG_DEFAULT))),
            )
            .child(
                text("终端设置集（§4.3）· 关闭时落盘 APPDATA/RidgeNext/settings.json")
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(fg(tok::color::FG_MUTED))),
            )
            .child(
                // Content taller/wider than the pane scrolls (vertical and
                // horizontal) instead of clipping at the pane edge.
                crate::panes::ridge_scroll(settings_y).grow().w_full().min_h(0.).child(
                    crate::panes::ridge_scroll_x(settings_x).w_full().child(
                        row()
                            .min_w(660.)
                            .w_full()
                            .gap(tok::space::S6 as f32)
                            .child(nav)
                            .child(content.grow().min_w(0.)),
                    ),
                ),
            )
    })
}

/// One settings nav entry; the active section carries the `state.selected`
/// wash (CHG-041 R-001), hover answers with `state.hover` via `hover_wash`.
fn settings_nav_item(label: &str, target: usize, section: Signal<usize>) -> View {
    let style_section = section.clone();
    let click_section = section.clone();
    let key_section = section;
    let activate: Rc<dyn Fn()> = Rc::new(move || {
        key_section.set(target);
    });
    let row_view = row()
        .w_full()
        .h(tok::density::CONTROL_HEIGHT as f32)
        .px(tok::space::S4 as f32)
        .items_center()
        .rounded(tok::radius::MD as f32)
        .reactive_style(move || {
            if style_section.get() == target {
                Styles::new().bg(rgba(crate::panes::tok_rgb_alpha(tok::state::SELECTED)))
            } else {
                Styles::new()
            }
        })
        .hover(crate::panes::hover_wash)
        .focusable(true)
        .focus(crate::panes::focus_ring)
        .child(
            text(label)
                .text_size(tok::font::UI_SIZE_SM as f32)
                .text_color(rgb(fg(tok::color::FG_DEFAULT))),
        )
        .on_click(move || {
            click_section.set(target);
        });
    crate::panes::key_activate(row_view, activate)
}

/// A numeric setting as a range control (CHG-041 R-002): zgx `slider` at
/// `density.control.height` (28px), stepped, with the live value echoed
/// beside it. The caller bridges `value` back into the persisted store.
fn range_row(
    name: &str,
    value: Signal<f32>,
    min: f32,
    max: f32,
    step: f32,
    unit: &str,
    disabled: bool,
) -> View {
    let echo = value.clone();
    let unit = unit.to_string();
    // Disabled rows (CHG-042): `state.disabled`底 + `fg.faint` 文本, and the
    // slider takes no pointer or keyboard input (`disabled(true)` plus
    // explicit `pointer_events(false)` / `focusable(false)`, R-002).
    let label_color = if disabled { tok::color::FG_FAINT } else { tok::color::FG_DEFAULT };
    let echo_color = if disabled { tok::color::FG_FAINT } else { tok::color::FG_MUTED };
    let control = slider(name, value, min..=max)
        .step(step)
        .h(tok::density::CONTROL_HEIGHT as f32)
        .grow()
        .disabled(disabled)
        .disabled_style(crate::panes::disabled_wash)
        .pointer_events(!disabled)
        .focusable(!disabled);
    let row_view = row()
        .w_full()
        .gap(tok::space::S4 as f32)
        .items_center()
        .rounded(tok::radius::MD as f32)
        .child(
            text(name)
                .text_size(tok::font::UI_SIZE_SM as f32)
                .text_color(rgb(fg(label_color)))
                .truncate()
                .min_w(0.)
                .flex_shrink(1.)
                .w(190.),
        )
        .child(control)
        .child(
            text_signal(move || format!("{} {unit}", echo.get().round() as i64))
                .text_size(tok::font::UI_SIZE_SM as f32)
                .text_color(rgb(fg(echo_color)))
                .w(72.),
        );
    if disabled {
        row_view.bg(rgba(crate::panes::tok_rgb_alpha(tok::state::DISABLED)))
    } else {
        row_view
    }
}

/// The terminal 16-colour preview (CHG-041 R-003): two rows of eight
/// swatches generated from `terminal::ANSI` on the terminal background,
/// under a sample line in `terminal.fg`. Preview only — it never writes a
/// theme (switching stays CHG-037/038's `theme_row`).
fn ansi_swatches() -> View {
    let mut grid = column().w_full().gap(tok::space::S2 as f32);
    for row_index in 0..2 {
        let mut strip = row().w_full().gap(tok::space::S2 as f32);
        for column_index in 0..8 {
            let color = tok::terminal::ANSI[row_index * 8 + column_index];
            strip = strip.child(
                div()
                    .grow()
                    .h(tok::density::CONTROL_HEIGHT as f32)
                    .rounded(tok::radius::SM as f32)
                    .border(1.)
                    .border_color(rgb(fg(tok::color::BORDER_DEFAULT)))
                    .bg(rgb(fg(color))),
            );
        }
        grid = grid.child(strip);
    }
    column()
        .w_full()
        .gap(tok::space::S3 as f32)
        .child(
            text("终端 16 色预览（terminal.ansi.0–15）")
                .text_size(tok::font::UI_SIZE_SM as f32)
                .text_color(rgb(fg(tok::color::FG_DEFAULT))),
        )
        .child(
            column()
                .w_full()
                .p(tok::space::S5 as f32)
                .gap(tok::space::S4 as f32)
                .rounded(tok::radius::MD as f32)
                .bg(rgb(fg(tok::terminal::BG)))
                .child(
                    text("Ridge 终端预览 · AaBbCc 0123")
                        .text_size(tok::font::UI_SIZE_SM as f32)
                        .text_color(rgb(fg(tok::terminal::FG))),
                )
                .child(grid),
        )
}

/// Theme choice bound to the design-system §2 themes (`ridge-dark` plus the
/// valid `themes/*.json` entries). Switching takes effect immediately; a
/// corrupt or unknown-version file is surfaced here as a visible note rather
/// than silently dropped.
fn theme_row(theme: ThemeSlots) -> View {
    let active_theme = theme.active.clone();
    let on_theme = theme.on_switch.clone();
    let theme_note = theme.note.clone();
    let mut chips = row().gap(tok::space::S3 as f32).items_center();
    for (id, label) in theme.list.clone() {
        let active = active_theme.clone();
        let id_for_state = id.clone();
        let id_for_click = id.clone();
        let on_theme = on_theme.clone();
        let selected = active.with_untracked(|current| current == &id_for_state);
        let chip = button()
            .h(tok::density::CONTROL_HEIGHT as f32)
            .px(tok::space::S5 as f32)
            .rounded(tok::radius::MD as f32)
            .bg(if selected {
                rgba(crate::panes::tok_rgb_alpha(tok::state::SELECTED))
            } else {
                rgba(crate::panes::tok_rgb_alpha(tok::state::HOVER))
            })
            .child(text(label).text_size(tok::font::UI_SIZE_SM as f32))
            .on_click(move || on_theme(id_for_click.clone()));
        chips = chips.child(chip);
    }
    column()
        .w_full()
        .gap(tok::space::S3 as f32)
        .child(
            text("主题（design-system §2）")
                .text_size(tok::font::UI_SIZE_SM as f32)
                .text_color(rgb(fg(tok::color::FG_DEFAULT))),
        )
        .child(chips)
        .child(
            text_signal({
                let active_theme = active_theme.clone();
                let note = theme_note.clone();
                move || {
                    if note.is_empty() {
                        format!(
                            "主题文件：APPDATA/RidgeNext/themes/*.json · 当前：{}",
                            active_theme.get()
                        )
                    } else {
                        format!("主题：{note}")
                    }
                }
            })
            .text_size(tok::font::UI_SIZE_XS as f32)
            .text_color(rgb(fg(tok::color::FG_FAINT))),
        )
}

fn setting_row(name: &str, value: Signal<String>) -> View {
    row()
        .w_full()
        .gap(tok::space::S4 as f32)
        .items_center()
        .child(
            text(name)
                .text_size(tok::font::UI_SIZE_SM as f32)
                .text_color(rgb(fg(tok::color::FG_DEFAULT)))
                .truncate()
                .min_w(0.)
                .flex_shrink(1.)
                .w(190.),
        )
        .child(text_input(name, value).h(tok::density::CONTROL_HEIGHT as f32).grow())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unique per test: the two tests run in parallel and must not share a
    /// fixture root (one `remove_dir_all` would race the other's writes).
    fn fixture(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ridge-views-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(root.join("README.md"), "hello ridge\nsecond line\n").unwrap();
        std::fs::write(root.join("src").join("main.rs"), "fn main() {} // ridge\n").unwrap();
        std::fs::write(root.join(".git").join("config"), "hidden\n").unwrap();
        std::fs::write(root.join("target").join("junk"), "built\n").unwrap();
        root
    }

    #[test]
    fn flatten_lists_sorted_rows_and_recurses_only_expanded() {
        let root = fixture("flatten");
        let closed = flatten(&root, &HashSet::new());
        let names: Vec<_> = closed.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["src", "README.md"], "dirs first, hidden/target skipped");
        assert!(closed[0].is_dir && !closed[1].is_dir);

        let mut expanded = HashSet::new();
        expanded.insert(root.join("src").to_string_lossy().to_string());
        let open = flatten(&root, &expanded);
        let names: Vec<_> = open.iter().map(|row| (row.depth, row.name.as_str())).collect();
        assert_eq!(names, vec![(0, "src"), (1, "main.rs"), (0, "README.md")]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn range_value_clamps_and_falls_back() {
        assert_eq!(range_value("17", 8., 32., 13.), 17.);
        assert_eq!(range_value("900", 8., 32., 13.), 32.);
        assert_eq!(range_value("1", 100., 10_000., 2_000.), 100.);
        assert_eq!(range_value("abc", 8., 32., 13.), 13.);
        assert_eq!(tok::terminal::ANSI.len(), 16, "swatch grid is 2x8");
    }

    #[test]
    fn search_finds_lines_and_honors_caps_and_skips() {
        let root = fixture("search");
        let hits = search(&root, "ridge", 500);
        assert_eq!(hits.len(), 2, "README + main.rs, not .git/target");
        assert!(hits.iter().any(|hit| hit.line_no == 1 && hit.path.ends_with("README.md")));
        let capped = search(&root, "e", 2);
        assert!(capped.len() <= 2, "cap respected");
        assert!(search(&root, "   ", 500).is_empty(), "blank query is empty");
        assert!(search(&root, "zzz-no-such", 500).is_empty(), "no results");
        let _ = std::fs::remove_dir_all(&root);
    }
}
