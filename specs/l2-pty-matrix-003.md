---
id: L2-PTY-MATRIX-003
level: L2
title: Mouse attribution corrected to ConPTY platform limitation
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - docs/terminal/capability-matrix.md
  - docs/development/terminal-spike.md
  - docs/upstream/zgx-adoption.md
  - docs/roadmap/00-foundation-and-validation.md
  - scripts/windows-terminal-matrix.ps1
test_targets:
  - scripts/windows-terminal-matrix.ps1
---

# Mouse attribution corrected to ConPTY platform limitation

## Goal

Replace the earlier "zgx view pointer path FAIL" attribution with the diagnosed truth: Windows 10 ConPTY consumes the client's mouse DECSETs (`ESC[?1000h`/`?1006h`), so the terminal never learns mouse reporting is wanted; zgx's view and `keys::mouse` gating are correct, and a forced-send workaround is unsafe because conhost does not filter inbound reports by client mode. Upstream zeronsh/zgx#3633 was corrected and closed as a platform limitation.

## Requirements

- `docs/terminal/capability-matrix.md`: mouse reporting row becomes DEFERRED with the platform cause; the minimum-matrix summary and exit-gate note reflect3 PASS +1 platform-blocked (exit-gate item stays unchecked).
- `docs/development/terminal-spike.md`: the attribution chain is rewritten with the byte-level evidence (what arrived, what was stripped, forced-send results, unsafe conclusion) and the closed-issue link.
- `docs/upstream/zgx-adoption.md`: ledger row and observed-issue note updated to "closed as platform limitation".
- `docs/roadmap/00-foundation-and-validation.md`: status and exit-gate wording updated.
- `scripts/windows-terminal-matrix.ps1`: Part B failure line names the platform cause (row stays DEFERRED; script still exits non-zero as the known platform-failure record).

## Acceptance

- `cargo test --workspace` passes (docs + script-message change).
- `stc verify CHG-011 --run-tests` passes.
