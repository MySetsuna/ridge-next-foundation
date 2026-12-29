---
id: L2-PERF-001
level: L2
title: M00.5 performance comparison
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - .gitignore
  - Cargo.toml
  - Cargo.lock
  - bench/ridge-engine-bench/Cargo.toml
  - bench/ridge-engine-bench/Cargo.lock
  - bench/ridge-engine-bench/src/main.rs
  - scripts/windows-term-benchmark.ps1
  - docs/development/term-benchmark.md
  - docs/decisions/ADR-0001-zgx-as-native-gui.md
  - docs/roadmap/00-foundation-and-validation.md
test_targets:
  - scripts/windows-term-benchmark.ps1
---

# M00.5 performance comparison

## Goal

Compare the same terminal workloads against the existing Ridge-term engine and the zgx/alacritty terminal engine, measure CPU/memory/throughput plus runtime resources, frame pacing and input latency for the zgx terminal spike, and update ADR-0001 to Accepted or Rejected with evidence.

## Requirements

- A standalone benchmark crate (`bench/ridge-engine-bench`, its own workspace so the main workspace never depends on the old checkout) feeds one deterministic VT byte stream into old `ridge-term` (path dep, `default-features = false`) and into a zgx `Session::replay` (the alacritty_terminal-based engine), reporting wall time, MB/s and allocation peaks per engine.
- A Windows benchmark script runs the engine bench, then samples CPU/working-set/private bytes of `ridge-terminal-spike` during a sustained-output run and prints machine-readable evidence.
- Frame pacing (zgx `windows_framepace.py`) and input latency (zgx `windows_latency_probe.py`) are run against the terminal spike where the tools are available; results and any gaps (old Ridge runtime is a WASM/webview path) are recorded in `docs/development/term-benchmark.md`.
- ADR-0001 status moves from Proposed to Accepted or Rejected based on the measurements; roadmap M00.5 and the exit gate reflect the evidence.
- `.gitignore` ignores the benchmark crate's own `target/` directory.

## Acceptance

- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass.
- `cargo run --release --manifest-path bench/ridge-engine-bench/Cargo.toml` prints comparable BENCH lines for both engines.
- `pwsh -File scripts/windows-term-benchmark.ps1` passes and prints captured evidence.
- `stc verify CHG-006 --run-tests` passes.
