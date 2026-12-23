# Terminal capability matrix

Track each as NOT TESTED / PASS / FAIL / DEFERRED, with platform and evidence.

## Minimum M00 matrix (agreed 2026-12-23)

The exit-gate minimum is: **VT corpus, selection/copy, mouse reporting, CJK**,
on top of the already-passing ConPTY / resize / sustained-output rows.

| Minimum item | Status | Evidence |
|---|---|---|
| VT corpus (SGR, cursor, modes) | PASS | `apps/ridge-terminal-spike/tests/vt_corpus.rs` (6 tests) + upstream `zgx-terminal` suite |
| Selection / copy | PASS | `scripts/windows-terminal-matrix.ps1`: drag over `RIDGE_SELECT_OK` + Ctrl+C puts it on the native clipboard |
| Mouse reporting (end to end) | **PASS (with WT conpty.dll)** | `scripts/windows-terminal-matrix.ps1 -ConptyDir <dir>`: child receives the X10 report `MOUSE 1b 5b 4d`, full run `PASS ... exit 0`. Without the DLL the same run reports DEFERRED (exit 1): Windows 10's inbox ConPTY strips the program's `ESC[?1000h`/`?1006h`, so zgx never sees the mode. Fix = ship Windows Terminal's `conpty.dll` + `OpenConsole.exe` (zgx's loader already prefers them; Windows 11 needs nothing). Attribution and provisioning: `docs/development/terminal-spike.md`; zeronsh/zgx#3633 closed as platform limitation |
| CJK | PASS | `vt_corpus.rs`: `中` takes two cells (`WIDE_CHAR` + `WIDE_CHAR_SPACER`), next character lands at column 2 |

**Minimum matrix result:4/4 PASS — the fourth row needs Windows Terminal's
`conpty.dll` + `OpenConsole.exe` beside the executable or on `PATH` (the box
below documents it); with only the Windows 10 inbox ConPTY it reports DEFERRED.
With that condition met, the exit-gate item `Real PTY terminal passes agreed
minimum matrix` can be checked.**

## Full matrix

| Capability | Windows | macOS | Linux | Evidence |
|---|---|---|---|---|
| VT/ANSI + DEC modes | PASS | NOT TESTED | NOT TESTED | `vt_corpus.rs` (named + truecolor SGR, cursor addressing, mouse/bracketed-paste modes); upstream `cargo test -p zgx-terminal`:58 unit tests pass (its2 Windows integration tests fail on this zh-CN host because they assert English `Reply from` / `Columns:` output) |
| Alternate screen | PASS | NOT TESTED | NOT TESTED | `vt_corpus.rs`:1049h hides the main screen,1049l gives it back |
| Bounded scrollback | PASS | NOT TESTED | NOT TESTED | `vt_corpus.rs`:12,000 lines fed, `history_size() <= 10_000` with the viewport intact |
| Resize/reflow | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: native resize changed the grid 123x25 -> 152x30 |
| CJK/combining/emoji | PASS | NOT TESTED | NOT TESTED | `vt_corpus.rs` wide-cell assertions; OSC 52 CJK payload survives ConPTY (`RIDGE_TERM_OK 你好`). Glyph rasterization itself not asserted |
| Selection/copy | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-matrix.ps1`: mouse drag + Ctrl+C -> native clipboard |
| Mouse reporting | **PASS (Win10 with WT conpty.dll)** | NOT TESTED | NOT TESTED | `-ConptyDir` run receives the X10 report (`1b 5b 4d`), exit 0; inbox ConPTY alone = DEFERRED (strips `ESC[?1000h`/`?1006h`; zeronsh/zgx#3633 closed as platform limitation). Windows 11's inbox ConPTY forwards them (VT input enabled), so no files needed. See `docs/development/terminal-spike.md` |
| IME | NOT TESTED | NOT TESTED | NOT TESTED | Terminal IME commit needs a watched manual run. Observed: with Microsoft Pinyin composing, keystrokes stay in the preedit and never reach the program; with the US layout keys arrive (`LINE abc`) through both TSF and `ZGX_TSF=0` |
| Kitty keyboard/hyperlinks/search | NOT TESTED | NOT TESTED | NOT TESTED | Outside the M00 minimum |
| ConPTY/local PTY | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: ProcessChanged, clean `Exited { code: 0 }`, `TERM closed ... exited=Some(0)` |
| Remote ordering/replay/resync | NOT TESTED | NOT TESTED | NOT TESTED | M02/M03 scope |
| Sustained output soak | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: 20,000-line flood, window Responding=True throughout, exit 0 |
