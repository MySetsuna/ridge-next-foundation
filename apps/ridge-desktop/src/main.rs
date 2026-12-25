//! Ridge Next native shell (`product-ux.md` §2–§3, settled CHG-019).
//!
//! M01 chrome increment: header (window controls, account avatar menu,
//! workspace tabs + management dropdown, singleton agent pills, status),
//! floating-tab pane framework over real terminal sessions, the command
//! palette with the §3.5/§4.2 key table, and structure persistence through
//! `ridge-core::layout` (load on start per §3.6, save on close).

mod chrome;
mod panels;
mod panes;
mod remote;
mod splash;
mod views;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use panes::{CloseTabFn, Terminals, UiTab, ViewSlots, leaf_content, pane_title_row, tab_strip};
use remote::{RemoteState, remote_panel};
use ridge_core::{
    layout::{self, AgentPanelState, LayoutState, PanelPlacement, TabKind, TabRef},
    settings::Settings,
    workspace::WorkspaceBook,
};
use ridge_ui::tokens as tok;
use zgx::{
    compose::prelude::*,
    input::{EventPhase, InputEvent, Key, Modifiers},
    reactive::Signal,
};
use zgx_components::{PaletteCommand, command_palette};
use zgx_desktop::{AppMenu, AppMenuEntry, Application, MenuAccelerator, WindowOptions};

/// `…/RidgeNext/layout.json` under APPDATA, temp as the fallback (§3.6
/// restores structure only; the file is versioned JSON).
fn layout_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|dir| dir.join("RidgeNext").join("layout.json"))
        .unwrap_or_else(|| std::env::temp_dir().join("ridge-next-layout.json"))
}

fn load_structure() -> (LayoutState, Option<String>) {
    let path = layout_path();
    match std::fs::read(&path) {
        Ok(raw) => {
            let outcome = layout::load(&raw);
            let note = outcome
                .report()
                .map(|failure| format!("结构恢复：{failure:?} → 默认（§3.6 可见报告）"));
            (outcome.state(), note)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (LayoutState::fresh(), None),
        Err(error) => (LayoutState::fresh(), Some(format!("结构读取失败：{error} → 默认"))),
    }
}

fn tabs_of(pane: &layout::PaneLayout) -> Vec<UiTab> {
    pane.tabs.iter().map(|tab| UiTab { id: tab.id.clone(), kind: tab.kind }).collect()
}

/// `…/RidgeNext/settings.json` beside the layout (§4.3 store).
fn settings_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|dir| dir.join("RidgeNext").join("settings.json"))
        .unwrap_or_else(|| std::env::temp_dir().join("ridge-next-settings.json"))
}

/// Missing file = normal first run; corrupt/unknown-version surfaces a note
/// (the same honesty as the layout load).
fn load_settings() -> (Settings, Option<String>) {
    match std::fs::read(settings_path()) {
        Ok(raw) => Settings::load(&raw),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Settings::default(), None),
        Err(error) => (Settings::default(), Some(format!("设置读取失败：{error} → 默认"))),
    }
}

/// Read a file for the view tabs with a size cap and honest failure text —
/// never a blank surface (§4.4).
fn file_text(path: &str) -> String {
    const CAP: usize = 200 * 1024;
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() > CAP => {
            let head = String::from_utf8_lossy(&bytes[..CAP]);
            format!("{head}\n…（超过 200KB，仅显示前部）")
        }
        Ok(bytes) => String::from_utf8(bytes)
            .unwrap_or_else(|_| "二进制或非 UTF-8 文件（不显示内容）".to_string()),
        Err(error) => format!("无法读取：{error}"),
    }
}

fn parse_setting(value: &str, fallback: u16) -> u16 {
    value.trim().parse().unwrap_or(fallback)
}

fn refs_of(tabs: &[UiTab]) -> Vec<TabRef> {
    tabs.iter().map(|tab| TabRef { id: tab.id.clone(), kind: tab.kind }).collect()
}

fn empty_pane() -> layout::PaneLayout {
    layout::PaneLayout { tabs: Vec::new(), selected: None }
}

type Gather = Rc<dyn Fn() -> LayoutState>;
type SyncBook = Rc<dyn Fn()>;

