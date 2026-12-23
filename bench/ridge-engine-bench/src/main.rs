//! M00.5 engine comparison: one deterministic VT byte stream fed through the
//! existing Ridge-term engine (`ridge-term`, vte-based parser + its own grid)
//! and through the engine zgx draws terminals with (`zgx-terminal` replay
//! sessions on `alacritty_terminal`). Both parse the same bytes into the same
//! grid size (120x30, 10,000 lines of scrollback where configurable), in
//! identical chunks; each run reports wall time, throughput and allocation
//! peaks from a counting allocator.
//!
//! Run: cargo run --release --manifest-path bench/ridge-engine-bench/Cargo.toml
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use zgx_terminal::alacritty_terminal::grid::Dimensions;

struct CountingAllocator;

static ALLOCATED: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = System.alloc(layout);
        if !pointer.is_null() {
            let now = ALLOCATED.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
            TOTAL.fetch_add(layout.size(), Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        ALLOCATED.fetch_sub(layout.size(), Ordering::Relaxed);
        System.dealloc(pointer, layout)
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let resized = System.realloc(pointer, layout, new_size);
        if !resized.is_null() {
            let delta = new_size as isize - layout.size() as isize;
            if delta >= 0 {
                let delta = delta as usize;
                let now = ALLOCATED.fetch_add(delta, Ordering::Relaxed) + delta;
                PEAK.fetch_max(now, Ordering::Relaxed);
                TOTAL.fetch_add(delta, Ordering::Relaxed);
            } else {
                ALLOCATED.fetch_sub((-delta) as usize, Ordering::Relaxed);
            }
        }
        resized
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn reset_counters() {
    ALLOCATED.store(0, Ordering::Relaxed);
    PEAK.store(0, Ordering::Relaxed);
    TOTAL.store(0, Ordering::Relaxed);
}

fn peak() -> usize {
    PEAK.load(Ordering::Relaxed)
}

fn total() -> usize {
    TOTAL.load(Ordering::Relaxed)
}

/// A deterministic mix a terminal sees: colours, wraps, CJK, cursor moves,
/// scrollback lines, the alternate screen, mouse/bracketed-paste modes and
/// truecolor SGR, repeated until `target` bytes.
fn workload(target: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target + 8192);
    let mut i: usize = 0;
    while out.len() < target {
        let piece = match i % 10 {
            0 => format!(
                "\x1b[38;5;{}mcolor line {} {}\x1b[0m\r\n",
                i % 256,
                i,
                "payload ".repeat(6)
            ),
            1 => format!("中文测试 {} 日本語のテキスト 한국어 텍스트\r\n", i),
            2 => format!("\x1b[2K\x1b[{};5Hcursor move {}\x1b[K", (i % 29) + 1, i),
            3 => format!("{}wrap test\r\n", "abcdefghij".repeat(12)),
            4 => {
                if i % 20 == 4 {
                    "\x1b[?1049h".to_string()
                } else {
                    "\x1b[?1049l\r\n".to_string()
                }
            }
            5 => format!("scrollback line {:06} {}\r\n", i, "-".repeat(60)),
            6 => format!("\x1b[1m\x1b[3m\x1b[4mstyled {}\x1b[0m\r\n", i),
            7 => format!(
                "\x1b[38;2;{};{};{}mtruecolor {}\x1b[0m\r\n",
                i % 256,
                (i * 3) % 256,
                (i * 7) % 256,
                i
            ),
            8 => format!(
                "\x1b[?1000h\x1b[?2004h\x1b[?25ltext {}\x1b[?25h\x1b[?1000l\x1b[?2004l\r\n",
                i
            ),
            _ => format!("plain line {:06} end\r\n", i),
        };
        out.extend_from_slice(piece.as_bytes());
        i += 1;
    }
    out.truncate(target.max(1));
    out
}

struct Sample {
    ms: f64,
    peak_kib: u64,
    total_kib: u64,
}

/// The old Ridge-term engine: `Terminal::new` + `feed`, no renderer.
fn bench_ridge_term(bytes: &[u8], chunk: usize) -> Sample {
    let mut term = ridge_term::term::Terminal::new(30, 120, 10_000);
    reset_counters();
    let start = Instant::now();
    for piece in bytes.chunks(chunk) {
        term.feed(piece);
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    black_box(term.grid().rows());
    black_box(term.grid().cols());
    Sample { ms, peak_kib: (peak() / 1024) as u64, total_kib: (total() / 1024) as u64 }
}

/// The zgx engine: a replay session (same parser/grid path the desktop host
/// uses, minus the PTY thread) fed the same chunks.
fn bench_zgx(bytes: &[u8], chunk: usize) -> Sample {
    let session = zgx_terminal::Session::replay(
        &zgx_terminal::SessionOptions::default(),
        zgx_terminal::GridSize::new(120, 30),
        || {},
    );
    reset_counters();
    let start = Instant::now();
    for piece in bytes.chunks(chunk) {
        session.feed(piece);
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    black_box(session.term().grid().screen_lines());
    black_box(session.term().grid().columns());
    session.take_events();
    Sample { ms, peak_kib: (peak() / 1024) as u64, total_kib: (total() / 1024) as u64 }
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

fn main() {
    let mut mib = 8usize;
    let mut runs = 5usize;
    let mut chunk_kib = 64usize;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut at = 0;
    while at < args.len() {
        let value = args
            .get(at + 1)
            .expect("flag needs a value")
            .parse::<usize>()
            .expect("flag value must be a number");
        match args[at].as_str() {
            "--mib" => mib = value,
            "--runs" => runs = value,
            "--chunk-kib" => chunk_kib = value,
            other => panic!("unknown flag {other}"),
        }
        at += 2;
    }

    let bytes = workload(mib * 1024 * 1024);
    let chunk = chunk_kib * 1024;
    println!(
        "BENCH meta bytes={} mib={} chunk_kib={} runs={} grid=120x30 scrollback=10000",
        bytes.len(),
        mib,
        chunk_kib,
        runs
    );

    // Warmup (page cache, allocator, code paths) before any timed run.
    black_box(bench_ridge_term(&bytes[..bytes.len().min(1024 * 1024)], chunk));
    black_box(bench_zgx(&bytes[..bytes.len().min(1024 * 1024)], chunk));

    let mut ridge_ms = Vec::new();
    let mut ridge_peak = Vec::new();
    let mut zgx_ms = Vec::new();
    let mut zgx_peak = Vec::new();

    for run in 0..runs {
        let sample = bench_ridge_term(&bytes, chunk);
        ridge_ms.push(sample.ms);
        ridge_peak.push(sample.peak_kib as f64);
        println!(
            "BENCH engine=ridge-term run={} ms={:.2} mbs={:.1} alloc_peak_kib={} alloc_total_kib={}",
            run,
            sample.ms,
            bytes.len() as f64 / 1024.0 / 1024.0 / (sample.ms / 1000.0),
            sample.peak_kib,
            sample.total_kib
        );
    }
    for run in 0..runs {
        let sample = bench_zgx(&bytes, chunk);
        zgx_ms.push(sample.ms);
        zgx_peak.push(sample.peak_kib as f64);
        println!(
            "BENCH engine=zgx-alacritty run={} ms={:.2} mbs={:.1} alloc_peak_kib={} alloc_total_kib={}",
            run,
            sample.ms,
            bytes.len() as f64 / 1024.0 / 1024.0 / (sample.ms / 1000.0),
            sample.peak_kib,
            sample.total_kib
        );
    }

    let mib_f = bytes.len() as f64 / 1024.0 / 1024.0;
    let ridge_median_ms = median(&ridge_ms);
    let zgx_median_ms = median(&zgx_ms);
    println!(
        "BENCH_SUMMARY engine=ridge-term runs={} median_ms={:.2} median_mbs={:.1} median_peak_kib={:.0}",
        runs,
        ridge_median_ms,
        mib_f / (ridge_median_ms / 1000.0),
        median(&ridge_peak)
    );
    println!(
        "BENCH_SUMMARY engine=zgx-alacritty runs={} median_ms={:.2} median_mbs={:.1} median_peak_kib={:.0}",
        runs,
        zgx_median_ms,
        mib_f / (zgx_median_ms / 1000.0),
        median(&zgx_peak)
    );
    println!(
        "BENCH_COMPARE throughput_ratio_zgx_over_ridge={:.2} peak_mem_ratio_zgx_over_ridge={:.2}",
        ridge_median_ms / zgx_median_ms,
        median(&zgx_peak) / median(&ridge_peak).max(1.0)
    );
}
