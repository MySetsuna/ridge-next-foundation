//! Versioned workspace layout persistence core — **structure only**.
//!
//! Semantics are fixed by `docs/design/product-ux.md` §3.6:
//! - restore rebuilds structure (dock order/selection/visibility/width, split
//!   flag, pane ratio, per-pane view-stack tabs + selection, singleton agent
//!   panel placement/visibility, Communion selected group, history display
//!   mode, roster sort/pin prefs — the §3.7 落盘 set) and never carries
//!   process state — process truth comes from the kernel at runtime;
//! - a missing file is a fresh start (default layout, no user-visible report);
//! - corrupt JSON falls back to the default layout while surfacing the raw
//!   bytes so the caller can keep the original and show the required report;
//! - an unsupported version falls back to the default layout while surfacing
//!   the raw bytes so the caller can back the file up (no guessing migrations);
//! - `save` writes pretty JSON carrying the current version.
//!
//! File I/O (debounce, atomic writes, backups) belongs to the future adapter;
//! this module stays pure so the presentation layer can iterate independently.

use serde::{Deserialize, Serialize};

/// Smallest share either split pane may take when a layout is restored
/// or saved. A divider dragged to the pixel minimum on a narrow window
/// used to persist as e.g. 0.1875 and then restore as a cramped 18%
/// terminal on every later start; below this share the pane is not a
/// usable terminal, so restore/save pull it back to the floor. The live
/// drag itself still follows the pixel limits in the desktop adapter.
pub const PANE_RATIO_MIN: f64 = 0.25;
/// Mirror of [`PANE_RATIO_MIN`] for the second pane.
pub const PANE_RATIO_MAX: f64 = 1.0 - PANE_RATIO_MIN;

/// Bring a persisted pane ratio into the usable range. Non-finite
/// values (hand-edited files) fall back to an even split.
pub fn sanitize_pane_ratio(ratio: f64) -> f64 {
    if ratio.is_finite() { ratio.clamp(PANE_RATIO_MIN, PANE_RATIO_MAX) } else { 0.5 }
}

/// Current layout format version. Unknown versions fall back per §3.6.
pub const LAYOUT_VERSION: u32 = 1;

/// A persisted workspace layout (structure only).
///
/// The view-state fields added in CHG-018 (singleton panel placement,
/// Communion selected group, history mode, roster prefs) are structure too
/// per §3.6/§3.7: they reference pane positions and structural ids only —
/// never processes, sessions or other runtime state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutState {
    pub version: u32,
    pub dock: DockLayout,
    /// Whether the editor split is active.
    pub split: bool,
    /// Divider ratio between the two panes when `split` is active (0..=1).
    pub pane_ratio: f64,
    /// Leaves of the split tree, in visual order.
    pub panes: Vec<PaneLayout>,
    /// Singleton panel Commune: placement + visibility (§3.7/§3.9).
    #[serde(default)]
    pub commune_panel: AgentPanelState,
    /// Singleton panel Communion: placement + visibility (§3.7/§3.9).
    #[serde(default)]
    pub communion_panel: AgentPanelState,
    /// Currently selected Communion group id (§3.6 选中组); structural id,
    /// `None` = no selection. Default `None`.
    #[serde(default)]
    pub communion_selected_group: Option<String>,
    /// History display three-state persisted with the layout (§3.7 落盘).
    /// Default [`HistoryMode::GroupedByCwd`] (prototype behavior).
    #[serde(default)]
    pub history_mode: HistoryMode,
    /// Roster sort/pin preferences (§3.7 落盘).
    #[serde(default)]
    pub roster_prefs: RosterPrefs,
}

/// Dock (icon rail + sidebar) structure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockLayout {
    /// Item order = display order (drag-reorder persists here).
    pub items: Vec<DockItem>,
    pub selected: Option<String>,
    pub width: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockItem {
    pub id: String,
    pub visible: bool,
}

/// One split-tree leaf: a unified view stack of tabs (D2-3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaneLayout {
    pub tabs: Vec<TabRef>,
    pub selected: Option<String>,
}

