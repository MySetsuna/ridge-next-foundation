# M00.2 Windows zgx compatibility

Checked 2026-12-23 on Windows 10 Pro 22H2 (build 19045), x86_64-pc-windows-msvc,
rustc/cargo 1.100.1, PowerShell 7.7.1, 1920x1080 display at 100% (AppliedDPI 96),
Simplified Chinese (zh-CN) with Microsoft Pinyin installed.

zgx source: adjacent local `main` at `D:\Coding\zgx`, commit
`09144063fa556483ee681b65a718fa723e00abaa` (0.4.1, 2026-12-21), the same path
dependencies used by `apps/ridge-desktop`.

## Probe and smoke script

- `apps/ridge-compat-probe` is a development-only zgx desktop app with two
  labelled editors, focus/shortcut/IME event logging, a viewport report and a
  semantic-accessibility dump on close. It is in the workspace but is not a
  production feature.
- `scripts/windows-zgx-compat.ps1` drives it with real Win32 input: launch,
  title/DPI awareness, pointer activation, focus, text entry, Ctrl+K shortcut
  dispatch, native clipboard copy/paste (ASCII and Unicode), Tab navigation,
  resize, viewport check, semantic dump and normal close.
- Optional `-DpiPercent <125|150|...>` performs a live signed-in-user display
  scale transition (DisplayConfigSetDeviceInfo) and restores the original scale
  in its finally block.

Exact commands and evidence:

| Label | Command | Result |
|---|---|---|
| BUILD | `cargo build -p ridge-compat-probe` | pass (exit 0) |
| STATIC/UNIT | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets`, `cargo test --workspace` | pass; `cargo test --workspace` runs 0 tests (M00 baseline) |
| RUNTIME | `pwsh -NoProfile -File scripts/windows-zgx-compat.ps1` | `PASS: Windows zgx compatibility (dpi=96 scale=1 awareness=PER_MONITOR_AWARE, launch, focus, text, shortcut, clipboard ASCII/Unicode, Tab, resize, close, semantics)`; exit 0 |
| RUNTIME | `pwsh -NoProfile -File scripts/windows-zgx-compat.ps1 -DpiPercent 150` | FAIL (see DPI issue below); display restored to 100% |
| RUNTIME | `python D:\Coding\zgx\scripts\windows_tsf_chinese_smoke.py target/debug/ridge-compat-probe.exe --out <temp>` | PASS: Microsoft Pinyin through the default Text Services Framework; `FINAL first="你好" second=""` |
| RUNTIME | same with `--imm32` | PASS: Microsoft Pinyin through IMM32; `FINAL first="你好" second=""` |

The successful smoke run reported, in order:

```text
RUNTIME launch: pid=... title='Ridge compatibility probe'
RUNTIME dpi: dpi=96 scale=1 awareness=PER_MONITOR_AWARE
RUNTIME initial client: 640x340 physical, viewport (640.0, 340.0) logical
RUNTIME focus: pointer click focused first editor and activated the window
RUNTIME text entry: first="ridge zgx smoke"
RUNTIME shortcut: Ctrl+K dispatched to first editor
RUNTIME clipboard copy: ridge zgx smoke
RUNTIME clipboard paste: Tab focus second editor, second="ridge zgx smoke"
RUNTIME clipboard Unicode paste: second='Ridge 你好'
RUNTIME resize: client 640x340 -> 760x420 physical, viewport -> (760.0, 420.0) logical
RUNTIME accessibility metadata: SEMANTIC labels and editor values emitted on close
RUNTIME close: normal window close, exit code 0
PASS: Windows zgx compatibility (...)
```

The semantic dump contained `SEMANTIC "first" Some(...)`, `SEMANTIC "second" Some(...)`
and `SEMANTIC "Ridge compatibility probe" None`, so zgx exposes labelled editor
values to the accessibility tree.

The interactive IME runs require an unlocked desktop with exclusive foreground.
Later reruns were interrupted when another application (the old Ridge window)
took foreground; the guard correctly refused to send keys elsewhere. That is
environment contention, not a probe failure; the PASS lines above are from runs
with exclusive foreground.

## Observed zgx compatibility issues

1. **Live display scale change does not resize existing windows on this host.**
   With `-DpiPercent 150`, the display scale changes 100% -> 150% and
   `GetDpiForWindow` reports 144 (per-monitor aware), but the Ridge probe's
   physical client stays 640x340 and its logical viewport stays (640, 340);
   typing at the scaled coordinate does not reach the editor. The same
   observation reproduces with zgx's own `dpi_transition` example
   (`dpi=96 client=800x500` -> `dpi=144 client=800x500`). The display scale is
   restored to 100% (AppliedDPI 96) afterwards. This needs a minimal upstream
   reproduction against winit/zgx on Windows 10 22H2 before 125/150/200% can be
   marked PASS; see the compatibility ledger in `docs/upstream/zgx-adoption.md`.
2. **Foreground contention makes automated input flaky.** SendInput/TSF probes
   must own the foreground window; any other application taking focus causes the
   smoke to stop rather than type into the wrong window.

## Remaining M00.2 checks (manual or later automation)

- Native file/message dialogs (`platform_services`) with an interactive click.
- Clipboard image and HTML formats (the smoke covers Unicode text only).
- IME preedit visual review and candidate-window screenshots (the scripts
  automate composition/commit; a person should watch at least one run).
- Screen-reader/keyboard-navigation pass beyond Tab focus (semantics are
  emitted; no UIA client is automated here).
- Multi-monitor and per-monitor 125/150/200% transitions after issue 1 is
  understood.
