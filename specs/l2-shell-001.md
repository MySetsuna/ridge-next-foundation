---
id: L2-SHELL-001
level: L2
title: M01 shell foundation
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - Cargo.toml
  - Cargo.lock
  - crates/ridge-ui/Cargo.toml
  - crates/ridge-ui/src/lib.rs
  - crates/ridge-ui/src/tokens.rs
  - crates/ridge-core/Cargo.toml
  - crates/ridge-core/src/lib.rs
  - crates/ridge-core/src/layout.rs
  - docs/roadmap/01-product-shell.md
  - docs/archive/workspace-spike.md
  - .gitattributes
  - LICENSE
  - opencode.json
  - package.json
  - package-lock.json
  - rust-toolchain.toml
  - rustfmt.toml
  - docs/architecture/system-overview.md
  - docs/design/README.md
  - docs/development/design-system.md
  - docs/governance/README.md
  - docs/governance/change-template.md
test_targets:
  - crates/ridge-core/src/layout.rs
  - crates/ridge-ui/src/tokens.rs
---

# M01 shell foundation

## Goal

Land the UI-free foundation of the M01 product shell: the design-token single source in Rust plus the versioned layout-persistence core, so later zgx presentation code consumes stable business/data APIs. Business logic and the UI presentation layer stay separated because the UI version will keep iterating. This change also executes the M00-review D3 resolution - the first task of M01 - by removing the workspace spike app whose mechanisms are already absorbed into `docs/design/product-ux.md` section 3.7.

## Requirements

- New crate `ridge-ui` with **zero dependencies** (never zgx): a `tokens` module that mirrors `docs/design/design-system.md` section 1 as constants - color, state, terminal (incl. all 16 ANSI entries), space, radius, font, density, motion, focus, chrome, and the `material.*` glass values marked as exploration - plus unit tests asserting scale/ordering invariants (space strictly increasing, motion reduced = 0, ANSI = 16 entries, chrome initial values). The CHG-029 contrast additions mirror design-system section 1: `FG_FAINT = #838c9c` and `ACCENT_FILL` / `ACCENT_FILL_HOVER` / `ACCENT_FILL_ACTIVE = #2f6ae0 / #3a6fd8 / #2b63d9`, with a WCAG contrast unit test asserting faint >= 4.5:1 against canvas/panel/surface/sunken and white on accent fill >= 4.5:1.
- `ridge-core::layout`: a versioned `LayoutState` holding **structure only** (dock item order/selection/visibility/width, split flag, pane ratio, per-pane view-stack tabs with kind `terminal|file|chat|communion` and selection) with the load semantics of `docs/design/product-ux.md` section 3.6: missing file -> default state without a report; corrupt JSON -> default state with the raw bytes surfaced for the required visible report (original file kept); unsupported version -> default state with the raw bytes surfaced for backup; save writes pretty JSON carrying the current version. Unit tests cover every path and prove restore never carries process state. The CHG-018 view-state extensions (singleton panel placement, Communion selected group, history mode, roster prefs) round-trip with `#[serde(default)]` compatibility.
- `ridge-core` keeps its no-GUI-dependency rule; `ridge-ui` stays dependency-free (both enforced in Cargo.toml and checked by the build).
- **D3 teardown executed (CHG-020)**: `apps/ridge-workspace-spike` (app + member entries in the workspace manifests), its Windows smoke script and direct references are removed; the spike evidence document is archived at `docs/archive/workspace-spike.md` (never deleted); the `L2-WORKSPACE-SPIKE-001` spec node is retired; roadmap M01 records the teardown as done and names the next task - zgx capability verification (design-system section 8 assumptions), then the shell chrome.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass **without** the removed spike member.
- `stc verify CHG-020 --run-tests` passes.
- `stc verify CHG-029 --run-tests` passes (contrast token mirror + WCAG unit test).
