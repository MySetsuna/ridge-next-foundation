//! The settled startup splash (`design-system.md` §5.1, CHG-019/026):
//! ~1.45s of dial ring + three mountain ridges + prompt row + the
//! nineteen-stroke signature wordmark drawing in sync (strokes and ridges
//! start together ~190/175ms, single stroke 70ms, wordmark done ~0.8s),
//! then the shell shows. Geometry, per-stroke delays and gradients are taken
//! from the approved prototype F1. The white-dot fix is structural: a stroke
//! is simply not drawn before its start, so the round dash cap can never
//! bleed a dot past the path start.

use std::{f32::consts::PI, sync::OnceLock};

use crate::panes::tok_rgb;
use ridge_ui::tokens as tok;
use zgx::{compose::prelude::*, reactive::Signal};

/// Total splash time before the shell appears (§5.1: ~1.45s).
pub const SPLASH_MS: f32 = 1450.0;

const STROKE_DUR: f32 = 70.0;
const WORDMARK_SCALE: f32 = 352. / 330.; // prototype: svg width 352 / viewBox width 330
const WORDMARK_LEFT: f32 = 84.; // (520 - 352) / 2
const WORDMARK_TOP: f32 = 16.;
const ART_SCALE: f32 = 470. / 520.; // prototype: art width 470 / viewBox 520
const ART_LEFT: f32 = 25.; // (520 - 470) / 2
const ART_TOP: f32 = 86.;
const STAGE_W: f32 = 520.;
const STAGE_H: f32 = 360.;
/// skewX(-7°) = tan(-7°) — a const because `tan` isn't const-stable.
const SKEW: f32 = -0.12278456;

/// One wordmark stroke: timing in ms, ink in svg units, the nested group
/// translate applied before the base `translate(4,4) skewX(-7)`.
struct Mark {
    delay: f32,
    dur: f32,
    width: f32,
    opacity: f32,
    inner: (f32, f32),
    d: &'static str,
}

const fn m(delay: f32, inner: (f32, f32), d: &'static str) -> Mark {
    Mark { delay, dur: STROKE_DUR, width: 5.5, opacity: 1.0, inner, d }
}

/// The prototype's 19 strokes (`viewBox="-10 -8 330 84"`, base group
/// `translate(4,4) skewX(-7)`); the i-tittle arc is pre-converted to cubics.
const WORDMARK: [Mark; 19] = [
    m(190., (0., 0.), "M-2,42 C6,46 11,38 8,29"),
    m(215., (0., 0.), "M8,48 C6,34 7,16 10,6"),
    m(240., (0., 0.), "M10,7 C26,3 34,16 24,21 C18,24 12,23 9,21 C15,29 23,39 31,48"),
    m(280., (0., -3.), "M42,20 C41,29 41,38 42,47"),
    m(
        305.,
        (0., -3.),
        "M44,9 C44,10.1 43.1,11 42,11 C40.9,11 40,10.1 40,9 C40,7.9 40.9,7 42,7 C43.1,7 44,7.9 44,9",
    ),
    m(345., (0., 0.), "M76,28 C68,21 60,31 64,39 C67,45 76,45 79,37"),
    m(370., (0., 0.), "M80,5 C78,19 78,35 79,47"),
    m(410., (0., 2.), "M106,28 C98,21 90,31 94,39 C97,45 106,45 109,37"),
    m(435., (0., 2.), "M110,5 C108,21 108,42 109,50 C110,58 102,61 96,57"),
    m(475., (0., 0.), "M124,34 C133,31 140,27 138,21 C136,15 128,17 126,27 C124,37 130,45 140,43"),
    m(515., (0., 0.), "M160,47 C158,33 159,15 162,5"),
    m(540., (0., 0.), "M162,6 C171,19 179,33 185,45"),
    m(565., (0., 0.), "M187,47 C189,33 188,15 185,5"),
    m(605., (0., 0.), "M200,34 C209,31 216,27 214,21 C212,15 204,17 202,27 C200,37 206,45 216,43"),
    m(645., (0., 1.), "M228,6 C236,18 244,33 250,47"),
    m(670., (0., 1.), "M252,6 C244,18 236,33 230,47"),
    m(710., (0., 0.), "M266,8 C264,22 264,38 266,47 C268,53 274,55 281,51"),
    m(735., (0., 0.), "M258,21 C264,19 272,19 277,21"),
    Mark {
        delay: 775.,
        dur: 200.,
        width: 3.5,
        opacity: 0.85,
        inner: (0., 0.),
        d: "M14,60 C90,67 210,67 296,56",
    },
];

