# M00 architecture and migration review

Status: **package ready, review pending** (exit-gate item `Architecture and
migration plan reviewed`). Prepared 2026-12-23; reviewer: the Ridge Next
owner. Record the outcome (Accepted / Accepted-with-actions / Rejected) and
the date in this file when the review happens.

## Why this review exists

M00 may only hand over to M01 once the architecture and migration plan have
been looked at by a person, not just by tests. Everything below is already
merged; the review decides whether it is the right shape.

## Materials to read (in order)

1. `docs/architecture/terminal-pipeline.md` + `docs/decisions/ADR-0002-terminal-boundary.md`
   — three owners (runtime host / terminal engine / renderer), no zgx types in
   domain crates, PTY bytes never silently dropped.
2. `docs/decisions/ADR-0001-zgx-as-native-gui.md` — status **Accepted**
   (M00.5 evidence) with conditions: release pin before ship, open items below.
3. `docs/development/windows-zgx-compat.md`, `workspace-spike.md`,
   `terminal-spike.md`, `term-benchmark.md` — what actually ran and passed.
4. `docs/terminal/capability-matrix.md` — minimum matrix result **3/4**,
   mouse reporting FAIL.
5. `docs/roadmap/00-foundation-and-validation.md` — exit gate state.
6. Code: `apps/ridge-compat-probe`, `apps/ridge-workspace-spike`,
   `apps/ridge-terminal-spike`, `bench/ridge-engine-bench` — all development
   spikes, none wired into `ridge-desktop`.

## Decisions the reviewer must make

| # | Decision | Options / current lean |
|---|---|---|
| D1 | Keep zgx as primary native GUI? (ADR-0001) | Accepted on evidence; confirm or send back |
| D2 | Accept the terminal boundary (ADR-0002) as the M01 contract: runtime host owns PTY/session/replay, engine owns VT state, renderer owns paint? | lean: confirm |
| D3 | Keep the three spike apps in-tree for M01, or drop any? | lean: keep probe + terminal spike (they back the matrix), revisit workspace spike |
| D4 | Mouse-reporting defect ([zeronsh/zgx#3633](https://github.com/zeronsh/zgx/issues/3633)): block M01 terminal work until fixed, or proceed with it as a known gap? | lean: proceed, track in ledger |
| D5 | Dependency pin timing: stay on local `main` through M00 (decided 2026-12-23), pin at release — confirm the trigger for opening the pin change | lean: confirm |
| D6 | Migration stance: no old-Ridge code migration in M00 holds for M01 too? Old code stays reference-only (`D:\Coding\ridge`, push disabled) | lean: confirm |

## Open items and what closes each

| Item | State | Closes when |
|---|---|---|
| Mouse reporting (zgx view pointer path) | FAIL, upstream [zeronsh/zgx#3633](https://github.com/zeronsh/zgx/issues/3633) filed | upstream fix lands on the pinned line, matrix Part B passes |
| Terminal IME commit | NOT TESTED | one watched manual run recorded in `terminal-spike.md` |
| DPI live transition (100→150%) | FAIL, not yet filed upstream | minimal standalone repro filed, then fixed or accepted as limitation |
| GPU time / frame-pacing outliers | measured p50/p95; p99 multi-second outliers unexplained, GPU ms not captured | follow-up measurement with `ZGX_PROFILE=1` phases |
| Dependency pin | deferred by decision | release-prep change pins crates.io `=x.y.z` or full SHA with its own ADR |
| CJK glyph rasterization | cell widths proven, pixels not | screenshot check added to the matrix |

## How to record the outcome

Append here:

```text
Review date: <date>
Reviewer: <who>
Outcome: Accepted | Accepted with actions | Rejected
Actions: <list with owners>
```

Then tick the roadmap exit-gate item only if the outcome is Accepted or
Accepted with actions whose owners and dates are written down.
