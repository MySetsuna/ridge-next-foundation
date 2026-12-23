# ADR-0003: Runtime authority outside desktop UI

- Status: Accepted as architectural constraint

A future `ridge-kernel` owns PTY lifecycle, runtime identity, byte ordering, output sequencing, replay and recovery. Desktop, CLI and Remote consume explicit contracts.

Invariants: no PTY ownership in UI; `input_seq` differs from `output_seq`; runtime epoch rejects stale events; bounded queues backpressure; raw bytes are never silently discarded; reconnect uses explicit replay/snapshot/resync.
