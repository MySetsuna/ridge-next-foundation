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

## M00 minimum matrix (CHG-007,2026-12-23)

Commands and results:

```text
cargo test -p ridge-terminal-spike          ->6 passed (vt_corpus.rs)
cargo test -p zgx-terminal   (in ../zgx)    ->58 unit passed; session integration5/7
                                               (2 fail: English-only `Reply from` /
 `Columns:` expectations on this zh-CN host)
pwsh -File scripts/windows-terminal-matrix.ps1
  == selection / copy ==
  RUNTIME selection: drag + copy put 'RIDGE_SELECT_OK' on the native clipboard
  RUNTIME selection: normal close, exit code 0
  == mouse reporting ==
  FAIL: mouse reporting end-to-end: Timed out waiting for mouse bytes back through the PTY
  FAIL: PTY minimum matrix (selection/copy PASS; mouse reporting FAIL; ...)
  (exit1)
```

### Attribution of the mouse-reporting FAIL

Isolated with the spike's diagnostic hooks (all on this host, local zgx
`09144063f`):

1. **Engine encoding — PASS.** Upstream `mouse_modes_decide_what_a_click_sends`
   (in the58 passing unit tests) asserts mode + coordinates -> exact bytes;
   our `vt_corpus.rs` asserts the modes toggle.
2. **ConPTY forwarding — PASS.** A child that switches its console to raw
   input (`mode=1008`, `ENABLE_VIRTUAL_TERMINAL_INPUT`) and blocks on `Read`
   receives bytes written by `RIDGE_TERM_INPUT='\e[M $%'`
   (`term.input()`): report file `MOUSE 20 24 25` — the exact X10 sequence.
3. **View pointer path — FAIL.** Output direction proven first: a child that
   writes `ESC]0;MOUSE_MODE_ON BEL` (flushed, right after `ESC[?1000h`) makes
   the spike print `TitleChanged { title: "MOUSE_MODE_ON" }`, so the flushed
   mode-enable **did** reach and parse in the app. With the same setup — raw
   console child in X10 mode, verified foreground (`EnsureFg` true), click at
   the terminal (300,300) — no input bytes arrive within10 s, repeatedly. So
   the pointer event never becomes a `keys::mouse` write in zgx0.4.1's engine
   terminal on Windows — a zgx defect candidate; minimal repro = spike +
   matrix script Part B.

### Keyboard / IME observations (extra)

- Programmatic `RIDGE_TERM_INPUT='abc\r'` reaches the child: `LINE abc` —
  the session write path is sound.
- Real keystrokes reach the child **only when the window's layout is not
  composing**: with the window switched to the US layout, `abc`+Enter arrives
  (`LINE abc`) through both TSF (default) and `ZGX_TSF=0`. With Microsoft
  Pinyin active, letters stay in the IME preedit and never reach the program
  (Enter included). Terminal IME commit therefore still needs a watched
  manual run; the matrix row stays `NOT TESTED`.

### Upstream test-suite note

`cargo test -p zgx-terminal` on this zh-CN host: the2 failing integration
tests assert English console output (`Reply from` / `Columns:`) while `ping`
and `mode con` print Chinese — a locale-dependent test expectation, not an
engine defect. Candidate for an upstream test fix (needs authorization to
file).

## Remaining work after CHG-007

- **Mouse reporting (FAIL)**: minimal repro is ready (spike + matrix script
  Part B); needs an upstream zgx investigation before the row can pass.
- Terminal **IME commit**: one watched manual run (compose `nihao`, commit,
  assert the program receives it).
- Kitty keyboard / hyperlinks / search, remote ordering/replay/resync, and
  macOS/Linux rows: outside the M00 minimum, still `NOT TESTED`.
- CJK glyph rasterization (the matrix proves cell widths and the byte path,
  not drawn pixels) — a screenshot check can close it later.
