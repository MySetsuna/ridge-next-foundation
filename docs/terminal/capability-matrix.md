# Terminal capability matrix

Track each as NOT TESTED / PASS / FAIL / DEFERRED, with platform and evidence.

| Capability | Windows | macOS | Linux | Evidence |
|---|---|---|---|---|
| VT/ANSI + DEC modes | NOT TESTED | NOT TESTED | NOT TESTED | Incidental sequences only (OSC 0/2 title, OSC 52, OSC 7); no VT corpus run |
| Alternate screen | NOT TESTED | NOT TESTED | NOT TESTED | |
| Bounded scrollback | NOT TESTED | NOT TESTED | NOT TESTED | zgx documents 10,000 lines; not exercised |
| Resize/reflow | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: native resize changed the grid 123x25 -> 152x30 |
| CJK/combining/emoji | NOT TESTED | NOT TESTED | NOT TESTED | CJK bytes survive ConPTY -> parser -> OSC 52 clipboard (`RIDGE_TERM_OK 你好`); glyph rendering/widths not checked |
| Selection/copy | NOT TESTED | NOT TESTED | NOT TESTED | |
| IME | NOT TESTED | NOT TESTED | NOT TESTED | Manual run with a person watching still required |
| Mouse reporting | NOT TESTED | NOT TESTED | NOT TESTED | |
| Kitty keyboard/hyperlinks/search | NOT TESTED | NOT TESTED | NOT TESTED | |
| ConPTY/local PTY | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: ProcessChanged, clean `Exited { code: 0 }`, `TERM closed ... exited=Some(0)` |
| Remote ordering/replay/resync | NOT TESTED | NOT TESTED | NOT TESTED | |
| Sustained output soak | PASS | NOT TESTED | NOT TESTED | `scripts/windows-terminal-spike.ps1`: 20,000-line flood, window Responding=True throughout, exit 0 |
