---
id: L2-SHELL-010
level: L2
title: M01 terminal usability
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - apps/ridge-desktop/src/panes.rs
  - apps/ridge-desktop/src/main.rs
  - apps/ridge-desktop/Cargo.toml
  - scripts/windows-ridge-desktop-smoke.ps1
  - docs/roadmap/01-product-shell.md
test_targets:
  - apps/ridge-desktop/src/panes.rs
  - apps/ridge-desktop/src/conpty.rs
  - scripts/windows-ridge-desktop-smoke.ps1
---

# M01 terminal usability

## Goal

Make the terminal pane actually usable as a real PTY surface: a terminal session subscribes to its controller events (so output is observable as evidence), the active terminal holds keyboard focus - at startup and whenever the selected tab changes - through the deferred-focus pattern the M00 terminal spike proved (focus before the view mounts is a no-op, so focus is re-asserted after mount), and an automated Win32 smoke drives real keystrokes into the app to prove the round trip: typed input reaches ConPTY, the echo comes back as events, and the global Ctrl+Shift+P still opens the palette while the terminal has focus.

## Requirements

- `panes.rs`: a `Session` value (terminal + retained event subscription) in the `Terminals` map; terminal events print machine-readable `TERM event` lines (the M00 evidence pattern); the terminal view carries a `term-{id}` node id; pane-title lookups go through the session.
- `main.rs`: startup focuses the active terminal's node (falling back to the workspace-dropdown anchor when the active tab is a view); selection changes re-assert terminal focus after mount via `ui.bind` + a short task (the spike's proven pattern, using the `Terminal::focus` command); palette/settings/split handlers print smoke markers.
- `scripts/windows-ridge-desktop-smoke.ps1` (new): launch with redirected stdout, wait for `READY` and the ConPTY `ProcessChanged` event, take the foreground and SendInput a PowerShell command that sets the console title to the marker `RIDGE_PTY_OK`, assert the `TitleChanged` TERM event carries the marker (input reached the PTY and the shell answered - zgx `TerminalEvent` has no output-bytes variant), assert Ctrl+Shift+P prints the palette marker while the terminal is focused, then close normally with exit code 0. The palette chord is handled in the event capture phase so the focused terminal cannot swallow it. Reuses the proven Win32 helpers from the workspace-spike smoke (recovered from git history).
- Native application menu bar removed per product decision (the header is entirely self-drawn): `app_menus`, `Application::menus` and `on_menu_action` are deleted; the shared `Rc<dyn Fn(&str)>` action set stays as the palette's single source. `L2-SHELL-009` body is revised accordingly (capability verified, adoption rejected).
- `apps/ridge-desktop/Cargo.toml`: the `zgx-desktop` dependency enables the `terminal` feature. The M01 smoke proved the pane was falling back to the native terminal view, which the Windows host does not provide, so no PTY session started and no `TERM event` lines were emitted; with the feature the engine-drawn terminal (ConPTY + alacritty engine) attaches and `ProcessChanged` / output events flow.
- Roadmap M01 status records the increment.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- `scripts/windows-ridge-desktop-smoke.ps1` passes: PTY round trip + palette-from-terminal-focus + clean exit (RUNTIME evidence).
- `stc verify CHG-030 --run-tests` passes.
