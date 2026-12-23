# Ridge Next — Native Rust Desktop Foundation

A clean-room foundation for the next Ridge generation. GUI direction: **zgx** (retained-mode Rust GUI). This is an engineering scaffold and minimal UI shell, not a completed Ridge rewrite.

## First run
Requirements: Rust stable 1.95+, Windows MSVC + Visual Studio Build Tools, macOS Xcode CLT, or Linux fontconfig/xkbcommon/D-Bus development packages and pkg-config.

```sh
cargo run -p ridge-desktop
cargo check --workspace --all-targets
cargo test --workspace
```

## Layout
- `apps/ridge-desktop`: zgx desktop entry point.
- `crates/ridge-core`: GUI-independent domain primitives.
- `crates/ridge-terminal-model`: terminal model boundary only.
- `docs/`: architecture, ADRs, governance, zgx adoption, test matrix and roadmap.

## Hard boundaries
1. GUI never owns PTY lifecycle, byte ordering, runtime identity, replay or Remote sessions.
2. Terminal engine, renderer adapter and runtime host are separate.
3. zgx types stay inside desktop/UI adapter crates.
4. Kernel remains the runtime authority; CLI and desktop consume shared contracts.
5. Single ACP chat and explicit Agent Communion remain distinct. Ridge is not an Agent Runtime.
6. No silent dropping of terminal bytes.
7. No push/tag/release/deploy or destructive migration without explicit authorization.

## zgx policy
During M00 development, Ridge builds `zgx` and `zgx-desktop` from the adjacent local zgx checkout at `../zgx` (`D:\Coding\zgx` on this machine), which tracks upstream `main` (observed `0.4.1`, commit `09144063fa556483ee681b65a718fa723e00abaa` on 2026-12-23). `cargo run -p ridge-desktop`, `cargo build` and `cargo check` compile the local zgx crates as part of the Ridge build; do not pre-build zgx separately. Keep all zgx crates on one source line. The local checkout is updated daily outside this repository and is a moving development line, not a release pin: production/release dependencies still require an exact crates.io release or full Git SHA with separate ADR approval. Some dependency patches in zgx's own repository do not automatically flow into path or crates.io consumers. Read `docs/upstream/zgx-adoption.md` before changing dependency strategy.

## First milestone
Follow `docs/roadmap/00-foundation-and-validation.md`. Prove a real Windows native window, IME, Dock/focus behavior and PTY-backed terminal spike before broad implementation.
