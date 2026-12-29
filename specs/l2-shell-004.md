---
id: L2-SHELL-004
level: L2
title: "M01 views: files, search, settings"
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - Cargo.lock
  - crates/ridge-core/src/lib.rs
  - crates/ridge-core/src/settings.rs
  - apps/ridge-desktop/src/main.rs
  - apps/ridge-desktop/src/panes.rs
  - apps/ridge-desktop/src/views.rs
  - docs/roadmap/01-product-shell.md
test_targets:
  - crates/ridge-core/src/settings.rs
  - apps/ridge-desktop/src/views.rs
---

# M01 views: files, search, settings

## Goal

Give the three IA v3 tool views real, honest functionality against the CHG-019 design: Files browses the real directory tree and opens files into the unified view stack, Search runs a real content search whose results open files, and Settings exposes the product-ux section 4.3 terminal settings bound to a versioned persisted store. Everything is local and truthful - no fake listings, no fabricated state (invariants 3/7).

## Requirements

- `ridge-core::settings` (new module): versioned `Settings` for `product-ux.md` section 4.3 - font size (8-32, default 13), scrollback lines (100-10000, default 2000), terminal font family, default shell, default cwd - with `load`/`save` over raw bytes: missing -> defaults without report; corrupt/unsupported -> defaults plus a surfaced failure string (the same visible-report honesty as section 3.6); save writes pretty versioned JSON. Unit tests cover defaults, clamping ranges, roundtrip and the failure paths.
- Files view (`files` tab): a real recursive tree of the workspace root (process cwd at start), directories expand/collapse in place, clicking a file opens it as a tab whose id is the absolute path (kind `file`), reading its content with a size cap and an honest note when the file cannot be read; a restored tab whose file vanished shows an honest missing state, never a blank (section 4.4). Tab label derives the basename from the path.
- Search view (`search` tab): substring search over the same root, skipping `target/`, `.git/` and hidden directories, capped results; each result opens the file tab. Empty query and no-results are distinct honest states.
- Settings view binds live signals to the store; the store saves next to the layout (`APPDATA/RidgeNext/settings.json`) on close. Font size is applied to newly created terminals when the zgx `TerminalOptions` surface allows it; otherwise the value persists and the roadmap records the apply follow-up.
- Command palette gains `打开 Search 视图`; the existing Files command opens the tree.
- Roadmap M01 status records the increment.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- Runtime smoke: `ridge-desktop.exe` launches and exits 0 under `ZGX_SECONDS`; settings persist across the run.
- `stc verify CHG-022 --run-tests` passes.
