# ADR-0001: zgx as native GUI

- Status: Accepted (M00.5 validation on 2026-12-23; release pin still required)
- Date: 2026-12-23

## Context
Ridge Next needs a native Rust desktop workspace with panels, terminals, file views, ACP chat and explicit Communion. The project is willing to maintain a young framework and contribute generic improvements upstream.

## Decision
Use zgx provisionally as primary native GUI. This is not proof of production suitability. During M00 validation, build `zgx` and `zgx-desktop` from the adjacent local zgx checkout tracking upstream `main` (observed `0.4.1`, commit `09144063fa556483ee681b65a718fa723e00abaa` on 2026-12-23), so Ridge and local zgx compile together and framework fixes can be exercised directly. This is a development source, not a production pin. Before release, pin all zgx crates to the same published release or an exact full Git SHA with separate approval/ADR; never mix release lines. Add `zgx-components` only after API/accessibility review.

## Alternatives
- egui/eframe: mature immediate-mode ecosystem, useful for tools and inspectors.
- GPUI: retained UI alternative with its own ecosystem/maintenance tradeoffs.
- Tauri/WebView: keeps web UI, not the desired all-Rust native direction.
- Custom wgpu UI: maximum control and maximum maintenance burden.

## Consequences
Fine-grained retained UI and integrated text/layout/GPU foundation, balanced against API churn, platform gaps and upstream patch management. Keep zgx types out of domain/runtime crates. Local zgx `main` is a moving, daily-updated development line; record its commit in compatibility evidence and replace it with a reproducible pin before release. zgx's own dependency patches do not flow into Ridge automatically.

## Revisit if
Critical Ridge features require invasive fork changes, Windows reliability is inadequate, maintenance cost becomes disproportionate, or measured performance misses targets.

## M00.5 validation result (2026-12-23)

Evidence in `docs/development/term-benchmark.md` (commands:
`cargo run --release --manifest-path bench/ridge-engine-bench/Cargo.toml`,
`pwsh -File scripts/windows-term-benchmark.ps1 -WithFramepace -WithLatency`):

- **Engine throughput**: the same8 MiB VT stream through old `ridge-term` vs the
  zgx/alacritty engine — median 2.9 MB/s vs 127.1 MB/s (**~44x**, observed
  33–48x across runs), with the old engine allocating ~566 MiB cumulatively vs
  19 MiB (peak 9.7 MiB vs 18.8 MiB).
- **Runtime**: `ridge-terminal-spike` during a 50,000-line flood — 7.3% of one
  core, peak RSS 127 MiB / private 147 MiB, zero unresponsive samples, clean
  exit 0.
- **Frame pacing**: 60 Hz display, p50 16.8 ms (one refresh), p95 33.4 ms
  (matches the workload's own ~33 ms cadence); multi-second p99/max outliers
  are unexplained and remain a follow-up item.
- **Input latency**: keystroke → composed screen pixels, median 20.8 ms, p90
  29.5 ms (GDI read-back; scan-out adds up to one refresh).

Decision: **Accepted** — zgx stays the primary native GUI. Conditions carried
forward: pin all zgx crates to one published release or full Git SHA before
release (local `main` remains a moving development line); treat the old
engine's allocation churn, the frame-pacing outliers and the unmeasured GPU
time/old-runtime comparison as open items; keep zgx types out of domain and
runtime crates. Revisit if a later measurement or platform gap fails the
conditions above.
