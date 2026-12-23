//! Versioned workspace layout persistence core — **structure only**.
//!
//! Semantics are fixed by `docs/design/product-ux.md` §3.6:
//! - restore rebuilds structure (dock order/selection/visibility/width, split
//!   flag, pane ratio, per-pane view-stack tabs + selection) and never carries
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

/// Current layout format version. Unknown versions fall back per §3.6.
pub const LAYOUT_VERSION: u32 = 1;

/// A persisted workspace layout (structure only).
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
        }
    }
}

/// Load a layout per §3.6. Pure: no I/O, no guessing, no silent migration.
pub fn load(raw: &[u8]) -> LoadOutcome {
    if raw.iter().all(u8::is_ascii_whitespace) {
        return LoadOutcome::Default { reason: LoadFailure::Missing, raw: Vec::new() };
    }
    match serde_json::from_slice::<LayoutState>(raw) {
        Ok(state) if state.version == LAYOUT_VERSION => LoadOutcome::Restored(Box::new(state)),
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
    // Pretty output keeps layout files diff-friendly; serialization of this
    // shape cannot fail (no maps, no custom serializers).
    serde_json::to_vec_pretty(&pinned).expect("layout serialization is infallible")
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn all_four_view_kinds_roundtrip_lowercase() {
        for (kind, wire) in [
            (TabKind::Terminal, "terminal"),
            (TabKind::File, "file"),
            (TabKind::Chat, "chat"),
            (TabKind::Communion, "communion"),
        ] {
            let tab = TabRef { id: "x".into(), kind };
            let json = serde_json::to_string(&tab).unwrap();
            assert!(json.contains(&format!("\"{wire}\"")), "wire form of {kind:?}");
            let back: TabRef = serde_json::from_str(&json).unwrap();
            assert_eq!(back.kind, kind);
        }
    }
}