/// A view-stack entry. `id` is a structural reference; restoring it never
/// re-creates processes or sessions (kernel reports the real state, §3.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabRef {
    pub id: String,
    pub kind: TabKind,
}

/// The four view-stack content types approved in D2-3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabKind {
    Terminal,
    File,
    Chat,
    Communion,
    /// The Commune roster view opened as its own pane (dual-form, §7.4).
    Member,
    /// The Commune history view opened as its own pane (dual-form, §7.4).
    History,
}

/// Where a singleton agent panel docks in the split tree (§3.7).
///
/// Chosen representation: a small enum instead of a direct index into
/// [`LayoutState::panes`] because the §3.7 default target — the leftmost
/// *sidebar-width* leaf shared with the Files sidebar — is a logical column,
/// not a stable leaf index (drag-dock reorders/splits leaves). Wire form is
/// snake_case: `"left_column"`, `{"leaf": 2}`, `"right_column"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelPlacement {
    /// The leftmost sidebar-width column — §3.7 default dock target.
    LeftColumn,
    /// A specific leaf, indexing [`LayoutState::panes`] in visual order.
    Leaf(usize),
    /// The rightmost column (mirror of [`PanelPlacement::LeftColumn`]).
    RightColumn,
}

/// Placement + visibility of one singleton agent panel (Commune / Communion).
///
/// Default = not placed and hidden (fresh start, §3.9). Hiding the panel
/// keeps `placement` — "数据不灭": the remembered position survives toggles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentPanelState {
    /// Where the panel docks when shown; `None` = never placed. A visible
    /// panel without a placement renders at the §3.7 default (left column)
    /// and persists the resolved placement.
    #[serde(default)]
    pub placement: Option<PanelPlacement>,
    /// Whether the panel is currently shown in this workspace (§3.9 pill
    /// toggle).
    #[serde(default)]
    pub visible: bool,
}

/// History display three-state persisted with the layout (§3.7 落盘).
///
/// Wire values are lowercase strings: `"flat"`, `"cwd"`, `"agent"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistoryMode {
    /// One flat, ungrouped list.
    #[serde(rename = "flat")]
    Flat,
    /// Grouped by working directory — prototype default (§3.7).
    #[serde(rename = "cwd")]
    GroupedByCwd,
    /// Grouped by agent.
    #[serde(rename = "agent")]
    GroupedByAgent,
}

impl Default for HistoryMode {
    /// Matches the prototype: history defaults to grouped-by-cwd.
    fn default() -> Self {
        HistoryMode::GroupedByCwd
    }
}

/// Roster group ordering preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroupSort {
    /// Pinned groups first, then the active order (default).
    #[default]
    PinnedFirst,
    /// Most recently active first.
    RecentActive,
    /// Alphabetical by name.
    Name,
}

/// Roster member ordering preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemberSort {
    /// Most recently active first (default).
    #[default]
    RecentActive,
    /// Alphabetical by name.
    Name,
}

/// Roster sort/pin preferences persisted with the layout (§3.7 落盘).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RosterPrefs {
    /// How groups are ordered.
    pub group_sort: GroupSort,
    /// How members inside a group are ordered.
    pub member_sort: MemberSort,
    /// Pinned group ids, in pin order (structural ids, §3.6).
    pub pinned_groups: Vec<String>,
}

/// Why a load fell back to the default layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadFailure {
    /// No file / empty file: a fresh start, not an error (no visible report).
    Missing,
    /// Unparseable JSON: keep the original file, show the required report.
    Corrupt,
    /// Version outside this build's knowledge: back up the original file.
    UnsupportedVersion { found: u32 },
}

/// Result of loading a layout file.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadOutcome {
    /// A structurally valid layout at the current version.
    Restored(Box<LayoutState>),
    /// Fall back to [`LayoutState::fresh`]. `raw` holds the original bytes so
    /// the caller can preserve/backup them before the next save overwrites the
    /// file (empty for [`LoadFailure::Missing`]).
    Default { reason: LoadFailure, raw: Vec<u8> },
}

