---
id: L2-PTY-MATRIX-002
level: L2
title: Matrix mouse attribution fix
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - scripts/windows-terminal-matrix.ps1
  - docs/development/terminal-spike.md
  - docs/terminal/capability-matrix.md
test_targets:
  - scripts/windows-terminal-matrix.ps1
---

# Matrix mouse attribution fix

## Goal

Make the mouse-reporting FAIL in the M00 minimum matrix airtight: the test child must flush its `ESC[?1000h` mode-enable write, and the recorded attribution must include the output-direction proof that the mode-enable reached the application (child writes a title change the spike prints) before the click produced no input bytes.

## Requirements

- `scripts/windows-terminal-matrix.ps1` flushes the child's mode-enable write to the ConPTY.
- `docs/development/terminal-spike.md` records the full attribution chain: engine encoding PASS (upstream conformance + vt_corpus), ConPTY input forwarding PASS (programmatic `ESC [ M` injection reached the child as `20 24 25`), output direction PASS (child title change printed by the spike proves the flushed mode-enable reached the app), view pointer path FAIL (verified-foreground click produces no input).
- Re-run the matrix script: selection/copy PASS, mouse reporting FAIL reproduced with the flushed child.

## Acceptance

- `cargo test --workspace` passes (unchanged code paths).
- `pwsh -File scripts/windows-terminal-matrix.ps1` reproduces selection PASS + mouse FAIL with the flushed child.
- `stc verify CHG-008 --run-tests` passes.
