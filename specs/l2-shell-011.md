---
id: L2-SHELL-011
level: L2
title: M01 implementation token convergence
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - apps/ridge-desktop/src/chrome.rs
  - apps/ridge-desktop/src/remote.rs
  - apps/ridge-desktop/src/panels.rs
  - apps/ridge-desktop/src/panes.rs
  - apps/ridge-desktop/src/views.rs
  - apps/ridge-desktop/src/main.rs
  - apps/ridge-desktop/src/ui.rs
  - apps/ridge-desktop/src/conpty.rs
  - scripts/windows-ridge-desktop-smoke.ps1
  - scripts/windows-conpty-provision.ps1
  - scripts/windows-ridge-visual-regression.ps1
  - docs/roadmap/01-product-shell.md
  - docs/development/handoff.md
test_targets:
  - apps/ridge-desktop/src/panes.rs
  - apps/ridge-desktop/src/views.rs
  - apps/ridge-desktop/src/panels.rs
  - scripts/windows-ridge-visual-regression.ps1
  - scripts/windows-ridge-desktop-smoke.ps1
---

# M01 implementation token convergence

## Goal

Consume the approved design tokens in the shipped M01 shell instead of raw literals (the follow-up recorded in the CHG-029 critique): the desktop views take colors, spacing, radii and UI type sizes from `ridge-ui::tokens` so a token change reaches every surface, and the spacing values land on the design-system scale (0 and 2/4/6/8/12/16/24/32 px) with the radius scale (4/8/12/16).

## Requirements

- `chrome.rs`, `remote.rs`, `panels.rs`, `panes.rs`, `views.rs`, `main.rs`: replace raw color literals (`rgb(0x...)` / `rgba(0x...)` outside the whitelisted OS window-control dots and the splash illustration) with values parsed from `ridge-ui::tokens` (`color::*`, `state::*`, `material::*`, `terminal::*`); the handful of surfaces without a token equivalent stay named constants only where a token is genuinely absent.
- Spacing: padding/margin/gap values come from `space::S1..S8` (or 0), radii from `radius::*`, and UI font sizes from `font::UI_SIZE_*`.
- No behavior change: tags, labels, focus handling and commands stay as they were; only style values move to tokens.
- `scripts/windows-ridge-desktop-smoke.ps1`: the foreground step uses the AttachThreadInput path so another app holding focus no longer fails the smoke; the evidence assertions are unchanged.
- `docs/roadmap/01-product-shell.md` records the increment.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- `scripts/windows-ridge-desktop-smoke.ps1` still passes (no regression in launch, PTY round trip, palette chord, clean exit).
- `stc verify CHG-031 --run-tests` passes.
