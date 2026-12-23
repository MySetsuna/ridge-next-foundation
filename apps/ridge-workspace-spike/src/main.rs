//! M00.3 workspace spike.
//!
//! A development-only zgx desktop app that prototypes the workspace shell:
//! a dock sidebar whose items reorder by drag and drop, editor tabs that
//! close and move between grouped split panes, a modal dialog that traps and
//! restores focus, a Ctrl+K command palette, and versioned JSON layout
//! persistence. It prints machine-readable lines consumed by
//! `scripts/windows-workspace-spike.ps1`.
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use zgx::{
    compose::{Context, prelude::*},
    input::{EventPhase, InputEvent, Key},
    reactive::Signal,
};
use zgx_components::{
    CloseTab, PaletteCommand, Tab, TabsMore, TabsOptions, command_palette, tabs_with,
};
use zgx_desktop::{Application, WindowOptions};

const SIDEBAR_DEFAULT: [&str; 5] = ["Files", "Search", "Source Control", "Terminal", "Settings"];
const TABS_DEFAULT: [&str; 4] = ["readme.md", "main.rs", "Cargo.toml", "notes.txt"];

#[derive(Serialize, Deserialize, Clone, Debug)]
struct LayoutState {
    version: u32,
    sidebar_order: Vec<String>,
    sidebar_selected: String,
    sidebar_visible: bool,
    sidebar_width: f32,
    split: bool,
    pane_width: f32,
    pane1_tabs: Vec<String>,
    pane2_tabs: Vec<String>,
    pane1_selected: String,
    pane2_selected: String,
}

fn default_layout() -> LayoutState {
    LayoutState {
        version: 1,
        sidebar_order: SIDEBAR_DEFAULT.iter().map(|s| (*s).to_string()).collect(),
        sidebar_selected: "Files".to_string(),
        sidebar_visible: true,
        sidebar_width: 240.0,
        split: false,
        pane_width: 520.0,
        pane1_tabs: TABS_DEFAULT.iter().map(|s| (*s).to_string()).collect(),
        pane2_tabs: Vec::new(),
        pane1_selected: "readme.md".to_string(),
        pane2_selected: String::new(),
    }
}

