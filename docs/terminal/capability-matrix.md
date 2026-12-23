# Terminal capability matrix

Track each as NOT TESTED / PASS / FAIL / DEFERRED, with platform and evidence.

## Minimum M00 matrix (agreed 2026-12-23)

The exit-gate minimum is: **VT corpus, selection/copy, mouse reporting, CJK**,
on top of the already-passing ConPTY / resize / sustained-output rows.

| Minimum item | Status | Evidence |
|---|---|---|
| VT corpus (SGR, cursor, modes) | PASS | `apps/ridge-terminal-spike/tests/vt_corpus.rs` (6 tests) + upstream `zgx-terminal` suite |
| Selection / copy | PASS | `scripts/windows-terminal-matrix.ps1`: drag over `RIDGE_SELECT_OK` + Ctrl+C puts it on the native clipboard |
| Mouse reporting (end to end) | **DEFERRED (platform)** | `scripts/windows-terminal-matrix.ps1` Part B cannot pass on Windows 10: ConPTY consumes the program's `ESC[?1000h`/`?1006h`, so the terminal never learns reporting is wanted. zgx's view and mode gating are correct; forcing the send is unsafe (conhost does not filter inbound reports by client mode). Upstream zeronsh/zgx#3633 corrected and closed as a platform limitation |
| CJK | PASS | `vt_corpus.rs`: `中` takes two cells (`WIDE_CHAR` + `WIDE_CHAR_SPACER`), next character lands at column 2 |

**Minimum matrix result:3 PASS,1 DEFERRED (platform-blocked) — the exit-gate
item `Real PTY terminal passes agreed minimum matrix` stays unchecked until a
platform where ConPTY forwards mouse DECSETs (or an accepted workaround)
makes the fourth row pass.**

## Full matrix

| Capability | Windows | macOS | Linux | Evidence |
|---|---|---|---|---|
| VT/ANSI + DEC modes | PASS | NOT TESTED | NOT TESTED | `vt_corpus.rs` (named + truecolor SGR, cursor addressing, mouse/bracketed-paste modes); upstream `cargo test -p zgx-terminal`:58 unit tests pass (its2 Windows integration tests fail on this zh-CN host because they assert English `Reply from` / `Columns:` output) |
| Alternate screen | PASS | NOT TESTED | NOT TESTED | `vt_corpus.rs`:1049h hides the main screen,1049l gives it back |
| Bounded scrollback | PASS | NOT TESTED | NOT TESTED | `vt_corpus.rs`:12,000 lines fed, `history_size() <= 10_000` with the viewport intact |
| Resize/reflow | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: native resize changed the grid 123x25 -> 152x30 |
| CJK/combining/emoji | PASS | NOT TESTED | NOT TESTED | `vt_corpus.rs` wide-cell assertions; OSC 52 CJK payload survives ConPTY (`RIDGE_TERM_OK 你好`). Glyph rasterization itself not asserted |
| Selection/copy | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-matrix.ps1`: mouse drag + Ctrl+C -> native clipboard |
| Mouse reporting | **DEFERRED (platform)** | NOT TESTED | NOT TESTED | Windows 10 ConPTY strips the program's `ESC[?1000h`/`?1006h`, so the view never sees the mode; engine encoding passes upstream and the view's gating is correct (headless dispatch test). Forced sends are unsafe: conhost delivers inbound report payloads even to clients that never asked. zeronsh/zgx#3633 closed as platform limitation |
| IME | NOT TESTED | NOT TESTED | NOT TESTED | Terminal IME commit needs a watched manual run. Observed: with Microsoft Pinyin composing, keystrokes stay in the preedit and never reach the program; with the US layout keys arrive (`LINE abc`) through both TSF and `ZGX_TSF=0` |
| Kitty keyboard/hyperlinks/search | NOT TESTED | NOT TESTED | NOT TESTED | Outside the M00 minimum |
| ConPTY/local PTY | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: ProcessChanged, clean `Exited { code: 0 }`, `TERM closed ... exited=Some(0)` |
| Remote ordering/replay/resync | NOT TESTED | NOT TESTED | NOT TESTED | M02/M03 scope |
| Sustained output soak | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: 20,000-line flood, window Responding=True throughout, exit 0 |
