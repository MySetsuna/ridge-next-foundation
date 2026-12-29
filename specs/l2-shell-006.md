---
id: L2-SHELL-006
level: L2
title: M01 pane header title
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - apps/ridge-desktop/src/main.rs
  - apps/ridge-desktop/src/panes.rs
  - docs/roadmap/01-product-shell.md
test_targets:
  - apps/ridge-desktop/src/panes.rs
---

# M01 pane header title

## Goal

Give the pane header the settled terminal title row (`design-system.md` section 7 item 2, CHG-019): the active pane shows its title as the OSC title (falling back to the foreground process name) with the collapsed cwd, and at narrow window widths keeps only the OSC title or the cwd - never both - driven live by the zgx `TerminalState` signals that carry `title` (OSC 0/2), `pwd` (OSC 7) and `process`.

## Requirements

- `pane_title_row` in `panes.rs`: a reactive title line bound to the active pane's `TerminalState` - wide window: `title - cwd` with the cwd collapsed to an ellipsized tail; narrow window (<= 1180px): a real OSC title wins, otherwise the process name yields and the cwd stays; an empty state renders nothing (never a fake label). The row sits at the right of the floating tab strip via a new optional `trailing` slot on `tab_strip`.
- The window width comes from the reactive `WindowInfo.bounds` signal, so the narrow rule re-evaluates on resize.
- The agent-running badge is honestly deferred: agent identity comes from the E-series registry, which does not exist yet - no badge is fabricated (state honesty, invariant 7); the roadmap records the deferral.
- Roadmap M01 status records the increment.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- Runtime smoke: `ridge-desktop.exe` launches and exits 0 under `ZGX_SECONDS`.
- `stc verify CHG-024 --run-tests` passes.
