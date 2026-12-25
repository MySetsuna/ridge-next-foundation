---
id: L2-SHELL-009
level: L2
title: M01 native application menu
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - apps/ridge-desktop/src/main.rs
  - docs/roadmap/01-product-shell.md
---

# M01 native application menu

## Goal

Adopt the progressive-enhancement native menu path settled in `product-ux.md` section 3.1 now that the capability check passed (design-system section 8: `Application::menus(Vec<AppMenu>)` + `WindowContext::on_menu_action`): the shell offers the same command ids as the palette through a native application menu (视图 / 终端 / 工作区 / 面板), so keyboard, palette and native menu are three routes to one action set. What a platform cannot show is left out by zgx with a stderr note - enhancement, never a dependency (the palette and the shared menu component stay the real path).

## Requirements

- `main.rs`: an `app_menus()` builder using `AppMenu`/`AppMenuEntry` with accelerators for the key-table commands (Ctrl+Shift+P palette, Ctrl+, settings, Ctrl+\\ right split); installed via `Application::menus` before run. The palette command closure is shared as `Rc<dyn Fn(&str)>` so the palette and `cx.on_menu_action` dispatch one identical action set (view / terminal / workspace / panel ids - no divergent copies).
- Menu items: 视图 (命令面板, 设置, Files, Search), 终端 (新建终端, 在右侧分割, 在下侧分割), 工作区 (新建未命名工作区, 复制当前为新工作区), 面板 (Commune, Communion, 成员独立 pane, 历史独立 pane).
- Roadmap M01 status records the increment and the platform caveat.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- Runtime smoke: `ridge-desktop.exe` launches and exits 0 under `ZGX_SECONDS`.
- `stc verify CHG-027 --run-tests` passes.
