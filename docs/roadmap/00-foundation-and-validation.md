# M00 — Foundation and validation

Status: In progress. M00.1–M00.5 validation work completed 2026-12-23 (baseline, zgx compatibility, workspace spike, terminal spike, performance comparison), plus the agreed PTY minimum matrix: **4/4 PASS — mouse reporting passes by shipping Windows Terminal's `conpty.dll` + `OpenConsole.exe` (Windows 10 inbox ConPTY alone strips the program's mouse DECSETs; zeronsh/zgx#3633 closed as platform limitation, fix path recorded)**. Exit gate met 2026-12-23 (7/7): the architecture review was recorded as **Accepted with actions** — decisions D1–D6 and five actions with owners/dates in `docs/reviews/m00-architecture-review.md` (recorded via CHG-013). This document does not authorize production feature changes.

## M00.1 Repository baseline
Initialize Git, protect main, run fmt/clippy/check/test, record exact toolchain and dependencies, connect SpecTree.

Status (2026-12-23): Git initialized on `main`; `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` and `cargo test --workspace` pass; exact toolchain, host and dependency baseline recorded in `docs/development/build-and-test.md`; SpecTree connected and validated. Protecting `main` on GitHub remains pending until the repository is pushed and branch protection is enabled.

## M00.2 zgx compatibility
Windows first: native launch/close/resize/DPI/focus/shortcuts/clipboard/dialogs; Chinese IME composition/commit; accessibility and keyboard navigation. Ridge currently builds against the adjacent local `main` checkout; record the observed commit and crates.io vs repository-main differences. No silent patches.

Status (2026-12-23): probe `apps/ridge-compat-probe` and `scripts/windows-zgx-compat.ps1` pass on Windows at 100% DPI (launch, focus, text entry, Ctrl+K, clipboard ASCII/Unicode, Tab, resize, semantics, close). Microsoft Pinyin commits through both TSF and IMM32 (`windows_tsf_chinese_smoke.py`). Live display scale transition to 150% updates DPI to 144 but does not resize existing windows; reproduced with zgx's own `dpi_transition` example and recorded in the zgx adoption ledger. Details and remaining manual checks: `docs/development/windows-zgx-compat.md`.

## M00.3 Workspace spike
Prototype sidebar, tabs, split panes, Dock drag/reorder, modal, command palette, focus restoration and versioned layout persistence.

Status (2026-12-23): `apps/ridge-workspace-spike` prototypes all of the above on the local zgx main integration (dock drag reorder via `keyed` + `on_drag`/`on_drop`, tabs/split via `zgx_components::tabs_with` in an `editor` group, modal focus restore via the zgx modal portal, Ctrl+K `command_palette`, versioned JSON layout load/save). `pwsh -File scripts/windows-workspace-spike.ps1` passes: palette, split, modal focus restore, dock drag reorder, tab close and persistence are automated; tab-between-panes drag and the sidebar toggle command are manual. Details: `docs/development/workspace-spike.md`.

## M00.4 Terminal spike
Inspect zgx built-in terminal and public customization points. Compare independent engines including Ghostty VT and Alacritty ecosystem. Connect real PTY. Test resize, scrollback, selection, CJK, IME, mouse reporting and sustained output. Keep runtime ownership outside widget.

Status (2026-12-23): zgx's engine-drawn terminal (`zgx-desktop/terminal`, `zgx-terminal` on `alacritty_terminal` 0.26, ConPTY on Windows; `ghostty` feature is the macOS native-surface alternative) is inspected in `docs/development/terminal-spike.md`. `apps/ridge-terminal-spike` mounts it through the public `Terminal`/`terminal()` API with the PTY owned by the backend. `pwsh -File scripts/windows-terminal-spike.ps1` passes: ConPTY session, OSC 52 ASCII+CJK clipboard byte path, grid resize (123x25 -> 152x30), responsive 20k-line flood, clean exit 0. Capability matrix updated (`docs/terminal/capability-matrix.md`); VT corpus, selection, IME, mouse reporting and remote ordering remain NOT TESTED.

## M00.5 Performance and decision
Compare same workloads against existing Ridge-term; measure CPU/GPU/memory/frame pacing/throughput/input latency. Update ADR-0001 to Accepted or Rejected.

Status (2026-12-23): `bench/ridge-engine-bench` (own workspace, path deps on the read-only old checkout and local zgx) feeds one deterministic8 MiB VT stream to both engines: old `ridge-term` median 2.9 MB/s vs zgx/alacritty 127.1 MB/s (~44x,33–48x across runs), old engine churns ~566 MiB of allocations vs 19 MiB. `scripts/windows-term-benchmark.ps1` measures the terminal spike at 7.3% of one core / 127 MiB peak RSS during a 50k-line flood, frame pacing p50 16.8 ms / p95 33.4 ms (60 Hz, outliers logged) and input latency median 20.8 ms. Old Ridge's runtime (Tauri + WASM terminal) and GPU time were not measured — recorded as gaps. ADR-0001 updated to **Accepted** with conditions (release pin before ship). Details: `docs/development/term-benchmark.md`.

## Exit gate
- [x] Windows app launches reliably
- [x] Chinese IME works
- [x] Dock/split/focus feasible
- [x] Real PTY terminal passes agreed minimum matrix (agreed minimum = VT corpus, selection/copy, mouse reporting, CJK: **4/4 PASS.** Mouse reporting needs Windows Terminal's `conpty.dll` + `OpenConsole.exe` beside the executable or on `PATH` on Windows 10 — the inbox ConPTY strips `ESC[?1000h`/`?1006h`; Windows 11 needs nothing. Evidence: `docs/terminal/capability-matrix.md`, `docs/development/terminal-spike.md`)
- [x] Dependency strategy reproducible (strategy recorded and reproducible today: local zgx `main` @ `09144063fa55` + toolchain baseline in `docs/development/build-and-test.md`, decision 2026-12-23 keep local `main` until release pinning; **condition**: the pin itself is action 5 of the review outcome — a release-prep change pins crates.io `=x.y.z` or full SHA with its own ADR)
- [x] Performance measured
- [x] Architecture and migration plan reviewed (outcome 2026-12-23: **Accepted with actions** — decisions D1–D6 resolutions and five actions with owners/dates recorded in `docs/reviews/m00-architecture-review.md`; recorded via CHG-013)

No old Ridge production migration, Kernel/Remote rewrite, ACP/Communion redesign, deletion of WebGPU code, or release actions in M00.
