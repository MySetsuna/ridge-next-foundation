---
id: L2-PTY-MATRIX-001
level: L2
title: M00 PTY minimum matrix
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - Cargo.toml
  - Cargo.lock
  - apps/ridge-terminal-spike/Cargo.toml
  - apps/ridge-terminal-spike/src/main.rs
  - apps/ridge-terminal-spike/tests/vt_corpus.rs
  - scripts/windows-terminal-matrix.ps1
  - docs/terminal/capability-matrix.md
  - docs/development/terminal-spike.md
  - docs/roadmap/00-foundation-and-validation.md
test_targets:
  - apps/ridge-terminal-spike/tests/vt_corpus.rs
  - scripts/windows-terminal-matrix.ps1
---

# M00 PTY minimum matrix

## Goal

Define and pass the agreed M00 minimum terminal matrix (VT corpus, selection/copy, mouse reporting, CJK) with Ridge-owned evidence on Windows, so the exit gate item `Real PTY terminal passes agreed minimum matrix` can be judged.

## Requirements

- The minimum matrix is written into `docs/terminal/capability-matrix.md`: VT/ANSI corpus, bounded scrollback, alternate screen, selection/copy, mouse reporting, CJK width, plus the already-passing ConPTY/resize/sustained rows; rows outside the minimum stay NOT TESTED with a reason.
- `apps/ridge-terminal-spike/tests/vt_corpus.rs` (session-level, no PTY) asserts on a replay session: named + truecolor SGR reaching cells, cursor move/overwrite, alternate screen restore, CJK taking two cells with a spacer, mouse/bracketed-paste mode set and reset, and scrollback bounded at10,000 lines.
- `scripts/windows-terminal-matrix.ps1` drives the real spike end to end: mouse drag selection + copy to the native clipboard, and a child that enables X10 mouse reporting, receives the click bytes back through the PTY and reports them.
- The spike gains a diagnostic input hook (`RIDGE_TERM_INPUT` writes text into the session after a delay) so a UI-keys-vs-PTY-path failure can be attributed; any keyboard/mouse gap found is recorded honestly rather than papered over.
- Upstream `cargo test -p zgx-terminal` results (including locale-dependent failures on this zh-CN host) are recorded as supporting evidence with an honest note.
- The roadmap exit gate item is updated only if every minimum row has PASS evidence.

## Acceptance

- `cargo test -p ridge-terminal-spike` passes (vt corpus).
- `pwsh -File scripts/windows-terminal-matrix.ps1` passes and prints captured evidence.
- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` pass.
- `stc verify CHG-007 --run-tests` passes.
