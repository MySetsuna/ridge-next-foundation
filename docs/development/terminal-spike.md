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

### Attribution of the mouse-reporting failure (corrected after CHG-011)

The first attribution ("view pointer path FAIL, zgx defect candidate") was
**wrong**. Byte-level logging at the PTY reader plus a headless dispatch test
(all on this host, local zgx `09144063f`, Windows 10 22H2) established:

1. **Engine encoding — PASS.** Upstream `mouse_modes_decide_what_a_click_sends`
   (in the58 passing unit tests) asserts mode + coordinates -> exact bytes;
   our `vt_corpus.rs` asserts the modes toggle.
2. **The program's mode-enable never arrives: Windows 10 ConPTY strips it.**
   One raw child write of
   `ESC[?1000h ESC[?1006h ESC[?2004h ESC[?25l MARK` arrives at the parser as
   `ESC[?2004h` + `MARK` + `ESC[?25l` — the two mouse DECSETs are consumed by
   conhost. Independent of stdout `ENABLE_VIRTUAL_TERMINAL_PROCESSING` (already
   on, mode `7`), of whether the VT-input console mode is set before or after
   the DECSET, and of PowerShell `Console.Out` vs a raw ASCII `Write`. (The
   earlier `TitleChanged` evidence only proved the *OSC after* the DECSET
   arrived — the DECSET itself was silently dropped.)
3. **The view is correct given what it sees.** A headless
   `ui.dispatch(PointerDown)` on a mounted `terminal_view` (no Win32, no
   foreground involved) shows `mode` without `MOUSE_REPORT_CLICK` ->
   `reported=false` and `keys::mouse` returns `None`. The view never learns
   the program asked for mouse reporting.
4. **Forcing the send is unsafe.** With the mode forced into the local check,
   writing the X10 press to the PTY delivers payload bytes `20 2c 25` to a
   client that *did* ask (conhost's input parser consumes the `ESC[M`
   introducer) — and the **same payload to a client that never asked**.
   conhost does not filter inbound reports by client mode, so an
   "always send" workaround would inject stray bytes into ordinary shells.

Corroborated independently by psmux/psmux `docs/mouse-ssh.md` ("On Windows 10,
ConPTY consumes output DEC private-mode sequences such as `ESC[?1000h`,
`ESC[?1002h`, and `ESC[?1006h`"), oven-sh/bun#43450 and 1jehuang/jcode#956.
Upstream zeronsh/zgx#3633 was corrected with this diagnosis and **closed as a
platform limitation**.

### Fix verified: Windows Terminal's conpty.dll (CHG-012)

zgx's vendored `tty/windows/conpty.rs` already prefers **Windows Terminal's
`conpty.dll`** (`LoadLibraryW("conpty.dll")` in the executable's directory or
on `PATH`) and falls back to the OS API when it is absent — so Windows 11,
whose inbox ConPTY forwards the DECSETs (program with VT input enabled), keeps
working with no files at all. Supplying the DLL fixes Windows 10:

| Run | Result |
|---|---|
| Headless `#[ignore]` test, no DLL | times out: `["MARK3"]`, DECSET stripped |
| Headless test, `conpty.dll` on `PATH` | **PASS**: child receives the complete SGR report `ESC[<0;12;5M` (`1b5b3c303b31323b354d`) |
| `scripts/windows-terminal-matrix.ps1` (no `-ConptyDir`) | selection PASS; mouse `DEFERRED` (exit 1) |
| `scripts/windows-terminal-matrix.ps1 -ConptyDir <dir>` | **`PASS: PTY minimum matrix end to end`** — child receives the X10 report `1b 5b 4d`, exit 0 |

Provision the pair (from the `Microsoft.Windows.Console.ConPTY` package in
microsoft/terminal releases; no binaries are committed to this repo):

```powershell
$dir = "$env:TEMP\conpty"; New-Item -ItemType Directory -Force $dir | Out-Null
$url = 'https://github.com/microsoft/terminal/releases/download/v1.25.3551.0/Microsoft.Windows.Console.ConPTY.1.25.261221001.nupkg'
curl.exe -L -o "$dir\conpty.nupkg" "https://gh-proxy.com/$url"   # github.com asset CDN is slow here
Copy-Item "$dir\conpty.nupkg" "$dir\conpty.zip"
Expand-Archive "$dir\conpty.zip" "$dir\x" -Force
$bin = "$dir\bin"; New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$dir\x\runtimes\win-x64\native\conpty.dll" $bin
Copy-Item "$dir\x\build\native\runtimes\x64\OpenConsole.exe" $bin
pwsh -File scripts/windows-terminal-matrix.ps1 -ConptyDir $bin
```

(The pair must live in the same directory: `conpty.dll` spawns `OpenConsole.exe`
beside itself. The loader's `Conpty::hands_on_strings` bonus applies too — WT's
conpty passes APC/DCS strings, i.e. kitty graphics, that the Windows one drops.)

One transient failure during this validation was foreground contention (the
machine was in interactive use at the time); the rerun passed.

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

- **Mouse reporting (DEFERRED, platform)**: Windows 10 ConPTY strips the
  program's `ESC[?1000h`/`?1006h`, so the terminal never learns reporting is
  wanted (attribution above; zeronsh/zgx#3633 closed as platform limitation).
  Re-test on Windows 11 / any ConPTY that forwards mouse DECSETs, or after an
  accepted workaround; matrix Part B stays a known-failure record until then.
- Terminal **IME commit**: one watched manual run (compose `nihao`, commit,
  assert the program receives it).
- Kitty keyboard / hyperlinks / search, remote ordering/replay/resync, and
  macOS/Linux rows: outside the M00 minimum, still `NOT TESTED`.
- CJK glyph rasterization (the matrix proves cell widths and the byte path,
  not drawn pixels) — a screenshot check can close it later.
