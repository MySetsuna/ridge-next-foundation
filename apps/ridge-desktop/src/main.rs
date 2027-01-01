//! Ridge Next native shell (`product-ux.md` §2–§3, settled CHG-019).
//!
//! M01 chrome increment: header (window controls, account avatar menu,
//! workspace tabs + management dropdown, singleton agent pills, status),
//! floating-tab pane framework over real terminal sessions, the command
//! palette with the §3.5/§4.2 key table, and structure persistence through
//! `ridge-core::layout` (load on start per §3.6, save on close).

// GUI subsystem on Windows: without this, launching the desktop also
// opens a console window that takes keyboard focus, so letters typed
// after launch go to the console instead of the terminal editor.
// Redirected stdout (smoke scripts) still receives the log lines.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod chrome;
mod components;
mod conpty;
mod panels;
mod panes;
mod remote;
mod showcase;
mod splash;
#[allow(dead_code)] // shared UI kit: some icons arrive with later screens
mod ui;
mod views;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use panes::{
    CloseTabFn, DockTabFn, HISTORY_TAB_ID, MEMBER_TAB_ID, MenuActionFn, Terminals, UiTab,
    ViewSlots, clamp_pane_size, dedupe_singletons, dock_target, leaf_content, pane_split_label,
    pane_split_limits, pane_title_row, singleton_pane, startup_focus_target, tab_strip,
};
use remote::{RemoteState, remote_panel};

/// Shared controller auth (CHG-069): (user token, username) refreshed
/// after a panel login so the controller thread picks it up live.
type SharedAuth = std::sync::Arc<std::sync::Mutex<Option<(String, Option<String>)>>>;
use ridge_core::{
    layout::{self, AgentPanelState, LayoutState, PanelPlacement, TabKind, TabRef},
    settings::{Settings, ThemeDocument, ThemeEntry, ThemeKind as RidgeThemeKind},
    workspace::WorkspaceBook,
};
use ridge_ui::tokens as tok;
use zgx::{
    compose::{ModalPlacement, PlacementEdge, prelude::*},
    input::{EventPhase, InputEvent, Key},
    reactive::Signal,
    scene::{BoxShadow, Color, Transform},
    semantics::Role,
};
use zgx_desktop::{Application, Titlebar, WindowOptions};

/// `…/RidgeNext/layout.json` under APPDATA, temp as the fallback (§3.6
/// restores structure only; the file is versioned JSON).

/// Project the real kernel session onto the header avatar: username (or
/// email) initial + plan when logged in; expired/missing/corrupt stay
/// visibly not-logged-in (crab avatar) instead of a fabricated identity.
fn account_from_session(status: &ridge_kernel::session::SessionStatus) -> chrome::AccountView {
    use ridge_kernel::session::SessionStatus;
    match status {
        SessionStatus::EnvOverride => {
            chrome::account_view(Some("Ridge"), None, true, "logged in (env)")
        }
        SessionStatus::Persisted(session) => chrome::account_view(
            session.username.as_deref().or(Some(session.email.as_str())),
            session.plan.as_deref(),
            true,
            "not logged in",
        ),
        SessionStatus::Expired(session) => chrome::account_view(
            session.username.as_deref().or(Some(session.email.as_str())),
            session.plan.as_deref(),
            false,
            "登录已过期",
        ),
        SessionStatus::Missing => chrome::account_view(None, None, false, "未登录"),
        SessionStatus::Corrupt(_) => chrome::account_view(None, None, false, "登录凭据异常"),
    }
}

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

/// `…/RidgeNext/themes/*.json` — the design-system §2.1 user theme files.
fn themes_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|dir| dir.join("RidgeNext").join("themes"))
        .unwrap_or_else(|| std::env::temp_dir().join("ridge-next-themes"))
}

