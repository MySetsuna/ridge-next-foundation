# Terminal pipeline

```text
PTY / ConPTY / Remote RTP1 bytes
  -> ordered runtime events
  -> VT parser + terminal state
  -> grid / scrollback / selection
  -> Ridge terminal view model
  -> zgx renderer + input adapter
```

Keep three owners distinct:
1. Host/runtime: process, PTY I/O, resize, exit, ordering, session identity, replay.
2. Terminal engine: VT parsing, modes, buffers, cursor, scrollback, reflow, selection and input encoding.
3. Renderer/view: glyph cache, GPU batching, clipping, cursor, selection paint, hit testing, keyboard/pointer/IME mapping.

zgx built-in terminal is a candidate and reference, not automatically Ridge-complete. Existing WebGPU code is a source of algorithms and behavior specifications, not assumed drop-in native code.

Acceptance matrix: VT corpus; sustained output; bounded scrollback; resize/reflow; selection/copy; CJK/combining/emoji; IME; mouse reporting; hyperlinks/search; ConPTY; Remote ordering/replay/resync; Windows DPI/focus; accessibility. A demo that prints text is not terminal completion.
