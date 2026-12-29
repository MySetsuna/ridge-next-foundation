---
id: L2-SHELL-002
level: L2
title: "M01 data layer: layout extensions and commune domain types"
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - crates/ridge-core/src/layout.rs
  - crates/ridge-core/src/commune.rs
  - crates/ridge-core/src/lib.rs
test_targets:
  - crates/ridge-core/src/layout.rs
  - crates/ridge-core/src/commune.rs
---

# M01 data layer: layout extensions and commune domain types

## Goal

Land the UI-free data layer for M01: the layout-persistence extensions whose semantics are already settled (per-workspace singleton panel placement, Communion selected group, history display mode) and the commune domain types (registry record with group/lead, capability tiers, truthful delivery states) as pure data with tests, so later zgx UI and the future kernel consume stable APIs. Business logic stays out of the presentation layer because the UI version will keep iterating.

## Requirements

- `ridge-core::layout` gains the settled per-workspace view state: singleton panel placement and visibility (Commune, Communion), the Communion selected group, the history display mode (flat / grouped-by-cwd / grouped-by-agent) and roster sort/pin preferences — persisted in `LayoutState`, round-tripping through save/load, still structure-only (no process or session state), with all existing load paths (missing / corrupt / unsupported-version) keeping their product-ux section 3.6 behavior and tests green.
- `ridge-core::commune` (new module) provides the domain types: the agent session record (kind, launch argv, cwd, agent session id, running/exited/unknown state, workspace/pane binding, capability tier, single group membership, lead flag) per product-ux section 7.1; the group record (global, one-to-many membership, non-optional lead field encoding "lead can never be empty") per section 7.7; the capability tier enum T0..T4 per section 7.2; and the truthful delivery-state types per section 7.5 (protocol: delivered / rejected / transport-failed-may-have-executed; injection: written-unknown; uncertain tri-state with no auto-retry) with doc comments carrying the honesty rules.
- Pure data only: no zgx, no I/O, no storage engine — `ridge-core` keeps its no-GUI-dependency rule; storage and kernel wiring are later changes.
- Tests cover serde roundtrips, the one-to-many invariant (an agent has at most one group), lead non-emptiness at the type level, tier ordering, and delivery-state distinctness.

## Acceptance

- `cargo test -p ridge-core`, `cargo clippy -p ridge-core --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- `stc verify CHG-018 --run-tests` passes.
