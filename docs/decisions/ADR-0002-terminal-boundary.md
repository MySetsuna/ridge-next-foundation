# ADR-0002: Separate terminal engine, renderer and runtime

- Status: Accepted as architectural constraint
- Date: 2026-12-23

Terminal semantics, rendering and process/transport hosting are independent. zgx terminal is evaluated as an implementation candidate, never the owner of Ridge runtime.

A renderer can be replaced without replacing VT state. Local and remote streams enter through the same ordered engine boundary. The engine does not know zgx; renderer does not parse protocol bytes or own PTY.
