# ADR-0001: zgx as native GUI

- Status: Proposed — validation required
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
