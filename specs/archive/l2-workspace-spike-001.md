---
id: L2-WORKSPACE-SPIKE-001
level: L2
title: M00.3 workspace spike
status: RETIRED
lifecycle: ARCHIVED
parent: L1-PROJECT-001
code_targets:
  - docs/archive/workspace-spike.md
archived_at: 2026-12-24T11:03:12.662Z
archived_by_change: CHG-020
---

# M00.3 workspace spike

## Goal

Prototype the M00.3 workspace shell on the local zgx main integration: a dock sidebar with drag/reorder, editor tabs with close/reorder, split panes with tab groups, a modal dialog, a command palette, focus restoration and versioned layout persistence.

> **Teardown (CHG-020, review D3):** the spike app, its smoke script and the workspace manifests' member entries were removed; the mechanism had already been absorbed into `docs/design/product-ux.md` section 3.7. The evidence document below is the node's only remaining code target (the sources live in git history).

## Requirements

- A Ridge workspace spike app (`apps/ridge-workspace-spike`) uses the same local zgx path dependencies plus `zgx-components` for tabs and the command palette.
- Dock items reorder by drag and drop; tabs reorder within and move between grouped split panes; tabs close on request.
- A modal dialog traps focus and restores it on close (zgx modal portal); a command palette opens with Ctrl+K and runs commands that mutate layout state.
- Layout state (version, dock order/selection/width, tab order/selection per pane, split flag and pane width) is loaded on start and saved on close as versioned JSON.
- A Windows smoke script drives launch, palette open/run, split toggle, dock reorder-by-keyboard is manual; evidence is recorded in `docs/development/workspace-spike.md`.

## Acceptance

- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass.
- `pwsh -File scripts/windows-workspace-spike.ps1` passes and prints captured evidence.
- `stc verify CHG-004 --run-tests` passes.
