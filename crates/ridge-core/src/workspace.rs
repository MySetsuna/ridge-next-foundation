//! Workspace list and per-workspace structure book (`product-ux.md` §2.2,
//! settled in CHG-019).
//!
//! The header tab strip + dropdown is the single management surface: create an
//! untitled workspace, rename it in place later, duplicate the current one,
//! close. The per-workspace *layout* is an implicit structure-only property —
//! it is never surfaced as a user-facing concept (no save/open commands).
//!
//! Duplicating copies the complete split-tree structure (panes, tab kinds,
//! selection, singleton-panel view state) and **never** any running terminal or
//! task: [`LayoutState`] cannot carry process state by construction, so the
//! copy is a plain deep clone that starts fresh shells.

use std::collections::HashMap;

use crate::layout::LayoutState;

/// One row of the header workspace tab strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceEntry {
    pub id: String,
    pub name: String,
}

/// Ordered workspaces + one [`LayoutState`] each + the current id.
///
/// Structure storage is explicit here (not inside [`LayoutState`]): switching
/// workspaces stores the outgoing structure and hands back the incoming one.
#[derive(Debug, Clone)]
pub struct WorkspaceBook {
    entries: Vec<WorkspaceEntry>,
    current: String,
    layouts: HashMap<String, LayoutState>,
    next_id: u64,
}

impl WorkspaceBook {
    /// First run: a single workspace with a fresh structure.
    pub fn new(default_name: impl Into<String>) -> Self {
        let id = "ws-1".to_string();
        let mut layouts = HashMap::new();
        layouts.insert(id.clone(), LayoutState::fresh());
        Self {
            entries: vec![WorkspaceEntry { id: id.clone(), name: default_name.into() }],
            current: id,
            layouts,
            next_id: 2,
        }
    }

    pub fn entries(&self) -> &[WorkspaceEntry] {
        &self.entries
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    fn fresh_id(&mut self) -> String {
        let id = format!("ws-{}", self.next_id);
        self.next_id += 1;
        id
    }

    /// 新建未命名工作区：appends with the caller's (localized) name, starts
    /// from a fresh structure and becomes current — the dropdown shows its row
    /// in the inline rename state.
    pub fn create_untitled(&mut self, name: impl Into<String>) -> String {
        let id = self.fresh_id();
        self.entries.push(WorkspaceEntry { id: id.clone(), name: name.into() });
        self.layouts.insert(id.clone(), LayoutState::fresh());
        self.current = id.clone();
        id
    }

    /// In-place rename from the dropdown (never a dialog).
    pub fn rename(&mut self, id: &str, name: impl Into<String>) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        entry.name = name.into();
        true
    }

    /// 复制当前为新工作区：deep-copies the current structure (split tree, tab
    /// kinds, selection, singleton panel view state) into a new workspace that
    /// becomes current. Running terminals and tasks are never copied — the
    /// structure type carries none, so the copy starts fresh shells.
    pub fn duplicate_current(&mut self, name: impl Into<String>) -> String {
        let source = self.current.clone();
        let structure = self.layouts.get(&source).cloned().unwrap_or_else(LayoutState::fresh);
        let id = self.fresh_id();
        self.entries.push(WorkspaceEntry { id: id.clone(), name: name.into() });
        self.layouts.insert(id.clone(), structure);
        self.current = id.clone();
        id
    }

    /// Closes a workspace. Refused for the last one (a workspace always
    /// exists); closing the current falls back to a neighbour.
    pub fn close(&mut self, id: &str) -> bool {
        let Some(index) = self.entries.iter().position(|entry| entry.id == id) else {
            return false;
        };
        if self.entries.len() == 1 {
            return false;
        }
        self.entries.remove(index);
        self.layouts.remove(id);
        if self.current == id {
            let fallback = self.entries[index.min(self.entries.len() - 1)].id.clone();
            self.current = fallback;
        }
        true
    }

    /// Switches to `id`, storing `outgoing` under the previous current and
    /// returning the target's structure. `None` = unknown id (nothing stored).
    pub fn activate(&mut self, id: &str, outgoing: LayoutState) -> Option<LayoutState> {
        if !self.entries.iter().any(|entry| entry.id == id) {
            return None;
        }
        self.layouts.insert(self.current.clone(), outgoing);
        self.current = id.to_string();
        self.layouts.get(id).cloned()
    }

    pub fn layout(&self, id: &str) -> Option<&LayoutState> {
        self.layouts.get(id)
    }

