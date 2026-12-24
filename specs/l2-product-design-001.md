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
- Three-layer separation: panel view state (placement, visibility, Communion selected group, history display mode) is per-workspace and lives in that workspace's LayoutState; Communion sessions are per-group (never per-workspace); registry data (members, history, groups, lead, per-member sessions) is one global copy shared across workspaces.
- Objects: a single auto layout plus explicitly named workspaces (command-style save/open/recent, no persistent tab strip, new file format, no `.ridge` import); each workspace = its own layout plus its own terminal panes, and a terminal pane may move between workspaces via context menu or drag (kernel re-binds process ownership; UI only initiates); split-tree leaves host a unified view stack; tab drafts are session-scoped.
- Singleton agent panels: only Commune and Communion are singleton panels, entered exclusively through the header dropdown pill (show/hide toggle per workspace: first open -> default left column leaf, placed before -> remembered position, shown -> focus jump, again -> hide with data intact). The left rail never carries agent entries (minimal set Files/Search/Settings stands).
- Members and chat: a member = one registry agent record with a 1:1 direct session and a locatable terminal pane; "single ACP chat" means the 1:1 connection type, not cardinality. Member chat is embedded in the Commune panel as collapsible member cards (collapsed = name/location/latest message/quick-send; expanded = full transcript + composer + locate button); cards are not individually draggable. The chat channel degrades by capability tier: T4 speaks the protocol, T0-T3 fall back to PTY injection with truthful delivery states.
- Commune panel (singleton, default left column): roster (running with loading marker, never reopened as duplicates, locate/rebuild view) + history with a three-mode display toggle (flat / grouped by cwd / grouped by agent, remembered as panel view state) + group cards (lead badge, group quick-send box, jump-to-Communion entry) + member cards.
- Grouping and lead: groups are global objects (not workspace-scoped); membership is one-to-many with no cross-group member and no cross-group lead; members start ungrouped and grouping is an explicit action; lead is created invisibly at the instant of grouping (first/focused member, zero computation, imperceptible), can never be empty, and is changed only by an explicit reselect; the registry gains group and lead fields. When the lead is offline, dispatch is disabled with a visible notice and never silently redirected to another member; succession is the explicit reselect action; frozen in-flight tasks keep displaying their last known state. Group-context fan-out must carry the group ledger context (no unfrozen side channels). The former "groups deferred" stance is revoked - design is settled now, implementation phases via E-series then M03.
- Team workflow (settled, CHG-017): a group task flows as - (1) group quick-send delivers the objective to the lead's prompt; (2) the lead's reply is projected as a Plan (UI keeps no Plan copy); (3) the review stop - the user approves the member-by-task assignment, editable, default paused here (this is where Auto-Run default-off lands); (4) on confirm Ridge delivers the approved subtasks to the members' existing sessions (frozen group revision, idempotency keys, online eligibility, exact binding - inherited from the previously built kernel mechanisms); (5) receipts and real terminal states stream back into that group's Communion event stream; (6) an explicit submit-to-lead action yields the lead's LeadFinal. Dispatch is never orchestration: Ridge never generates, edits or decides the assignment (orchestration intelligence = the lead's plan plus user approval) but does execute delivery of the approved structure. Plan representation degrades by capability: a lead with tool ability submits a structured assignment via ridge_submit_plan; a talk-only lead gets its text projected into a hand-filled member-by-task review table - no AI parsing of lead text. Three dispatch actions stay distinct and never substitute for each other: send objective to lead, deliver approved assignments, broadcast/assign to selected members (<=32 targets, frozen and idempotent).
- Communion: the panel is a singleton while sessions are per-group (one per group); the panel has two layers (group list with per-group status and empty-state dispatch entry; event stream of the selected group); selected group is remembered per workspace.
- Commune lifecycle: capability tiers T0 (record+relaunch) through T4 (ACP) with a T0 fallback and user-defined command templates; history = Ridge records plus official enumeration import (no unofficial file scanning); exited records offer explicit quick-launch composing resume commands (launch is user-triggered, never automatic); closing an agent view never kills its process while closing a plain shell tab does.
- Communication: one composer entry over four capability layers (focus-and-type, agent-native side channel, PTY write, ACP multi-connection); delivery states are truthful per channel; every PTY write is preceded by a liveness/ownership check; uncertain delivery is surfaced and never auto-retried.
- Claude Agent Teams: L0 nested tmux works today; L1 process-tree grouping in the members view is in design scope; L2 is native tmux integration via a control-mode (-CC) client only, gated on a bounded Windows spike; the CLI shim approach is rejected as fragile and redundant.
- Design system: token naming follows the design-system rules; the glass material layer `material.*` is settled (blur 8/20/40, chrome surface opacity .62, terminal deep-translucent .92 readability-first, accent tint, edge highlights, shadow) with usage boundary chrome-glass vs terminal-deep-translucent.

## Invariants (normative)

1. UI never owns PTY lifecycle, byte ordering, runtime identity, replay or Remote connections.
2. Ridge never auto-restarts an exited session and never auto-launches or impersonates takeover of externally started agents.
3. Views keep zero state ownership: chat, Communion and terminal surfaces are projections; the UI keeps no Plan copy.
4. Communion exists only by explicit user action; without the explicit Auto-Run switch (default off) a generated Plan never starts executing by itself; sensitive-operation approvals always apply.
5. Simple chat never enters the Communion path; member chats and the Communion event stream remain distinct objects.
6. Delivery honesty: a PTY write reports "written to the terminal" and never a fabricated protocol reply; uncertain delivery is visible and never auto-retried; a protocol transport failure is never blindly retried because the agent may already have executed it.
7. State honesty: panes show real process state (running / exit code / reconnecting / replaying); layout restore never fakes sessions; error and exit banners never disappear silently.
8. Focus restoration after modal or navigation is a contract; background updates never steal focus; global shortcuts stay few and yield to the TUI except Ctrl+Shift+P.
9. No workflow designer, Staff tabs, kanban, standalone task page or general Agent Runtime; dispatch delivers prompts, approved structures and receipts and never schedules.
10. No data migration: `.ridge` files, `ridge.theme` and legacy localStorage are not imported; new formats only.

## Design-system authority

Token tables, theme format, the settled `material.*` glass group and component visual specs are defined once in `docs/design/design-system.md`; product behavior, interaction and the key table live in `docs/design/product-ux.md`. This node references both and does not restate their tables. `docs/development/design-system.md` remains a pointer.

## Acceptance

- `docs/design/product-ux.md` covers the three-layer separation, singleton panels with header-pill entry, Commune panel (member cards, three-mode history toggle, grouping and instant lead), Communion per-group two layers, the team workflow sequence with its review stop and three distinct dispatch actions, cross-workspace pane moves and their observable acceptance rows.
- `docs/design/design-system.md` carries `material.*` as settled and the glass usage boundary as the single definition place.
- `cargo test --workspace` passes (docs-only change) via `stc verify CHG-017 --run-tests`.