impl LoadOutcome {
    /// The user-visible report §3.6 requires: `Some` for corrupt/unsupported,
    /// `None` for a fresh start.
    pub fn report(&self) -> Option<&LoadFailure> {
        match self {
            LoadOutcome::Restored(_) => None,
            LoadOutcome::Default { reason: LoadFailure::Missing, .. } => None,
            LoadOutcome::Default { reason, .. } => Some(reason),
        }
    }

    /// The layout to use (restored or fresh default).
    pub fn state(&self) -> LayoutState {
        match self {
            LoadOutcome::Restored(state) => (**state).clone(),
            LoadOutcome::Default { .. } => LayoutState::fresh(),
        }
    }
}

impl LayoutState {
    /// Cross-pane tab dock (CHG-045 R-001): move — never copy — `tab_id`
    /// from pane `from` into pane `to`, inserted before `before` when that
    /// tab lives in the target, appended otherwise. The target selects the
    /// docked tab; the source falls back to its first remaining tab (or no
    /// selection) when the docked tab was selected there. Returns `false`
    /// without touching anything for a same-pane move (strip reorder owns
    /// that), an unknown tab, or an out-of-range pane. Structure only: the
    /// result persists through [`save`]/[`load`] unchanged (R-003).
    pub fn dock_tab(&mut self, tab_id: &str, from: usize, to: usize, before: Option<&str>) -> bool {
        if from == to || from >= self.panes.len() || to >= self.panes.len() {
            return false;
        }
        let Some(position) = self.panes[from].tabs.iter().position(|tab| tab.id == tab_id) else {
            return false;
        };
        let moved = self.panes[from].tabs.remove(position);
        if self.panes[from].selected.as_deref() == Some(tab_id) {
            self.panes[from].selected = self.panes[from].tabs.first().map(|tab| tab.id.clone());
        }
        let insert_at = before
            .and_then(|id| self.panes[to].tabs.iter().position(|tab| tab.id == id))
            .unwrap_or(self.panes[to].tabs.len());
        self.panes[to].tabs.insert(insert_at, moved);
        self.panes[to].selected = Some(tab_id.to_string());
        true
    }

    /// Fresh start: terminal-first single pane, minimal Dock set (Files/Search/
    /// Settings per D2-2), no split.
    pub fn fresh() -> Self {
        Self {
            version: LAYOUT_VERSION,
            dock: DockLayout {
                items: ["files", "search", "settings"]
                    .into_iter()
                    .map(|id| DockItem { id: id.to_string(), visible: true })
                    .collect(),
                selected: Some("files".to_string()),
                width: 260,
            },
            split: false,
            pane_ratio: 0.5,
            panes: vec![PaneLayout {
                tabs: vec![TabRef { id: "terminal-1".to_string(), kind: TabKind::Terminal }],
                selected: Some("terminal-1".to_string()),
            }],
            // CHG-018 view-state defaults: panels not placed/hidden, no
            // selected group, grouped-by-cwd history, unpinned roster.
            commune_panel: AgentPanelState::default(),
            communion_panel: AgentPanelState::default(),
            communion_selected_group: None,
            history_mode: HistoryMode::GroupedByCwd,
            roster_prefs: RosterPrefs::default(),
        }
    }
}

/// Load a layout per §3.6. Pure: no I/O, no guessing, no silent migration.
pub fn load(raw: &[u8]) -> LoadOutcome {
    if raw.iter().all(u8::is_ascii_whitespace) {
        return LoadOutcome::Default { reason: LoadFailure::Missing, raw: Vec::new() };
    }
    match serde_json::from_slice::<LayoutState>(raw) {
        Ok(mut state) if state.version == LAYOUT_VERSION => {
            state.pane_ratio = sanitize_pane_ratio(state.pane_ratio);
            LoadOutcome::Restored(Box::new(state))
        }
        Ok(state) => LoadOutcome::Default {
            reason: LoadFailure::UnsupportedVersion { found: state.version },
            raw: raw.to_vec(),
        },
        Err(_) => LoadOutcome::Default { reason: LoadFailure::Corrupt, raw: raw.to_vec() },
    }
}

