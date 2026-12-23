---
id: L2-BASELINE-001
level: L2
title: M00.1 repository baseline and toolchain record
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - crates/ridge-core/src/lib.rs
  - crates/ridge-core/src/events.rs
  - crates/ridge-core/src/identity.rs
  - crates/ridge-terminal-model/src/lib.rs
  - docs/development/build-and-test.md
  - docs/roadmap/00-foundation-and-validation.md
---

# M00.1 repository baseline and toolchain record

## Goal

Complete the local M00.1 foundation baseline: make the workspace format-clean under the pinned stable toolchain, record the exact observed toolchain and dependency baseline, and track M00 roadmap progress.

## Requirements

- `cargo fmt --all -- --check` passes on the pinned stable toolchain.
- Exact observed toolchain, OS and dependency baseline are recorded in `docs/development/build-and-test.md`.
- `docs/roadmap/00-foundation-and-validation.md` accurately records M00.1 local completion and the remaining remote/GitHub protection step.

## Acceptance

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` and `cargo test --workspace` pass.
- `stc verify CHG-002 --run-tests` passes.