fn layout_path() -> PathBuf {
    std::env::var_os("RIDGE_LAYOUT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("ridge-workspace-spike-layout.json"))
}

fn load_layout() -> LayoutState {
    let path = layout_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<LayoutState>(&text) {
            Ok(state) if state.version == 1 => {
                println!("LAYOUT loaded path={} version=1", path.display());
                state
            }
            Ok(state) => {
                println!("LAYOUT default reason=version-{} path={}", state.version, path.display());
                default_layout()
            }
            Err(error) => {
                println!("LAYOUT default reason={error} path={}", path.display());
                default_layout()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            println!("LAYOUT default reason=missing path={}", path.display());
            default_layout()
        }
        Err(error) => {
            println!("LAYOUT default reason={error} path={}", path.display());
            default_layout()
        }
    }
}

fn save_layout(state: &LayoutState) {
    let path = layout_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match serde_json::to_string_pretty(state) {
        Ok(json) => match std::fs::write(&path, json) {
            Ok(()) => println!("LAYOUT saved path={} version=1", path.display()),
            Err(error) => println!("LAYOUT save-failed path={} error={error}", path.display()),
        },
        Err(error) => println!("LAYOUT save-failed error={error}"),
    }
}

fn tabs_from_ids(ids: &[String]) -> Vec<Tab> {
    ids.iter().map(|id| Tab::new(id.clone(), id.clone()).closable()).collect()
}

fn ids_from_tabs(tabs: &[Tab]) -> Vec<String> {
    tabs.iter().map(|tab| tab.id.clone()).collect()
}

/// The dock: a keyed list whose rows drag onto each other to reorder.
fn sidebar_view(order: Signal<Vec<String>>, selected: Signal<String>) -> View {
    let keys_order = order.clone();
    let items_order = order.clone();
    column()
        .w_full()
        .h_full()
        .p(12.)
        .gap(6.)
        .child(text("DOCK").text_size(11.).text_color(rgb(0x8aa0bd)))
        .child(keyed(
            move || keys_order.get().clone(),
            move |name: String, _cx: &mut Context| {
                let style_name = name.clone();
                let click_name = name.clone();
                let drag_name = name.clone();
                let drop_target = name.clone();
                let label = name.clone();
                let style_selected = selected.clone();
                let click_selected = selected.clone();
                let order = items_order.clone();
                div()
                    .id(name)
                    .w_full()
                    .h(34.)
                    .rounded(6.)
                    .px(10.)
                    .items_center()
                    .reactive_style(move || {
                        if style_selected.get() == style_name {
                            Styles::new().bg(rgb(0x2f4f6f))
                        } else {
                            Styles::new().bg(rgb(0x1b2636))
                        }
                    })
                    .child(text(label))
                    .on_click(move || {
                        click_selected.set(click_name.clone());
                        println!("SIDEBAR select {click_name}");
                    })
                    .on_drag(move || drag_name.clone())
                    .drag_preview(|dragged: &String| {
                        div()
                            .px(8.)
                            .py(4.)
                            .rounded(6.)
                            .bg(rgb(0x3d7ef7))
                            .child(text(dragged.clone()))
                    })
                    .on_drop(move |dragged: &String, _| {
                        if dragged == &drop_target {
                            return;
                        }
                        order.update(|list| {
                            let Some(from) = list.iter().position(|x| x == dragged) else {
                                return;
                            };
                            let item = list.remove(from);
                            let to =
                                list.iter().position(|x| x == &drop_target).unwrap_or(list.len());
                            list.insert(to, item);
                        });
                        println!("DOCK reorder {dragged} -> {drop_target}");
                    })
            },
        ))
}

/// One editor pane: a grouped, reorderable, closable tab strip over a draft
/// editor whose content is kept outside the view tree.
fn pane_view(
    label: &str,
    items: Signal<Vec<Tab>>,
    selected: Signal<String>,
    options: TabsOptions,
    more: TabsMore,
    contents: Rc<RefCell<HashMap<String, Signal<String>>>>,
) -> View {
    let label = label.to_string();
    let panel_label = label.clone();
    tabs_with(label, items, selected, options, more, move |id: String, cx: &mut Context| {
        let content = {
            let mut map = contents.borrow_mut();
            map.entry(id.clone())
                .or_insert_with(|| cx.runtime().signal(format!("Draft for {id}")))
                .clone()
        };
        column()
            .p(12.)
            .gap(8.)
            .child(text(format!("{panel_label} · {id}")))
            .child(text_input(format!("{id} editor"), content).h(200.).w_full())
    })
}

fn build(cx: &mut zgx_desktop::WindowContext) {
    let layout = load_layout();
    let ui = &mut cx.ui;
    let sidebar_order = ui.signal(layout.sidebar_order.clone());
    let sidebar_selected = ui.signal(layout.sidebar_selected.clone());
    let sidebar_visible = ui.signal(layout.sidebar_visible);
    let sidebar_width = ui.signal(layout.sidebar_width);
    let split_on = ui.signal(layout.split);
    let pane_size = ui.signal(layout.pane_width);
    let pane1_tabs = ui.signal(tabs_from_ids(&layout.pane1_tabs));
    let pane2_tabs = ui.signal(tabs_from_ids(&layout.pane2_tabs));
    let pane1_selected = ui.signal(layout.pane1_selected.clone());
    let pane2_selected = ui.signal(layout.pane2_selected.clone());
    let palette_open = ui.signal(false);
    let settings_open = ui.signal(false);
    let app_name = ui.signal(String::from("Ridge Next"));
    let contents: Rc<RefCell<HashMap<String, Signal<String>>>> =
        Rc::new(RefCell::new(HashMap::new()));

    let on_close: CloseTab = Rc::new(|id: &str| {
        println!("TAB_CLOSE {id}");
        true
    });

    let report = {
        let sidebar_order = sidebar_order.clone();
        let sidebar_selected = sidebar_selected.clone();
        let sidebar_visible = sidebar_visible.clone();
        let split_on = split_on.clone();
        let pane1_tabs = pane1_tabs.clone();
        let pane2_tabs = pane2_tabs.clone();
        let pane1_selected = pane1_selected.clone();
        let pane2_selected = pane2_selected.clone();
        Rc::new(move || {
            let order = sidebar_order.with_untracked(|o| o.join(","));
            let pane1 = pane1_tabs.with_untracked(|t| ids_from_tabs(t).join(","));
            let pane2 = pane2_tabs.with_untracked(|t| ids_from_tabs(t).join(","));
            println!(
                "STATE split={} sidebar_visible={} sidebar=[{}] sidebar_selected={} pane1=[{}] pane1_selected={} pane2=[{}] pane2_selected={}",
                split_on.with_untracked(|s| *s),
                sidebar_visible.with_untracked(|v| *v),
                order,
                sidebar_selected.with_untracked(|s| s.clone()),
                pane1,
                pane1_selected.with_untracked(|s| s.clone()),
                pane2,
                pane2_selected.with_untracked(|s| s.clone()),
            );
        })
    };
    report();

    let toggle_sidebar = {
        let sidebar_visible = sidebar_visible.clone();
        Rc::new(move || {
            sidebar_visible.update(|v| *v = !*v);
            println!("SIDEBAR_VISIBLE {}", sidebar_visible.with_untracked(|v| *v));
        })
    };

    let toggle_split = {
        let split_on = split_on.clone();
        let pane1_tabs = pane1_tabs.clone();
        let pane2_tabs = pane2_tabs.clone();
        let pane2_selected = pane2_selected.clone();
        Rc::new(move || {
            let turning_off = split_on.with_untracked(|s| *s);
            if turning_off {
                let extra = pane2_tabs.with_untracked(|t| t.clone());
                pane1_tabs.update(|l| l.extend(extra));
                pane2_tabs.set(Vec::new());
                pane2_selected.set(String::new());
            } else if pane1_tabs.with_untracked(|t| t.len() > 1)
                && let Some(tab) = pane1_tabs.with_untracked(|t| t.last().cloned())
            {
                let id = tab.id.clone();
                pane1_tabs.update(|l| {
                    l.pop();
                });
                pane2_tabs.update(|l| l.push(tab));
                pane2_selected.set(id);
            }
            split_on.set(!turning_off);
            println!("SPLIT {}", if turning_off { "off" } else { "on" });
        })
    };

    let commands = vec![
        PaletteCommand::new("toggle-sidebar", "Toggle sidebar").shortcut("Ctrl+B"),
        PaletteCommand::new("toggle-split", "Toggle split pane").shortcut("Ctrl+\\"),
        PaletteCommand::new("focus-files", "Focus Files dock item"),
        PaletteCommand::new("open-settings", "Open settings").shortcut("Ctrl+,"),
    ];
    let run = {
        let toggle_sidebar = toggle_sidebar.clone();
        let toggle_split = toggle_split.clone();
        let sidebar_selected = sidebar_selected.clone();
        let settings_open = settings_open.clone();
        move |id: &str| {
            match id {
                "toggle-sidebar" => toggle_sidebar(),
                "toggle-split" => toggle_split(),
                "focus-files" => {
                    sidebar_selected.set("Files".to_string());
                }
                "open-settings" => {
                    println!("MODAL open command");
                    settings_open.set(true);
                }
                _ => {}
            }
            println!("COMMAND {id}");
        }
    };

    let input = ui.input.clone();

    let header = row()
        .w_full()
        .h(36.)
        .items_center()
        .gap(12.)
        .child(text("Ridge workspace spike").text_size(18.))
        .child(text_signal({
            let split_on = split_on.clone();
            let sidebar_selected = sidebar_selected.clone();
            let sidebar_visible = sidebar_visible.clone();
            move || {
                format!(
                    "split={} dock={} sidebar={}",
                    split_on.with_untracked(|s| *s),
                    sidebar_selected.with_untracked(|s| s.clone()),
                    sidebar_visible.with_untracked(|v| *v),
                )
            }
        }));

    let toolbar = row()
        .w_full()
        .h(40.)
        .gap(8.)
        .items_center()
        .child(
            button()
                .h(30.)
                .px(12.)
                .rounded(6.)
                .bg(rgb(0x2f4058))
                .child(text("Toggle sidebar"))
                .on_click({
                    let toggle = toggle_sidebar.clone();
                    move || toggle()
                }),
        )
        .child(button().h(30.).px(12.).rounded(6.).bg(rgb(0x2f4058)).child(text("Split")).on_click(
            {
                let toggle = toggle_split.clone();
                move || toggle()
            },
        ))
        .child(
            button().h(30.).px(12.).rounded(6.).bg(rgb(0x2f4058)).child(text("Settings")).on_click(
                {
                    let open = settings_open.clone();
                    let input = input.clone();
                    move || {
                        println!("FOCUS before modal {:?}", input.focused());
                        open.set(true);
                        println!("MODAL open");
                    }
                },
            ),
        )
        .child(
            button()
                .id("palette-button")
                .h(30.)
                .px(12.)
                .rounded(6.)
                .bg(rgb(0x2f4058))
                .child(text("Palette (Ctrl+K)"))
                .on_click({
                    let open = palette_open.clone();
                    move || {
                        open.set(true);
                        println!("PALETTE open");
                    }
                }),
        );

    let body = switch(
        {
            let sidebar_visible = sidebar_visible.clone();
            move || sidebar_visible.get()
        },
        {
            let sidebar_order = sidebar_order.clone();
            let sidebar_selected = sidebar_selected.clone();
            let sidebar_width = sidebar_width.clone();
            let pane1_tabs = pane1_tabs.clone();
            let pane2_tabs = pane2_tabs.clone();
            let pane1_selected = pane1_selected.clone();
            let pane2_selected = pane2_selected.clone();
            let split_on = split_on.clone();
            let pane_size = pane_size.clone();
            let contents = contents.clone();
            let on_close = on_close.clone();
            move |visible: bool, _cx: &mut Context| {
                let options = TabsOptions { reorderable: true, on_close: Some(on_close.clone()) };
                let mut more = TabsMore::default();
                more.group = Some("editor".to_string());
                let split_select = split_on.clone();
                let pane1_tabs = pane1_tabs.clone();
                let pane2_tabs = pane2_tabs.clone();
                let pane1_selected = pane1_selected.clone();
                let pane2_selected = pane2_selected.clone();
                let options_inner = options.clone();
                let more_inner = more.clone();
                let contents_inner = contents.clone();
                let pane_size_inner = pane_size.clone();
                let editor = switch(
                    move || split_select.get(),
                    move |on: bool, _cx: &mut Context| {
                        let pane1 = pane_view(
                            "Pane 1",
                            pane1_tabs.clone(),
                            pane1_selected.clone(),
                            options_inner.clone(),
                            more_inner.clone(),
                            contents_inner.clone(),
                        );
                        if on {
                            let pane2 = pane_view(
                                "Pane 2",
                                pane2_tabs.clone(),
                                pane2_selected.clone(),
                                options_inner.clone(),
                                more_inner.clone(),
                                contents_inner.clone(),
                            );
                            split(
                                pane_size_inner.clone(),
                                SplitOptions {
                                    vertical: false,
                                    min: 240.,
                                    max: 900.,
                                    label: Some("Pane width".to_string()),
                                    ..Default::default()
                                },
                                pane1,
                                pane2,
                            )
                        } else {
                            pane1
                        }
                    },
                );
                let sidebar = sidebar_view(sidebar_order.clone(), sidebar_selected.clone());
                if visible {
                    split(
                        sidebar_width.clone(),
                        SplitOptions {
                            vertical: false,
                            min: 180.,
                            max: 420.,
                            label: Some("Sidebar width".to_string()),
                            ..Default::default()
                        },
                        sidebar,
                        editor,
                    )
                } else {
                    editor
                }
            }
        },
    );

    let settings = modal("Settings", settings_open.clone())
        .w(420.)
        .p(20.)
        .gap(12.)
        .child(text("Settings").text_size(18.))
        .child(text_input("App name", app_name.clone()).w_full())
        .child(row().gap(8.).child(
            button().h(30.).px(12.).rounded(6.).bg(rgb(0x2f4058)).child(text("Close")).on_click({
                let open = settings_open.clone();
                move || {
                    open.set(false);
                    println!("MODAL close");
                }
            }),
        ));

    let root = column()
        .w_full()
        .h_full()
        .p(16.)
        .gap(12.)
        .child(header)
        .child(toolbar)
        .child(body.grow().flex_basis(0.))
        .child(command_palette(palette_open.clone(), move || commands.clone(), run))
        .child(settings);
    let root = root.on_event({
        let palette_open = palette_open.clone();
        move |cx| {
            if cx.phase == EventPhase::Bubble
                && let InputEvent::KeyDown { key: Key::Character(c), modifiers, .. } = &cx.event
                && modifiers.control
                && c == "k"
                && !palette_open.get()
            {
                palette_open.set(true);
                println!("PALETTE open key");
                cx.prevent_default();
            }
        }
    });
    let view = cx.render(root);

    // Keyboard shortcuts need a focused node; start on the palette button.
    if let Some(node) = view.find("palette-button") {
        cx.ui.input.focus(&cx.ui.scene, Some(node));
        let scene = cx.ui.scene.clone();
        cx.tasks.spawn(async move {
            zgx::timer::sleep(Duration::from_millis(400)).await;
            let bounds = scene.borrow().bounds(node);
            println!("BOUNDS palette-button {bounds:?}");
        });
    }

    // Any close path (Close, Escape, backdrop) reports where focus went after
    // the zgx modal portal restores it.
    {
        let settings_open = settings_open.clone();
        let input = cx.ui.input.clone();
        let tasks = cx.tasks.clone();
        let last = Cell::new(false);
        let node = view.node();
        cx.ui.bind(node, move || {
            let open = settings_open.get();
            let was = last.replace(open);
            if was && !open {
                let input = input.clone();
                tasks.spawn(async move {
                    zgx::timer::sleep(Duration::from_millis(60)).await;
                    println!("FOCUS after modal {:?}", input.focused());
                });
            }
        });
    }

    // A state line on every layout change (dock reorder, tab close/move,
    // selection, split and visibility).
    {
        let sidebar_order = sidebar_order.clone();
        let sidebar_selected = sidebar_selected.clone();
        let sidebar_visible = sidebar_visible.clone();
        let split_on = split_on.clone();
        let pane1_tabs = pane1_tabs.clone();
        let pane2_tabs = pane2_tabs.clone();
        let pane1_selected = pane1_selected.clone();
        let pane2_selected = pane2_selected.clone();
        let report = report.clone();
        let node = view.node();
        cx.ui.bind(node, move || {
            sidebar_order.get();
            sidebar_selected.get();
            sidebar_visible.get();
            split_on.get();
            pane1_tabs.get();
            pane2_tabs.get();
            pane1_selected.get();
            pane2_selected.get();
            report();
        });
    }

    let gather = {
        let sidebar_order = sidebar_order.clone();
        let sidebar_selected = sidebar_selected.clone();
        let sidebar_visible = sidebar_visible.clone();
        let sidebar_width = sidebar_width.clone();
        let split_on = split_on.clone();
        let pane_size = pane_size.clone();
        let pane1_tabs = pane1_tabs.clone();
        let pane2_tabs = pane2_tabs.clone();
        let pane1_selected = pane1_selected.clone();
        let pane2_selected = pane2_selected.clone();
        move || LayoutState {
            version: 1,
            sidebar_order: sidebar_order.with_untracked(|o| o.clone()),
            sidebar_selected: sidebar_selected.with_untracked(|s| s.clone()),
            sidebar_visible: sidebar_visible.with_untracked(|v| *v),
            sidebar_width: sidebar_width.with_untracked(|w| *w),
            split: split_on.with_untracked(|s| *s),
            pane_width: pane_size.with_untracked(|w| *w),
            pane1_tabs: pane1_tabs.with_untracked(|t| ids_from_tabs(t)),
            pane2_tabs: pane2_tabs.with_untracked(|t| ids_from_tabs(t)),
            pane1_selected: pane1_selected.with_untracked(|s| s.clone()),
            pane2_selected: pane2_selected.with_untracked(|s| s.clone()),
        }
    };
    cx.on_closed(move || {
        let state = gather();
        save_layout(&state);
    });

    println!("READY");
    if let Some(seconds) = zgx::env::var("ZGX_SECONDS").ok().and_then(|s| s.parse::<f64>().ok())
        && seconds > 0.0
    {
        let window = cx.window.clone();
        cx.tasks.spawn(async move {
            zgx::timer::sleep(Duration::from_secs_f64(seconds)).await;
            window.close();
        });
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    Application::new()
        .window(WindowOptions {
            title: "Ridge workspace spike".into(),
            width: 1200.,
            height: 800.,
            ..Default::default()
        })
        .run(build)
}