    pub fn set_layout(&mut self, id: &str, state: LayoutState) {
        self.layouts.insert(id.to_string(), state);
    }

    pub fn current_layout(&self) -> &LayoutState {
        self.layouts.get(&self.current).expect("current workspace always has a structure")
    }

    pub fn current_layout_mut(&mut self) -> &mut LayoutState {
        self.layouts.get_mut(&self.current).expect("current workspace always has a structure")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{AgentPanelState, PanelPlacement, TabKind, TabRef};

    fn seeded() -> WorkspaceBook {
        let mut book = WorkspaceBook::new("ridge-next-foundation");
        // A non-trivial structure so duplication is observable.
        let structure = {
            let mut state = LayoutState::fresh();
            state.split = true;
            state.pane_ratio = 0.4;
            state.panes = vec![
                crate::layout::PaneLayout {
                    tabs: vec![
                        TabRef { id: "t1".into(), kind: TabKind::Terminal },
                        TabRef { id: "t2".into(), kind: TabKind::File },
                    ],
                    selected: Some("t2".into()),
                },
                crate::layout::PaneLayout {
                    tabs: vec![TabRef { id: "t3".into(), kind: TabKind::Terminal }],
                    selected: Some("t3".into()),
                },
            ];
            state.commune_panel =
                AgentPanelState { placement: Some(PanelPlacement::LeftColumn), visible: true };
            state
        };
        let current = book.current().to_string();
        book.set_layout(&current, structure);
        book
    }

    #[test]
    fn first_run_has_one_workspace_with_fresh_structure() {
        let book = WorkspaceBook::new("ridge-next-foundation");
        assert_eq!(book.entries().len(), 1);
        assert_eq!(book.current(), "ws-1");
        assert_eq!(book.current_layout(), &LayoutState::fresh());
    }

    #[test]
    fn create_untitled_appends_renames_later_and_becomes_current() {
        let mut book = WorkspaceBook::new("ridge-next-foundation");
        let id = book.create_untitled("未命名工作区");
        assert_eq!(book.entries().len(), 2);
        assert_eq!(book.current(), id);
        assert_eq!(book.entries()[1].name, "未命名工作区");
        assert!(book.rename(&id, "新名字"));
        assert_eq!(book.entries()[1].name, "新名字");
        assert!(!book.rename("missing", "x"));
    }

    #[test]
    fn duplicate_copies_complete_structure_and_stays_independent() {
        let mut book = seeded();
        let original = book.current_layout().clone();
        let copy_id = book.duplicate_current("ridge-next-foundation 副本");
        // Same structure: split tree, tab kinds, selection, panel view state.
        assert_eq!(book.layout(&copy_id), Some(&original));
        assert_eq!(book.current(), copy_id);
        assert_ne!(copy_id, "ws-1");
        // Independent instance: mutating the copy never touches the original.
        book.current_layout_mut().split = false;
        assert!(book.layout("ws-1").expect("original kept").split);
        // And the copy carries structure only — nothing runtime exists to copy.
        let json = serde_json::to_string(book.layout(&copy_id).unwrap()).unwrap();
        assert!(!json.contains("pid") && !json.contains("process") && !json.contains("session_id"));
    }

    #[test]
    fn close_refuses_the_last_and_falls_back_when_closing_current() {
        let mut book = WorkspaceBook::new("only");
        assert!(!book.close("ws-1"), "a workspace always exists");
        let a = book.create_untitled("A");
        let b = book.create_untitled("B");
        assert_eq!(book.current(), b);
        assert!(book.close(&b), "closing current falls back");
        assert_eq!(book.current(), a);
        assert_eq!(book.entries().len(), 2);
        assert!(book.close("ws-1"));
        assert_eq!(book.entries().len(), 1);
        assert!(!book.close(&a), "still one workspace left");
        assert!(!book.close("missing"));
    }

    #[test]
    fn activate_stores_outgoing_and_returns_incoming() {
        let mut book = seeded();
        let first = book.current_layout().clone();
        let b = book.create_untitled("B");
        // current is now B with a fresh structure; switch back to ws-1.
        let incoming = book.activate("ws-1", LayoutState::fresh()).expect("known id");
        assert_eq!(incoming, first, "ws-1 structure restored");
        assert_eq!(book.current(), "ws-1");
        // The B structure stored by activate is the outgoing fresh one.
        assert_eq!(book.layout(&b), Some(&LayoutState::fresh()));
        assert!(book.activate("missing", LayoutState::fresh()).is_none());
    }
}
