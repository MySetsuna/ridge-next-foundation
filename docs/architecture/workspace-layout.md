# Workspace boundaries

Current:
- `apps/ridge-desktop`: executable; during M00 builds against the adjacent local zgx `main` path dependencies (`../zgx`), compiled together with Ridge.
- `crates/ridge-core`: GUI-neutral domain primitives.
- `crates/ridge-terminal-model`: future terminal model boundary only.

Create future crates only when a real milestone requires them:
- `ridge-ui`: Ridge design tokens and reusable widgets; may depend on zgx.
- `ridge-ui-zgx`: framework adapter and compatibility boundary.
- `ridge-terminal-engine`: VT parser, grid, scrollback and selection; no GUI.
- `ridge-terminal-zgx`: renderer/input adapter.
- `ridge-runtime-api`: versioned commands/events.
- `ridge-kernel`: PTY authority and process lifecycle.
- `ridge-remote`: RTP1, replay and resync.
- `ridge-acp`: single AgentSession client.
- `ridge-communion`: Plan/Task/Staff coordination.
- `ridge-cli`: headless client.

Forbidden: `ridge-core -> zgx`, `ridge-kernel -> zgx`, `terminal-engine -> zgx`, UI owning PTY/Remote lifecycle.
