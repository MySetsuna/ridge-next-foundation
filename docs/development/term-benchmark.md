# M00.5 terminal performance comparison

Checked 2026-12-23 on the M00 host (Windows 10 Pro 22H2, x86_64-pc-windows-msvc,
rustc/cargo 1.100.1, PowerShell 7.7.1). Compared commits: old Ridge
`215e1ce4` (read-only reference checkout), zgx local `main` `09144063f` (0.4.1),
Ridge Next `6c76c21`.

## What was compared

**Engine level (same bytes, same grid).** `bench/ridge-engine-bench` (its own
Cargo workspace, path deps on `../ridge/packages/ridge-term` with
`default-features = false` and `../zgx/crates/zgx-terminal`) generates one
deterministic VT stream — colours, truecolor SGR, wraps, CJK, cursor moves,
scrollback lines, alternate screen, mouse/bracketed-paste modes — and feeds it
in identical 64 KiB chunks to:

- `ridge_term::term::Terminal::new(30, 120, 10_000)` + `feed()` (the existing
  Ridge-term engine, vte-based parser + its own grid), and
- `zgx_terminal::Session::replay()` (the alacritty_terminal-based engine zgx
  actually draws with), fed the same chunks.

8 MiB per run, 5 timed runs each, wall time + throughput + allocation peaks
from a counting `#[global_allocator]`.

**Runtime level.** `scripts/windows-term-benchmark.ps1` runs the engine bench,
then launches `apps/ridge-terminal-spike` with a 50,000-line flood and samples
CPU/working set/private bytes every 200 ms until the session exits 0. With
`-WithFramepace` / `-WithLatency` it also runs zgx's
`scripts/windows_framepace.py` (Desktop-Duplication capture of the window) and
`scripts/windows_latency_probe.py` (SendInput → composed screen pixels) against
the same spike.

## Results

Engine comparison (8 MiB, 64 KiB chunks, 5 runs, grid 120x30, scrollback
10,000 — the stream is ~140k lines, so both engines pass their scrollback
limit):

| Engine | Median time | Throughput | Peak allocated | Total allocated |
|---|---|---|---|---|
| old `ridge-term` | 2,757.9 ms | 2.9 MB/s | 9.7 MiB | 566.1 MiB |
| zgx `alacritty_terminal` | 63.0 ms | 127.1 MB/s | 18.8 MiB | 18.8 MiB |
| **ratio (zgx / old)** | **43.8x faster** | **43.8x** | **1.95x peak** | **30x less churn** |

Across repeated script runs the throughput ratio stayed between **33x and
48x** (machine-load variance: old engine 2.4–4.7 s, zgx 50–77 ms per 8 MiB).
The old engine's cumulative allocation (~70 bytes allocated per input byte)
stands out; the cause was not isolated in M00.5 and is recorded as a
Ridge-term performance-defect candidate (the stream exceeds the 10,000-line
scrollback, where per-line history churn would show).

Runtime of `ridge-terminal-spike` during a 50,000-line flood:

```text
RESOURCES wall_seconds=9.2 cpu_seconds=0.67 cpu_pct_one_core=7.3 peak_rss_mb=126.9 peak_private_mb=147.0 unresponsive_samples=0
RESOURCES close: normal window close, exit code 0
```

Frame pacing of the same window while a program repainted it every ~33 ms
(zgx `windows_framepace.py`, display 60 Hz):

```text
FRAMEPACE display_hz=60 frames=133 fps=16.6 p50_ms=16.8 p95_ms=33.4 p99_ms=2279.3 max_ms=2349.6 long_intervals=17 long_fraction=0.129 merged_frames=0
```

p50 16.8 ms is one 60 Hz refresh; p95 33.4 ms matches the workload's own
~33 ms repaint cadence, so most "long" intervals are the workload, not missed
refreshes. The multi-second p99/max outliers are not explained by the
workload and are logged for follow-up (capture start or a real stall).

Input latency (zgx `windows_latency_probe.py`, 30 keystrokes into `cmd /k`
echoing in the terminal, GDI read-back of the composed screen):

```text
LATENCY 30 keystrokes, input to composed screen (ms): median 20.8, p90 29.5, min 9.4, max 160.4
```

## Gaps and caveats

- **Old Ridge runtime not measured.** The existing Ridge desktop is a Tauri +
  WebView app whose terminal runs `ridge-term` compiled to WASM; building and
  running that stack was out of M00 scope, and the old checkout is a read-only
  reference. The engine-level numbers above are the same Rust core its wasm
  bundle runs, but wasm allocator/perf differ from native — treat the ratio as
  engine-level evidence, not an app-to-app claim.
- **GPU time not measured.** Framepace measures presented-frame cadence, not
  GPU milliseconds; `ZGX_PROFILE=1` phase splits are the follow-up tool.
- **Workload shape.** One deterministic mix; a TUI-heavy stream (less plain
  text) would exercise both engines differently.
- The frame-pacing p99/max outliers and the old engine's allocation churn
  both need follow-up before they are called defects.

## Commands

```powershell
cargo build --release --manifest-path bench/ridge-engine-bench/Cargo.toml
cargo run --release --manifest-path bench/ridge-engine-bench/Cargo.toml -- --mib 8 --runs 5
pwsh -File scripts/windows-term-benchmark.ps1
pwsh -File scripts/windows-term-benchmark.ps1 -WithFramepace -WithLatency -Python <python3>
```
