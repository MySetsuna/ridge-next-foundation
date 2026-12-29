---
id: L2-SHELL-007
level: L2
title: M01 commune and communion panels
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - Cargo.lock
  - crates/ridge-core/src/layout.rs
  - apps/ridge-desktop/src/main.rs
  - apps/ridge-desktop/src/panes.rs
  - apps/ridge-desktop/src/panels.rs
  - docs/roadmap/01-product-shell.md
  - docs/roadmap/03-communication.md
test_targets:
  - apps/ridge-desktop/src/panels.rs
  - crates/ridge-core/src/layout.rs
---

# M01 commune and communion panels

## Goal

Replace the panel placeholders with the settled panel structures (`product-ux.md` §7.4 / §6, CHG-019) rendered over honest empty states: the Commune panel carries the member/history tabs with the group-cluster skeleton (group-color dot headers, single-row member language, pinned lead + group footer positions reserved for real data) and the three-mode history toggle; the Communion panel carries its two layers (group list, event stream). With no E-series registry yet, every region states its empty truth instead of fabricating agents, groups or events (invariants 3/7). The Communion pill joins the Communion pill semantics - show/hide per workspace, persisted placement - and both visible panels stack in the default left column. The dual-form gains its pane vocabulary: `TabKind::Member` / `TabKind::History` let palette commands open either view as an independent pane.

## Requirements

- `ridge-core::layout`: add `TabKind::Member` and `TabKind::History` (additive, lowercase wire form; existing files keep loading); update the kind roundtrip/coverage tests to six kinds.
- `panels.rs`: `commune_panel_view` (header, member|history segmented tabs, group-cluster skeleton with group-color dot headers and reserved pinned-lead/group-footer slots rendering honest empty notes, ungrouped pseudo-divider, history page with the flat/cwd/agent three-mode toggle and its honest empty state) and `communion_panel_view` (group-list layer with per-group status empty truth + event-stream layer prompting a group selection), all styled with the settled borderless background-layer language (no borders, no accent bars).
- `main.rs`: the Communion pill toggles `communion_panel` visibility/placement (first open = left column, persisted per §3.9/§3.7); the left column stacks visible panels (Commune over Communion via a vertical split) before the editor; palette gains `成员独立 pane` / `历史独立 pane` opening the views as tabs; `panes::leaf_content` renders the new kinds through the same panel view functions (single view source, no copy).
- Roadmap M01 status records the increment; the merge-back sync (closing the independent tab restores the panel tab) is recorded as follow-up.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- Runtime smoke: `ridge-desktop.exe` launches and exits 0 under `ZGX_SECONDS`.
- `stc verify CHG-025 --run-tests` passes.
