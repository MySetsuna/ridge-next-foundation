---
id: L2-SHELL-003
level: L2
title: M01 shell chrome
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - Cargo.lock
  - crates/ridge-ui/src/tokens.rs
  - crates/ridge-core/src/lib.rs
  - crates/ridge-core/src/workspace.rs
  - apps/ridge-desktop/Cargo.toml
  - apps/ridge-desktop/src/main.rs
  - apps/ridge-desktop/src/chrome.rs
  - apps/ridge-desktop/src/panes.rs
  - docs/roadmap/01-product-shell.md
  - docs/design/design-system.md
test_targets:
  - crates/ridge-core/src/workspace.rs
  - apps/ridge-desktop/src/panes.rs
---

# M01 shell chrome

## Goal

Implement the first zgx shell increment against the CHG-019 design authority: the header chrome (window controls, account avatar with its permission menu, workspace tabs with the dropdown management surface, singleton agent pills, status), the pane framework (floating rounded tab strips over real terminal panes with right/down splits), the command palette and key table, and structure persistence through `ridge-core::layout` - all styled from `ridge-ui::tokens`, closing the design-system section 8 capability assumptions with evidence.

## Requirements

- `ridge-ui::tokens` synced to the settled values: radius scale `4/8/12/16` (CHG-019), `chrome.tab.height = 28` and `chrome.pane.header.height = 28` (unified pane header), `chrome.rail.width` removed (rail abolished by IA v3), `material.edge` = `rgba(255,255,255,0.10)`, `material.edge-strong` = `rgba(255,255,255,0.22)`, `material.shadow` = `0 24px 70px rgba(0,0,0,0.5)` per design-system section 1.11; unit tests updated to the new values and scale invariants.
- `ridge-core::workspace` (new module): `WorkspaceBook` - ordered workspace list plus one `LayoutState` per workspace plus the current id - with `create_untitled`, `rename`, `duplicate_current`, `close` (refused on the last workspace; closing the current falls back to a neighbour), `switch`, and layout accessors. `duplicate_current` copies the complete split-tree structure (panes, tab kinds, selection, singleton panel view state) and never any running terminal or task state - guaranteed by `LayoutState` being structure-only; unit tests cover the operations and the structure-only duplicate invariant.
- `ridge-desktop` header (44px, glass via `backdrop_blur` + token colors): window controls at the top-left corner, account avatar (login dot) whose dropdown menu holds remote connect / remote accept / settings / sign-out, workspace tabs with a collapse dropdown (list, inline rename row for a freshly created untitled workspace, new-untitled and duplicate-current actions), `Commune` / `Communion` pills that toggle singleton panel placement (persisted), status text and the palette hint.
- Pane framework: floating rounded tab strips (28px strip, active tab = selected-background pill, closable, drag-reorderable) over leaf content; terminal tabs mount a real zgx `Terminal` session; file/settings tabs render view placeholders; split commands create a right (`vertical: false`) or down (`vertical: true`) divider with persisted ratio; closing a terminal tab drops its session (close = kill for plain shells, product-ux section 3.3).
- Command palette and keys per product-ux section 3.5/4.2: `Ctrl+Shift+P` opens globally, `Ctrl+K` alias, `Ctrl+,` settings view, `Ctrl+\` right split; palette commands include settings, split right, split down, new terminal, new untitled workspace, duplicate current workspace, toggle Commune, toggle Communion.
- Persistence: `LayoutState` loads from the app data directory on start (missing/corrupt/unsupported per product-ux section 3.6 semantics via `ridge-core::layout::load`) and saves on close; switching workspace stores the outgoing structure and restores the incoming one; the layout remains structure-only and the implicit per-workspace concept is never surfaced as user-facing copy.
- Design-system section 8 assumptions closed with evidence: theme/style binding resolves to zgx `Themed<T>` constants (dark baseline, single theme for M01); native application menu has no zgx API yet so the progressive-enhancement path stays deferred with the palette as the real path; backdrop blur is available (`backdrop_blur`, scene-level tests exist); roadmap M01 status records the increment and the verification results.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- Runtime smoke: `ridge-desktop.exe` launches, renders the chrome and exits 0 under `ZGX_SECONDS`.
- `stc verify CHG-021 --run-tests` passes.
