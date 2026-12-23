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
---

# M01 shell foundation

## Goal

Land the UI-free foundation of the M01 product shell: the design-token single source in Rust plus the versioned layout-persistence core, so later zgx presentation code consumes stable business/data APIs. Business logic and the UI presentation layer stay separated because the UI version will keep iterating.

## Requirements

- New crate `ridge-ui` with **zero dependencies** (never zgx): a `tokens` module that mirrors `docs/design/design-system.md` section 1 as constants — color, state, terminal (incl. all 16 ANSI entries), space, radius, font, density, motion, focus, chrome, and the `material.*` glass values marked as exploration — plus unit tests asserting scale/ordering invariants (space strictly increasing, motion reduced = 0, ANSI = 16 entries, chrome initial values).
- `ridge-core::layout`: a versioned `LayoutState` holding **structure only** (dock item order/selection/visibility/width, split flag, pane ratio, per-pane view-stack tabs with kind `terminal|file|chat|communion` and selection) with the load semantics of `docs/design/product-ux.md` section 3.6: missing file -> default state without a report; corrupt JSON -> default state with the raw bytes surfaced for the required visible report (original file kept); unsupported version -> default state with the raw bytes surfaced for backup; save writes pretty JSON carrying the current version. Unit tests cover every path and prove restore never carries process state.
- `ridge-core` keeps its no-GUI-dependency rule; `ridge-ui` stays dependency-free (both enforced in Cargo.toml and checked by the build).
- Roadmap M01 records this increment and names the next task: the workspace-spike teardown decision (review D3 resolution).

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- `stc verify CHG-014 --run-tests` passes.
