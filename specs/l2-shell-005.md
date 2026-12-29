---
id: L2-SHELL-005
level: L2
title: M01 remote slide-over
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - apps/ridge-desktop/src/main.rs
  - apps/ridge-desktop/src/remote.rs
  - apps/ridge-desktop/src/panes.rs
  - docs/roadmap/01-product-shell.md
  - apps/ridge-desktop/Cargo.toml
  - crates/ridge-kernel/Cargo.toml
  - crates/ridge-kernel/src/lib.rs
  - crates/ridge-kernel/src/cloud.rs
  - crates/ridge-kernel/src/signaling.rs
  - crates/ridge-kernel/src/e2ee.rs
  - crates/ridge-kernel/src/rtc.rs
  - crates/ridge-kernel/src/bridge.rs
  - crates/ridge-kernel/src/controller.rs
  - crates/ridge-kernel/src/pty.rs
  - crates/ridge-kernel/src/session.rs
  - crates/ridge-kernel/src/discovery.rs
  - apps/ridge-cli/Cargo.toml
  - apps/ridge-cli/src/main.rs
  - Cargo.lock
  - crates/ridge-kernel/src/share.rs
  - crates/ridge-kernel/src/lan.rs
  - crates/ridge-kernel/src/remote_view.rs
  - crates/ridge-kernel/src/wss.rs
  - apps/ridge-web-controller/Cargo.toml
  - apps/ridge-web-controller/src/lib.rs
  - apps/ridge-web-controller/src/ui.rs
  - apps/ridge-web-controller/src/terminal.rs
  - apps/ridge-web-controller/src/net.rs
  - Cargo.toml
test_targets:
  - crates/ridge-kernel/src/cloud.rs
  - crates/ridge-kernel/src/signaling.rs
  - crates/ridge-kernel/src/e2ee.rs
  - crates/ridge-kernel/src/rtc.rs
  - crates/ridge-kernel/src/bridge.rs
  - crates/ridge-kernel/src/controller.rs
  - crates/ridge-kernel/src/pty.rs
  - crates/ridge-kernel/src/session.rs
  - crates/ridge-kernel/src/discovery.rs
  - apps/ridge-cli/src/main.rs
  - crates/ridge-kernel/src/share.rs
  - crates/ridge-kernel/src/lan.rs
  - crates/ridge-kernel/src/remote_view.rs
  - crates/ridge-kernel/src/wss.rs
  - apps/ridge-web-controller/src/lib.rs
  - apps/ridge-web-controller/src/terminal.rs
  - apps/ridge-web-controller/src/net.rs
---

# M01 remote slide-over

## Goal

Implement the settled Remote presentation (`product-ux.md` §3.8, CHG-019): the account avatar menu opens a right-side slide-over - no view switch, single instance, two tabs (connect / accept) - carrying the outbound quick form with grouped device sections and the inbound dual gates with QR enrollment, authorized devices and live connections. Every state is honest: with no gateway service yet, preferences are labeled as preferences, service status reads "not running", device and connection groups show their empty states, and pressing connect reports the boundary instead of faking a session (invariants 1/3/7).

## Requirements

- `remote.rs` builds the slide-over: 408px right-side panel anchored under the header, rounded left corners, glass backdrop, a `接入 | 被接入` segmented control sharing one chrome, close button; `Escape` closes it while open (the panel never steals the workspace view).
- Avatar menu entries `远程 · 接入（出站）▸` / `远程 · 被接入（入站）▸` open the panel on the matching tab (replacing the placeholder prints).
- Connect tab: one-line quick form (address + 6-digit TOTP + connect), the folded `高级向导 ▸` four-step outline, `我的设备` and `分享给我的` group headers each with an honest empty state (cross-user group keeps its tint), and the `host ≠ SSH · 断开 ≠ 杀` note. Connect reports the §3.8 boundary (kernel/RTP1 owns transport) instead of fabricating a connection.
- Accept tab, main-to-secondary per §3.8: the two independent gates (LAN / public) as preference switches each paired with an honest service-status line ("服务未运行（remote 增量前）"), TOTP QR enrollment block labeled as generated at enrollment time (no fake QR/code), authorized-devices group and live-connections group with honest empty states, plus the `controller_id` / epoch notes.
- Gate preferences are session-scoped in this increment; persistence lands with the gateway service (documented in code and roadmap).
- Roadmap M01 status records the increment.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- Runtime smoke: `ridge-desktop.exe` launches and exits 0 under `ZGX_SECONDS`.
- `stc verify CHG-023 --run-tests` passes.
