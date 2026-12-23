# M00.3 workspace spike

Checked 2026-12-23 on the same host as `windows-zgx-compat.md` (Windows 10 Pro
22H2, x86_64-pc-windows-msvc, rustc/cargo 1.100.1, local zgx `main` @
`09144063fa55` 0.4.1).

## What the spike is

`apps/ridge-workspace-spike` is a development-only zgx desktop app that
prototypes the workspace shell from `docs/roadmap/00-foundation-and-validation.md`:

- **Dock sidebar**: a `keyed` list of five items; rows carry `on_drag` /
  `on_drop` payloads and reorder by drag and drop. Selection is a signal.
- **Editor tabs**: `zgx_components::tabs_with` strips that are reorderable and
  closable (Delete / middle click), one Tab stop with arrow navigation.
- **Split panes**: the "Split" command moves the last tab into a second pane;
  both strips are in the `editor` tab group, so tabs drag between panes. The
  panes themselves use zgx's `split` with a draggable, persisted divider.
- **Modal**: the settings dialog is a zgx `modal` portal; it traps focus and
  restores it on any close path (Close, Escape, backdrop). The spike prints
  `FOCUS after modal Some(NodeId ...)` after the restore.
- **Command palette**: `zgx_components::command_palette`, opened with Ctrl+K or
  the toolbar button, fuzzy-filtered, Enter runs the highlighted command
  (`toggle-sidebar`, `toggle-split`, `focus-files`, `open-settings`).
- **Versioned layout persistence**: `LayoutState { version: 1, ... }` (dock
  order/selection/visibility/width, split flag, pane width, per-pane tab order
  and selection) is loaded at start and written as pretty JSON on close.
  `RIDGE_LAYOUT_PATH` overrides the file; default is the temp directory.

## Commands and evidence

| Label | Command | Result |
|---|---|---|
| BUILD | `cargo build -p ridge-workspace-spike` | pass (exit 0) |
| STATIC/UNIT | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets`, `cargo test --workspace` | pass; `cargo test --workspace` runs 0 tests (M00 baseline) |
| RUNTIME | `pwsh -NoProfile -File scripts/windows-workspace-spike.ps1` | `PASS: workspace spike (launch, palette, split, modal focus restore, dock drag reorder, tab close, persistence, close)`; exit 0 |

The passing smoke run reported, in order:

```text
RUNTIME launch: pid=... hwnd=...
RUNTIME layout: fresh start reported default state
RUNTIME activation: clicked palette button at (369,84), Escape closed palette
RUNTIME palette: Ctrl+K opened palette, Enter ran toggle-split, split=true
RUNTIME modal: opened from palette, Escape closed it, focus restored
RUNTIME dock: Search dragged onto Files, order updated
RUNTIME tabs: Right moved selection, Delete closed main.rs
RUNTIME persistence: saved version=1 split=true sidebar=[Search,Files,Source Control,Terminal,Settings] pane1=[readme.md,Cargo.toml] pane2=[notes.txt]
RUNTIME close: normal window close, exit code 0
PASS: workspace spike (...)
```

The saved JSON was asserted by the script: `version=1`, `split=true`, dock
order `[Search, Files, Source Control, Terminal, Settings]`, pane 1 tabs
`[readme.md, Cargo.toml]`, pane 2 tabs `[notes.txt]`.

## Notes and remaining manual checks

- The smoke script owns the foreground window before every SendInput group
  (`Ensure-Foreground`); another application taking focus stops it rather than
  typing into the wrong window.
- Dragging a tab between the two split strips (the zgx `editor` group) and the
  `toggle-sidebar` palette command are implemented but exercised manually, not
  by the smoke script.
- Tab reorder along a strip (drag or Ctrl+Shift+arrow) and tear-off are zgx
  `tabs` features enabled by `reorderable`; not separately automated here.
- Layout persistence covers layout only, not draft text; draft content lives in
  per-tab signals for the session.
