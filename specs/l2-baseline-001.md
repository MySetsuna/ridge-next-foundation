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
  - stc.cmd
  - crates/ridge-terminal-model/Cargo.toml
  - docs/decisions/ADR-0003-runtime-authority.md
test_targets:
  - crates/ridge-core/src/identity.rs
  - crates/ridge-terminal-model/src/lib.rs
---

# M00.1 repository baseline and toolchain record

## Goal

Complete the local M00.1 foundation baseline: make the workspace format-clean under the pinned stable toolchain, record the exact observed toolchain and dependency baseline, and track M00 roadmap progress.

## Requirements

- `cargo fmt --all -- --check` passes on the pinned stable toolchain.
- Exact observed toolchain, OS and dependency baseline are recorded in `docs/development/build-and-test.md`.
- `docs/roadmap/00-foundation-and-validation.md` accurately records M00.1 local completion and the remaining remote/GitHub protection step.
- The repository-local SpecTree launcher `stc.cmd` resolves its Node runtime at run time and never hard-codes an absolute path. Resolution order: the `STC_NODE` environment variable, then `node.exe` on `PATH`, then the NVM installation root (`NVM_HOME`, the directory containing `nvm.exe`, or `NVM_SYMLINK`), taking the highest installed `v*` version directory under that root. The resolved runtime must report a major version of at least 18. When nothing resolves, the launcher prints every candidate it tried plus the `STC_NODE` remediation hint and exits non-zero, so a broken launcher fails loudly instead of silently.

## Acceptance

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` and `cargo test --workspace` pass.
- `stc.cmd status`, `stc.cmd next` and `stc.cmd verify` start and return SpecTree CLI output on a machine where any previously pinned Node path is absent.
- `stc verify CHG-002 --run-tests` passes.
