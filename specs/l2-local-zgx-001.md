---
id: L2-LOCAL-ZGX-001
level: L2
title: Local zgx main development integration
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - apps/ridge-desktop/Cargo.toml
  - apps/ridge-desktop/src/main.rs
  - Cargo.toml
  - Cargo.lock
  - README.md
  - AGENTS.md
  - .github/workflows/ci.yml
  - docs/development/build-and-test.md
  - docs/decisions/ADR-0001-zgx-as-native-gui.md
  - docs/upstream/zgx-adoption.md
  - docs/roadmap/00-foundation-and-validation.md
  - docs/architecture/workspace-layout.md
test_targets:
  - scripts/windows-zgx-compat.ps1
---

# Local zgx main development integration

## Goal

During M00 development, Ridge builds its desktop entry point against the adjacent local zgx checkout at `../zgx` (`D:\Coding\zgx` on this machine) tracking `main`, so framework issues can be reproduced and improvements tested without a separate zgx build step.

## Requirements

- `apps/ridge-desktop` consumes `zgx` and `zgx-desktop` from the adjacent local zgx main checkout through Cargo path dependencies.
- Building or running Ridge compiles the local zgx crates as part of the Ridge build; no separate pre-build of zgx is required.
- Documentation consistently records the development integration, the observed zgx revision/version baseline, and the release-time requirement to replace moving `main` with a reproducible pin under ADR approval.
- CI checks out an adjacent zgx main checkout so a fresh CI workspace can resolve the same path dependencies.

## Acceptance

- `cargo check --workspace --all-targets` succeeds against the local zgx main checkout.
- `cargo test --workspace` succeeds.
- `stc verify CHG-001 --run-tests` passes.
