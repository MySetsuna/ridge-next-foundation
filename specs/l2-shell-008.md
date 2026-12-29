---
id: L2-SHELL-008
level: L2
title: M01 startup splash
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - apps/ridge-desktop/src/main.rs
  - apps/ridge-desktop/src/splash.rs
  - docs/roadmap/01-product-shell.md
test_targets:
  - apps/ridge-desktop/src/splash.rs
---

# M01 startup splash

## Goal

Implement the settled startup sequence (`design-system.md` section 5.1, CHG-019): about 1.45 seconds of dial ring + three mountain ridges + prompt row + the nineteen-stroke signature wordmark drawing in sync (strokes and ridges start together around 190/175ms, single stroke 70ms, wordmark done around 0.8s), no residual decoration points, then the shell appears. The geometry and timings are taken from the approved prototype F1 (viewBoxes, per-stroke delays, group transforms, gradients); the white-dot fix is structural - a stroke is not drawn at all before its start, so the round dash cap can never bleed a dot.

## Requirements

- `splash.rs`: embeds the prototype geometry (dial circle, three ridge polylines with their horizontal gradient stops, rule, chevron, caret, the 19 wordmark strokes with per-stroke delay/duration/width/opacity and their nested translate/skew transforms), flattens SVG path data (M/L/C; the i-tittle arc is pre-converted to cubics) into polylines once (OnceLock), and draws a frame into a zgx `Canvas` from the reactive elapsed-millisecond signal: dash-pattern progressive strokes with round caps, cubic-bezier(0.2,0,0,1) easing, caret blink at 1100ms, caption fade at 1025/225ms as reactive-opacity text. The overlay fills with the canvas color and covers the shell until done.
- `main.rs`: an elapsed signal driven by a 16ms ticker task until `SPLASH_MS` (1450), then the splash unmounts; under the system reduced-motion preference the splash is skipped entirely (`Themes::of(&ui.runtime).system_preferences().reduced_motion`). The overlay mounts last so it paints above the shell; keyboard focus is unaffected.
- Roadmap M01 status records the increment.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- Runtime smoke: `ridge-desktop.exe` shows the splash, exits 0 under `ZGX_SECONDS` (>= 3s covers the sequence).
- `stc verify CHG-026 --run-tests` passes.
