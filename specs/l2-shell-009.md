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

Record the capability verification and the product decision on the native menu surface (`product-ux.md` section 3.1 progressive enhancement, design-system section 8): `Application::menus(Vec<AppMenu>)` and `WindowContext::on_menu_action` exist and were exercised, but the product **rejects the native menu bar** - the header is entirely self-drawn (user decision, CHG-030) - so the menu model, its accelerator table and the menu-action routing are removed from the shell. The command palette and the shared rendered menu component remain the only menu surfaces; `show_context_menu` stays a future right-click candidate.

## Requirements

- Native menu bar code removed from `main.rs` (`app_menus`, `Application::menus`, `on_menu_action`); the palette keeps the shared `Rc<dyn Fn(&str)>` action set as its single source (no divergent copies).
- The palette command list and the `Ctrl+Shift+P` / `Ctrl+K` / `Ctrl+,` / `Ctrl+\` key table remain the keyboard and rendered-menu routes (product-ux sections 3.5/4.2).
- Roadmap M01 status records the rejection and the retained capability note.

## Acceptance

- `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo check --workspace --all-targets` pass.
- Runtime smoke: `ridge-desktop.exe` launches and exits 0 under `ZGX_SECONDS` (no native menu bar in the window).
- `stc verify CHG-030 --run-tests` passes.