/// Precomputed splash geometry (built once per process), in stage
/// coordinates (the prototype's 520×360 stage).
struct SplashData {
    wordmark: Vec<Vec<[f32; 2]>>,
    /// (polyline, horizontal gradient stops, svg stroke width)
    ridges: Vec<(Vec<[f32; 2]>, Vec<GradientStop>, f32)>,
    dial: Vec<[f32; 2]>,
    rule: Vec<[f32; 2]>,
    chev: Vec<[f32; 2]>,
    /// x, y, w, h in stage coords.
    caret: [f32; 4],
}

fn data() -> &'static SplashData {
    static DATA: OnceLock<SplashData> = OnceLock::new();
    DATA.get_or_init(|| {
        let wordmark = WORDMARK
            .iter()
            .map(|stroke| {
                flatten(stroke.d)
                    .into_iter()
                    .map(|(x, y)| {
                        // Nested group translate, then skewX(-7°), then the
                        // base translate(4,4) — SVG applies the rightmost
                        // transform first — then viewBox → stage.
                        let (ix, iy) = stroke.inner;
                        let x = x + ix;
                        let y = y + iy;
                        let x = x + SKEW * y;
                        [
                            WORDMARK_LEFT + (x + 4. + 10.) * WORDMARK_SCALE,
                            WORDMARK_TOP + (y + 4. + 8.) * WORDMARK_SCALE,
                        ]
                    })
                    .collect()
            })
            .collect();

        let to_stage =
            |x: f32, y: f32| -> [f32; 2] { [ART_LEFT + x * ART_SCALE, ART_TOP + y * ART_SCALE] };
        let ridge = |d: &'static str,
                     stops: &[(f32, u32)],
                     width: f32|
         -> (Vec<[f32; 2]>, Vec<GradientStop>, f32) {
            let pts = flatten(d).into_iter().map(|(x, y)| to_stage(x, y)).collect();
            let stops = stops
                .iter()
                .map(|(offset, color)| GradientStop { offset: *offset, color: rgba(*color) })
                .collect();
            (pts, stops, width)
        };
        let ridges = vec![
            ridge(
                "M60 186 L130 120 L176 154 L232 94 L292 148 L338 116 L400 172 L460 134",
                &[(0.0, 0x4f8cff00), (0.3, 0x4f8cff8c), (0.7, 0x7aa8ff8c), (1.0, 0x7aa8ff00)],
                1.2,
            ),
            ridge(
                "M52 206 L120 154 L172 184 L236 132 L300 178 L350 150 L412 192 L470 164",
                &[(0.0, 0x4f8cff00), (0.25, 0x4f8cffff), (0.75, 0x8f7affff), (1.0, 0x8f7aff00)],
                1.6,
            ),
            ridge(
                "M44 226 L112 186 L168 212 L238 170 L306 210 L362 188 L424 220 L484 196",
                &[
                    (0.0, 0x6ba0ff00),
                    (0.2, 0x6ba0ffff),
                    (0.55, 0xc9d9ffff),
                    (0.8, 0xa06affff),
                    (1.0, 0xa06aff00),
                ],
                2.4,
            ),
        ];
        let dial = circle_poly(260., 140., 118.).into_iter().map(|(x, y)| to_stage(x, y)).collect();
        let rule = vec![to_stage(150., 266.), to_stage(370., 266.)];
        let chev = flatten("M246 280 L257 288 L246 296")
            .into_iter()
            .map(|(x, y)| to_stage(x, y))
            .collect();
        let [cx, cy] = to_stage(266., 281.);
        let caret = [cx, cy, 32. * ART_SCALE, 15. * ART_SCALE];
        SplashData { wordmark, ridges, dial, rule, chev, caret }
    })
}

