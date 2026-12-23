# M00.4 terminal spike

Checked 2026-12-23 on the same host as `windows-zgx-compat.md` (Windows 10 Pro
22H2, x86_64-pc-windows-msvc, rustc/cargo 1.100.1, local zgx `main` @
`09144063fa55` 0.4.1).

## What was inspected

- **zgx built-in terminal**: `zgx-desktop` feature `terminal` (docs
  `native-surfaces.md`, `linux.md#terminals`). The engine-drawn backend is the
  `zgx-terminal` crate built on `alacritty_terminal` 0.26: a pseudoterminal
  (ConPTY on Windows) runs the session on its own I/O thread, parses output
  into the screen, and the view draws the grid (10,000 lines of scrollback,
  CJK/emoji width handling, mouse reporting, alternate screen, OSC 52,
  hyperlinks). The `ghostty` feature (macOS only, needs Zig 0.16) draws the
  same controller through a native Ghostty surface instead.
- **Public customization points used by the spike**:
  `zgx::terminal::Terminal::new(&runtime, TerminalOptions)` (command, cwd,
  env, font size), `zgx::terminal::terminal(&term)` for the view,
  `Terminal::state()` (grid size, focus, process, exit), `Terminal::on_event`
  (title/pwd/process/bell/command-finished/notification/close/exit),
  `Terminal::focus()`/`input()`/`binding()`.
- **Ownership boundary (ADR-0002)**: the PTY, byte ordering and screen state
  live in the zgx terminal backend; the spike app only constructs the
  controller and mounts the view. Ridge's future runtime host will own
  session identity/replay outside the widget the same way.
- **Engine comparison input for ADR-0001**: the engine-drawn path is
  `alacritty_terminal` (the Alacritty ecosystem's VT/screen crate); Ghostty's
  VT is reachable on macOS through the `ghostty` feature. Performance
  comparison against old Ridge-term stays M00.5 work.

## Spike and smoke

`apps/ridge-terminal-spike` enables `zgx-desktop/terminal`, creates one
`Terminal` controller (`RIDGE_TERM_COMMAND` overrides the command line), and
prints machine-readable lines: `TERM options`, `TERM event ...`,
`TERM state columns=... rows=... focused=... exited=... process=...` on every
state change, `TERM closed ...` on close.

`scripts/windows-terminal-spike.ps1` launches it with a real command that:

1. writes an OSC 52 clipboard payload (`RIDGE_TERM_OK 你好`) built from
   characters (no raw control bytes in the command line),
2. floods 20,000 lines,
3. sleeps 8 seconds so the smoke can resize, then exits 0.

| Label | Command | Result |
|---|---|---|
| BUILD | `cargo build -p ridge-terminal-spike` | pass (exit 0) |
| STATIC/UNIT | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets`, `cargo test --workspace` | pass; `cargo test --workspace` runs 0 tests (M00 baseline) |
| RUNTIME | `pwsh -NoProfile -File scripts/windows-terminal-spike.ps1` | `PASS: terminal spike (launch, ConPTY, OSC 52 ASCII+CJK clipboard, grid size, responsiveness, resize, clean exit, close)`; exit 0 |

The passing run reported:

```text
RUNTIME launch: pid=... hwnd=...
RUNTIME pty: ConPTY session started (ProcessChanged)
RUNTIME osc52: clipboard holds payload (RIDGE_TERM_OK 你好)
RUNTIME grid: initial 123x25
RUNTIME soak: window responding during 20k-line flood
RUNTIME resize: grid 123x25 -> 152x30 (client 1100x640)
RUNTIME exit: session exited with code 0 after sustained output
RUNTIME close: normal window close, exit code 0
PASS: terminal spike (...)
```

This is end-to-end byte-path evidence: ConPTY -> zgx parser -> OSC 52 ->
native clipboard, with CJK intact; plus grid resize, sustained-output
responsiveness and a clean exit.

## Remaining capability-matrix work

Rows still `NOT TESTED` (see `docs/terminal/capability-matrix.md`): a VT
corpus, alternate screen, bounded scrollback, selection/copy, IME (needs a
person watching), mouse reporting, kitty keyboard/hyperlinks/search, remote
ordering/replay/resync, and CJK/emoji *rendering* (the smoke proves CJK bytes
and parsing, not glyph widths on screen). macOS/Linux rows are untested on
this Windows host.
