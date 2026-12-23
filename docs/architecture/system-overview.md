# System overview

```text
Ridge Native Desktop (zgx)
  UI shell / panels / views
          |
Ridge UI adapter and design system
  |             |               |
Terminal View  ACP Chat     Communion UI
  |             |               |
Terminal Engine AgentSession  Plan/Task/Staff
          |                     |
Application services and versioned runtime contracts
          |
ridge-kernel (future authority)
PTY lifecycle / byte ordering / output sequence / replay
          |
Remote / RTP1
          |
Web Remote / CLI / Desktop
```

This is the target architecture, not a claim that all modules exist.

## Ownership
- Kernel: PTY lifecycle, runtime identity/epoch, byte ordering, output sequence, replay/resync.
- Terminal engine: VT parser, screen/grid, scrollback, cursor, selection, terminal input semantics.
- zgx + Ridge adapter: rendering, layout, focus and UI event translation.
- Remote/RTP1: transport and recovery protocol.
- ACP: one direct AgentSession chat.
- Communion: explicit multi-agent coordination (Plan/Story/Task/WorkflowCoordinator); each Staff owns an independent AgentSession.

## Invariants
- Desktop views never own `portable_pty` or remote sockets.
- Terminal View is a projection, not runtime owner.
- `input_seq` and `output_seq` are distinct.
- Runtime epoch rejects stale events.
- Bounded queues apply backpressure; raw terminal bytes are never silently dropped.
- Kernel, protocol and terminal engine do not depend on zgx.
- Ridge is not an Agent Runtime. Do not add a general workflow designer or staff-tab system.