/// Flatten an absolute-command SVG path (`M`/`L`/`C`) into a polyline.
fn flatten(d: &str) -> Vec<(f32, f32)> {
    let mut nums: Vec<f32> = Vec::new();
    let mut cmd = 'M';
    let mut number = String::new();
    for ch in d.chars() {
        match ch {
            'M' | 'L' | 'C' => {
                flush_number(&mut number, &mut nums);
                cmd = ch;
            }
            ' ' | ',' | '\n' | '\t' | '\r' => flush_number(&mut number, &mut nums),
            '-' | '+' | '.' | '0'..='9' => {
                // A sign right after digits starts a new number.
                if matches!(ch, '-' | '+')
                    && !number.is_empty()
                    && !number.ends_with(['-', '+', '.'])
                {
                    flush_number(&mut number, &mut nums);
                }
                number.push(ch);
            }
            _ => {}
        }
    }
    flush_number(&mut number, &mut nums);

    let mut out: Vec<(f32, f32)> = Vec::new();
    let mut i = 0usize;
    let mut cur = (0f32, 0f32);
    while i < nums.len() {
        match cmd {
            'M' => {
                if i + 1 >= nums.len() {
                    break;
                }
                cur = (nums[i], nums[i + 1]);
                i += 2;
                out.push(cur);
                cmd = 'L'; // subsequent pairs are line-tos (SVG rule)
            }
            'L' => {
                if i + 1 >= nums.len() {
                    break;
                }
                cur = (nums[i], nums[i + 1]);
                i += 2;
                out.push(cur);
            }
            'C' => {
                if i + 5 >= nums.len() {
                    break;
                }
                let c1 = (nums[i], nums[i + 1]);
                let c2 = (nums[i + 2], nums[i + 3]);
                let end = (nums[i + 4], nums[i + 5]);
                i += 6;
                for step in 1..=16 {
                    let t = step as f32 / 16.;
                    let u = 1. - t;
                    let x = u * u * u * cur.0
                        + 3. * u * u * t * c1.0
                        + 3. * u * t * t * c2.0
                        + t * t * t * end.0;
                    let y = u * u * u * cur.1
                        + 3. * u * u * t * c1.1
                        + 3. * u * t * t * c2.1
                        + t * t * t * end.1;
                    out.push((x, y));
                }
                cur = end;
            }
            _ => break,
        }
    }
    out
}

fn flush_number(number: &mut String, nums: &mut Vec<f32>) {
    if !number.is_empty() {
        if let Ok(value) = number.parse::<f32>() {
            nums.push(value);
        }
        number.clear();
    }
}

/// A circle as a polyline (starts at 3 o'clock, like an SVG circle).
fn circle_poly(cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
    (0..=72)
        .map(|step| {
            let angle = step as f32 / 72. * 2. * PI;
            (cx + r * angle.cos(), cy + r * angle.sin())
        })
        .collect()
}

fn poly_len(pts: &[[f32; 2]]) -> f32 {
    pts.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum()
}