fn build(cx: &mut zgx_desktop::WindowContext) {
    let (loaded, recovery) = load_structure();
    let window_width = cx.window_info.bounds.with_untracked(|bounds| bounds.size.0.max(640)) as f32;
    // The splash is skipped entirely under the system reduced-motion
    // preference (design-system §5: instant, never omitted content).
    let reduced_motion = {
        let themes = zgx::theme::Themes::of(&cx.ui.runtime);
        themes.system_preferences().reduced_motion
    };

    let runtime = cx.ui.runtime.clone();
    let window_bounds = cx.window_info.bounds.clone();
    let ui = &mut cx.ui;
    let first_pane = loaded.panes.first().cloned().unwrap_or_else(empty_pane);
    let second_pane = loaded.panes.get(1).cloned();
    let pane1_tabs = ui.signal(tabs_of(&first_pane));
    let pane1_selected = ui.signal(first_pane.selected.clone().unwrap_or_default());
    let pane2_tabs = ui.signal(second_pane.as_ref().map(tabs_of).unwrap_or_default());
    let pane2_selected =
        ui.signal(second_pane.as_ref().and_then(|p| p.selected.clone()).unwrap_or_default());
    let split_on = ui.signal(loaded.split);
    // Session-only until the schema grows a direction field (follow-up): the
    // menu offers both directions live; the persisted `split` stays a bool.
    let split_vertical = ui.signal(false);
    let divider = ui.signal(((loaded.pane_ratio as f32) * window_width).clamp(240., 900.));
    let panel_width = ui.signal(tok::chrome::SIDEBAR_WIDTH_DEFAULT as f32);

    let commune_visible = ui.signal(loaded.commune_panel.visible);
    let commune_placed = ui.signal(loaded.commune_panel.placement.is_some());
    let communion_visible = ui.signal(loaded.communion_panel.visible);
    let communion_placed = ui.signal(loaded.communion_panel.placement.is_some());
    let member_tab = ui.signal(true);
    let history_mode = ui.signal(loaded.history_mode);
    // The left-column stack divider when both panels are visible.
    let commune_height = ui.signal(420f32);
    let palette_open = ui.signal(false);
    let avatar_open = ui.signal(false);
    let ws_open = ui.signal(false);
    let renaming = ui.signal(false);
    let rename_name = ui.signal(String::from("未命名工作区"));
    let (loaded_settings, settings_note) = load_settings();
    let status =
        ui.signal([recovery, settings_note].into_iter().flatten().collect::<Vec<_>>().join("；"));

    // §4.3 settings bound live; saved next to the layout on close.
    let font_size = ui.signal(loaded_settings.font_size.to_string());
    let scrollback = ui.signal(loaded_settings.scrollback.to_string());
    let font_family = ui.signal(loaded_settings.font_family.clone().unwrap_or_default());
    let default_shell = ui.signal(loaded_settings.default_shell.clone().unwrap_or_default());
    let default_cwd = ui.signal(loaded_settings.default_cwd.clone().unwrap_or_default());

    // IA v3 tool views (CHG-022): tree/search/content state lives in the
    // shell so it survives switching tabs.
    let root_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let expanded: Signal<HashSet<String>> = ui.signal(HashSet::new());
    let files_offset = ui.signal(0f32);
    let search_offset = ui.signal(0f32);
    let search_query = ui.signal(String::new());
    let search_hits: Signal<Vec<views::SearchHit>> = ui.signal(Vec::new());
    let search_submitted = ui.signal(String::new());
    let contents: Rc<RefCell<HashMap<String, Signal<String>>>> =
        Rc::new(RefCell::new(HashMap::new()));

    // §3.8 remote slide-over state (session-scoped; persistence lands with
    // the gateway service).
    let remote_state = RemoteState {
        open: ui.signal(false),
        accept: ui.signal(false),
        address: ui.signal(String::new()),
        totp: ui.signal(String::new()),
        advanced: ui.signal(false),
        connect_note: ui.signal(String::new()),
        gate_lan: ui.signal(false),
        gate_public: ui.signal(false),
    };

    // §5.1 startup splash: elapsed-ms signal ticked by a task below; the
    // done flag starts true when reduced motion skips the sequence.
    let splash_elapsed = ui.signal(0f32);
    let splash_done = ui.signal(reduced_motion);
    if !reduced_motion {
        let elapsed = splash_elapsed.clone();
        let done = splash_done.clone();
        cx.tasks.spawn(async move {
            let start = std::time::Instant::now();
            loop {
                zgx::timer::sleep(Duration::from_millis(16)).await;
                let ms = start.elapsed().as_secs_f32() * 1000.;
                if ms >= splash::SPLASH_MS {
                    break;
                }
                elapsed.set(ms);
            }
            done.set(true);
        });
    }

    let book = Rc::new(RefCell::new(WorkspaceBook::new("ridge-next-foundation")));
    let ws_entries = ui.signal(book.borrow().entries().to_vec());
    let ws_current = ui.signal(book.borrow().current().to_string());

    let terminals: Terminals = Rc::new(RefCell::new(HashMap::new()));
    let term_seq = Rc::new(RefCell::new(1u32));

    // Structure fields the shell does not edit yet — carried through save.
    let dock = loaded.dock.clone();
    let communion_selected_group = loaded.communion_selected_group.clone();
    let roster_prefs = loaded.roster_prefs.clone();

    let gather: Gather = {
        let pane1_tabs = pane1_tabs.clone();
        let pane1_selected = pane1_selected.clone();
        let pane2_tabs = pane2_tabs.clone();
        let pane2_selected = pane2_selected.clone();
        let split_on = split_on.clone();
        let divider = divider.clone();
        let commune_visible = commune_visible.clone();
        let commune_placed = commune_placed.clone();
        let communion_visible = communion_visible.clone();
        let communion_placed = communion_placed.clone();
        let history_mode = history_mode.clone();
        let dock = dock.clone();
        let communion_selected_group = communion_selected_group.clone();
        let roster_prefs = roster_prefs.clone();
        Rc::new(move || LayoutState {
            version: layout::LAYOUT_VERSION,
            dock: dock.clone(),
            split: split_on.with_untracked(|s| *s),
            pane_ratio: {
                let px = divider.with_untracked(|d| *d);
                ((px / window_width).clamp(0.05, 0.95)) as f64
            },
            panes: {
                let mut panes = vec![layout::PaneLayout {
                    tabs: refs_of(&pane1_tabs.with_untracked(|t| t.clone())),
                    selected: pane1_selected
                        .with_untracked(|s| if s.is_empty() { None } else { Some(s.clone()) }),
                }];
                if split_on.with_untracked(|s| *s) {
                    panes.push(layout::PaneLayout {
                        tabs: refs_of(&pane2_tabs.with_untracked(|t| t.clone())),
                        selected: pane2_selected
                            .with_untracked(|s| if s.is_empty() { None } else { Some(s.clone()) }),
                    });
                }
                panes
            },
            commune_panel: AgentPanelState {
                placement: if commune_placed.with_untracked(|p| *p) {
                    Some(PanelPlacement::LeftColumn)
                } else {
                    None
                },
                visible: commune_visible.with_untracked(|v| *v),
            },
            communion_panel: AgentPanelState {
                placement: if communion_placed.with_untracked(|p| *p) {
                    Some(PanelPlacement::LeftColumn)
                } else {
                    None
                },
                visible: communion_visible.with_untracked(|v| *v),
            },
            communion_selected_group: communion_selected_group.clone(),
            history_mode: history_mode.with_untracked(|m| *m),
            roster_prefs: roster_prefs.clone(),
        })
    };

    let apply_structure = {
        let pane1_tabs = pane1_tabs.clone();
        let pane1_selected = pane1_selected.clone();
        let pane2_tabs = pane2_tabs.clone();
        let pane2_selected = pane2_selected.clone();
        let split_on = split_on.clone();
        let divider = divider.clone();
        let commune_visible = commune_visible.clone();
        let commune_placed = commune_placed.clone();
        let communion_visible = communion_visible.clone();
        let communion_placed = communion_placed.clone();
        let history_mode = history_mode.clone();
        Rc::new(move |state: &LayoutState| {
            pane1_tabs.set(state.panes.first().map(tabs_of).unwrap_or_default());
            pane1_selected
                .set(state.panes.first().and_then(|p| p.selected.clone()).unwrap_or_default());
            let second = state.panes.get(1);
            pane2_tabs.set(second.map(tabs_of).unwrap_or_default());
            pane2_selected.set(second.and_then(|p| p.selected.clone()).unwrap_or_default());
            split_on.set(state.split);
            divider.set(((state.pane_ratio as f32) * window_width).clamp(240., 900.));
            commune_visible.set(state.commune_panel.visible);
            commune_placed.set(state.commune_panel.placement.is_some());
            communion_visible.set(state.communion_panel.visible);
            communion_placed.set(state.communion_panel.placement.is_some());
            history_mode.set(state.history_mode);
        })
    };

    let sync_book: SyncBook = {
        let book = book.clone();
        let entries = ws_entries.clone();
        let current = ws_current.clone();
        Rc::new(move || {
            entries.set(book.borrow().entries().to_vec());
            current.set(book.borrow().current().to_string());
        })
    };

    // ---- workspace actions ------------------------------------------
    let switch_workspace = {
        let book = book.clone();
        let gather = gather.clone();
        let apply = apply_structure.clone();
        let sync = sync_book.clone();
        Rc::new(move |id: String| {
            if id == book.borrow().current() {
                return;
            }
            let outgoing = gather();
            if let Some(incoming) = book.borrow_mut().activate(&id, outgoing) {
                apply(&incoming);
                sync();
            }
        })
    };

    let new_workspace = {
        let book = book.clone();
        let gather = gather.clone();
        let apply = apply_structure.clone();
        let sync = sync_book.clone();
        let renaming = renaming.clone();
        let rename_name = rename_name.clone();
        Rc::new(move || {
            let outgoing = gather();
            let previous = book.borrow().current().to_string();
            book.borrow_mut().set_layout(&previous, outgoing);
            let id = book.borrow_mut().create_untitled("未命名工作区");
            let fresh = book.borrow().layout(&id).cloned().unwrap_or_else(LayoutState::fresh);
            apply(&fresh);
            sync();
            rename_name.set("未命名工作区".to_string());
            renaming.set(true);
        })
    };

    let duplicate_workspace = {
        let book = book.clone();
        let gather = gather.clone();
        let sync = sync_book.clone();
        let renaming = renaming.clone();
        let rename_name = rename_name.clone();
        Rc::new(move || {
            // The copy keeps the live structure: signals already hold it, so
            // only the book needs the outgoing snapshot before the switch.
            let outgoing = gather();
            let previous = book.borrow().current().to_string();
            book.borrow_mut().set_layout(&previous, outgoing);
            let name = book
                .borrow()
                .entries()
                .iter()
                .find(|entry| entry.id == previous)
                .map(|entry| format!("{} 副本", entry.name))
                .unwrap_or_else(|| "副本".to_string());
            book.borrow_mut().duplicate_current(name.clone());
            sync();
            rename_name.set(name);
            renaming.set(true);
        })
    };

    let rename_workspace = {
        let book = book.clone();
        let sync = sync_book.clone();
        let renaming = renaming.clone();
        Rc::new(move |name: String| {
            let current = book.borrow().current().to_string();
            book.borrow_mut().rename(&current, name);
            sync();
            renaming.set(false);
        })
    };

    // ---- tab / view actions ------------------------------------------
    let open_settings = {
        let tabs = pane1_tabs.clone();
        let selected = pane1_selected.clone();
        Rc::new(move || {
            let exists = tabs.with_untracked(|list| list.iter().any(|tab| tab.id == "settings"));
            if !exists {
                tabs.update(|list| list.push(UiTab::file("settings")));
            }
            selected.set("settings".to_string());
        })
    };

    let open_files = {
        let tabs = pane1_tabs.clone();
        let selected = pane1_selected.clone();
        Rc::new(move || {
            let exists = tabs.with_untracked(|list| list.iter().any(|tab| tab.id == "files"));
            if !exists {
                tabs.update(|list| list.push(UiTab::file("files")));
            }
            selected.set("files".to_string());
        })
    };

    let open_search = {
        let tabs = pane1_tabs.clone();
        let selected = pane1_selected.clone();
        Rc::new(move || {
            let exists = tabs.with_untracked(|list| list.iter().any(|tab| tab.id == "search"));
            if !exists {
                tabs.update(|list| list.push(UiTab::file("search")));
            }
            selected.set("search".to_string());
        })
    };

    // Dual-form (§7.4): open a panel view as an independent pane — the same
    // view source the panel tabs use, so the presentations cannot drift.
    let open_member_pane = {
        let tabs = pane1_tabs.clone();
        let selected = pane1_selected.clone();
        Rc::new(move || {
            let exists =
                tabs.with_untracked(|list| list.iter().any(|tab| tab.kind == TabKind::Member));
            if !exists {
                tabs.update(|list| {
                    list.push(UiTab { id: "commune-member".into(), kind: TabKind::Member })
                });
            }
            selected.set("commune-member".to_string());
        })
    };
    let open_history_pane = {
        let tabs = pane1_tabs.clone();
        let selected = pane1_selected.clone();
        Rc::new(move || {
            let exists =
                tabs.with_untracked(|list| list.iter().any(|tab| tab.kind == TabKind::History));
            if !exists {
                tabs.update(|list| {
                    list.push(UiTab { id: "commune-history".into(), kind: TabKind::History })
                });
            }
            selected.set("commune-history".to_string());
        })
    };

    // Open a real file into the view stack: read once (capped, honest on
    // failure), keep the text in a session signal, then select the tab.
    let open_file = {
        let tabs = pane1_tabs.clone();
        let selected = pane1_selected.clone();
        let contents = contents.clone();
        let runtime = runtime.clone();
        Rc::new(move |path: String| {
            if !contents.borrow().contains_key(&path) {
                let text = file_text(&path);
                contents.borrow_mut().insert(path.clone(), runtime.signal(text));
            }
            let exists = tabs.with_untracked(|list| list.iter().any(|tab| tab.id == path));
            if !exists {
                tabs.update(|list| list.push(UiTab::file(path.clone())));
            }
            selected.set(path);
        })
    };

    // Restored file tabs read their content once at startup; a file that
    // vanished keeps an honest "unavailable" state (no signal = missing).
    for tab in pane1_tabs
        .with_untracked(|list| list.clone())
        .iter()
        .chain(pane2_tabs.with_untracked(|list| list.clone()).iter())
    {
        if tab.kind == TabKind::File
            && !matches!(tab.id.as_str(), "settings" | "files" | "search")
            && !contents.borrow().contains_key(&tab.id)
        {
            let text = file_text(&tab.id);
            contents.borrow_mut().insert(tab.id.clone(), runtime.signal(text));
        }
    }

    let slots = ViewSlots {
        root: root_dir.clone(),
        expanded,
        files_offset,
        search_offset,
        search_query,
        search_hits,
        search_submitted,
        contents: contents.clone(),
        on_open: open_file,
        font_size: font_size.clone(),
        scrollback: scrollback.clone(),
        font_family: font_family.clone(),
        default_shell: default_shell.clone(),
        default_cwd: default_cwd.clone(),
        window_bounds,
        history_mode: history_mode.clone(),
    };

    let new_terminal = {
        let tabs = pane1_tabs.clone();
        let selected = pane1_selected.clone();
        let term_seq = term_seq.clone();
        Rc::new(move || {
            let id = {
                let mut seq = term_seq.borrow_mut();
                *seq += 1;
                format!("terminal-{seq}")
            };
            tabs.update(|list| list.push(UiTab::terminal(id.clone())));
            selected.set(id);
        })
    };

    let on_close: CloseTabFn = {
        let tabs1 = pane1_tabs.clone();
        let tabs2 = pane2_tabs.clone();
        let selected1 = pane1_selected.clone();
        let selected2 = pane2_selected.clone();
        let terminals = terminals.clone();
        let contents = contents.clone();
        Rc::new(move |id: String| {
            // Dropping the session ends its PTY: plain shell close = kill
            // (product-ux §3.3); view tabs only leave the stack.
            terminals.borrow_mut().remove(&id);
            contents.borrow_mut().remove(&id);
            for (tabs, selected) in [(&tabs1, &selected1), (&tabs2, &selected2)] {
                let index = tabs.with_untracked(|list| list.iter().position(|tab| tab.id == id));
                let Some(index) = index else {
                    continue;
                };
                tabs.update(|list| {
                    list.remove(index);
                });
                if selected.with_untracked(|s| *s == id) {
                    let next = tabs.with_untracked(|list| {
                        list.get(index.min(list.len().saturating_sub(1)))
                            .or_else(|| list.first())
                            .map(|tab| tab.id.clone())
                    });
                    if let Some(next) = next {
                        selected.set(next);
                    }
                }
                return;
            }
        })
    };

    let run_split = {
        let split_on = split_on.clone();
        let split_vertical = split_vertical.clone();
        let tabs1 = pane1_tabs.clone();
        let tabs2 = pane2_tabs.clone();
        let selected2 = pane2_selected.clone();
        Rc::new(move |vertical: bool| {
            if !split_on.with_untracked(|s| *s) {
                if tabs1.with_untracked(|list| list.len() > 1)
                    && let Some(tab) = tabs1.with_untracked(|list| list.last().cloned())
                {
                    let id = tab.id.clone();
                    tabs1.update(|list| {
                        list.pop();
                    });
                    tabs2.update(|list| list.push(tab));
                    selected2.set(id);
                }
                split_on.set(true);
            }
            // Adopt the requested direction either way; the (on, vertical)
            // switch key re-renders the divider.
            split_vertical.set(vertical);
        })
    };

    let toggle_commune = {
        let visible = commune_visible.clone();
        let placed = commune_placed.clone();
        Rc::new(move || {
            let showing = visible.with_untracked(|v| *v);
            if !showing {
                placed.set(true);
            }
            visible.set(!showing);
        })
    };
    let toggle_communion = {
        let visible = communion_visible.clone();
        let placed = communion_placed.clone();
        Rc::new(move || {
            let showing = visible.with_untracked(|v| *v);
            if !showing {
                placed.set(true);
            }
            visible.set(!showing);
        })
    };

    // ---- palette --------------------------------------------------------
    let commands = vec![
        PaletteCommand::new("settings", "设置").shortcut("Ctrl+,"),
        PaletteCommand::new("split-right", "在右侧分割").shortcut("Ctrl+\\"),
        PaletteCommand::new("split-down", "在下侧分割"),
        PaletteCommand::new("new-terminal", "新建终端"),
        PaletteCommand::new("focus-files", "打开 Files 视图"),
        PaletteCommand::new("focus-search", "打开 Search 视图"),
        PaletteCommand::new("new-workspace", "新建未命名工作区"),
        PaletteCommand::new("dup-workspace", "复制当前为新工作区"),
        PaletteCommand::new("toggle-commune", "切换 Commune 面板"),
        PaletteCommand::new("toggle-communion", "切换 Communion 面板"),
        PaletteCommand::new("open-member-pane", "成员独立 pane"),
        PaletteCommand::new("open-history-pane", "历史独立 pane"),
    ];
    // One action set shared by the palette and the native menu (§3.1:
    // keyboard / palette / native menu are three routes to one source).
    let handle_cmd: Rc<dyn Fn(&str)> = Rc::new({
        let open_settings = open_settings.clone();
        let open_files = open_files.clone();
        let open_search = open_search.clone();
        let open_member_pane = open_member_pane.clone();
        let open_history_pane = open_history_pane.clone();
        let new_terminal = new_terminal.clone();
        let run_split = run_split.clone();
        let new_workspace = new_workspace.clone();
        let duplicate_workspace = duplicate_workspace.clone();
        let toggle_commune = toggle_commune.clone();
        let toggle_communion = toggle_communion.clone();
        let palette_open = palette_open.clone();
        move |id: &str| match id {
            "palette" => {
                palette_open.set(true);
            }
            "settings" => open_settings(),
            "split-right" => run_split(false),
            "split-down" => run_split(true),
            "new-terminal" => new_terminal(),
            "focus-files" => open_files(),
            "focus-search" => open_search(),
            "open-member-pane" => open_member_pane(),
            "open-history-pane" => open_history_pane(),
            "new-workspace" => new_workspace(),
            "dup-workspace" => duplicate_workspace(),
            "toggle-commune" => toggle_commune(),
            "toggle-communion" => toggle_communion(),
            _ => {}
        }
    });
    let run = {
        let handle = handle_cmd.clone();
        move |id: &str| handle(id)
    };

    // ---- header --------------------------------------------------------
    let header = {
        let ws_entries_sig = ws_entries.clone();
        let ws_current_sig = ws_current.clone();
        let key_entries = ws_entries.clone();
        let item_entries = ws_entries.clone();
        let pick_current = ws_current.clone();
        let pick = switch_workspace.clone();
        let status = status.clone();
        let palette_open = palette_open.clone();
        row()
            .w_full()
            .h(tok::chrome::HEADER_HEIGHT as f32)
            .px(14.)
            .gap(10.)
            .items_center()
            .bg(rgba(0x1a1e269e))
            .backdrop_blur(tok::material::BLUR_MD_PX as f32)
            .child(chrome::lights())
            .child(chrome::avatar_menu(
                avatar_open,
                Rc::new({
                    let remote_state = remote_state.clone();
                    move || {
                        remote_state.accept.set(false);
                        remote_state.open.set(true);
                    }
                }),
                Rc::new({
                    let remote_state = remote_state.clone();
                    move || {
                        remote_state.accept.set(true);
                        remote_state.open.set(true);
                    }
                }),
                open_settings.clone(),
                Rc::new(|| println!("SIGNOUT")),
            ))
            .child(keyed(
                move || key_entries.get().iter().map(|entry| entry.id.clone()).collect::<Vec<_>>(),
                move |id: String, _cx: &mut Context| {
                    let entries = item_entries.clone();
                    let current = pick_current.clone();
                    let pick = pick.clone();
                    let name = entries
                        .with_untracked(|list| {
                            list.iter().find(|entry| entry.id == id).map(|entry| entry.name.clone())
                        })
                        .unwrap_or_else(|| id.clone());
                    let active = current.with_untracked(|c| *c == id);
                    chrome::ws_tab(name, active, move || pick(id.clone()))
                },
            ))
            .child(chrome::ws_dropdown(
                ws_open,
                ws_entries_sig,
                ws_current_sig,
                switch_workspace,
                new_workspace,
                duplicate_workspace,
                renaming,
                rename_name,
                rename_workspace,
            ))
            .child(chrome::agent_pill("◆ Commune", {
                let toggle = toggle_commune.clone();
                move || toggle()
            }))
            .child(chrome::agent_pill("✦ Communion", {
                let toggle = toggle_communion.clone();
                move || toggle()
            }))
            .child(
                row().gap(6.).items_center().child(chrome::status_dot()).child(
                    text_signal({
                        let status = status.clone();
                        move || {
                            let note = status.get();
                            if note.is_empty() { "就绪".to_string() } else { note }
                        }
                    })
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(crate::panes::tok_rgb(tok::color::FG_MUTED))),
                ),
            )
            .child(div().grow())
            .child(chrome::kbd("⌘⇧P").on_click({
                let palette_open = palette_open.clone();
                move || {
                    palette_open.set(true);
                }
            }))
    };

    // ---- body: commune singleton panel (left column) over the editor -----
    let body = switch(
        {
            let commune_visible = commune_visible.clone();
            let communion_visible = communion_visible.clone();
            move || (commune_visible.get(), communion_visible.get())
        },
        {
            let panel_width = panel_width.clone();
            let commune_height = commune_height.clone();
            let pane1_tabs = pane1_tabs.clone();
            let pane1_selected = pane1_selected.clone();
            let pane2_tabs = pane2_tabs.clone();
            let pane2_selected = pane2_selected.clone();
            let split_on = split_on.clone();
            let split_vertical = split_vertical.clone();
            let divider = divider.clone();
            let terminals = terminals.clone();
            let on_close = on_close.clone();
            let slots = slots.clone();
            let member_tab = member_tab.clone();
            let history_mode = history_mode.clone();
            move |(show_commune, show_communion): (bool, bool), _cx: &mut Context| {
                // Built inside the closure: views are consumed per render.
                let leaf = |tabs: Signal<Vec<UiTab>>,
                            selected: Signal<String>,
                            terminals: &Terminals,
                            on_close: &CloseTabFn,
                            slots: &ViewSlots| {
                    column()
                        .w_full()
                        .h_full()
                        .child(tab_strip(
                            tabs.clone(),
                            selected.clone(),
                            Rc::new(|_| {}),
                            on_close.clone(),
                            Some(pane_title_row(
                                selected.clone(),
                                terminals.clone(),
                                slots.window_bounds.clone(),
                            )),
                        ))
                        .child(
                            leaf_content(tabs, selected, terminals.clone(), slots.clone())
                                .grow()
                                .w_full(),
                        )
                };
                let editor = switch(
                    {
                        let split_on = split_on.clone();
                        let split_vertical = split_vertical.clone();
                        move || (split_on.get(), split_vertical.get())
                    },
                    {
                        let pane1_tabs = pane1_tabs.clone();
                        let pane1_selected = pane1_selected.clone();
                        let pane2_tabs = pane2_tabs.clone();
                        let pane2_selected = pane2_selected.clone();
                        let divider = divider.clone();
                        let terminals = terminals.clone();
                        let on_close = on_close.clone();
                        let slots = slots.clone();
                        move |(on, vertical): (bool, bool), _cx: &mut Context| {
                            let first = leaf(
                                pane1_tabs.clone(),
                                pane1_selected.clone(),
                                &terminals,
                                &on_close,
                                &slots,
                            );
                            if !on {
                                return first;
                            }
                            let second = leaf(
                                pane2_tabs.clone(),
                                pane2_selected.clone(),
                                &terminals,
                                &on_close,
                                &slots,
                            );
                            split(
                                divider.clone(),
                                SplitOptions {
                                    vertical,
                                    min: if vertical { 140. } else { 240. },
                                    max: if vertical { 640. } else { 900. },
                                    label: Some(
                                        if vertical { "下方高度" } else { "右侧宽度" }.to_string(),
                                    ),
                                    ..Default::default()
                                },
                                first,
                                second,
                            )
                        }
                    },
                );
                // The left column: the visible singleton panels, stacked when
                // both are shown (§3.7 default = left column; the v1
                // composition is recorded in the roadmap).
                let left = match (show_commune, show_communion) {
                    (false, false) => None,
                    (true, false) => {
                        Some(panels::commune_panel_view(member_tab.clone(), history_mode.clone()))
                    }
                    (false, true) => Some(panels::communion_panel_view()),
                    (true, true) => Some(split(
                        commune_height.clone(),
                        SplitOptions {
                            vertical: true,
                            min: 160.,
                            max: 640.,
                            label: Some("面板高度".to_string()),
                            ..Default::default()
                        },
                        panels::commune_panel_view(member_tab.clone(), history_mode.clone()),
                        panels::communion_panel_view(),
                    )),
                };
                match left {
                    None => editor,
                    Some(panel) => split(
                        panel_width.clone(),
                        SplitOptions {
                            vertical: false,
                            min: 200.,
                            max: 420.,
                            label: Some("面板宽度".to_string()),
                            ..Default::default()
                        },
                        panel,
                        editor,
                    ),
                }
            }
        },
    );

    let root = column()
        .w_full()
        .h_full()
        .bg(rgb(crate::panes::tok_rgb(tok::color::BG_CANVAS)))
        .child(header)
        .child(body.grow().w_full().flex_basis(0.))
        .child(command_palette(palette_open.clone(), move || commands.clone(), run))
        .child(switch(
            {
                let splash_done = splash_done.clone();
                move || splash_done.get()
            },
            {
                let splash_elapsed = splash_elapsed.clone();
                move |done: bool, _cx: &mut Context| {
                    if done { div() } else { splash::view(splash_elapsed.clone()) }
                }
            },
        ))
        .child(remote_panel(remote_state.clone()))
        .on_event({
            let palette_open = palette_open.clone();
            let open_settings = open_settings.clone();
            let run_split = run_split.clone();
            let remote_open = remote_state.open.clone();
            move |cx| {
                // Escape closes the remote slide-over first (§3.8); the
                // workspace view underneath never changes.
                if cx.phase == EventPhase::Bubble
                    && let InputEvent::KeyDown { key: Key::Escape, .. } = &cx.event
                    && remote_open.get()
                {
                    remote_open.set(false);
                    cx.prevent_default();
                }
                if cx.phase == EventPhase::Bubble
                    && let InputEvent::KeyDown { key: Key::Character(c), modifiers, .. } = &cx.event
                    && modifiers.control
                    && !palette_open.get()
                    && (c == "k" || (modifiers.shift && c == "p"))
                {
                    palette_open.set(true);
                    cx.prevent_default();
                } else if cx.phase == EventPhase::Bubble
                    && let InputEvent::KeyDown { key: Key::Character(c), modifiers, .. } = &cx.event
                    && modifiers.control
                    && c == ","
                {
                    open_settings();
                    cx.prevent_default();
                } else if cx.phase == EventPhase::Bubble
                    && let InputEvent::KeyDown { key: Key::Character(c), modifiers, .. } = &cx.event
                    && modifiers.control
                    && c == "\\"
                {
                    run_split(false);
                    cx.prevent_default();
                }
            }
        });

    let view = cx.render(root);

    // Keyboard shortcuts need a focused node; the workspace dropdown anchor
    // is the first focusable chrome element.
    if let Some(node) = view.find("ws-more") {
        cx.ui.input.focus(&cx.ui.scene, Some(node));
    }

    // The native menu routes into the same action set as the palette (§3.1).
    {
        let handle = handle_cmd.clone();
        cx.on_menu_action(move |action| handle(&action.0));
    }

    // Save structure and settings on close (§3.6 / §4.3: normal-close write).
    {
        let gather = gather.clone();
        let path = layout_path();
        let base = loaded_settings.clone();
        let font_size = font_size.clone();
        let scrollback = scrollback.clone();
        let font_family = font_family.clone();
        let default_shell = default_shell.clone();
        let default_cwd = default_cwd.clone();
        cx.on_closed(move || {
            let state = gather();
            let bytes = layout::save(&state);
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(&path, bytes) {
                Ok(()) => println!("LAYOUT saved path={}", path.display()),
                Err(error) => println!("LAYOUT save-failed path={} error={error}", path.display()),
            }

            let mut settings = base.clone();
            settings.font_size =
                parse_setting(&font_size.with_untracked(|v| v.clone()), base.font_size);
            settings.scrollback =
                parse_setting(&scrollback.with_untracked(|v| v.clone()), base.scrollback);
            let optional = |value: &Signal<String>| {
                let text = value.with_untracked(|v| v.clone());
                let text = text.trim();
                if text.is_empty() { None } else { Some(text.to_string()) }
            };
            settings.font_family = optional(&font_family);
            settings.default_shell = optional(&default_shell);
            settings.default_cwd = optional(&default_cwd);
            let target = settings_path();
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(&target, settings.save()) {
                Ok(()) => println!("SETTINGS saved path={}", target.display()),
                Err(error) => {
                    println!("SETTINGS save-failed path={} error={error}", target.display())
                }
            }
        });
    }

    println!("READY");
    if let Some(seconds) =
        zgx::env::var("ZGX_SECONDS").ok().and_then(|value| value.parse::<f64>().ok())
        && seconds > 0.0
    {
        let window = cx.window.clone();
        cx.tasks.spawn(async move {
            zgx::timer::sleep(Duration::from_secs_f64(seconds)).await;
            window.close();
        });
    }
}

