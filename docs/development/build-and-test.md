# Build and test

During M00, `zgx` and `zgx-desktop` resolve from the adjacent local zgx `main` checkout at `../zgx` (`D:\Coding\zgx` on this machine). `cargo check`, `cargo build`, `cargo test` and `cargo run -p ridge-desktop` compile local zgx as part of the Ridge build; there is no separate zgx pre-build step. Ensure the adjacent checkout exists (on this machine the `ZgxDailyUpdate` scheduled task keeps it fetched). CI checks out an adjacent `zgx` `main` checkout before running Cargo.

Commands:
```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace --all-targets
cargo test --workspace
cargo run -p ridge-desktop
```

Platform checks:
- Windows: MSVC + VS Build Tools; launch, DPI, IME/TSF, clipboard, dialogs, ConPTY spike.
- macOS: launch, Retina, IME, VoiceOver, native menus.
- Linux: X11/Wayland, IME, clipboard, accessibility; install fontconfig/xkbcommon/DBus dev packages.

Test layers: unit, component, integration, runtime, E2E, soak. CI compile is not interactive runtime verification.

Performance: record idle CPU/wakeups, RSS/private bytes, GPU time, damaged area, p50/p95/p99 frame interval, input-to-visible latency, terminal throughput/memory growth and startup/first useful frame. Compare identical hardware, resolution, scale, build and workload.

## Local SpecTree tooling (2026-12-25)

- `@mysetsuna/spectree` is pinned to `0.4.0` in `package.json` and `package-lock.json`; restore it with `npm.cmd install --ignore-scripts`.
- Use `.\stc.cmd next`, `.\stc.cmd status`, `.\stc.cmd validate` and the other commands documented in `AGENTS.md`. The launcher runs the project-local package and resolves Node.js **at run time**; it hard-codes no absolute path. Resolution order (`stc.cmd`, L2-BASELINE-001 / CHG-038 R-004):
  1. `STC_NODE` environment variable — an explicit override. Set but unusable is a hard failure, because an override that silently fell back would let the wrong runtime run.
  2. `node.exe` on `PATH`.
  3. the NVM installation root — `NVM_HOME` when it holds `nvm.exe`, else the directory containing `nvm.exe`, else `NVM_SYMLINK` (used directly, since it is a junction to the active version rather than a version folder). For a version root the highest numeric `v*\node.exe` wins.
  The chosen runtime must report a major version of at least 18. On failure the launcher prints every candidate it tried plus the `STC_NODE` remediation hint and exits non-zero, so a broken launcher fails loudly instead of silently. This removes the previous hard dependency on `D:\nvm\v24.24.0\node.exe`, which did not exist on this machine and made every `.\stc.cmd` invocation fail with "系统找不到指定的路径".
  Observed on 2026-12-26: candidate 2 resolves to `C:\DevKit\nodejs\node.exe` (`v25.9.0`, nvm symlink at `NVM_SYMLINK`, root `NVM_HOME=C:\DevKit\nvm`).
  The `.cmd` launcher itself is kept (rather than a `.ps1`) to avoid the PowerShell 5.1 script-policy block.
- The launcher does not depend on whichever version `nvm use` currently points at: the `STC_NODE` override and the version gate are both tested, and the NVM-root branch selects the highest installed version rather than the first one enumerated.
- `opencode.json` starts the same local package over MCP stdio with workspace `cwd`. Verify both `opencode mcp list` and an actual SpecTree tool result; a cached tool schema alone is not a successful connection.
- `stc next` is advisory and can select a pending change other than the active lock. Follow the active-lock guard in `AGENTS.md`; never treat a lock conflict as completed work.

## Recorded baseline (2026-12-23)

- Host: Windows 10 Pro 22H2 (`10.0.19045`), `x86_64-pc-windows-msvc`.
- Toolchain: `rust-toolchain.toml` pins channel `stable`, components `rustfmt` and `clippy`, profile `minimal`. Observed `rustc 1.100.1 (20ddd0171 2026-11-25)` and `cargo 1.100.1 (3acc79c0f 2026-11-05)`. Workspace uses `edition = "2024"` and `rust-version = "1.95"`.
- Dependency baseline: workspace crates `ridge-desktop`, `ridge-core` and `ridge-terminal-model` at `0.1.0`; `zgx` and `zgx-desktop` resolve from the adjacent `../zgx` `main` checkout at commit `09144063fa556483ee681b65a718fa723e00abaa` (version `0.4.1`); `Cargo.lock` is committed. See `docs/upstream/zgx-adoption.md`.
- Tooling: Git `2.56.1.windows.2`; Node.js `v24.24.0`; SpecTree CLI `@mysetsuna/spectree@0.4.0` with `testCommand` `cargo test --workspace`.
- Verified on this baseline: `cargo fmt --all -- --check` (stable rustfmt reports ignored unstable options in `rustfmt.toml` as warnings), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets`, `cargo test --workspace` (0 tests), and runtime launch of `target/debug/ridge-desktop.exe` (window title `Ridge Next`, responding, clean stop).
