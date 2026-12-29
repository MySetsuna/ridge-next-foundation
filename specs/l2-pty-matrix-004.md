---
id: L2-PTY-MATRIX-004
level: L2
title: WT conpty.dll wired into the mouse matrix
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - scripts/windows-terminal-matrix.ps1
  - docs/development/terminal-spike.md
  - docs/terminal/capability-matrix.md
  - docs/upstream/zgx-adoption.md
  - docs/roadmap/00-foundation-and-validation.md
test_targets:
  - scripts/windows-terminal-matrix.ps1
---

# WT conpty.dll wired into the mouse matrix

## Goal

Make the minimum matrix's mouse row pass on Windows 10 by supplying Windows Terminal's `conpty.dll` + `OpenConsole.exe` (the loader in zgx's `tty/windows/conpty.rs` already prefers them; verified A/B on this host: with the package on `PATH` a dispatched click reaches the child as a complete SGR report, without it the test times out). Windows 11 keeps working unchanged through the loader's OS fallback.

## Requirements

- `scripts/windows-terminal-matrix.ps1` gains `-ConptyDir <dir>`: the directory holding `conpty.dll` + `OpenConsole.exe` is prepended to `PATH` for the spike processes (restored afterwards); Part B accepts X10 or SGR report bytes; the DEFERRED message only applies when no directory was supplied.
- `docs/development/terminal-spike.md` records the A/B verification (with/without DLL, exact package `Microsoft.Windows.Console.ConPTY 1.25.261221001`, complete `ESC[<0;12;5M` received) and the provisioning commands.
- `docs/terminal/capability-matrix.md`: mouse reporting becomes PASS with the WT conpty.dll condition documented (inbox ConPTY alone stays DEFERRED); the minimum-matrix summary and exit-gate item update accordingly.
- `docs/upstream/zgx-adoption.md` and `docs/roadmap/00-foundation-and-validation.md` reflect the fix path.
- Acceptance run: `pwsh -File scripts/windows-terminal-matrix.ps1 -ConptyDir <dir>` passes end to end (exit 0).

## Acceptance

- `cargo test --workspace` passes.
- The matrix script passes with `-ConptyDir` and still reports DEFERRED without it.
- `stc verify CHG-012 --run-tests` passes.
