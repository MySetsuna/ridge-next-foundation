---
id: L2-PRODUCT-DESIGN-001
level: L2
title: Ridge Next product and UX design
status: LOCKED
lifecycle: ACTIVE
parent: L1-PROJECT-001
code_targets:
  - docs/design/product-ux.md
---

# Ridge Next product and UX design

## Goal

Fix the approved product semantics, interaction contracts and design-system authority for the Ridge Next desktop product (M01 shell onward), derived from the old Ridge desktop inventory and the approved D0-D8 / E / R decision rounds plus the Claude Agent Teams tier decision.

## Product semantics (summary)

- Positioning: a native, kernel-authoritative terminal workspace; agents are first-class but never overstep. Core loop: restore workspace -> terminal/edit -> run -> agent collaboration -> durable restore.
- Objects: a single auto layout plus explicitly named workspaces (command-style save/open/recent, no persistent tab strip, new file format, no `.ridge` import); split-tree leaves host a unified view stack where terminal sessions, files, chat and Communion are tab types; the Agent Session Registry is a kernel-owned persistent object; tab drafts are session-scoped; terminal session restore and ACP transcripts belong to kernel/M03.
- Agent three forms: agents the user runs in terminals are plain terminals (no roster); owned ACP sessions render as a chat transcript; explicit Communion renders as one continuous conversation.
- Shell interaction: narrow header; minimal Dock set Files/Search/Settings with git, remote and agent entries entering at their milestones (the Remote panel design is fixed in product-ux section 3.8 for the remote milestone); unified view stack per leaf; single mixed command palette; focus restoration contract; layout persistence with corrupt/unknown-version fallbacks.
- Free drag and dock (product-ux section 3.7): every leaf view — including the three agent views (single ACP chat, Communion, members/history) — is draggable within the split tree with a four-quadrant dock preview; palette commands provide the keyboard equivalent; results persist into the LayoutState structure.
- Commune lifecycle: the registry records agent kind, launch argv, cwd, agent session id and state; capability tiers T0 (record+relaunch) through T4 (ACP) with a T0 fallback and user-defined command templates for unknown agents; history = Ridge records plus official enumeration import (no unofficial file scanning); running records show a loading marker, never reopen as duplicates, and locate or rebuild their view from the members tab; exited records offer an explicit quick-launch that composes resume commands (this replaces the old prohibition on Ridge relaunching brand CLIs; launch is user-triggered, never automatic); closing an agent view never kills its process (only an explicit end-session does), while closing a plain shell tab does.
- Communication: one composer entry over four capability layers (focus-and-type, agent-native side channel, PTY write, ACP multi-connection); delivery states are truthful per channel; every PTY write is preceded by a liveness/ownership check; uncertain delivery is surfaced and never auto-retried.
- Claude Agent Teams: L0 (nested tmux / in-process; on Windows requires a real tmux via MSYS2 or WSL and is recorded as a capability with zero Ridge work) works today; L1 (registry groups team members by process tree, members tab shows the team, the `View teammates` attach command opens as a Ridge pane) is in design scope; L2 is native tmux integration via a tmux control-mode (-CC) client only: a real tmux server owns sessions while Ridge renders panes natively (iTerm2 precedent, documented stable protocol, keeps the tmux ecosystem compatible and is immune to Claude version drift). The CLI shim approach is explicitly rejected as fragile and redundant; session discovery uses read-only real-tmux queries or control-mode events, never command interception. L2 is gated on a bounded control-mode spike (MSYS2 tmux server + -CC attach + native rendering + input round-trip + SIGWINCH on Windows); known integration bugs are fixed on the Ridge side and upstream tmux/control-mode bugs are filed upstream with an adoption-ledger entry. L2 implementation is a separate future change.

## Invariants (normative)

1. UI never owns PTY lifecycle, byte ordering, runtime identity, replay or Remote connections.
2. Ridge never auto-restarts an exited session and never auto-launches or impersonates takeover of externally started agents.
3. Views keep zero state ownership: chat, Communion and terminal surfaces are projections; the UI keeps no Plan copy.
4. Communion exists only by explicit user action; without the explicit Auto-Run switch (default off) a generated Plan never starts executing by itself; sensitive-operation approvals always apply.
5. Simple chat never enters the Communion path; single ACP chat and explicit Communion remain distinct session objects.
6. Delivery honesty: a PTY write reports "written to the terminal" and never a fabricated protocol reply; uncertain delivery is visible and never auto-retried; a protocol transport failure is never blindly retried because the agent may already have executed it.
7. State honesty: panes show real process state (running / exit code / reconnecting / replaying); layout restore never fakes sessions; error and exit banners never disappear silently.
8. Focus restoration after modal or navigation is a contract; background updates never steal focus; global shortcuts stay few and yield to the TUI except Ctrl+Shift+P.
9. No workflow designer, Staff tabs, kanban, standalone task page or general Agent Runtime.
10. No data migration: `.ridge` files, `ridge.theme` and legacy localStorage are not imported; new formats only.

## Design-system authority

Token tables, theme format and component visual specs are defined once in `docs/design/design-system.md`; product behavior, interaction and the key table live in `docs/design/product-ux.md`. This node references both and does not restate their tables. `docs/development/design-system.md` becomes a pointer.

## Acceptance

- `docs/design/README.md`, `docs/design/product-ux.md` and `docs/design/design-system.md` exist and cover D0-D8, E/R and the Claude team-mode tiers, each domain with observable acceptance and a shared assumption list.
- `docs/development/design-system.md` and `docs/roadmap/01-product-shell.md` point at the design body; no second copy of token or rule definitions remains.
- `cargo test --workspace` passes (docs-only change) via `stc verify CHG-015 --run-tests`.
