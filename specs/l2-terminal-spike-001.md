---
id: L2-TERMINAL-SPIKE-001
level: L2
title: M00.4 terminal spike
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - Cargo.toml
  - Cargo.lock
  - apps/ridge-terminal-spike/Cargo.toml
  - apps/ridge-terminal-spike/src/main.rs
  - scripts/windows-terminal-spike.ps1
  - docs/development/terminal-spike.md
  - docs/terminal/capability-matrix.md
  - docs/roadmap/00-foundation-and-validation.md
  - docs/architecture/terminal-pipeline.md
  - docs/decisions/ADR-0002-terminal-boundary.md
  - docs/roadmap/02-terminal.md
test_targets:
  - apps/ridge-terminal-spike/tests/vt_corpus.rs
  - scripts/windows-terminal-spike.ps1
---

# M00.4 terminal spike

## Goal

Inspect the zgx built-in terminal and connect a real ConPTY session through the public `zgx::terminal` API while keeping PTY/runtime ownership outside the widget, then exercise resize, sustained output, CJK and the clipboard byte path on Windows.

## Requirements

- A Ridge terminal spike app (`apps/ridge-terminal-spike`) enables `zgx-desktop`'s `terminal` feature, creates a `zgx::terminal::Terminal` controller with `TerminalOptions`, renders it with `zgx::terminal::terminal(&term)` and reports state/events as machine-readable lines. The PTY/session stays owned by the zgx terminal backend, not the view.
- A Windows smoke script launches the spike with a command that emits an OSC 52 clipboard payload (ASCII + CJK), a sustained20k-line flood and then exits0; it asserts the clipboard payload arrives intact, the window stays responsive during the flood, a resize changes the grid, and the session exits 0.
- Findings and remaining capability-matrix rows are recorded in `docs/development/terminal-spike.md`; `docs/terminal/capability-matrix.md` rows updated with observed evidence.

## Acceptance

- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass.
- `pwsh -File scripts/windows-terminal-spike.ps1` passes and prints captured evidence.
- `stc verify CHG-005 --run-tests` passes.
