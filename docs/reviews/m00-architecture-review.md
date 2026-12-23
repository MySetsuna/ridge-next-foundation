# M00 architecture and migration review

Status: **reviewed — Accepted with actions** (exit-gate item `Architecture and
migration plan reviewed`). Prepared 2026-12-23; reviewed 2026-12-23 by the
Ridge Next owner; outcome recorded below. Recorded via CHG-013.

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
4. `docs/terminal/capability-matrix.md` — minimum matrix result **4/4 PASS**,
   mouse reporting passing with Windows Terminal conpty.dll supplied
   (CHG-012; without the DLL it is DEFERRED by the Win10 ConPTY platform
   limitation — see the corrected diagnosis in `terminal-spike.md`).
5. `docs/roadmap/00-foundation-and-validation.md` — exit gate state.
6. Code: `apps/ridge-compat-probe`, `apps/ridge-workspace-spike`,
   `apps/ridge-terminal-spike`, `bench/ridge-engine-bench` — all development
   spikes, none wired into `ridge-desktop`.

## Decisions the reviewer must make

| # | Decision | Options / current lean | Resolution (2026-12-23) |
|---|---|---|---|
| D1 | Keep zgx as primary native GUI? (ADR-0001) | Accepted on evidence; confirm or send back | **Accepted** — M00.5 evidence confirmed; ADR-0001 conditions unchanged |
| D2 | Accept the terminal boundary (ADR-0002) as the M01 contract: runtime host owns PTY/session/replay, engine owns VT state, renderer owns paint? | lean: confirm | **Confirmed** as the M01 contract |
| D3 | Keep the three spike apps in-tree for M01, or drop any? | lean: keep probe + terminal spike (they back the matrix), revisit workspace spike | **Keep all three until M01**; the workspace-spike teardown decision is M01's first task (mechanism already absorbed into `docs/design/product-ux.md`) |
| D4 | Mouse-reporting defect ([zeronsh/zgx#3633](https://github.com/zeronsh/zgx/issues/3633)): block M01 terminal work until fixed, or proceed with it as a known gap? | lean: proceed, track in ledger | **Resolved by CHG-012** — WT conpty.dll + OpenConsole.exe supplied to the matrix, A/B verified, 4/4 PASS; no longer a gap |
| D5 | Dependency pin timing: stay on local `main` through M00 (decided 2026-12-23), pin at release — confirm the trigger for opening the pin change | lean: confirm | **Confirmed**; trigger = release-prep change start (action5 below) |
| D6 | Migration stance: no old-Ridge code migration in M00 holds for M01 too? Old code stays reference-only (`D:\Coding\ridge`, push disabled) | lean: confirm | **Confirmed** for M01 |

## Open items and what closes each

| Item | State | Closes when |
|---|---|---|
| Mouse reporting | **Resolved by CHG-012**: WT conpty.dll + OpenConsole.exe supplied to the matrix script (`-ConptyDir`), A/B verified on this host, 4/4 PASS; Win11 unchanged via the loader's OS fallback; upstream #3633 closed with the corrected platform diagnosis | closed 2026-12-23 |
| Terminal IME commit | NOT TESTED | one watched manual run recorded in `terminal-spike.md` (action 1) |
| DPI live transition (100→150%) | FAIL, not yet filed upstream | minimal standalone repro filed, then fixed or accepted as limitation (action 2) |
| GPU time / frame-pacing outliers | measured p50/p95; p99 multi-second outliers unexplained, GPU ms not captured | follow-up measurement with `ZGX_PROFILE=1` phases (action 3) |
| Dependency pin | deferred by decision | release-prep change pins crates.io `=x.y.z` or full SHA with its own ADR (action 5) |
| CJK glyph rasterization | cell widths proven, pixels not | screenshot check added to the matrix (action 4) |

## Outcome

```text
Review date: 2026-12-23
Reviewer: Ridge Next owner
Outcome: Accepted with actions
Actions:
1. Watched terminal-IME manual run recorded in terminal-spike.md — owner: Ridge Next owner, due: before M01 start
2. DPI live-transition minimal repro filed upstream — owner: Ridge Next owner, due: during M01
3. GPU p99 follow-up measurement (ZGX_PROFILE=1 phases) — owner: Ridge Next owner, due: during M01
4. CJK pixel screenshot check added to the matrix — owner: Ridge Next owner, due: during M01
5. Dependency pin (crates.io =x.y.z or full SHA + its own ADR) — owner: Ridge Next owner, due: release-prep change start
```

Decisions: D1 Accepted (zgx primary, ADR-0001 conditions unchanged); D2
confirmed as the M01 terminal contract; D3 keeps all three spike apps until
M01 with the workspace-spike teardown decided as M01's first task; D4 resolved
by CHG-012 (WT conpty.dll, matrix 4/4 PASS); D5 confirmed with the pin
trigger at release-prep change start; D6 confirmed — no old-Ridge code
migration in M01 either.

The roadmap exit-gate items `Architecture and migration plan reviewed` and
`Dependency strategy reproducible` are ticked together with this outcome
(the latter with its recorded condition: strategy and toolchain baseline are
reproducible today; the pin itself lands at release prep per action 5).