/// cubic-bezier(0.2, 0, 0, 1) — the prototype's `var(--ease)`.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    let (x1, y1, x2, y2) = (0.2f32, 0.0f32, 0.0f32, 1.0f32);
    let bez = |u: f32, a: f32, b: f32| {
        let v = 1. - u;
        3. * v * v * u * a + 3. * v * u * u * b + u * u * u
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..16 {
        let mid = (lo + hi) / 2.;
        if bez(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez((lo + hi) / 2., y1, y2)
}

/// Progressive stroke over a screen-space polyline: draws only `progress`
/// of it. Draws nothing before its start — the white-dot fix (§5.1).
fn stroke_poly(
    canvas: &mut Canvas,
    pts: &[[f32; 2]],
    progress: f32,
    width: f32,
    brush: impl Into<Brush>,
) {
    if progress <= 0. || pts.len() < 2 {
        return;
    }
    let mut builder = Path::builder();
    builder.move_to(pts[0][0], pts[0][1]);
    for point in &pts[1..] {
        builder.line_to(point[0], point[1]);
    }
    let Ok(path) = builder.build() else {
        return;
    };
    let length = poly_len(pts);
    canvas.stroke(
        path,
        brush,
        Stroke {
            width,
            cap: LineCap::Round,
            join: LineJoin::Round,
            dash: vec![length * progress, length],
            ..Default::default()
        },
    );
}

/// One frame of the splash (§5.1 composition: dial + three ridges + ruler +
/// prompt row + wordmark; no residual decoration points).
fn draw_frame(elapsed: f32, w: f32, h: f32) -> Canvas {
    let mut canvas = Canvas::new();
    let mut bg = Path::builder();
    bg.move_to(0., 0.).line_to(w, 0.).line_to(w, h).line_to(0., h);
    if let Ok(path) = bg.build() {
        canvas.fill(path, rgb(tok_rgb(tok::color::BG_CANVAS)));
    }

    let scale = (w / STAGE_W).min(h / STAGE_H) * 0.94;
    let ox = (w - STAGE_W * scale) / 2.;
    let oy = (h - STAGE_H * scale) / 2.;
    let to_screen = |p: [f32; 2]| -> [f32; 2] { [ox + p[0] * scale, oy + p[1] * scale] };
    let mapped =
        |pts: &Vec<[f32; 2]>| -> Vec<[f32; 2]> { pts.iter().copied().map(to_screen).collect() };
    let data = data();

    // Dial ring: draws 75→400ms.
    if elapsed >= 75. {
        let progress = ease((elapsed - 75.) / 325.);
        let dial = mapped(&data.dial);
        stroke_poly(&mut canvas, &dial, progress, 1. * ART_SCALE * scale, rgba(0x8caadc80));
    }

    // Three ridges: 175/275/375ms, each with its horizontal gradient.
    let ridge_timing = [(175., 275.), (275., 300.), (375., 350.)];
    for (index, (pts, stops, width)) in data.ridges.iter().enumerate() {
        let (delay, dur) = ridge_timing[index];
        if elapsed < delay {
            continue;
        }
        let progress = ease((elapsed - delay) / dur);
        let screen = mapped(pts);
        let min_x = screen.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let max_x = screen.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let mid_y = screen.iter().map(|p| p[1]).sum::<f32>() / screen.len() as f32;
        let brush =
            Brush::linear(Point::new(min_x, mid_y), Point::new(max_x, mid_y), stops.clone());
        match brush {
            Ok(brush) => {
                stroke_poly(&mut canvas, &screen, progress, width * ART_SCALE * scale, brush)
            }
            Err(_) => stroke_poly(
                &mut canvas,
                &screen,
                progress,
                width * ART_SCALE * scale,
                rgb(0x6ba0ff),
            ),
        }
    }

    // Ruler: 650→900ms.
    if elapsed >= 650. {
        let progress = ease((elapsed - 650.) / 250.);
        let rule = mapped(&data.rule);
        stroke_poly(&mut canvas, &rule, progress, 1. * ART_SCALE * scale, rgba(0xc8dcefff));
    }

    // Prompt chevron: 925→1075ms.
    if elapsed >= 925. {
        let progress = ease((elapsed - 925.) / 150.);
        let chev = mapped(&data.chev);
        stroke_poly(&mut canvas, &chev, progress, 2.2 * ART_SCALE * scale, rgb(0x7ee0c3));
    }

    // Cursor block: appears at 1100ms, blinks in 1.05s steps.
    if elapsed >= 1100. && (((elapsed - 1100.) / 1050.) as u32).is_multiple_of(2) {
        let [x, y, cw, ch] = data.caret;
        let [sx, sy] = to_screen([x, y]);
        let mut rect = Path::builder();
        rect.move_to(sx, sy)
            .line_to(sx + cw * scale, sy)
            .line_to(sx + cw * scale, sy + ch * scale)
            .line_to(sx, sy + ch * scale);
        if let Ok(path) = rect.build() {
            canvas.fill(path, rgb(0xe6e9ef));
        }
    }

    // The wordmark: 19 strokes from 190ms (70ms each, the final flourish
    // 200ms) — ridges and strokes start in the same beat (§5.1).
    for (index, stroke) in WORDMARK.iter().enumerate() {
        if elapsed < stroke.delay {
            continue;
        }
        let progress = ease((elapsed - stroke.delay) / stroke.dur);
        let color = if stroke.opacity >= 1. {
            rgb(0xe9edf4)
        } else {
            rgba(0xe9edf4d9) // .85 alpha for the flourish
        };
        let pts = mapped(&data.wordmark[index]);
        stroke_poly(&mut canvas, &pts, progress, stroke.width * WORDMARK_SCALE * scale, color);
    }

    canvas
}

/// The caption fades in at 1025ms (225ms) — `NATIVE · … · TERMINAL WORKSPACE`.
fn caption(elapsed: Signal<f32>) -> View {
    let fade_a = elapsed.clone();
    let fade_b = elapsed.clone();
    let fade_c = elapsed.clone();
    let text_style = |fade: &Signal<f32>| {
        let fade = fade.clone();
        move || {
            let progress = ease((fade.get() - 1025.) / 225.);
            Styles::new().opacity(progress.clamp(0., 1.))
        }
    };
    row()
        .absolute()
        .left(0.)
        .right(0.)
        .bottom(46.)
        .justify_center()
        .child(
            text("NATIVE · ")
                .text_size(10.)
                .letter_spacing(5.)
                .text_color(rgb(0x5c6678))
                .reactive_style(text_style(&fade_a)),
        )
        .child(
            text("KERNEL-AUTHORITATIVE")
                .text_size(10.)
                .letter_spacing(5.)
                .text_color(rgb(0x8ab4ff))
                .reactive_style(text_style(&fade_b)),
        )
        .child(
            text(" · TERMINAL WORKSPACE")
                .text_size(10.)
                .letter_spacing(5.)
                .text_color(rgb(0x5c6678))
                .reactive_style(text_style(&fade_c)),
        )
}

/// The full-screen splash overlay: reactive canvas + caption; the shell
/// mounts underneath from the first frame (keyboard focus is unaffected).
pub fn view(elapsed: Signal<f32>) -> View {
    let caption_elapsed = elapsed.clone();
    div()
        .absolute()
        .top(0.)
        .left(0.)
        .right(0.)
        .bottom(0.)
        // Visual only: clicks during the splash must reach the
        // terminal underneath so focus lands in its editor.
        .pointer_events(false)
        .child(canvas({
            let elapsed = elapsed.clone();
            move |(w, h)| draw_frame(elapsed.get(), w, h)
        }))
        .child(caption(caption_elapsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_parses_move_line_and_implicit_line_tos() {
        assert_eq!(flatten("M0 0 L10 0 10 10"), vec![(0., 0.), (10., 0.), (10., 10.)]);
        assert_eq!(flatten("M1.5-2.5"), vec![(1.5, -2.5)]);
    }

    #[test]
    fn flatten_samples_cubic_to_its_endpoint() {
        let pts = flatten("C0 10 10 10 10 0");
        assert_eq!(pts.len(), 16);
        assert_eq!(*pts.last().unwrap(), (10., 0.));
    }

    #[test]
    fn ease_and_poly_helpers_hit_their_endpoints() {
        assert!(ease(0.).abs() < 1e-6);
        assert!((ease(1.) - 1.).abs() < 1e-6);
        assert!(ease(0.5) > 0.5);
        assert_eq!(poly_len(&[[0., 0.], [3., 4.]]), 5.);
        let circle = circle_poly(0., 0., 2.);
        assert_eq!(circle.len(), 73);
        assert!((circle[0].0 - 2.).abs() < 1e-6 && circle[0].1.abs() < 1e-6);
    }
}
