---
id: L2-ZGX-COMPAT-001
level: L2
title: M00.2 Windows zgx compatibility validation
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - Cargo.toml
  - Cargo.lock
  - apps/ridge-compat-probe/Cargo.toml
  - apps/ridge-compat-probe/src/main.rs
  - scripts/windows-zgx-compat.ps1
  - docs/development/windows-zgx-compat.md
  - docs/roadmap/00-foundation-and-validation.md
  - docs/upstream/zgx-adoption.md
test_targets:
  - scripts/windows-zgx-compat.ps1
---

# M00.2 Windows zgx compatibility validation

## Goal

Validate Windows compatibility of the local zgx `main` integration through a minimal Ridge probe application and reproducible runtime checks, covering launch, close, resize, DPI reporting, focus, shortcuts, clipboard, keyboard/IME input events, and accessibility metadata where automatable.

## Requirements

- A Ridge workspace probe (`apps/ridge-compat-probe`) uses the same local zgx path dependencies as `ridge-desktop` and exposes labelled text editors, focus/shortcut/IME event logging, and deterministic shutdown.
- A reproducible Windows smoke script records STATIC/BUILD/RUNTIME evidence for launch, close, resize, DPI, focus activation, shortcut dispatch, clipboard copy/paste and Tab focus navigation.
- M00.2 results and remaining manual checks are documented in `docs/development/windows-zgx-compat.md`; roadmap and zgx compatibility ledger reflect the observed evidence.

## Acceptance

- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass.
- `pwsh -File scripts/windows-zgx-compat.ps1` passes on this Windows machine and prints captured evidence.
- `stc verify CHG-003 --run-tests` passes.
