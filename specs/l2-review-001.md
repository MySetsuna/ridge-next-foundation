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
  - docs/reviews/prototype-visual-critique-001.md
---

# Upstream issue record and architecture review

## Goal

Record the filed upstream zgx issue for the mouse-reporting defect in the compatibility ledger, and record the human M00 architecture/migration review outcome so the exit-gate item can be judged.

## Requirements

- `docs/upstream/zgx-adoption.md` keeps the `zgx-terminal` ledger row (zeronsh/zgx#3633 with the corrected ConPTY platform diagnosis, closed) and the CHG-012 conpty.dll resolved-by note.
- `docs/reviews/m00-architecture-review.md` records the review outcome: date, reviewer, `Accepted with actions`, the per-decision resolutions (D1 Accepted; D2/D5/D6 confirmed; D3 keeps all three spike apps until M01 with the workspace-spike teardown decision as M01's first task; D4 resolved by CHG-012 supplying Windows Terminal conpty.dll, minimum matrix 4/4 PASS), and the actions list with owners and dates.
- The same review file's stale pre-CHG-012 rows are corrected: materials item 4 and open item 1 no longer say 3/4 FAIL / issue merely filed.
- `docs/roadmap/00-foundation-and-validation.md` ticks `Architecture and migration plan reviewed`, and ticks `Dependency strategy reproducible` with its recorded condition (strategy and toolchain baseline recorded; the pin itself is a release-prep action with owner and date).
- Actions carry owner and dates: watched terminal-IME manual run (before M01 start), DPI live-transition minimal repro filed upstream, GPU p99 follow-up with `ZGX_PROFILE=1`, CJK screenshot check added to the matrix (all during M01), dependency pin at release-prep change start.

## Requirements (continued)

- `docs/reviews/prototype-visual-critique-001.md` records the CHG-029 design critique: the five-lens review of prototype v3.11 against design-system, the four user rulings (glass kept per CHG-016, design-system as the authority, contrast tokens changed via CHG, product-canvas scope), the material/type/spacing/contrast rules, the per-frame prototype modification checklist, the acceptance assertions and the evidence (contrast math, DOM probes, screenshot set).

## Acceptance

- `cargo test --workspace` passes (docs-only change).
- `stc verify CHG-013 --run-tests` passes.