/// Load every `*.json` in the themes directory (design-system §2.1). A
/// missing directory is a normal first run; every corrupt or unknown-version
/// file is surfaced as a note with its raw byte count — never silently
/// replaced (the same honesty as `Settings::load`).
fn load_user_themes() -> (Vec<ThemeEntry>, Vec<String>) {
    let dir = themes_dir();
    let read = match std::fs::read_dir(&dir) {
        Ok(read) => read,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (Vec::new(), Vec::new());
        }
        Err(error) => return (Vec::new(), vec![format!("主题目录读取失败：{error}")]),
    };
    let mut paths: Vec<PathBuf> = read
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    let mut themes = Vec::new();
    let mut notes = Vec::new();
    for path in paths {
        let name =
            path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        match std::fs::read(&path) {
            Ok(raw) => {
                let (parsed, file_notes) = ThemeDocument::load(&raw);
                notes.extend(file_notes.into_iter().map(|note| format!("{name}：{note}")));
                themes.extend(parsed);
            }
            Err(error) => notes.push(format!("{name}：主题读取失败：{error}")),
        }
    }
    (themes, notes)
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
    let (loaded_settings, settings_note) = load_settings();
    // design-system §2 (CHG-037/038): register `ridge-dark` plus every valid
    // `themes/*.json` entry with zgx so built-in controls (menus, inputs,
    // palette) follow the active theme; corrupt/unknown-version files are
    // surfaced into the status line, never silently dropped.
    let (user_themes, theme_notes) = load_user_themes();
    let themes = zgx::theme::Themes::of(&cx.ui.runtime);
    let theme_entries: Rc<HashMap<String, ThemeEntry>> =
        Rc::new(user_themes.into_iter().map(|entry| (entry.id.clone(), entry)).collect());
    let active_theme_id = loaded_settings
        .theme
        .clone()
        .filter(|id| id == "ridge-dark" || theme_entries.contains_key(id))
        .unwrap_or_else(|| "ridge-dark".to_string());
    let theme_list: Vec<(String, String)> =
        std::iter::once(("ridge-dark".to_string(), "Ridge Dark".to_string()))
            .chain(theme_entries.values().map(|entry| (entry.id.clone(), entry.label.clone())))
            .collect();
    for (id, _) in &theme_list {
        register_ridge_theme(
            &themes,
            id,
            theme_entries.get(id),
            loaded_settings.font_family.as_deref(),
        );
    }
    // The splash is skipped entirely under the system reduced-motion
    // preference (design-system §5: instant, never omitted content).
    let reduced_motion = {
        // Built-in zgx controls (button, text_input, menus) paint their focus
        // ring with the zgx theme token `focus.ring`; point it at design-system
        // `color.accent.default` so their ring hue matches our 2px accent ring
        // (CHG-044). The 1px offset is zgx's own default - recorded as an
        // upstream gap (design-system says 2px).
        let accent = crate::panes::tok_rgb(tok::color::ACCENT_DEFAULT);
        // `declare` only sets app-token defaults; the built-in platform
        // theme already defines focus.ring, so the override has to go through
        // the system-token layer, which applies over built-in themes
        // (CHG-048).
        themes.set_system_tokens([(
            Into::<zgx::theme::TokenId>::into(zgx::theme::tok::FOCUS_RING),
            Into::<zgx::theme::TokenInput>::into(zgx::scene::Color(
                ((accent >> 16) & 0xff) as u8,
                ((accent >> 8) & 0xff) as u8,
                (accent & 0xff) as u8,
                255,
            )),
        )]);
        // The winning theme is applied last (registering each one sets it).
        if let Err(err) = themes.set(&active_theme_id) {
            println!("THEME {active_theme_id} failed: {err:?}");
        }
        themes.system_preferences().reduced_motion
    };
    // CHG-040: the overlay transitions read the same system preference live
    // at every open/close (§5), so a preference change mid-session is honored.
    let reduced_live = {
        let themes = themes.clone();
        Rc::new(move || themes.system_preferences().reduced_motion)
    };

    let runtime = cx.ui.runtime.clone();
    let window_bounds = cx.window_info.bounds.clone();
    let ui = &mut cx.ui;
    let first_pane = loaded.panes.first().cloned().unwrap_or_else(empty_pane);
    let second_pane = loaded.panes.get(1).cloned();
    // Singleton normalization (CHG-057): a restored layout carrying two
    // member/history tabs collapses to the first instance across panes.
    let mut first_tabs = tabs_of(&first_pane);
    let mut second_tabs = second_pane.as_ref().map(tabs_of).unwrap_or_default();
    dedupe_singletons(&mut [&mut first_tabs, &mut second_tabs]);
    let pane1_tabs = ui.signal(first_tabs);
    let pane1_selected = ui.signal(first_pane.selected.clone().unwrap_or_default());
    let pane2_tabs = ui.signal(second_tabs);
    let pane2_selected =
        ui.signal(second_pane.as_ref().and_then(|p| p.selected.clone()).unwrap_or_default());
    let split_on = ui.signal(loaded.split);
    // Session-only until the schema grows a direction field (follow-up): the
    // menu offers both directions live; the persisted `split` stays a bool.
    let split_vertical = ui.signal(false);
    // CHG-058: one divider signal per direction — sharing one meant a
    // horizontal drag (240..900) became the stacked height and vice
    // versa, so the first drag after switching direction jumped. The
    // persisted ratio is the side-by-side width; the stacked height is
    // session-only like the direction itself.
    let divider = ui.signal(clamp_pane_size(
        (layout::sanitize_pane_ratio(loaded.pane_ratio) as f32) * window_width,
        false,
        window_width,
    ));
    let divider_v = ui.signal(clamp_pane_size(320., true, f32::INFINITY));
    let panel_width = ui.signal(tok::chrome::SIDEBAR_WIDTH_DEFAULT as f32);

    // Window resize: re-clamp the split dividers to the new window size so
    // a shrunken window never crushes the second pane (and its terminal
    // grid) shut; the terminal then refits via zgx observe_size.
    {
        let bounds = window_bounds.clone();
        let divider = divider.clone();
        let divider_v = divider_v.clone();
        cx.tasks.spawn(async move {
            loop {
                let size = bounds.with_untracked(|bounds| bounds.size);
                let (width, height) = (size.0 as f32, size.1 as f32);
                if width > 0. {
                    let current = divider.with_untracked(|value| *value);
                    let clamped = clamp_pane_size(current, false, width);
                    if (clamped - current).abs() > 0.5 {
                        divider.set(clamped);
                    }
                }
                if height > 0. {
                    let current = divider_v.with_untracked(|value| *value);
                    let clamped = clamp_pane_size(
                        current,
                        true,
                        (height - tok::chrome::HEADER_HEIGHT as f32).max(0.),
                    );
                    if (clamped - current).abs() > 0.5 {
                        divider_v.set(clamped);
                    }
                }
                zgx::timer::sleep(std::time::Duration::from_millis(250)).await;
            }
        });
    }

    let commune_visible = ui.signal(loaded.commune_panel.visible);
    let commune_placed = ui.signal(loaded.commune_panel.placement.is_some());
    let communion_visible = ui.signal(loaded.communion_panel.visible);
    let communion_placed = ui.signal(loaded.communion_panel.placement.is_some());
    // §5 (CHG-040): the singleton panels appear and disappear with a short
    // task-driven fade/slide. The `_visible` signals above stay the
    // persistence source (gather/apply); the transitions own mounting and
    // animate — restored layout starts completed, no startup animation.
    let commune_fade = crate::panes::Transition::new(
        ui.signal(loaded.commune_panel.visible),
        ui.signal(0f32),
        cx.tasks.clone(),
        reduced_live.clone(),
        (-crate::panes::TRANSITION_SLIDE_PANEL_PX, 0.),
    );
    let communion_fade = crate::panes::Transition::new(
        ui.signal(loaded.communion_panel.visible),
        ui.signal(0f32),
        cx.tasks.clone(),
        reduced_live.clone(),
        (-crate::panes::TRANSITION_SLIDE_PANEL_PX, 0.),
    );
    let member_tab = ui.signal(true);
    let history_mode = ui.signal(loaded.history_mode);
    // The left-column stack divider when both panels are visible.
    let commune_height = ui.signal(420f32);
    let palette_open = ui.signal(false);
    let avatar_open = ui.signal(false);
    let ws_open = ui.signal(false);
    let renaming = ui.signal(false);
    let rename_name = ui.signal(String::from("未命名工作区"));
    let theme_note = theme_notes.join("；");
    let status = ui.signal(
        [recovery, settings_note]
            .into_iter()
            .flatten()
            .chain(theme_notes)
            .collect::<Vec<_>>()
            .join("；"),
    );
    let active_theme = ui.signal(active_theme_id);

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
    // Controller connect intents (CHG-068): panel asks, kernel thread owns
    // the connection (§3.8). The receiver is drained by the controller
    // thread spawned below.
    let (connect_tx, connect_rx) = std::sync::mpsc::channel::<String>();
    // Login intents (CHG-069): panel form -> kernel thread login+persist.
    let (login_tx, login_rx) = std::sync::mpsc::channel::<(String, String)>();
    // Share intents (CHG-070): panel form -> kernel share thread.
    let (share_tx, share_rx) = std::sync::mpsc::channel::<(String, String, String)>();
    // Pairing intents: panel device-name form -> kernel bind thread.
    let (pair_tx, pair_rx) = std::sync::mpsc::channel::<String>();
    // Remote terminal input (CHG-070): panel line -> live controller
    // session input channel (set by the controller thread per session).
    let remote_input_slot: std::sync::Arc<
        std::sync::Mutex<Option<std::sync::mpsc::Sender<Vec<u8>>>>,
    > = std::sync::Arc::new(std::sync::Mutex::new(None));
    // Dual-gate linkage (CHG-070): the public gate flag the kernel host
    // loop polls; the panel checkbox drives it via a sync task below.
    // Starts closed (§3.8): a paired host stays offline until opened.
    let gate_public_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Shared controller auth (CHG-069): persisted session resolved at
    // startup (env override wins), refreshed in place after a panel login
    // so the controller thread never needs a restart to pick it up.
    let desktop_kernel_dir =
        ridge_kernel::cloud::kernel_data_dir(ridge_kernel::cloud::KernelEntry::Desktop);
    let (initial_session, initial_env_token) =
        ridge_kernel::session::resolve_session_from_env(&desktop_kernel_dir);
    let initial_login_line = initial_session.status_line();
    let account = ui.signal(account_from_session(&initial_session));
    let shared_auth: SharedAuth = std::sync::Arc::new(std::sync::Mutex::new(
        initial_session
            .token(initial_env_token.as_deref())
            .map(|token| (token.to_string(), initial_session.username().map(str::to_string))),
    ));
    // Runtime discovery (CHG-069, pattern A): claim the desktop kernel
    // status service, or reuse the live host another instance started.
    // The host handle lives in a static for the process lifetime; its
    // Drop (discovery-file removal) runs at process exit paths that
    // unwind, and a stale file is honestly probed as such otherwise.
    static DISCOVERY_HOST: std::sync::OnceLock<ridge_kernel::discovery::DiscoveryHost> =
        std::sync::OnceLock::new();
    let discovery_line = {
        let provider_dir = desktop_kernel_dir.clone();
        match ridge_kernel::discovery::claim_or_probe(
            &desktop_kernel_dir,
            ridge_kernel::cloud::KernelEntry::Desktop,
            move || {
                let paired = ridge_kernel::cloud::load_credentials(&provider_dir)
                    .map(|creds| creds.is_some())
                    .unwrap_or(false);
                let (session, env_token) =
                    ridge_kernel::session::resolve_session_from_env(&provider_dir);
                (paired, session.token(env_token.as_deref()).is_some())
            },
        ) {
            Ok((host, probe)) => {
                if let Some(host) = host {
                    let _ = DISCOVERY_HOST.set(host);
                    format!(
                        "运行时发现：本桌面托管内核状态服务（v{}）· CLI 可探测复用",
                        ridge_kernel::discovery::KERNEL_VERSION
                    )
                } else {
                    format!(
                        "运行时发现：复用已运行的内核 · {}",
                        probe.status_line(ridge_kernel::cloud::KernelEntry::Desktop)
                    )
                }
            }
            Err(err) => format!("运行时发现异常（{err}）· 不复用、不伪造"),
        }
    };
    let remote_state = RemoteState {
        // §3.8 slide-over, §5 (CHG-040): mounts at once, fades and slides in
        // from the right, fades out before unmounting (instant reduced-motion).
        fade: crate::panes::Transition::new(
            ui.signal(false),
            ui.signal(0f32),
            cx.tasks.clone(),
            reduced_live.clone(),
            (crate::panes::TRANSITION_SLIDE_REMOTE_PX, 0.),
        ),
        account: account.clone(),
        accept: ui.signal(false),
        address: ui.signal(String::new()),
        totp: ui.signal(String::new()),
        advanced: ui.signal(false),
        connect_note: ui.signal(String::new()),
        gate_lan: ui.signal(false),
        gate_public: ui.signal(false),
        cloud_status: ui.signal("ridge-cloud 探测中…".to_string()),
        account_status: ui.signal(
            match ridge_kernel::cloud::load_credentials(&ridge_kernel::cloud::kernel_data_dir(
                ridge_kernel::cloud::KernelEntry::Desktop,
            )) {
                Ok(creds) => ridge_kernel::cloud::account_status_line(creds.as_ref()),
                Err(err) => format!("凭据文件异常（{err}）· 未配对"),
            },
        ),
        paired: ui.signal(
            ridge_kernel::cloud::load_credentials(&desktop_kernel_dir)
                .map(|creds| creds.is_some())
                .unwrap_or(false),
        ),
        pair_device: ui.signal(ridge_kernel::cloud::default_device_name(
            &std::env::var("COMPUTERNAME").unwrap_or_default(),
        )),
        pair_status: ui.signal(String::new()),
        on_pair: Rc::new(move |device: String| {
            let _ = pair_tx.send(device);
        }),
        signal_status: ui.signal(ridge_kernel::signaling::signal_status_line(
            &ridge_kernel::signaling::HostState::NotEnrolled,
        )),
        devices_status: ui
            .signal("未登录（无 user JWT）· 登录后显示账号设备，不伪造在线".to_string()),
        controller_status: ui.signal(ridge_kernel::controller::controller_status_line(
            &ridge_kernel::controller::ControllerState::NotLoggedIn,
        )),
        on_connect: Rc::new(move |device: String| {
            let _ = connect_tx.send(device);
        }),
        login_email: ui.signal(String::new()),
        login_password: ui.signal(String::new()),
        login_status: ui.signal(initial_login_line),
        discovery_status: ui.signal(discovery_line),
        on_login: Rc::new(move |email: String, password: String| {
            let _ = login_tx.send((email, password));
        }),
        share_grantee: ui.signal(String::new()),
        share_workspace: ui.signal(String::new()),
        share_grant_id: ui.signal(String::new()),
        share_status: ui.signal(ridge_kernel::share::share_lines(None, true)),
        shared_with_me: ui.signal(ridge_kernel::share::share_lines(None, false)),
        on_share: Rc::new(move |kind: String, a: String, b: String| {
            let _ = share_tx.send((kind, a, b));
        }),
        remote_output: ui.signal(String::new()),
        remote_input: ui.signal(String::new()),
        on_remote_input: {
            let slot = remote_input_slot.clone();
            Rc::new(move |line: String| {
                if let Ok(guard) = slot.lock()
                    && let Some(tx) = guard.as_ref()
                {
                    let _ = tx.send(ridge_kernel::remote_view::encode_input_line(&line));
                }
            })
        },
        lan_status: ui.signal(ridge_kernel::lan::lan_status_line(false)),
        lan_endpoint: ui.signal(String::new()),
    };

    // Gate sync (CHG-070/071): panel checkboxes -> kernel gate flag and
    // the LAN service lifecycle. The LAN gate is independent (§3.8):
    // opening it starts mDNS advertise/browse + the :5001 TLS listener in
    // the kernel, closing it unregisters and stops accepting. The panel
    // only projects the kernel snapshot; it never owns the sockets.
    {
        let gate_public = remote_state.gate_public.clone();
        let gate_lan = remote_state.gate_lan.clone();
        let lan_status = remote_state.lan_status.clone();
        let lan_endpoint = remote_state.lan_endpoint.clone();
        let account = account.clone();
        let flag = gate_public_flag.clone();
        cx.tasks.spawn(async move {
            let mut lan_service: Option<ridge_kernel::lan::LanService> = None;
            let mut lan_error: Option<String> = None;
            loop {
                flag.store(
                    gate_public.with_untracked(|open| *open),
                    std::sync::atomic::Ordering::Relaxed,
                );
                // Remote requires login: signing out stops the LAN
                // listener even if the gate checkbox was left on.
                let lan_open = gate_lan.with_untracked(|open| *open)
                    && account.with_untracked(|account| account.logged_in);
                if !lan_open {
                    lan_error = None;
                }
                if lan_open && lan_service.is_none() && lan_error.is_none() {
                    let data_dir = ridge_kernel::cloud::kernel_data_dir(
                        ridge_kernel::cloud::KernelEntry::Desktop,
                    );
                    let device_name = ridge_kernel::cloud::load_credentials(&data_dir)
                        .ok()
                        .flatten()
                        .map(|creds| creds.device_name)
                        .unwrap_or_else(|| {
                            std::env::var("COMPUTERNAME")
                                .unwrap_or_else(|_| "ridge-desktop".to_string())
                        });
                    match ridge_kernel::lan::LanService::start(
                        ridge_kernel::lan::LanServiceConfig {
                            device_name,
                            data_dir,
                            port: ridge_kernel::lan::LAN_PORT,
                            mdns: true,
                        },
                    ) {
                        Ok(service) => lan_service = Some(service),
                        Err(err) => {
                            // Keep the failure visible until the gate is
                            // cycled; retrying every 500ms only hid it
                            // behind a permanent "starting" line.
                            lan_error = Some(err.to_string());
                        }
                    }
                }
                if !lan_open && let Some(service) = lan_service.take() {
                    service.stop();
                }
                let snapshot = lan_service.as_ref().map(|service| service.snapshot());
                let line = match &lan_error {
                    Some(err) if lan_open => {
                        format!("局域网闸已开 · LAN 服务失败（{err}）· 关闭后重新开启重试")
                    }
                    _ => ridge_kernel::lan::lan_snapshot_line(lan_open, snapshot.as_ref()),
                };
                if lan_status.with_untracked(|current| current != &line) {
                    lan_status.set(line);
                }
                let endpoint = snapshot
                    .as_ref()
                    .filter(|snap| snap.listening && !snap.local_ip.is_empty())
                    .map(|snap| {
                        format!(
                            "ridge://lan?host={}&port={}&fp={}",
                            snap.local_ip, snap.port, snap.fingerprint
                        )
                    })
                    .unwrap_or_default();
                if lan_endpoint.with_untracked(|current| current != &endpoint) {
                    lan_endpoint.set(endpoint);
                }
                zgx::timer::sleep(std::time::Duration::from_millis(500)).await;
            }
        });
    }

    // Kernel cloud probe (CHG-064): blocking HTTPS health check runs on a
    // background thread; the panel only projects the result (§3.8 boundary —
    // UI never owns the connection). No login/device token yet, so a
    // reachable cloud still reads as not-enrolled, never as online.
    {
        let cloud_status = remote_state.cloud_status.clone();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            let config = ridge_kernel::cloud::CloudConfig::from_env();
            let line =
                match ridge_kernel::cloud::probe_health(&config, std::time::Duration::from_secs(8))
                {
                    Ok(health) => format!(
                        "ridge-cloud 可达（v{}）· 未登录/未配对，开关为接入偏好，不伪造在线",
                        health.version
                    ),
                    Err(err) => format!("ridge-cloud 不可达（{err}）· 开关为接入偏好"),
                };
            let _ = tx.send(line);
        });
        cx.tasks.spawn(async move {
            loop {
                match rx.try_recv() {
                    Ok(line) => {
                        cloud_status.set(line);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        zgx::timer::sleep(std::time::Duration::from_millis(100)).await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        });
    }

    // Kernel signaling host (CHG-066): paired credentials bring this
    // machine online as host on the tenant signaling WS; without pairing
    // it honestly does not connect. The kernel thread owns the socket,
    // heartbeat and reconnect; the panel only projects state lines.
    // Starting is once-only and callable later: pairing from the panel
    // starts the host in the same run, no restart needed.
    let (signal_tx, signal_rx) = std::sync::mpsc::channel::<String>();
    let start_host: std::sync::Arc<
        dyn Fn(ridge_kernel::cloud::Credentials) + Send + Sync,
    > = {
        let tx = signal_tx.clone();
        let gate = gate_public_flag.clone();
        let started = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        std::sync::Arc::new(move |creds: ridge_kernel::cloud::Credentials| {
            if started.swap(true, std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            let tx_state = tx.clone();
            let tx_note = tx.clone();
            let gate = gate.clone();
            std::thread::spawn(move || {
                // CHG-068 linkage: signaling loop drives RtcHost; each
                // controller mounts a kernel PTY session (disconnect
                // retains it in the registry, never kills the shell).
                let registry = std::sync::Arc::new(ridge_kernel::pty::PtyRegistry::new());
                let factory_registry = registry.clone();
                let config = ridge_kernel::cloud::CloudConfig::from_env();
                // CHG-070 reattach: controllers of this account share
                // one retained identity session; reconnect replays
                // buffered output instead of spawning a fresh shell.
                let identity = format!("{}-controller", creds.username);
                ridge_kernel::signaling::run_host_rtc_gated(
                    &creds,
                    &config,
                    Box::new(move |cid: &str| {
                        factory_registry
                            .spawn_or_reattach(
                                &identity,
                                cid,
                                &ridge_kernel::pty::default_shell_command(),
                            )
                            .map(|(bridge, _reattached)| bridge)
                    }),
                    gate,
                    move |state| {
                        let _ =
                            tx_state.send(ridge_kernel::signaling::signal_status_line(state));
                    },
                    move |note| {
                        let _ = tx_note.send(note);
                    },
                );
            });
        })
    };
    {
        let signal_status = remote_state.signal_status.clone();
        let dir = desktop_kernel_dir.clone();
        match ridge_kernel::cloud::load_credentials(&dir) {
            Ok(Some(creds)) => start_host(creds),
            Ok(None) => {
                let _ = signal_tx.send(ridge_kernel::signaling::signal_status_line(
                    &ridge_kernel::signaling::HostState::NotEnrolled,
                ));
            }
            Err(err) => {
                let _ = signal_tx.send(format!("信令未连接 · 凭据文件异常（{err}）"));
            }
        }
        cx.tasks.spawn(async move {
            loop {
                match signal_rx.try_recv() {
                    Ok(line) => {
                        signal_status.set(line);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        zgx::timer::sleep(std::time::Duration::from_millis(200)).await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        });
    }

    // Pairing thread: panel device name -> bind this machine with the
    // logged-in account, persist the device credentials, then start
    // the host loop above in the same run. Every failure is a visible
    // line; nothing is marked paired until credentials are on disk.
    {
        let pair_status = remote_state.pair_status.clone();
        let account_status = remote_state.account_status.clone();
        let paired = remote_state.paired.clone();
        let shared_auth = shared_auth.clone();
        let start_host = start_host.clone();
        let (result_tx, result_rx) =
            std::sync::mpsc::channel::<(bool, String, String)>();
        std::thread::spawn(move || {
            let config = ridge_kernel::cloud::CloudConfig::from_env();
            let dir =
                ridge_kernel::cloud::kernel_data_dir(ridge_kernel::cloud::KernelEntry::Desktop);
            while let Ok(device) = pair_rx.recv() {
                let token = shared_auth
                    .lock()
                    .ok()
                    .and_then(|auth| auth.as_ref().map(|(token, _)| token.clone()));
                let Some(token) = token else {
                    let _ = result_tx.send((
                        false,
                        String::new(),
                        "绑定失败：登录已过期，请重新登录后再绑定".to_string(),
                    ));
                    continue;
                };
                let bound = ridge_kernel::cloud::bind_device(
                    &config,
                    &token,
                    &device,
                    std::time::Duration::from_secs(10),
                )
                .and_then(|bind| {
                    let creds = ridge_kernel::cloud::Credentials::from(&bind);
                    ridge_kernel::cloud::save_credentials(&dir, &creds).map(|()| creds)
                });
                match bound {
                    Ok(creds) => {
                        let line = ridge_kernel::cloud::account_status_line(Some(&creds));
                        let entry = creds.public_entry.clone();
                        start_host(creds);
                        let _ = result_tx.send((
                            true,
                            line,
                            format!("绑定成功 · 公网入口 {entry} · 打开公网开关即可被连接"),
                        ));
                    }
                    Err(err) => {
                        let _ = result_tx.send((
                            false,
                            String::new(),
                            format!("绑定失败（{err}）· 设备名可能已被占用，换一个再试"),
                        ));
                    }
                }
            }
        });
        cx.tasks.spawn(async move {
            loop {
                match result_rx.try_recv() {
                    Ok((ok, account_line, pair_line)) => {
                        if ok {
                            paired.set(true);
                            account_status.set(account_line);
                        }
                        pair_status.set(pair_line);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        zgx::timer::sleep(std::time::Duration::from_millis(200)).await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        });
    }

    // Kernel controller (CHG-068/069): device list + outbound connection.
    // A user JWT (scope=user) is required for both (§4.4/§5.3); it comes
    // from the persisted login session (env override wins) via shared
    // auth, refreshed after a panel login. Absence/expiry is the honest
    // not-logged-in state — never a fabricated device list or connection.
    {
        let devices_status = remote_state.devices_status.clone();
        let controller_status = remote_state.controller_status.clone();
        let login_status = remote_state.login_status.clone();
        let remote_output = remote_state.remote_output.clone();
        let account = account.clone();
        let (remote_bytes_tx, remote_bytes_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        cx.tasks.spawn(async move {
            let mut view = ridge_kernel::remote_view::RemoteTerminalView::default();
            loop {
                match remote_bytes_rx.try_recv() {
                    Ok(bytes) => {
                        view.push(&bytes);
                        remote_output.set(view.render());
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        zgx::timer::sleep(std::time::Duration::from_millis(100)).await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        });
        let (tx, rx) = std::sync::mpsc::channel::<(bool, String)>();
        let (login_result_tx, login_result_rx) =
            std::sync::mpsc::channel::<(String, Option<chrome::AccountView>)>();
        // Login thread (CHG-069): kernel login + persist, then refresh
        // shared auth and the device list projection. The password only
        // ever travels in the login request body.
        {
            let shared_auth = shared_auth.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                let config = ridge_kernel::cloud::CloudConfig::from_env();
                let dir =
                    ridge_kernel::cloud::kernel_data_dir(ridge_kernel::cloud::KernelEntry::Desktop);
                // Startup: renew expired access via persisted refresh
                // cookie so a previously logged-in machine regains
                // access capability without re-typing the password.
                {
                    let status = ridge_kernel::session::ensure_fresh_session(
                        &config,
                        &dir,
                        std::time::Duration::from_secs(10),
                    );
                    if let ridge_kernel::session::SessionStatus::Persisted(session) = &status {
                        if let Ok(mut auth) = shared_auth.lock() {
                            *auth = Some((session.user_token.clone(), session.username.clone()));
                        }
                        let _ = login_result_tx
                            .send((status.status_line(), Some(account_from_session(&status))));
                    }
                }
                loop {
                    let (email, password) =
                        match login_rx.recv_timeout(std::time::Duration::from_secs(300)) {
                            Ok(pair) => pair,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                                let status = ridge_kernel::session::ensure_fresh_session(
                                    &config,
                                    &dir,
                                    std::time::Duration::from_secs(10),
                                );
                                if let ridge_kernel::session::SessionStatus::Persisted(session) =
                                    &status
                                {
                                    if let Ok(mut auth) = shared_auth.lock() {
                                        *auth = Some((
                                            session.user_token.clone(),
                                            session.username.clone(),
                                        ));
                                    }
                                    let _ = login_result_tx.send((
                                        status.status_line(),
                                        Some(account_from_session(&status)),
                                    ));
                                }
                                continue;
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        };
                    match ridge_kernel::session::login_and_persist(
                        &config,
                        &email,
                        &password,
                        &dir,
                        std::time::Duration::from_secs(10),
                    ) {
                        Ok(session) => {
                            let persisted =
                                ridge_kernel::session::SessionStatus::Persisted(session.clone());
                            let line = persisted.status_line();
                            let account_view = account_from_session(&persisted);
                            if let Ok(mut auth) = shared_auth.lock() {
                                *auth =
                                    Some((session.user_token.clone(), session.username.clone()));
                            }
                            let devices = match ridge_kernel::controller::fetch_devices(
                                &config,
                                &session.user_token,
                                std::time::Duration::from_secs(8),
                            ) {
                                Ok(list) => {
                                    let lines = ridge_kernel::controller::device_lines(&list);
                                    if lines.is_empty() {
                                        format!(
                                            "账号下暂无设备（配额 {} · 已启用 {}）",
                                            list.quota, list.enabled_count
                                        )
                                    } else {
                                        lines.join("\n")
                                    }
                                }
                                Err(err) => format!("设备列表获取失败（{err}）"),
                            };
                            let _ = tx.send((true, devices));
                            let _ = login_result_tx.send((line, Some(account_view)));
                        }
                        Err(err) => {
                            let _ = login_result_tx.send((format!("登录失败（{err}）"), None));
                        }
                    }
                }
            });
            cx.tasks.spawn(async move {
                loop {
                    match login_result_rx.try_recv() {
                        Ok((line, account_view)) => {
                            login_status.set(line);
                            if let Some(view) = account_view {
                                account.set(view);
                            }
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            zgx::timer::sleep(std::time::Duration::from_millis(200)).await;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            });
        }
        // Share thread (CHG-070): workspace-share create/revoke/refresh
        // against §4.5 with the persisted user JWT; projections only.
        {
            let share_status = remote_state.share_status.clone();
            let shared_with_me = remote_state.shared_with_me.clone();
            let (share_result_tx, share_result_rx) = std::sync::mpsc::channel::<(String, String)>();
            let shared_auth_share = shared_auth.clone();
            std::thread::spawn(move || {
                let config = ridge_kernel::cloud::CloudConfig::from_env();
                let dir =
                    ridge_kernel::cloud::kernel_data_dir(ridge_kernel::cloud::KernelEntry::Desktop);
                let refresh =
                    |config: &ridge_kernel::cloud::CloudConfig, token: &str| -> (String, String) {
                        let sent = ridge_kernel::share::list_owner_shares(
                            config,
                            token,
                            std::time::Duration::from_secs(8),
                        )
                        .map(|list| ridge_kernel::share::share_lines(Some(&list), true))
                        .unwrap_or_else(|err| format!("已发出分享获取失败（{err}）"));
                        let received = ridge_kernel::share::list_grantee_shares(
                            config,
                            token,
                            std::time::Duration::from_secs(8),
                        )
                        .map(|list| ridge_kernel::share::share_lines(Some(&list), false))
                        .unwrap_or_else(|err| format!("分享给我的获取失败（{err}）"));
                        (sent, received)
                    };
                // Initial projection if already logged in.
                if let Some((token, _)) =
                    shared_auth_share.lock().ok().and_then(|auth| auth.clone())
                {
                    let _ = share_result_tx.send(refresh(&config, &token));
                }
                while let Ok((kind, a, b)) = share_rx.recv() {
                    let auth = shared_auth_share.lock().ok().and_then(|auth| auth.clone());
                    let Some((token, _)) = auth else {
                        let _ = share_result_tx.send((
                            ridge_kernel::share::share_lines(None, true),
                            ridge_kernel::share::share_lines(None, false),
                        ));
                        continue;
                    };
                    let note = match kind.as_str() {
                        "create" => {
                            let device = ridge_kernel::cloud::load_credentials(&dir)
                                .ok()
                                .flatten()
                                .map(|creds| creds.device_name);
                            match device {
                                Some(device) => ridge_kernel::share::create_share(
                                    &config,
                                    &token,
                                    &device,
                                    &b,
                                    &a,
                                    std::time::Duration::from_secs(8),
                                )
                                .map(|share| format!("已发出分享邀请 · {}", share.line()))
                                .unwrap_or_else(|err| format!("分享创建失败（{err}）")),
                                None => "未配对本机设备 · 配对后才能分享工作区".to_string(),
                            }
                        }
                        "revoke" => ridge_kernel::share::revoke_share(
                            &config,
                            &token,
                            &a,
                            std::time::Duration::from_secs(8),
                        )
                        .map(|share| format!("已撤销分享 · {}", share.line()))
                        .unwrap_or_else(|err| format!("分享撤销失败（{err}）")),
                        _ => String::new(),
                    };
                    let (sent, received) = refresh(&config, &token);
                    let sent = if note.is_empty() { sent } else { format!("{note}\n{sent}") };
                    let _ = share_result_tx.send((sent, received));
                }
            });
            cx.tasks.spawn(async move {
                loop {
                    match share_result_rx.try_recv() {
                        Ok((sent, received)) => {
                            share_status.set(sent);
                            shared_with_me.set(received);
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            zgx::timer::sleep(std::time::Duration::from_millis(200)).await;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            });
        }
        let shared_auth = shared_auth.clone();
        let remote_input_slot = remote_input_slot.clone();
        let remote_bytes_tx = remote_bytes_tx.clone();
        std::thread::spawn(move || {
            let config = ridge_kernel::cloud::CloudConfig::from_env();
            let initial_auth = shared_auth.lock().ok().and_then(|auth| auth.clone());
            let user_token = initial_auth.as_ref().map(|(token, _)| token.clone());
            let username = initial_auth
                .as_ref()
                .and_then(|(_, name)| name.clone())
                .or_else(|| {
                    ridge_kernel::cloud::load_credentials(&ridge_kernel::cloud::kernel_data_dir(
                        ridge_kernel::cloud::KernelEntry::Desktop,
                    ))
                    .ok()
                    .flatten()
                    .map(|creds| creds.username)
                })
                .or_else(|| std::env::var("RIDGE_USERNAME").ok().filter(|u| !u.trim().is_empty()));
            match &user_token {
                Some(token) => {
                    match ridge_kernel::controller::fetch_devices(
                        &config,
                        token,
                        std::time::Duration::from_secs(8),
                    ) {
                        Ok(list) => {
                            let lines = ridge_kernel::controller::device_lines(&list);
                            let text = if lines.is_empty() {
                                format!(
                                    "账号下暂无设备（配额 {} · 已启用 {}）",
                                    list.quota, list.enabled_count
                                )
                            } else {
                                lines.join("\n")
                            };
                            let _ = tx.send((true, text));
                        }
                        Err(err) => {
                            let _ = tx.send((true, format!("设备列表获取失败（{err}）")));
                        }
                    }
                }
                None => {
                    let _ = tx.send((
                        true,
                        "未登录（无 user JWT）· 登录后显示账号设备，不伪造在线".to_string(),
                    ));
                }
            }
            // Connect intents, one session at a time. Remote terminal
            // input lines arrive via the shared slot (CHG-070); output
            // bytes mount into the panel's read-only view adapter.
            while let Ok(device) = connect_rx.recv() {
                // Re-read shared auth: a panel login after startup must
                // take effect without restarting the app (CHG-069).
                let current_auth = shared_auth.lock().ok().and_then(|auth| auth.clone());
                let current_token = current_auth.as_ref().map(|(token, _)| token.clone());
                let current_username = current_auth
                    .as_ref()
                    .and_then(|(_, name)| name.clone())
                    .or_else(|| username.clone());
                let (Some(token), Some(username)) = (&current_token, &current_username) else {
                    let _ = tx.send((
                        false,
                        ridge_kernel::controller::controller_status_line(
                            &ridge_kernel::controller::ControllerState::NotLoggedIn,
                        ),
                    ));
                    continue;
                };
                let (input_tx, input_rx) = std::sync::mpsc::channel::<Vec<u8>>();
                if let Ok(mut slot) = remote_input_slot.lock() {
                    *slot = Some(input_tx);
                }
                let tx_event = tx.clone();
                let tx_bytes = remote_bytes_tx.clone();
                ridge_kernel::controller::run_controller(
                    &config,
                    username,
                    &device,
                    token,
                    input_rx,
                    move |event| match event {
                        ridge_kernel::controller::ControllerEvent::State(state) => {
                            let _ = tx_event.send((
                                false,
                                ridge_kernel::controller::controller_status_line(&state),
                            ));
                        }
                        ridge_kernel::controller::ControllerEvent::Received(bytes) => {
                            let _ = tx_bytes.send(bytes);
                        }
                    },
                );
            }
        });
        cx.tasks.spawn(async move {
            loop {
                match rx.try_recv() {
                    Ok((is_devices, line)) => {
                        if is_devices {
                            devices_status.set(line);
                        } else {
                            controller_status.set(line);
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        zgx::timer::sleep(std::time::Duration::from_millis(200)).await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        });
    }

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

    // Theme switch (design-system §2.1, CHG-038): re-register with zgx so
    // built-in controls follow, and repaint every live terminal session.
    let switch_theme = {
        let themes = themes.clone();
        let terminals = terminals.clone();
        let active_theme = active_theme.clone();
        let font_family = font_family.clone();
        let theme_entries = theme_entries.clone();
        Rc::new(move |id: String| {
            let fonts = font_family.with_untracked(|value| value.clone());
            let fonts = fonts.trim();
            let fonts = if fonts.is_empty() { None } else { Some(fonts.to_string()) };
            let entry = theme_entries.get(&id);
            register_ridge_theme(&themes, &id, entry, fonts.as_deref());
            let colors = crate::panes::terminal_colors_for(entry);
            for session in terminals.borrow().values() {
                session.term.set_colors(colors);
            }
            active_theme.set(id);
        })
    };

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
        let gather_bounds = window_bounds.clone();
        let dock = dock.clone();
        let communion_selected_group = communion_selected_group.clone();
        let roster_prefs = roster_prefs.clone();
        Rc::new(move || LayoutState {
            version: layout::LAYOUT_VERSION,
            dock: dock.clone(),
            split: split_on.with_untracked(|s| *s),
            pane_ratio: {
                // Ratio against the live window width, not the width at
                // startup: after a maximize the startup width made the
                // persisted share far smaller than what was on screen.
                let width = gather_bounds.with_untracked(|bounds| bounds.size.0.max(640)) as f32;
                let px = clamp_pane_size(divider.with_untracked(|d| *d), false, width);
                layout::sanitize_pane_ratio((px / width) as f64)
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
        let commune_fade = commune_fade.clone();
        let communion_fade = communion_fade.clone();
        let apply_bounds = window_bounds.clone();
        Rc::new(move |state: &LayoutState| {
            let mut first_tabs = state.panes.first().map(tabs_of).unwrap_or_default();
            let second = state.panes.get(1);
            let mut second_tabs = second.map(tabs_of).unwrap_or_default();
            dedupe_singletons(&mut [&mut first_tabs, &mut second_tabs]);
            pane1_tabs.set(first_tabs);
            pane1_selected
                .set(state.panes.first().and_then(|p| p.selected.clone()).unwrap_or_default());
            pane2_tabs.set(second_tabs);
            pane2_selected.set(second.and_then(|p| p.selected.clone()).unwrap_or_default());
            split_on.set(state.split);
            let width = apply_bounds.with_untracked(|bounds| bounds.size.0.max(640)) as f32;
            divider.set(clamp_pane_size(
                (layout::sanitize_pane_ratio(state.pane_ratio) as f32) * width,
                false,
                width,
            ));
            commune_visible.set(state.commune_panel.visible);
            commune_placed.set(state.commune_panel.placement.is_some());
            communion_visible.set(state.communion_panel.visible);
            communion_placed.set(state.communion_panel.placement.is_some());
            history_mode.set(state.history_mode);
            // The transitions follow the restored visibility (CHG-040): a
            // workspace switch re-runs the appear, or fades the panel out.
            if state.commune_panel.visible {
                commune_fade.open();
            } else {
                commune_fade.close();
            }
            if state.communion_panel.visible {
                communion_fade.open();
            } else {
                communion_fade.close();
            }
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
    // Singleton (CHG-057): member/history exist at most once across both
    // panes — reopening selects the pane that already holds the instance
    // (revealing the split when it lives in pane 2) instead of duplicating.
    let open_singleton_pane = {
        let pane1_tabs = pane1_tabs.clone();
        let pane1_selected = pane1_selected.clone();
        let pane2_tabs = pane2_tabs.clone();
        let pane2_selected = pane2_selected.clone();
        let split_on = split_on.clone();
        Rc::new(move |kind: TabKind| {
            let (tab, id) = match kind {
                TabKind::History => (UiTab::history(), HISTORY_TAB_ID),
                _ => (UiTab::member(), MEMBER_TAB_ID),
            };
            let first = pane1_tabs.with_untracked(|list| list.clone());
            let second = pane2_tabs.with_untracked(|list| list.clone());
            match singleton_pane(&[&first, &second], kind) {
                Some(1) => {
                    split_on.set(true);
                    pane2_selected.set(id.to_string());
                }
                Some(_) => {
                    pane1_selected.set(id.to_string());
                }
                None => {
                    pane1_tabs.update(|list| list.push(tab));
                    pane1_selected.set(id.to_string());
                }
            }
        })
    };
    let open_member_pane = {
        let open = open_singleton_pane.clone();
        Rc::new(move || open(TabKind::Member))
    };
    let open_history_pane = {
        let open = open_singleton_pane.clone();
        Rc::new(move || open(TabKind::History))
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
        theme: views::ThemeSlots {
            active: active_theme.clone(),
            list: theme_list,
            on_switch: switch_theme,
            note: theme_note,
        },
        theme_entries: theme_entries.clone(),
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

    // Cross-pane dock (CHG-045 R-001): move — never copy — a tab between
    // the two pane signals, mirroring `LayoutState::dock_tab` semantics so
    // the gathered structure persists the docked layout (R-003). The
    // terminal session is keyed by tab id and is untouched: docking a
    // terminal tab never restarts its PTY.
    let make_dock = |source_tabs: Signal<Vec<UiTab>>,
                     source_selected: Signal<String>,
                     target_tabs: Signal<Vec<UiTab>>,
                     target_selected: Signal<String>|
     -> DockTabFn {
        Rc::new(move |id: String, before: Option<String>| {
            let moved =
                source_tabs.with_untracked(|list| list.iter().find(|tab| tab.id == id).cloned());
            let Some(moved) = moved else {
                return;
            };
            if target_tabs.with_untracked(|list| list.iter().any(|tab| tab.id == id)) {
                return;
            }
            source_tabs.update(|list| list.retain(|tab| tab.id != id));
            if source_selected.with_untracked(|s| *s == id) {
                let next =
                    source_tabs.with_untracked(|list| list.first().map(|tab| tab.id.clone()));
                source_selected.set(next.unwrap_or_default());
            }
            target_tabs.update(|list| {
                let at = before
                    .as_deref()
                    .and_then(|before| list.iter().position(|tab| tab.id == before))
                    .unwrap_or(list.len());
                list.insert(at, moved);
            });
            target_selected.set(id);
        })
    };
    let dock_to_pane1 = make_dock(
        pane2_tabs.clone(),
        pane2_selected.clone(),
        pane1_tabs.clone(),
        pane1_selected.clone(),
    );
    let dock_to_pane2 = make_dock(
        pane1_tabs.clone(),
        pane1_selected.clone(),
        pane2_tabs.clone(),
        pane2_selected.clone(),
    );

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
        let fade = commune_fade.clone();
        Rc::new(move || {
            let showing = visible.with_untracked(|v| *v);
            if !showing {
                placed.set(true);
                fade.open();
            } else {
                fade.close();
            }
            visible.set(!showing);
        })
    };
    let toggle_communion = {
        let visible = communion_visible.clone();
        let placed = communion_placed.clone();
        let fade = communion_fade.clone();
        Rc::new(move || {
            let showing = visible.with_untracked(|v| *v);
            if !showing {
                placed.set(true);
                fade.open();
            } else {
                fade.close();
            }
            visible.set(!showing);
        })
    };

    // ---- palette --------------------------------------------------------
    let commands = Rc::new(vec![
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
    ]);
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
                println!("PALETTE open");
                palette_open.set(true);
            }
            "settings" => {
                println!("SETTINGS open");
                open_settings();
            }
            "split-right" => {
                println!("SPLIT right");
                run_split(false);
            }
            "split-down" => {
                println!("SPLIT down");
                run_split(true);
            }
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
    let run: Rc<dyn Fn(&str)> = Rc::new({
        let handle = handle_cmd.clone();
        move |id: &str| handle(id)
    });

    // Context menus (CHG-043): one dispatch for every right-click menu.
    // Items carry a command id from the same set the palette uses plus
    // the target they were asked on; split ids go straight to
    // `handle_cmd`, target-scoped ids resolve here. No second semantics.
    let handle_menu: MenuActionFn = Rc::new({
        let handle = handle_cmd.clone();
        let book = book.clone();
        let gather = gather.clone();
        let apply = apply_structure.clone();
        let sync = sync_book.clone();
        let switch = switch_workspace.clone();
        let renaming = renaming.clone();
        let rename_name = rename_name.clone();
        let terminals = terminals.clone();
        let on_close = on_close.clone();
        move |id: &str, target: &str| match id {
            "split-right" | "split-down" => {
                // Splitting acts on the visible structure: a workspace
                // tab asked from the header switches first (a pane tab
                // is already selected by its menu). Unknown targets are
                // the current workspace, where switch is a no-op.
                if book.borrow().entries().iter().any(|entry| entry.id == target) {
                    switch(target.to_string());
                }
                handle(id);
            }
            "rename-workspace" => {
                // Same inline rename the dropdown drives, including for
                // an untitled workspace: switch, seed the field with the
                // current name, open the rename row.
                switch(target.to_string());
                let name = book
                    .borrow()
                    .entries()
                    .iter()
                    .find(|entry| entry.id == target)
                    .map(|entry| entry.name.clone())
                    .unwrap_or_else(|| target.to_string());
                rename_name.set(name);
                renaming.set(true);
            }
            "close-workspace" => {
                // `WorkspaceBook::close` refuses the last workspace and
                // falls back to a neighbour for the current one; only a
                // current close re-applies a structure.
                let was_current = book.borrow().current() == target;
                if was_current {
                    let outgoing = gather();
                    book.borrow_mut().set_layout(target, outgoing);
                }
                if book.borrow_mut().close(target) {
                    if was_current {
                        let current = book.borrow().current().to_string();
                        let layout = book
                            .borrow()
                            .layout(&current)
                            .cloned()
                            .unwrap_or_else(LayoutState::fresh);
                        apply(&layout);
                    }
                    sync();
                }
            }
            "close-tab" => on_close(target.to_string()),
            // Terminal actions are Ghostty binding actions on the asked
            // session (copy/paste/clear); the backend owns the bytes.
            "terminal-copy" => {
                if let Some(session) = terminals.borrow().get(target) {
                    session.term.binding("copy_to_clipboard");
                }
            }
            "terminal-paste" => {
                if let Some(session) = terminals.borrow().get(target) {
                    session.term.binding("paste_from_clipboard");
                }
            }
            "terminal-clear" => {
                if let Some(session) = terminals.borrow().get(target) {
                    session.term.binding("clear_screen");
                }
            }
            _ => {}
        }
    });

    // ---- header --------------------------------------------------------
    let header = {
        let ws_entries_sig = ws_entries.clone();
        let ws_current_sig = ws_current.clone();
        let key_entries = ws_entries.clone();
        let item_entries = ws_entries.clone();
        let pick_current = ws_current.clone();
        let pick = switch_workspace.clone();
        let tab_menu = handle_menu.clone();
        let status = status.clone();
        let palette_open = palette_open.clone();
        let controls = cx.window_info.controls.clone();
        row()
            .w_full()
            .h(tok::chrome::HEADER_HEIGHT as f32)
            .px(tok::space::S5 as f32)
            .gap(tok::space::S4 as f32)
            .items_center()
            .overflow_hidden()
            .bg(rgba(crate::panes::tok_rgba(
                tok::color::BG_SURFACE,
                tok::material::SURFACE_OPACITY,
            )))
            .backdrop_blur(tok::material::BLUR_MD_PX as f32)
            .child(chrome::caption_inset(controls.clone(), true))
            .child(chrome::avatar_menu(
                avatar_open,
                account.clone(),
                Rc::new({
                    let remote_state = remote_state.clone();
                    move || {
                        // Avatar login entry: the accept tab leads with
                        // the real login form / account status.
                        remote_state.accept.set(true);
                        remote_state.fade.open();
                    }
                }),
                Rc::new({
                    let remote_state = remote_state.clone();
                    move || {
                        remote_state.accept.set(false);
                        remote_state.fade.open();
                    }
                }),
                Rc::new({
                    let remote_state = remote_state.clone();
                    move || {
                        remote_state.accept.set(true);
                        remote_state.fade.open();
                    }
                }),
                open_settings.clone(),
                Rc::new({
                    let account = account.clone();
                    let shared_auth = shared_auth.clone();
                    let login_status = remote_state.login_status.clone();
                    move || {
                        let dir = ridge_kernel::cloud::kernel_data_dir(
                            ridge_kernel::cloud::KernelEntry::Desktop,
                        );
                        let _ = ridge_kernel::session::clear_session(&dir);
                        if let Ok(mut auth) = shared_auth.lock() {
                            *auth = None;
                        }
                        account.set(chrome::account_view(None, None, false, "未登录"));
                        login_status.set("已退出 · 本地登录凭据已清除".to_string());
                    }
                }),
            ))
            .child(keyed(
                move || key_entries.get().iter().map(|entry| entry.id.clone()).collect::<Vec<_>>(),
                move |id: String, _cx: &mut Context| {
                    let entries = item_entries.clone();
                    let current = pick_current.clone();
                    let pick = pick.clone();
                    let menu = tab_menu.clone();
                    let name = entries
                        .with_untracked(|list| {
                            list.iter().find(|entry| entry.id == id).map(|entry| entry.name.clone())
                        })
                        .unwrap_or_else(|| id.clone());
                    let active = current.with_untracked(|c| *c == id);
                    let can_close = entries.with_untracked(|list| list.len() > 1);
                    chrome::ws_tab(
                        id.clone(),
                        name,
                        active,
                        can_close,
                        move || pick(id.clone()),
                        menu,
                    )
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
                row().gap(tok::space::S3 as f32).items_center().child(chrome::status_dot()).child(
                    text_signal({
                        let status = status.clone();
                        move || {
                            let note = status.get();
                            if note.is_empty() { "就绪".to_string() } else { note }
                        }
                    })
                    .truncate()
                    .max_w(180.)
                    .min_w(0.)
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(crate::panes::tok_rgb(tok::color::FG_MUTED))),
                ),
            )
            .child(
                // CHG-059: the header gap is a native drag region; a double
                // click zooms/minimizes as the platform setting says.
                div().grow().h_full().window_drag(),
            )
            .child({
                let open_palette = palette_open.clone();
                let activate: Rc<dyn Fn()> = Rc::new(move || {
                    open_palette.set(true);
                });
                crate::panes::focus_control(
                    move || {
                        chrome::kbd("⌘⇧P")
                            .id("kbd-palette")
                            .hover(crate::panes::hover_wash)
                            .active(crate::panes::active_wash)
                    },
                    activate,
                )
            })
            .child(chrome::caption_inset(controls, false))
    };

    // ---- body: editor full-size; commune/communion float over it -----
    let body = switch(
        {
            // CHG-040: the switch keys on the transitions' mount signals, so
            // a closing panel stays laid out through its fade-out and an
            // opening one is mounted before its fade-in starts.
            let commune_mounted = commune_fade.mounted();
            let communion_mounted = communion_fade.mounted();
            move || (commune_mounted.get(), communion_mounted.get())
        },
        {
            let panel_width = panel_width.clone();
            let commune_height = commune_height.clone();
            let commune_fade = commune_fade.clone();
            let communion_fade = communion_fade.clone();
            let pane1_tabs = pane1_tabs.clone();
            let pane1_selected = pane1_selected.clone();
            let pane2_tabs = pane2_tabs.clone();
            let pane2_selected = pane2_selected.clone();
            let split_on = split_on.clone();
            let split_vertical = split_vertical.clone();
            let divider = divider.clone();
            let divider_v = divider_v.clone();
            let terminals = terminals.clone();
            let on_close = on_close.clone();
            let on_menu = handle_menu.clone();
            let dock_to_pane1 = dock_to_pane1.clone();
            let dock_to_pane2 = dock_to_pane2.clone();
            let slots = slots.clone();
            let member_tab = member_tab.clone();
            let history_mode = history_mode.clone();
            move |(show_commune, show_communion): (bool, bool), _cx: &mut Context| {
                // Built inside the closure: views are consumed per render.
                let leaf = |tabs: Signal<Vec<UiTab>>,
                            selected: Signal<String>,
                            terminals: &Terminals,
                            on_close: &CloseTabFn,
                            on_menu: &MenuActionFn,
                            on_dock: &DockTabFn,
                            slots: &ViewSlots| {
                    dock_target(
                        column()
                            .w_full()
                            .h_full()
                            // CHG-058 R-004: a leaf must be able to shrink
                            // below its content size, or the divider moves
                            // but the pane (and its terminal) does not.
                            .min_w(0.)
                            .min_h(0.)
                            .child(tab_strip(
                                tabs.clone(),
                                selected.clone(),
                                Rc::new(|_| {}),
                                on_close.clone(),
                                on_menu.clone(),
                                on_dock.clone(),
                                Some(pane_title_row(
                                    selected.clone(),
                                    terminals.clone(),
                                    slots.window_bounds.clone(),
                                )),
                            ))
                            .child(
                                leaf_content(
                                    tabs.clone(),
                                    selected,
                                    terminals.clone(),
                                    slots.clone(),
                                    on_menu.clone(),
                                )
                                .grow()
                                .flex_basis(0.)
                                .min_w(0.)
                                .min_h(0.)
                                .w_full(),
                            ),
                        tabs,
                        on_dock.clone(),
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
                        let divider_v = divider_v.clone();
                        let terminals = terminals.clone();
                        let on_close = on_close.clone();
                        let on_menu = on_menu.clone();
                        let dock_to_pane1 = dock_to_pane1.clone();
                        let dock_to_pane2 = dock_to_pane2.clone();
                        let slots = slots.clone();
                        move |(on, vertical): (bool, bool), _cx: &mut Context| {
                            let first = leaf(
                                pane1_tabs.clone(),
                                pane1_selected.clone(),
                                &terminals,
                                &on_close,
                                &on_menu,
                                &dock_to_pane1,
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
                                &on_menu,
                                &dock_to_pane2,
                                &slots,
                            );
                            // CHG-058 R-001/R-002: zgx `split`'s divider
                            // drags and takes arrow keys; the limits keep
                            // both panes usable (`min_rest` was missing,
                            // so the second pane could be crushed shut)
                            // and the label names the sized first pane.
                            let limits = pane_split_limits(vertical);
                            split(
                                if vertical { divider_v.clone() } else { divider.clone() },
                                SplitOptions {
                                    vertical,
                                    min: limits.min,
                                    max: limits.max,
                                    min_rest: limits.min_rest,
                                    label: Some(pane_split_label(vertical).to_string()),
                                    ..Default::default()
                                },
                                first,
                                second,
                            )
                        }
                    },
                );
                // Commune/Communion are floating overlays, not layout
                // columns: the editor keeps the full body size whether a
                // panel is open or not, so toggling never relayouts the
                // window or resizes the terminal panes underneath.
                let left = match (show_commune, show_communion) {
                    (false, false) => None,
                    (true, false) => Some(commune_fade.wrap(panels::commune_panel_view(
                        member_tab.clone(),
                        history_mode.clone(),
                        pane1_tabs.clone(),
                        pane2_tabs.clone(),
                    ))),
                    (false, true) => Some(communion_fade.wrap(panels::communion_panel_view())),
                    (true, true) => Some(split(
                        commune_height.clone(),
                        SplitOptions {
                            vertical: true,
                            min: 160.,
                            max: 640.,
                            min_rest: 160.,
                            label: Some("上下分割".to_string()),
                            ..Default::default()
                        },
                        commune_fade.wrap(panels::commune_panel_view(
                            member_tab.clone(),
                            history_mode.clone(),
                            pane1_tabs.clone(),
                            pane2_tabs.clone(),
                        )),
                        communion_fade.wrap(panels::communion_panel_view()),
                    )),
                };
                match left {
                    None => editor,
                    Some(panel) => {
                        let panel_width = panel_width.clone();
                        let window_bounds = slots.window_bounds.clone();
                        div()
                            .w_full()
                            .h_full()
                            .min_w(0.)
                            .min_h(0.)
                            .child(editor.w_full().h_full())
                            .child(crate::components::floating_panel(
                                panel,
                                panel_width,
                                window_bounds,
                            ))
                    }
                }
            }
        },
    );

    let root_maximized = cx.maximized.clone();
    let root_fullscreen = cx.window_info.fullscreen.clone();
    let root = column()
        .w_full()
        .h_full()
        .rounded(tok::radius::LG as f32)
        // CHG-059 R-004: maximized/fullscreen drops the rounded canvas so
        // the corners never clip the glass against the screen edge; the
        // platform rounds the restored window (DWM on Windows 11, AppKit
        // on macOS) and the transparent canvas shapes the rest.
        .reactive_style(move || {
            let square = root_maximized.get() || root_fullscreen.get();
            Styles::new().rounded(if square { 0. } else { tok::radius::LG as f32 })
        })
        .overflow_hidden()
        .bg(rgb(crate::panes::tok_rgb(tok::color::BG_CANVAS)))
        .child(header)
        .child(body.grow().w_full().flex_basis(0.))
        .child(command_palette(palette_open.clone(), commands.clone(), run, reduced_live.clone()))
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
            let remote_fade = remote_state.fade.clone();
            move |cx| {
                // Escape closes the remote slide-over first (§3.8); the
                // workspace view underneath never changes. The fade-out runs
                // its `motion.fast` course before the slide-over unmounts.
                if cx.phase == EventPhase::Bubble
                    && let InputEvent::KeyDown { key: Key::Escape, .. } = &cx.event
                    && remote_fade.is_open()
                {
                    remote_fade.close();
                    cx.prevent_default();
                }
                // The palette chord is global: handled in the capture phase so
                // a focused terminal (which reads its own keys) never swallows
                // it before the shell sees it (CHG-030 smoke evidence).
                if cx.phase == EventPhase::Capture
                    && let InputEvent::KeyDown { key: Key::Character(c), modifiers, .. } = &cx.event
                    && modifiers.control
                    && !palette_open.get()
                    && (c.eq_ignore_ascii_case("k")
                        || (modifiers.shift && c.eq_ignore_ascii_case("p")))
                {
                    println!("PALETTE open");
                    palette_open.set(true);
                    cx.prevent_default();
                }
                if cx.phase == EventPhase::Bubble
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

    // Terminal focus must land on the terminal's hidden editor, never
    // its root node: root focus drops IME composition (zgx guide §5),
    // so letters typed with a Chinese IME never reach the shell. The
    // editor only exists once the terminal branch mounts, and the
    // splash overlay sits on top for the first ~1.45s, so focus is
    // asserted after the splash finishes, through `Terminal::focus`
    // (which focuses the editor), not by focusing the root node.
    // `last_terminal` remembers which pane the user last selected so
    // closing an overlay returns focus to that terminal.
    let last_terminal: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    {
        let terminals = terminals.clone();
        let splash_done = splash_done.clone();
        let pane1_selected = pane1_selected.clone();
        let pane2_selected = pane2_selected.clone();
        let last_terminal = last_terminal.clone();
        cx.tasks.spawn(async move {
            // Wait out the splash (bounded, so a stuck splash cannot
            // leave the terminal unfocused forever).
            for _ in 0..50 {
                if splash_done.get() {
                    break;
                }
                zgx::timer::sleep(Duration::from_millis(100)).await;
            }
            zgx::timer::sleep(Duration::from_millis(60)).await;
            let last = last_terminal.borrow().clone();
            let first = pane1_selected.with_untracked(|s| s.clone());
            let second = pane2_selected.with_untracked(|s| s.clone());
            let target = startup_focus_target([&last, &first, &second], |id| {
                terminals.borrow().contains_key(id)
            })
            .map(str::to_string);
            if let Some(id) = target
                && let Some(session) = terminals.borrow().get(&id)
            {
                session.term.focus();
                println!("FOCUS terminal {id}");
            }
        });
    }
    // Closing the remote panel or the command palette returns focus to
    // the last terminal: both steal it while open, and without this
    // the shell silently stops taking letters after they close.
    {
        let terminals = terminals.clone();
        let last_terminal = last_terminal.clone();
        let tasks = cx.tasks.clone();
        let node = view.node();
        let remote_mounted = remote_state.fade.mounted();
        let palette_open = palette_open.clone();
        cx.ui.bind(node, move || {
            let overlay_open = remote_mounted.get() || palette_open.get();
            if overlay_open {
                return;
            }
            let id = last_terminal.borrow().clone();
            if id.is_empty() {
                return;
            }
            let terminals = terminals.clone();
            tasks.spawn(async move {
                zgx::timer::sleep(Duration::from_millis(60)).await;
                if let Some(session) = terminals.borrow().get(&id) {
                    session.term.focus();
                }
            });
        });
    }

    // E2E hook (CHG-048): focus a named node so the visual regression can
    // prove the CHG-034 focus ring is painted (`RIDGE_FOCUS_NODE=ws-more`).
    if let Ok(node_id) = std::env::var("RIDGE_FOCUS_NODE")
        && !node_id.is_empty()
    {
        let found = view.find(&node_id);
        println!("FOCUS NODE {node_id} found={}", found.is_some());
        if let Some(node) = found {
            // After the splash and the startup focus re-assertions settle
            // (CHG-030's deferred terminal focus runs 60ms after mount).
            let scene = cx.ui.scene.clone();
            let input = cx.ui.input.clone();
            cx.tasks.spawn(async move {
                zgx::timer::sleep(Duration::from_millis(1800)).await;
                input.focus(&scene, Some(node));
            });
        }
    }

    // Re-assert terminal focus after every selection change: the terminal
    // branch mounts after the signal flips, so focus waits one short task —
    // the pattern the M00 terminal spike validated. View tabs fall back to
    // the anchor so shortcuts never go dead.
    {
        let ws_node = view.find("ws-more");
        for selected in [pane1_selected.clone(), pane2_selected.clone()] {
            let terminals = terminals.clone();
            let last_terminal = last_terminal.clone();
            let tasks = cx.tasks.clone();
            let scene = cx.ui.scene.clone();
            let input = cx.ui.input.clone();
            let node = view.node();
            cx.ui.bind(node, move || {
                let id = selected.get();
                if id.is_empty() {
                    return;
                }
                let terminals = terminals.clone();
                let last_terminal = last_terminal.clone();
                let tasks = tasks.clone();
                let scene = scene.clone();
                let input = input.clone();
                tasks.spawn(async move {
                    zgx::timer::sleep(Duration::from_millis(60)).await;
                    let focused = terminals.borrow().get(&id).is_some_and(|session| {
                        session.term.focus();
                        true
                    });
                    if focused {
                        *last_terminal.borrow_mut() = id.clone();
                    }
                    if !focused && let Some(ws_node) = ws_node {
                        input.focus(&scene, Some(ws_node));
                    }
                });
            });
        }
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
        let active_theme = active_theme.clone();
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
            let theme = active_theme.with_untracked(|value| value.clone());
            settings.theme =
                if theme.is_empty() || theme == "ridge-dark" { None } else { Some(theme) };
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

// ---- command palette (design-system §7.5, CHG-039) ------------------------

/// A command the palette lists: its id (what `run` is given), its title and
/// the keys that run it.
///
/// The palette is built in the app rather than taken from
/// `zgx_components::command_palette`, which exposes no style or token entry
/// (CHG-039 R-001, decision D3=3A): the panel has to carry this app's glass
/// spec, and only a panel built here can.
#[derive(Clone, Debug, PartialEq)]
struct PaletteCommand {
    /// What `run` is given.
    id: String,
    /// What it shows, and what typing matches.
    title: String,
    /// The keys that run it, shown at its end ("Ctrl+,").
    shortcut: Option<String>,
}

impl PaletteCommand {
    /// A command titled `title`.
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self { id: id.into(), title: title.into(), shortcut: None }
    }

    /// With the keys that run it.
    fn shortcut(mut self, keys: impl Into<String>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }
}

/// How many rows show at once, and how tall a row is: nine rows on the
/// density scale's row height (design-system §1.7, CHG-039 R-002).
const PALETTE_ROWS: usize = 9;
const PALETTE_ROW: f32 = tok::density::ROW_HEIGHT as f32;
/// The pointer is over no row.
const NO_ROW: usize = usize::MAX;

/// How well `query` matches `candidate`: its letters in order (any case),
/// each scoring more at a word's start or right after the last match, the
/// shorter candidate ranking first among equals — and the candidate's
/// character positions that matched, which the row then highlights with
/// `color.accent` (design-system §7.5). `None` if they aren't all there; an
/// empty query matches everything with nothing highlighted. The ranking is
/// the one the previous palette shipped with, so the rewrite changes how it
/// looks, not what it finds.
fn fuzzy_match(query: &str, candidate: &str) -> Option<(i32, Vec<usize>)> {
    let query: Vec<char> =
        query.chars().flat_map(char::to_lowercase).filter(|c| !c.is_whitespace()).collect();
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let chars: Vec<char> = candidate.chars().collect();
    let mut score = 0;
    let mut at = 0;
    let mut last: Option<usize> = None;
    let mut hits = Vec::new();
    for (i, c) in chars.iter().enumerate() {
        if at == query.len() {
            break;
        }
        if c.to_lowercase().next() != Some(query[at]) {
            continue;
        }
        let start = i == 0
            || !chars[i - 1].is_alphanumeric()
            || (c.is_uppercase() && chars[i - 1].is_lowercase());
        score += 1;
        if start {
            score += 8;
        }
        // Runs count most: "save" in "Save All" over "Stash Away Valid Edits".
        if last.is_some_and(|l| l + 1 == i) {
            score += 10;
        }
        last = Some(i);
        hits.push(i);
        at += 1;
    }
    (at == query.len()).then(|| (score * 100 - chars.len() as i32, hits))
}

/// The title split into runs of matched and unmatched characters: a matched
/// run is `color.accent` text on a `color.accent.subtle` chip, the rest
/// plain (design-system §7.5, CHG-039 R-003). `hits` are the ascending
/// character positions [`fuzzy_match`] reported.
fn title_spans(title: &str, hits: &[usize]) -> Vec<TextSpan> {
    let styled = |text: &str, matched: bool| {
        let span = text_span(text);
        if matched {
            span.text_color(rgb(crate::panes::tok_rgb(tok::color::ACCENT_DEFAULT)))
                .background(rgba(crate::panes::tok_rgba(tok::color::ACCENT_SUBTLE, 1.0)))
                .padding(1., 0.)
                .radius(2.)
        } else {
            span
        }
    };
    let mut spans = Vec::new();
    let mut run = String::new();
    let mut matched: Option<bool> = None;
    for (at, character) in title.chars().enumerate() {
        let hit = hits.binary_search(&at).is_ok();
        if matched != Some(hit) && !run.is_empty() {
            spans.push(styled(&run, matched.unwrap_or(false)));
            run.clear();
        }
        matched = Some(hit);
        run.push(character);
    }
    if !run.is_empty() {
        spans.push(styled(&run, matched.unwrap_or(false)));
    }
    spans
}

/// The command palette (design-system §7.5, CHG-039): a zgx `modal`, so the
/// scrim (`color.overlay.scrim`), the focus trap, Escape and the backdrop
/// click come from the engine, while the panel carries this app's glass —
/// blur-lg over `color.bg.surface` at `material.surface.opacity`, the
/// material edge with its inset highlight, exactly one `material.shadow`,
/// padding on the space scale, a 28px field, and rows whose hit is
/// `color.accent.subtle` + `color.accent` and whose hover is `state.hover`.
/// It opens with nothing typed, keeps the best match highlighted, and Enter
/// runs it after the palette has closed.
fn command_palette(
    open: Signal<bool>,
    commands: Rc<Vec<PaletteCommand>>,
    run: Rc<dyn Fn(&str)>,
    reduced: Rc<dyn Fn() -> bool>,
) -> View {
    component(move |cx| {
        let runtime = cx.runtime();
        // CHG-040 (§5): the entrance is a short task-driven fade/slide — the
        // splash's pattern, zgx having no transition API. The engine's modal
        // unmounts the instant `open` flips back (zgx exposes no exit hook),
        // so the disappear stays instant; recorded as a known limitation in
        // CHG-040. Reduced-motion completes the entrance at once.
        let appear = cx.state(0f32);
        let ticket = Rc::new(std::cell::Cell::new(0u32));
        {
            let (open, appear, ticket, reduced) =
                (open.clone(), appear.clone(), ticket.clone(), reduced.clone());
            let tasks = cx.tasks();
            cx.retain(runtime.effect(move || {
                if !open.get() {
                    return;
                }
                let my = ticket.get() + 1;
                ticket.set(my);
                if (reduced)() {
                    appear.set(1.);
                    return;
                }
                appear.set(0.);
                let progress = appear.clone();
                let ticket = ticket.clone();
                tasks.spawn(async move {
                    let start = std::time::Instant::now();
                    let ms = tok::motion::DURATION_BASE_MS as f32;
                    loop {
                        zgx::timer::sleep(Duration::from_millis(16)).await;
                        if ticket.get() != my {
                            return;
                        }
                        let t = (start.elapsed().as_secs_f32() * 1000. / ms).min(1.);
                        progress.set(crate::panes::ease_standard(t));
                        if t >= 1. {
                            break;
                        }
                    }
                });
            }));
        }
        let query = cx.state(String::new());
        let highlight = runtime.signal(0usize);
        let hovered = runtime.signal(NO_ROW);
        let offset = runtime.signal(0_f32);
        // What matches, best first — only while open, so a closed palette
        // rebuilds its list from nothing the next time it opens.
        let matches = {
            let (query, commands, open) = (query.clone(), commands.clone(), open.clone());
            let shown = runtime.signal(Vec::<PaletteCommand>::new());
            let out = shown.clone();
            cx.retain(runtime.effect(move || {
                if !open.get() {
                    return;
                }
                let current = query.get();
                let mut scored: Vec<(i32, PaletteCommand)> = commands
                    .iter()
                    .filter_map(|command| {
                        fuzzy_match(&current, &command.title)
                            .map(|(score, _)| (score, command.clone()))
                    })
                    .collect();
                scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
                out.set(scored.into_iter().map(|(_, command)| command).collect());
            }));
            shown
        };
        // A new query or opening: the best match highlighted, at the top.
        {
            let (matches, highlight, hovered, offset) =
                (matches.clone(), highlight.clone(), hovered.clone(), offset.clone());
            cx.retain(runtime.effect(move || {
                matches.with(|_| ());
                highlight.set(0);
                hovered.set(NO_ROW);
                offset.set(0.);
            }));
        }
        // Opening starts from nothing typed.
        {
            let (open, query) = (open.clone(), query.clone());
            cx.retain(runtime.effect(move || {
                if open.get() {
                    query.set(String::new());
                }
            }));
        }
        let execute = {
            let (matches, open, run) = (matches.clone(), open.clone(), run.clone());
            Rc::new(move |at: usize| {
                let Some(command) = matches.with_untracked(|m| m.get(at).cloned()) else {
                    return;
                };
                open.set(false);
                run(&command.id);
            })
        };
        let visible = PALETTE_ROWS as f32;
        let field = {
            let (matches, highlight, execute, offset) =
                (matches.clone(), highlight.clone(), execute.clone(), offset.clone());
            text_input("命令", query.clone())
                .role(Role::ComboBox)
                .placeholder("输入命令…")
                .id("palette-input")
                .w_full()
                .h(tok::density::CONTROL_HEIGHT as f32)
                .on_event(move |cx| {
                    if cx.phase == EventPhase::Bubble {
                        return;
                    }
                    let InputEvent::KeyDown { key, .. } = &cx.event else {
                        return;
                    };
                    let n = matches.with_untracked(Vec::len);
                    let at = highlight.with_untracked(|h| *h);
                    let next = match key {
                        Key::ArrowDown if n > 0 => (at + 1) % n,
                        Key::ArrowUp if n > 0 => (at + n - 1) % n,
                        Key::PageDown if n > 0 => (at + 8).min(n - 1),
                        Key::PageUp => at.saturating_sub(8),
                        Key::Enter => {
                            execute(at);
                            cx.prevent_default();
                            cx.stop_propagation();
                            return;
                        }
                        _ => return,
                    };
                    highlight.set(next);
                    // Kept in the list's view.
                    let top = next as f32 * PALETTE_ROW;
                    let now = offset.with_untracked(|o| *o);
                    let height = visible * PALETTE_ROW;
                    if top < now {
                        offset.set(top);
                    } else if top + PALETTE_ROW > now + height {
                        offset.set(top + PALETTE_ROW - height);
                    }
                    cx.prevent_default();
                    cx.stop_propagation();
                })
        };
        let row_view = {
            let (matches, highlight, hovered, execute, query) = (
                matches.clone(),
                highlight.clone(),
                hovered.clone(),
                execute.clone(),
                query.clone(),
            );
            move |index: Signal<usize>, _: String, _: &mut Context| {
                let item = {
                    let (matches, index) = (matches.clone(), index.clone());
                    move || matches.with(|m| m.get(index.get()).cloned())
                };
                row()
                    .role(Role::ListBoxOption)
                    .selected_when({
                        let (selected, at) = (highlight.clone(), index.clone());
                        move || selected.get() == at.get()
                    })
                    .h(PALETTE_ROW)
                    .px(tok::space::S5 as f32)
                    .gap(tok::space::S4 as f32)
                    .items_center()
                    .rounded(tok::radius::MD as f32)
                    .reactive_style({
                        let (selected, hover, at) =
                            (highlight.clone(), hovered.clone(), index.clone());
                        move || {
                            let at = at.get();
                            if selected.get() == at {
                                // The hit row (R-003): `color.accent.subtle`.
                                Styles::new().bg(rgba(crate::panes::tok_rgba(
                                    tok::color::ACCENT_SUBTLE,
                                    1.0,
                                )))
                            } else if hover.get() == at {
                                Styles::new()
                                    .bg(rgba(crate::panes::tok_rgb_alpha(tok::state::HOVER)))
                            } else {
                                Styles::new().bg(rgba(0x00000000))
                            }
                        }
                    })
                    .on_event({
                        let (hover, at, execute) =
                            (hovered.clone(), index.clone(), execute.clone());
                        move |cx| {
                            if cx.phase == EventPhase::Capture {
                                return;
                            }
                            match cx.event {
                                InputEvent::PointerDown { .. } => {
                                    cx.prevent_default();
                                    cx.stop_propagation();
                                    execute(at.get());
                                }
                                InputEvent::PointerMove { .. }
                                    if hover.with_untracked(|h| *h) != at.get() =>
                                {
                                    hover.set(at.get());
                                }
                                InputEvent::PointerLeave
                                    if hover.with_untracked(|h| *h) != NO_ROW =>
                                {
                                    hover.set(NO_ROW);
                                }
                                _ => {}
                            }
                        }
                    })
                    .child(
                        rich_text_signal({
                            let (matches, query, index) =
                                (matches.clone(), query.clone(), index.clone());
                            move || {
                                let Some(command) = matches.with(|m| m.get(index.get()).cloned())
                                else {
                                    return Vec::new();
                                };
                                let hits = query
                                    .with(|q| fuzzy_match(q, &command.title).map(|(_, hits)| hits))
                                    .unwrap_or_default();
                                title_spans(&command.title, &hits)
                            }
                        })
                        .grow()
                        .truncate(),
                    )
                    .child(
                        text_signal(move || item().and_then(|c| c.shortcut).unwrap_or_default())
                            .text_color(rgb(crate::panes::tok_rgb(tok::color::FG_FAINT)))
                            .text_size(tok::font::UI_SIZE_SM as f32),
                    )
            }
        };
        let (count, keys, height, empty) =
            (matches.clone(), matches.clone(), matches.clone(), matches.clone());
        let list = virtual_list(
            offset,
            PALETTE_ROW,
            4,
            move || count.with(Vec::len),
            move |i| keys.with(|m| m.get(i).map(|c| c.id.clone()).unwrap_or_default()),
            row_view,
        )
        .role(Role::ListBox)
        .w_full()
        // The global scrollbar spec (§7.5, CHG-040).
        .scrollbar_style(crate::panes::scrollbar_style())
        .reactive_style(move || {
            Styles::new().h((height.with(Vec::len) as f32).min(visible) * PALETTE_ROW)
        });
        let empty_state = switch(
            move || empty.with(Vec::is_empty),
            |none: bool, _cx: &mut Context| {
                if none {
                    text("无匹配命令")
                        .p(tok::space::S4 as f32)
                        .text_color(rgb(crate::panes::tok_rgb(tok::color::FG_MUTED)))
                } else {
                    div()
                }
            },
        );
        modal("命令面板", open.clone())
            .modal_placement(ModalPlacement {
                x: PlacementEdge::Center,
                y: PlacementEdge::Start,
                insets: [80., 16., 16., 16.],
            })
            .w(560.)
            .p(tok::space::S8 as f32)
            .gap(tok::space::S4 as f32)
            .rounded(tok::radius::MD as f32)
            .bg(rgba(crate::panes::tok_rgba(
                tok::color::BG_SURFACE,
                tok::material::SURFACE_OPACITY,
            )))
            .backdrop_blur(tok::material::BLUR_LG_PX as f32)
            .border(1.)
            .border_color(rgba(crate::panes::tok_rgb_alpha(tok::material::EDGE)))
            // One `material.shadow` for the float: `0 24px 70px rgba(0,0,0,.5)`
            // — CSS's blur radius is twice the Gaussian sigma drawn here.
            .shadow(BoxShadow {
                color: Color(0, 0, 0, 128),
                offset: Transform { x: 0., y: 24. },
                blur_radius: 35.,
                spread: 0.,
            })
            // The glass inset highlight along the top edge (design-system §1.11).
            .inset_shadows([BoxShadow {
                color: Color(255, 255, 255, 26),
                offset: Transform { x: 0., y: 1. },
                blur_radius: 0.,
                spread: 0.,
            }])
            .child(field)
            .child(list)
            .child(empty_state)
            // The entrance fade/slide (§5, CHG-040): opacity plus a small
            // drop from above — a compositor-only change, no relayout.
            .reactive_style({
                let appear = appear.clone();
                move || {
                    let p = appear.get().clamp(0., 1.);
                    Styles::new()
                        .opacity(p)
                        .translate(0., -crate::panes::TRANSITION_SLIDE_PANEL_PX * (1. - p))
                }
            })
    })
}

/// Build the zgx theme for `id` from the ridge-ui token mirror (design-system
/// §1), overlayed by a user theme's `colors` when one is given (CHG-038), and
/// make it current. zgx's built-in controls render from these tokens, so the
/// palette, menus and fields follow the same palette as the app's own views.
pub(crate) fn register_ridge_theme(
    themes: &zgx::theme::Themes,
    id: &str,
    entry: Option<&ThemeEntry>,
    font_family: Option<&str>,
) {
    use zgx::theme::{Theme, ThemeKind, tok as t};

    let pick = |name: &str, fallback: &str| -> String {
        entry
            .and_then(|theme| theme.colors.get(name))
            .cloned()
            .unwrap_or_else(|| fallback.to_string())
    };
    let kind = match entry.map(|theme| theme.kind) {
        Some(RidgeThemeKind::Light) => ThemeKind::Light,
        _ => ThemeKind::Dark,
    };
    let mut theme = Theme::new(id, kind);
    let colors = [
        (t::BACKGROUND, pick("color.bg.canvas", tok::color::BG_CANVAS)),
        // The modal scrim behind the command palette (design-system §7.5:
        // `color.overlay.scrim`), rather than zgx's built-in #00000082.
        (t::BACKDROP, pick("color.overlay.scrim", tok::color::OVERLAY_SCRIM)),
        (t::SURFACE_SUNKEN, pick("color.bg.sunken", tok::color::BG_SUNKEN)),
        (t::SURFACE_BASE, pick("color.bg.panel", tok::color::BG_PANEL)),
        (t::SURFACE_RAISED, pick("color.bg.surface", tok::color::BG_SURFACE)),
        (t::SURFACE_OVERLAY, pick("color.bg.surface", tok::color::BG_SURFACE)),
        (t::TEXT_PRIMARY, pick("color.fg.default", tok::color::FG_DEFAULT)),
        (t::TEXT_SECONDARY, pick("color.fg.muted", tok::color::FG_MUTED)),
        (t::TEXT_TERTIARY, pick("color.fg.faint", tok::color::FG_FAINT)),
        (t::TEXT_DISABLED, pick("color.fg.faint", tok::color::FG_FAINT)),
        (t::BORDER, pick("color.border.default", tok::color::BORDER_DEFAULT)),
        (t::BORDER_STRONG, pick("color.border.strong", tok::color::BORDER_STRONG)),
        (t::ACCENT, pick("color.accent.default", tok::color::ACCENT_DEFAULT)),
        (t::ACCENT_HOVER, pick("color.accent.hover", tok::color::ACCENT_HOVER)),
        (t::ACCENT_TEXT, pick("color.fg.on-accent", tok::color::FG_ON_ACCENT)),
        (t::DANGER, pick("color.status.danger.fg", tok::color::STATUS_DANGER_FG)),
        (t::WARNING, pick("color.status.warning.fg", tok::color::STATUS_WARNING_FG)),
        (t::SUCCESS, pick("color.status.success.fg", tok::color::STATUS_SUCCESS_FG)),
        (t::INFO, pick("color.status.info.fg", tok::color::STATUS_INFO_FG)),
        (t::SELECTION, pick("state.selected", tok::state::SELECTED)),
        (t::SELECTION_ITEM, pick("state.selected", tok::state::SELECTED)),
        (t::FOCUS_RING, pick("color.accent.default", tok::color::ACCENT_DEFAULT)),
        (t::HOVER, pick("state.hover", tok::state::HOVER)),
        (t::PRESSED, pick("state.active", tok::state::ACTIVE)),
        // The global scrollbar (§7.5, CHG-040): one app-wide spec, not a
        // per-theme override, so every theme registers the baseline values
        // (a user theme's `colors` may only name §1 tokens).
        (t::SCROLLBAR_THUMB, tok::scrollbar::THUMB.to_string()),
        (t::SCROLLBAR_THUMB_ACTIVE, tok::scrollbar::THUMB_ACTIVE.to_string()),
        (t::SCROLLBAR_TRACK, tok::scrollbar::TRACK.to_string()),
    ];
    for (token, value) in &colors {
        match theme.clone().with_expr(*token, value) {
            Ok(next) => theme = next,
            Err(err) => println!("THEME token {token:?} skipped: {err:?}"),
        }
    }
    let mono =
        font_family.filter(|value| !value.trim().is_empty()).unwrap_or(tok::font::CODE_FAMILY);
    for (token, value) in [(t::FONT_MONO, mono), (t::FONT_SANS, tok::font::UI_FAMILY)] {
        match theme.clone().with_expr(token, value) {
            Ok(next) => theme = next,
            Err(err) => println!("THEME token {token:?} skipped: {err:?}"),
        }
    }
    themes.register(theme);
    if let Err(err) = themes.set(id) {
        println!("THEME {id} failed: {err:?}");
    }
}

/// 组件展厅入口：`--showcase` / `--showcase=avatar-open`（后者初始展开
/// 头像菜单，供截图检查）。不读真实账号、不写文件。
fn showcase_mode() -> Option<bool> {
    std::env::args().skip(1).find_map(|arg| match arg.as_str() {
        "--showcase" => Some(false),
        "--showcase=avatar-open" => Some(true),
        _ => None,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(avatar_open) = showcase_mode() {
        Application::new()
            .window(WindowOptions {
                title: "Ridge Next Showcase".into(),
                width: 1180.,
                height: 860.,
                decorations: cfg!(target_os = "macos"),
                titlebar: Titlebar::Inset,
                caption_height: Some(tok::chrome::HEADER_HEIGHT as f64),
                transparent: true,
                ..Default::default()
            })
            .run(move |cx| {
                let themes = zgx::theme::Themes::of(&cx.ui.runtime);
                register_ridge_theme(&themes, "ridge-dark", None, None);
                let bounds = cx.window_info.bounds.clone();
                cx.render(crate::showcase::showcase_view(bounds, avatar_open));
            })?;
        return Ok(());
    }
    // Windows 10 needs Windows Terminal's ConPTY pair for mouse reporting;
    // dev builds provision it once into the cache and place it beside the
    // binary (CHG-047). Windows 11 and already-provisioned hosts do nothing.
    conpty::ensure_pair_in_dev();
    // No native menu bar (CHG-030 product decision): the header is entirely
    // self-drawn; the palette and the rendered menu component are the only
    // menu surfaces. The capability stays verified in design-system §8.
    Application::new()
        .window(WindowOptions {
            title: "Ridge Next".into(),
            width: 1280.,
            height: 800.,
            // CHG-059 (option A): frameless self-drawn header, with zgx
            // supplying the OS window behaviour — `Titlebar::Inset` gives
            // Windows caption buttons with Snap Layouts / system menu via
            // WM_NCHITTEST, macOS native traffic lights inset over the
            // header, and Linux desktop-ordered window buttons. macOS
            // keeps decorations so AppKit owns its traffic lights (the
            // pattern zgx's own examples use); elsewhere the window is
            // frameless and zgx resizes it from its edges.
            decorations: cfg!(target_os = "macos"),
            titlebar: Titlebar::Inset,
            // Caption buttons span the full header height on Windows.
            caption_height: Some(tok::chrome::HEADER_HEIGHT as f64),
            // Whole-window rounded corners (CHG-049): a transparent window
            // lets the root's rounded canvas shape the four corners;
            // maximized/fullscreen squares it again (R-004, see root).
            transparent: true,
            ..Default::default()
        })
        .run(|cx| {
            build(cx);
        })?;
    Ok(())
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    #[test]
    fn an_empty_query_matches_everything_with_nothing_highlighted() {
        assert_eq!(fuzzy_match("", "新建终端"), Some((0, Vec::new())));
    }

    #[test]
    fn a_query_matches_in_order_and_reports_which_characters_hit() {
        let (score, hits) = fuzzy_match("ca", "Command Palette").expect("both letters are there");
        assert_eq!(hits, vec![0, 4], "the C of Command and the a of Palette");
        assert!(score > 0);
    }

    #[test]
    fn a_word_start_scores_above_the_same_letter_mid_word() {
        let start = fuzzy_match("a", "a list").expect("the letter is there");
        let mid = fuzzy_match("a", "Palette").expect("the letter is there");
        assert!(
            start.0 > mid.0,
            "a word start ({start:?}) should beat the same letter mid-word ({mid:?})"
        );
    }

    #[test]
    fn a_shorter_title_ranks_first_among_equals() {
        let short = fuzzy_match("ab", "ab").expect("both letters are there");
        let long = fuzzy_match("ab", "abxyz").expect("both letters are there");
        assert!(short.0 > long.0, "equal hits ({short:?}, {long:?}) rank by length");
    }

    #[test]
    fn a_query_that_is_not_there_matches_nothing() {
        assert_eq!(fuzzy_match("xyz", "新建终端"), None);
    }

    #[test]
    fn cjk_titles_match_character_by_character() {
        let (score, hits) = fuzzy_match("终端", "新建终端").expect("both characters are there");
        assert_eq!(hits, vec![2, 3]);
        assert!(score > 0, "a matched run scores above a lone match: {score}");
    }

    #[test]
    fn the_highlighted_run_is_exactly_the_characters_the_query_matched() {
        let (_, hits) = fuzzy_match("终端", "新建终端").expect("both characters are there");
        let accent = rgb(crate::panes::tok_rgb(tok::color::ACCENT_DEFAULT));
        let subtle = rgba(crate::panes::tok_rgba(tok::color::ACCENT_SUBTLE, 1.0));
        assert_eq!(
            title_spans("新建终端", &hits),
            vec![
                text_span("新建"),
                text_span("终端").text_color(accent).background(subtle).padding(1., 0.).radius(2.),
            ],
            "R-003: a hit run is color.accent on a color.accent.subtle chip"
        );
    }

    #[test]
    fn a_title_with_no_hits_is_left_plain() {
        assert_eq!(title_spans("新建终端", &[]), vec![text_span("新建终端")]);
    }
}
