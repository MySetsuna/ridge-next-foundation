---
id: L2-REVIEW-001
level: L2
title: Upstream issue record and architecture review
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - docs/upstream/zgx-adoption.md
  - docs/reviews/m00-architecture-review.md
  - docs/roadmap/00-foundation-and-validation.md
---

# Upstream issue record and architecture review

## Goal

Record the filed upstream zgx issue for the mouse-reporting defect in the compatibility ledger, and prepare the M00 architecture/migration review package (the exit-gate item that needs a human review).

## Requirements

- `docs/upstream/zgx-adoption.md` gains a `zgx-terminal` ledger row pointing at zeronsh/zgx#3633 with the local-main pin and review date.
- `docs/reviews/m00-architecture-review.md` lists the materials (ADR-0001/0002, terminal pipeline, workspace layout, spike evidence), the decisions the reviewer must make, and the open items (mouse defect, dependency pin, terminal IME manual run, GPU measurement) with what closes each.
- Roadmap M00 status points at the review package and the upstream issue.

## Acceptance

- `cargo test --workspace` passes (docs-only change).
- `stc verify CHG-009 --run-tests` passes.
