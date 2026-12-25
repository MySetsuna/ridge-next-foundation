//! Shared UI kit (`design-system.md` §7, CHG-050): the icon primitive and the
//! common controls every screen composes from, so a screen never invents its
//! own glyph, stroke weight, padding or border. Icons follow the approved
//! prototype's 24-unit viewBox with a 1.5 stroke (round caps/joins) drawn as
//! vector paths — no text look-alikes.

use ridge_ui::tokens as tok;
use zgx::compose::prelude::*;

use crate::panes::{tok_rgb, tok_rgb_alpha};

/// Prototype icon paths (24 × 24 viewBox, stroke 1.5, round caps).
pub const ICON_TERMINAL: &str = "M5 7l4 5-4 5M12 17h5";
pub const ICON_FILE: &str = "M6 4h9l3 3v13H6z";
pub const ICON_CHAT: &str = "M4 5h16v11H8l-4 4z";
pub const ICON_CLOSE: &str = "M6 6l12 12M18 6L6 18";
pub const ICON_CHEVRON_DOWN: &str = "M6 9l6 6 6-6";
pub const ICON_MINUS: &str = "M5 12h14";
pub const ICON_MAXIMIZE: &str = "M5 5h14v14H5z";
pub const ICON_PEOPLE: &str = "M12 8.5a3.5 3.5 0 100-7 3.5 3.5 0 000 7zM5.5 19a6.5 6.5 0 0113 0";
pub const ICON_PLUS: &str = "M12 5v14M5 12h14";
pub const ICON_STAR: &str = "M12 3l2.6 5.6 6.1.8-4.5 4.2 1.2 6-5.4-3-5.4 3 1.2-6L3.3 9.4l6.1-.8z";

/// Stroke width of the icon set at 1× (24-unit viewBox).
pub const ICON_STROKE: f32 = 1.5;

/// One line (or sub-path) of an icon path: a polyline in icon units.
fn subpaths(path: &str) -> Vec<Vec<(f32, f32)>> {
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut cur = (0.0f32, 0.0f32);
    let mut start = (0.0f32, 0.0f32);
    let mut cmd = 'M';
    let mut number = String::new();
    let mut nums: Vec<f32> = Vec::new();
    let flush = |number: &mut String, nums: &mut Vec<f32>| {
        if !number.is_empty() {
            if let Ok(value) = number.parse::<f32>() {
                nums.push(value);
            }
            number.clear();
        }
    };
    for ch in path.chars() {
        if ch.is_ascii_digit() || ch == '.' || ((ch == '-' || ch == '+') && number.is_empty()) {
            number.push(ch);
            continue;
        }
        flush(&mut number, &mut nums);
        if ch.is_ascii_alphabetic() {
            // Apply pending numbers before switching commands.
            apply(cmd, &nums, &mut out, &mut cur, &mut start);
            nums.clear();
            cmd = ch;
        }
    }
    flush(&mut number, &mut nums);
    apply(cmd, &nums, &mut out, &mut cur, &mut start);
    out
}

fn apply(
    cmd: char,
    nums: &[f32],
    out: &mut Vec<Vec<(f32, f32)>>,
    cur: &mut (f32, f32),
    start: &mut (f32, f32),
) {
    if nums.is_empty() && cmd != 'Z' && cmd != 'z' {
        return;
    }
    let rel = cmd.is_ascii_lowercase();
    let upper = cmd.to_ascii_uppercase();
    match upper {
        'M' => {
            if nums.len() >= 2 {
                let (x, y) = (nums[0], nums[1]);
                let p = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                *cur = p;
                *start = p;
                out.push(vec![p]);
            }
        }
        'L' => {
            let mut i = 0;
            while i + 1 < nums.len() {
                let (x, y) = (nums[i], nums[i + 1]);
                i += 2;
                let p = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                *cur = p;
                if let Some(last) = out.last_mut() {
                    last.push(p);
                }
            }
        }
        'H' => {
            for value in nums {
                let x = if rel { cur.0 + value } else { *value };
                let p = (x, cur.1);
                *cur = p;
                if let Some(last) = out.last_mut() {
                    last.push(p);
                }
            }
        }
        'V' => {
            for value in nums {
                let y = if rel { cur.1 + value } else { *value };
                let p = (cur.0, y);
                *cur = p;
                if let Some(last) = out.last_mut() {
                    last.push(p);
                }
            }
        }
        'Z' => {
            *cur = *start;
            if let Some(last) = out.last_mut() {
                last.push(*start);
            }
        }
        _ => {}
    }
}

/// Draw one icon path in a `size` box (points), `color` 0xRRGGBB.
pub fn icon(path: &'static str, size: f32, color: u32) -> View {
    canvas(move |(w, h)| {
        let mut canvas = Canvas::new();
        let scale = (w / 24.0).min(h / 24.0);
        let width = ICON_STROKE * scale;
        for points in subpaths(path) {
            if points.len() < 2 {
                continue;
            }
            let mut builder = Path::builder();
            builder.move_to(points[0].0 * scale, points[0].1 * scale);
            for point in &points[1..] {
                builder.line_to(point.0 * scale, point.1 * scale);
            }
            if let Ok(p) = builder.build() {
                canvas.stroke(
                    p,
                    rgb(color),
                    Stroke {
                        width,
                        cap: LineCap::Round,
                        join: LineJoin::Round,
                        ..Default::default()
                    },
                );
            }
        }
        canvas
    })
    .w(size)
    .h(size)
}

/// The muted close glyph used by tabs and dismissible rows.
pub fn close_icon() -> View {
    icon(ICON_CLOSE, 10.0, tok_rgb(tok::color::FG_FAINT))
}

/// A soft hover/active wash for clickable rows (state tokens).
pub fn row_wash(style: Styles) -> Styles {
    style.bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
}