/// Serialize a layout as pretty JSON pinned to [`LAYOUT_VERSION`].
pub fn save(state: &LayoutState) -> Vec<u8> {
    let mut pinned = state.clone();
    pinned.version = LAYOUT_VERSION;
    pinned.pane_ratio = sanitize_pane_ratio(pinned.pane_ratio);
    // Pretty output keeps layout files diff-friendly; serialization of this
    // shape cannot fail (no maps, no custom serializers).
    serde_json::to_vec_pretty(&pinned).expect("layout serialization is infallible")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_ratio_floor_keeps_both_panes_usable() {
        // The real cramped restore: 240px on a 1280 window persisted as
        // 0.1875 and came back as an 18% terminal.
        assert_eq!(sanitize_pane_ratio(0.1875), PANE_RATIO_MIN);
        assert_eq!(sanitize_pane_ratio(0.9), PANE_RATIO_MAX);
        assert_eq!(sanitize_pane_ratio(0.375), 0.375);
        assert_eq!(sanitize_pane_ratio(f64::NAN), 0.5);
        assert_eq!(sanitize_pane_ratio(f64::INFINITY), 0.5);
    }

    #[test]
    fn load_and_save_pull_cramped_ratio_back_to_floor() {
        let mut state = LayoutState::fresh();
        state.split = true;
        state.pane_ratio = 0.1875;
        // Save never writes the cramped ratio back out.
        let restored = load(&save(&state)).state();
        assert_eq!(restored.pane_ratio, PANE_RATIO_MIN);
        // A hand-edited / older file with the cramped ratio restores
        // at the floor instead of the cramped share.
        let raw = br#"{"version":1,"dock":{"items":[],"selected":null,"width":260},"split":true,"pane_ratio":0.1875,"panes":[]}"#;
        assert_eq!(load(raw).state().pane_ratio, PANE_RATIO_MIN);
    }

    fn sample_state() -> LayoutState {
        LayoutState {
            version: LAYOUT_VERSION,
            dock: DockLayout {
                items: vec![
                    DockItem { id: "search".into(), visible: true },
                    DockItem { id: "files".into(), visible: false },
                ],
                selected: Some("search".into()),
                width: 300,
            },
            split: true,
            pane_ratio: 0.375,
            panes: vec![
                PaneLayout {
                    tabs: vec![
                        TabRef { id: "t-a".into(), kind: TabKind::Terminal },
                        TabRef { id: "f-b".into(), kind: TabKind::File },
                    ],
                    selected: Some("f-b".into()),
                },
                PaneLayout {
                    tabs: vec![TabRef { id: "c-c".into(), kind: TabKind::Chat }],
                    selected: Some("c-c".into()),
                },
            ],
            // New view-state fields start at their fresh() defaults; the
            // dedicated view-state roundtrip test covers non-default values.
            ..LayoutState::fresh()
        }
    }

    #[test]
    fn missing_file_is_fresh_start_without_report() {
        let outcome = load(b"");
        assert_eq!(outcome, LoadOutcome::Default { reason: LoadFailure::Missing, raw: Vec::new() });
        assert!(outcome.report().is_none(), "fresh start must not report");
        let ws = outcome.state();
        assert_eq!(ws.version, LAYOUT_VERSION);
        assert!(!ws.split);
        assert_eq!(ws.panes.len(), 1);
    }

    #[test]
    fn fresh_dock_is_the_minimal_set() {
        let dock = &LayoutState::fresh().dock;
        let ids: Vec<&str> = dock.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["files", "search", "settings"], "D2-2 minimal Dock set");
        assert!(dock.items.iter().all(|i| i.visible));
        assert_eq!(dock.selected.as_deref(), Some("files"));
    }

    #[test]
    fn corrupt_json_falls_back_and_surfaces_raw_bytes() {
        let raw = b"{ not json";
        let outcome = load(raw);
        assert_eq!(outcome.report(), Some(&LoadFailure::Corrupt));
        match &outcome {
            LoadOutcome::Default { raw: kept, .. } => assert_eq!(kept, raw),
            other => panic!("expected fallback, got {other:?}"),
        }
    }

    #[test]
    fn unsupported_version_falls_back_and_surfaces_raw_bytes() {
        let raw = br#"{"version":99,"dock":{"items":[],"selected":null,"width":260},"split":false,"pane_ratio":0.5,"panes":[]}"#;
        let outcome = load(raw);
        assert_eq!(outcome.report(), Some(&LoadFailure::UnsupportedVersion { found: 99 }));
        match &outcome {
            LoadOutcome::Default { raw: kept, .. } => assert_eq!(kept, raw),
            other => panic!("expected fallback, got {other:?}"),
        }
    }

    #[test]
    fn dock_tab_moves_between_panes_and_roundtrips() {
        // CHG-045 R-001/R-003: dock is a move (source removes, target
        // selects), and the docked structure survives save/load identical.
        let mut state = sample_state();
        assert!(state.dock_tab("f-b", 0, 1, Some("c-c")));
        let source: Vec<&str> = state.panes[0].tabs.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(source, ["t-a"], "source pane removes the docked tab");
        assert_eq!(state.panes[0].selected.as_deref(), Some("t-a"), "source falls back");
        let target: Vec<&str> = state.panes[1].tabs.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(target, ["f-b", "c-c"], "inserted before the drop target, not copied");
        assert_eq!(state.panes[1].selected.as_deref(), Some("f-b"), "target selects it");
        let bytes = save(&state);
        match load(&bytes) {
            LoadOutcome::Restored(restored) => assert_eq!(*restored, state),
            other => panic!("expected restore, got {other:?}"),
        }
        // Append form, emptying the source selection honestly.
        assert!(state.dock_tab("t-a", 0, 1, None));
        assert!(state.panes[0].tabs.is_empty());
        assert_eq!(state.panes[0].selected, None);
        assert_eq!(state.panes[1].selected.as_deref(), Some("t-a"));
        // No-ops: same pane (strip reorder owns it), unknown tab, bad pane.
        let before = state.clone();
        assert!(!state.dock_tab("t-a", 1, 1, None));
        assert!(!state.dock_tab("nope", 1, 0, None));
        assert!(!state.dock_tab("t-a", 1, 9, None));
        assert_eq!(state, before, "refused docks touch nothing");
    }

    #[test]
    fn roundtrip_restores_structure_identically() {
        let original = sample_state();
        let bytes = save(&original);
        match load(&bytes) {
            LoadOutcome::Restored(restored) => assert_eq!(*restored, original),
            other => panic!("expected restore, got {other:?}"),
        }
    }

    #[test]
    fn save_is_pretty_and_pins_current_version() {
        let mut stale = sample_state();
        stale.version = 0;
        let text = String::from_utf8(save(&stale)).unwrap();
        assert!(text.contains('\n'), "layout files must be pretty JSON");
        assert!(text.contains("\"version\": 1"), "save pins the current version");
    }

    #[test]
    fn restore_carries_structure_only() {
        let text = String::from_utf8(save(&sample_state())).unwrap();
        let keys: Vec<&str> = text
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix('"'))
            .filter_map(|l| l.split('"').next())
            .collect();
        let expected = [
            "version",
            "dock",
            "split",
            "pane_ratio",
            "panes",
            "items",
            "id",
            "visible",
            "selected",
            "width",
            "tabs",
            "kind",
            // CHG-018 view-state fields — still structure-only (§3.6/§3.7).
            "commune_panel",
            "communion_panel",
            "placement",
            "communion_selected_group",
            "history_mode",
            "roster_prefs",
            "group_sort",
            "member_sort",
            "pinned_groups",
        ];
        for key in keys {
            assert!(
                expected.contains(&key),
                "unexpected structural key `{key}` — layout must stay structure-only (§3.6)"
            );
        }
        for forbidden in ["pid", "process", "session", "epoch", "seq"] {
            assert!(!text.to_lowercase().contains(forbidden), "no runtime state");
        }
    }

    #[test]
    fn all_six_view_kinds_roundtrip_lowercase() {
        for (kind, wire) in [
            (TabKind::Terminal, "terminal"),
            (TabKind::File, "file"),
            (TabKind::Chat, "chat"),
            (TabKind::Communion, "communion"),
            (TabKind::Member, "member"),
            (TabKind::History, "history"),
        ] {
            let tab = TabRef { id: "x".into(), kind };
            let json = serde_json::to_string(&tab).unwrap();
            assert!(json.contains(&format!("\"{wire}\"")), "wire form of {kind:?}");
            let back: TabRef = serde_json::from_str(&json).unwrap();
            assert_eq!(back.kind, kind);
        }
        // Old files with the original four kinds keep loading untouched.
        let legacy = r#"{"id":"t","kind":"terminal"}"#;
        let back: TabRef = serde_json::from_str(legacy).unwrap();
        assert_eq!(back.kind, TabKind::Terminal);
    }

    #[test]
    fn view_state_roundtrips_identically() {
        let mut state = sample_state();
        state.commune_panel =
            AgentPanelState { placement: Some(PanelPlacement::LeftColumn), visible: true };
        state.communion_panel =
            AgentPanelState { placement: Some(PanelPlacement::Leaf(1)), visible: false };
        state.communion_selected_group = Some("g-7".into());
        state.history_mode = HistoryMode::Flat;
        state.roster_prefs = RosterPrefs {
            group_sort: GroupSort::RecentActive,
            member_sort: MemberSort::Name,
            pinned_groups: vec!["g-1".into(), "g-2".into()],
        };
        match load(&save(&state)) {
            LoadOutcome::Restored(restored) => assert_eq!(*restored, state),
            other => panic!("expected restore, got {other:?}"),
        }
    }

    #[test]
    fn legacy_layout_without_view_state_loads_defaults() {
        // A pre-CHG-018 saved layout carries only the original five keys;
        // the view-state fields must deserialize to their defaults (§3.6).
        let raw = br#"{"version":1,"dock":{"items":[],"selected":null,"width":260},"split":false,"pane_ratio":0.5,"panes":[]}"#;
        let state = match load(raw) {
            LoadOutcome::Restored(state) => *state,
            other => panic!("expected restore, got {other:?}"),
        };
        assert_eq!(state.commune_panel, AgentPanelState::default());
        assert_eq!(state.communion_panel, AgentPanelState::default());
        assert_eq!(state.communion_selected_group, None);
        assert_eq!(state.history_mode, HistoryMode::GroupedByCwd);
        assert_eq!(state.roster_prefs, RosterPrefs::default());
    }

    #[test]
    fn history_mode_wire_values_are_lowercase() {
        for (mode, wire) in [
            (HistoryMode::Flat, "flat"),
            (HistoryMode::GroupedByCwd, "cwd"),
            (HistoryMode::GroupedByAgent, "agent"),
        ] {
            let json = serde_json::to_string(&mode).unwrap();
            assert_eq!(json, format!("\"{wire}\""), "wire form of {mode:?}");
            let back: HistoryMode = serde_json::from_str(&json).unwrap();
            assert_eq!(back, mode);
        }
    }

    #[test]
    fn fresh_defaults_for_view_state() {
        let ws = LayoutState::fresh();
        // Panels: not placed and hidden (§3.9 fresh start).
        assert_eq!(ws.commune_panel.placement, None);
        assert!(!ws.commune_panel.visible);
        assert_eq!(ws.communion_panel.placement, None);
        assert!(!ws.communion_panel.visible);
        // No Communion selection yet.
        assert_eq!(ws.communion_selected_group, None);
        // History defaults to grouped-by-cwd (prototype behavior).
        assert_eq!(ws.history_mode, HistoryMode::GroupedByCwd);
        // Roster: pinned-first groups, recent-active members, no pins.
        assert_eq!(ws.roster_prefs.group_sort, GroupSort::PinnedFirst);
        assert_eq!(ws.roster_prefs.member_sort, MemberSort::RecentActive);
        assert!(ws.roster_prefs.pinned_groups.is_empty());
    }
}