/// The native application menu (§3.1 progressive enhancement): the same
/// action ids as the palette — keyboard, palette and native menu are three
/// routes to one set. What a platform cannot show, zgx leaves out with a
/// stderr note; the palette stays the real path.
fn app_menus() -> Vec<AppMenu> {
    let ctrl_shift = |key: &str| {
        MenuAccelerator::new(
            Key::Character(key.to_string()),
            Modifiers { control: true, shift: true, ..Default::default() },
        )
    };
    let ctrl = |key: &str| {
        MenuAccelerator::new(
            Key::Character(key.to_string()),
            Modifiers { control: true, ..Default::default() },
        )
    };
    vec![
        AppMenu::new(
            "视图",
            [
                AppMenuEntry::item("命令面板", "palette").accelerator(ctrl_shift("p")),
                AppMenuEntry::item("设置", "settings").accelerator(ctrl(",")),
                AppMenuEntry::Separator,
                AppMenuEntry::item("Files 视图", "focus-files"),
                AppMenuEntry::item("Search 视图", "focus-search"),
            ],
        ),
        AppMenu::new(
            "终端",
            [
                AppMenuEntry::item("新建终端", "new-terminal"),
                AppMenuEntry::Separator,
                AppMenuEntry::item("在右侧分割", "split-right").accelerator(ctrl("\\")),
                AppMenuEntry::item("在下侧分割", "split-down"),
            ],
        ),
        AppMenu::new(
            "工作区",
            [
                AppMenuEntry::item("新建未命名工作区", "new-workspace"),
                AppMenuEntry::item("复制当前为新工作区", "dup-workspace"),
            ],
        ),
        AppMenu::new(
            "面板",
            [
                AppMenuEntry::item("Commune", "toggle-commune"),
                AppMenuEntry::item("Communion", "toggle-communion"),
                AppMenuEntry::Separator,
                AppMenuEntry::item("成员独立 pane", "open-member-pane"),
                AppMenuEntry::item("历史独立 pane", "open-history-pane"),
            ],
        ),
    ]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = Application::new().window(WindowOptions {
        title: "Ridge Next".into(),
        width: 1280.,
        height: 800.,
        ..Default::default()
    });
    let app =
        app.menus(app_menus()).unwrap_or_else(|error| panic!("native menu model: {}", error.0));
    app.run(|cx| {
        build(cx);
    })?;
    Ok(())
}
