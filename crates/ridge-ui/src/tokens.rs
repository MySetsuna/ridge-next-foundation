//! Design tokens — Rust mirror of `docs/design/design-system.md` §1.
//!
//! Naming follows the design-system rules: `<group>.<role>[.<variant>]`,
//! semantic first, no brand prefix. Values are the approved dark-theme
//! baselines; themes override colors at runtime.

/// Semantic colors (`color.*`).
pub mod color {
    pub const BG_CANVAS: &str = "#0f1115";
    pub const BG_PANEL: &str = "#14171d";
    pub const BG_SURFACE: &str = "#1a1e26";
    pub const BG_SUNKEN: &str = "#0b0d11";

    pub const FG_DEFAULT: &str = "#e6e9ef";
    pub const FG_MUTED: &str = "#9aa3b2";
    pub const FG_FAINT: &str = "#838c9c";
    pub const FG_ON_ACCENT: &str = "#ffffff";

    pub const BORDER_DEFAULT: &str = "#262b34";
    pub const BORDER_STRONG: &str = "#39404d";

    pub const ACCENT_DEFAULT: &str = "#4f8cff";
    pub const ACCENT_HOVER: &str = "#6ba0ff";
    pub const ACCENT_ACTIVE: &str = "#3f78e8";
    pub const ACCENT_FILL: &str = "#2f6ae0";
    pub const ACCENT_FILL_HOVER: &str = "#3a6fd8";
    pub const ACCENT_FILL_ACTIVE: &str = "#2b63d9";
    pub const ACCENT_SUBTLE: &str = "#16233a";

    pub const STATUS_INFO_FG: &str = "#58a6ff";
    pub const STATUS_INFO_BG: &str = "#102033";
    pub const STATUS_SUCCESS_FG: &str = "#3fb950";
    pub const STATUS_SUCCESS_BG: &str = "#10231a";
    pub const STATUS_WARNING_FG: &str = "#d29922";
    pub const STATUS_WARNING_BG: &str = "#2a2110";
    pub const STATUS_DANGER_FG: &str = "#f85149";
    pub const STATUS_DANGER_BG: &str = "#2a1214";

    pub const OVERLAY_SCRIM: &str = "rgba(0,0,0,0.55)";
}

/// Interaction-state overlays (`state.*`).
pub mod state {
    pub const HOVER: &str = "rgba(255,255,255,0.06)";
    pub const ACTIVE: &str = "rgba(255,255,255,0.10)";
    pub const SELECTED: &str = "rgba(79,140,255,0.18)";
    pub const DISABLED: &str = "rgba(255,255,255,0.04)";
}

/// Terminal surface (`terminal.*`). Font family/size are user settings, not tokens here.
pub mod terminal {
    pub const BG: &str = "#0b0d11";
    pub const FG: &str = "#d7dce4";
    pub const CURSOR: &str = "#e6e9ef";
    pub const CURSOR_TEXT: &str = "#0b0d11";
    pub const SELECTION_BG: &str = "rgba(79,140,255,0.35)";
    pub const SCROLLBAR: &str = "#2a3140";
    pub const SCROLLBAR_HOVER: &str = "#3a4356";

    /// Standard 16 ANSI colors: 0–7 standard, 8–15 bright.
    /// Every theme must supply all 16 values (`design-system.md` §1.4).
    pub const ANSI: [&str; 16] = [
        "#0b0d11", "#f85149", "#3fb950", "#d29922", "#58a6ff", "#bc8cff", "#39c5cf", "#e6e9ef",
        "#6b7382", "#ff7b72", "#56d364", "#e3b341", "#79c0ff", "#d2a8ff", "#56d4dd", "#ffffff",
    ];
}

/// Spacing scale (`space.1`–`space.8`, px).
pub mod space {
    pub const S1: u16 = 2;
    pub const S2: u16 = 4;
    pub const S3: u16 = 6;
    pub const S4: u16 = 8;
    pub const S5: u16 = 12;
    pub const S6: u16 = 16;
    pub const S7: u16 = 24;
    pub const S8: u16 = 32;
    pub const ALL: [u16; 8] = [S1, S2, S3, S4, S5, S6, S7, S8];
}

/// Corner radii (`radius.*`, px).
pub mod radius {
    // Settled scale (CHG-019): 4/8/12/16 — same-level elements share one arc.
    pub const SM: u16 = 4;
    pub const MD: u16 = 8;
    pub const LG: u16 = 12;
    pub const XL: u16 = 16;
    pub const FULL: u16 = 999;
}

/// Typography (`font.*`). Terminal typography is independent (user settings).
pub mod font {
    pub const UI_FAMILY: &str = "\"Segoe UI\", \"PingFang SC\", \"Noto Sans CJK SC\", sans-serif";
    pub const UI_SIZE_XS: u16 = 11;
    pub const UI_SIZE_SM: u16 = 12;
    pub const UI_SIZE_MD: u16 = 13;
    pub const UI_SIZE_LG: u16 = 16;
    pub const UI_SIZE_XL: u16 = 20;
    pub const UI_SIZES: [u16; 5] = [UI_SIZE_XS, UI_SIZE_SM, UI_SIZE_MD, UI_SIZE_LG, UI_SIZE_XL];

    pub const UI_WEIGHT_REGULAR: u16 = 400;
    pub const UI_WEIGHT_MEDIUM: u16 = 500;
    pub const UI_WEIGHT_SEMIBOLD: u16 = 600;

    pub const UI_LINE_HEIGHT_TIGHT: f32 = 1.2;
    pub const UI_LINE_HEIGHT_NORMAL: f32 = 1.45;

    pub const CODE_FAMILY: &str = "\"Cascadia Mono\", \"JetBrains Mono\", Consolas, monospace";
    pub const CODE_SIZE: u16 = 13;
    pub const CODE_LINE_HEIGHT: f32 = 1.5;
}

/// Single-density layout constants (`density.*`, px) — M01 ships one density.
pub mod density {
    pub const CONTROL_HEIGHT: u16 = 28;
    pub const ROW_HEIGHT: u16 = 30;
}

/// Motion (`motion.*`). Reduced-motion collapses everything to `REDUCED_MS`.
pub mod motion {
    pub const DURATION_FAST_MS: u16 = 120;
    pub const DURATION_BASE_MS: u16 = 180;
    pub const DURATION_SLOW_MS: u16 = 240;

    pub const EASING_STANDARD: &str = "cubic-bezier(0.2, 0, 0, 1)";
    pub const EASING_EXIT: &str = "cubic-bezier(0.4, 0, 1, 1)";

    /// `prefers-reduced-motion: reduce` duration (instant completion, states still change).
    pub const REDUCED_MS: u16 = 0;
}

/// Focus ring (`focus.*`); color defaults to `color::ACCENT_DEFAULT`, themes may override.
pub mod focus {
    pub const WIDTH: u16 = 2;
    pub const OFFSET: u16 = 2;
}

/// Shell size constants (`chrome.*`, px) — tokenized initial values, never hard-coded in views.
pub mod chrome {
    pub const HEADER_HEIGHT: u16 = 44;
    // `chrome.rail.width` removed: IA v3 abolishes the Dock/rail (CHG-019).
    pub const SIDEBAR_WIDTH_DEFAULT: u16 = 260;
    pub const SIDEBAR_WIDTH_MIN: u16 = 180;
    pub const SIDEBAR_WIDTH_MAX: u16 = 480;
    /// Pane header = the tab-strip row; both were unified at 28px (CHG-019).
    pub const TAB_HEIGHT: u16 = 28;
    pub const PANE_HEADER_HEIGHT: u16 = 28;
}

/// Glass material layer (`material.*`) — settled (CHG-016, design-system §1.11).
pub mod material {
    pub const BLUR_SM_PX: u16 = 8;
    pub const BLUR_MD_PX: u16 = 20;
    pub const BLUR_LG_PX: u16 = 40;

    pub const SURFACE_OPACITY: f32 = 0.62;
    /// Terminal surface stays a deeper translucent (readability first: CJK/code contrast).
    pub const TERMINAL_SURFACE_OPACITY: f32 = 0.92;

    pub const TINT: &str = "rgba(79,140,255,0.07)";
    pub const EDGE: &str = "rgba(255,255,255,0.10)";
    pub const EDGE_STRONG: &str = "rgba(255,255,255,0.22)";
    pub const SHADOW: &str = "0 24px 70px rgba(0,0,0,0.5)";
}

/// Global scrollbar (`design-system` §7.5, CHG-040): an 8px fully-rounded
/// thumb at `scrollbar.thumb` / `.active` over a transparent track, the
/// same on every platform. The colours register as zgx theme tokens
/// (`main::register_ridge_theme`); the geometry is the `ScrollbarStyle`
/// built by `ridge-desktop::panes::scrollbar_style`.
pub mod scrollbar {
    /// Thumb thickness at rest and under the pointer (`ScrollbarStyle`).
    pub const THUMB_PX: f32 = 8.;
    /// Thumb at rest (`scrollbar.thumb`).
    pub const THUMB: &str = "rgba(255,255,255,0.16)";
    /// Thumb under the pointer, dragged or focused (`scrollbar.thumb.active`).
    pub const THUMB_ACTIVE: &str = "rgba(255,255,255,0.28)";
    /// No track (`scrollbar.track`).
    pub const TRACK: &str = "transparent";
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Token invariants, checked at compile time (clippy's const-block form
    /// for constant assertions).
    const _: () = {
        // space scale strictly increasing, endpoints fixed by the design doc
        let mut i = 1;
        while i < space::ALL.len() {
            assert!(space::ALL[i - 1] < space::ALL[i]);
            i += 1;
        }
        assert!(space::ALL[0] == 2);
        assert!(space::ALL[7] == 32);
        // font sizes strictly increasing
        let mut j = 1;
        while j < font::UI_SIZES.len() {
            assert!(font::UI_SIZES[j - 1] < font::UI_SIZES[j]);
            j += 1;
        }
        // motion ordering + reduced-motion is instant
        assert!(motion::DURATION_FAST_MS < motion::DURATION_BASE_MS);
        assert!(motion::DURATION_BASE_MS < motion::DURATION_SLOW_MS);
        assert!(motion::REDUCED_MS == 0);
        // all 16 ANSI entries are #rrggbb
        let mut k = 0;
        while k < terminal::ANSI.len() {
            let c = terminal::ANSI[k];
            assert!(c.len() == 7);
            assert!(c.as_bytes()[0] == b'#');
            k += 1;
        }
        // chrome initial values match the design doc (CHG-019)
        assert!(chrome::HEADER_HEIGHT == 44);
        assert!(chrome::PANE_HEADER_HEIGHT == 28);
        assert!(chrome::TAB_HEIGHT == 28);
        assert!(chrome::SIDEBAR_WIDTH_MIN < chrome::SIDEBAR_WIDTH_DEFAULT);
        assert!(chrome::SIDEBAR_WIDTH_DEFAULT < chrome::SIDEBAR_WIDTH_MAX);
        // settled radius scale (CHG-019): strictly increasing 4/8/12/16
        assert!(radius::SM == 4 && radius::MD == 8 && radius::LG == 12 && radius::XL == 16);
        assert!(radius::SM < radius::MD && radius::MD < radius::LG && radius::LG < radius::XL);
        // glass material stays translucent; terminal surface is the deeper one
        assert!(material::SURFACE_OPACITY > 0.0 && material::SURFACE_OPACITY < 1.0);
        assert!(material::TERMINAL_SURFACE_OPACITY > material::SURFACE_OPACITY);
        assert!(material::BLUR_SM_PX < material::BLUR_MD_PX);
        assert!(material::BLUR_MD_PX < material::BLUR_LG_PX);
        // focus ring is visibly sized
        assert!(focus::WIDTH >= 2);
        assert!(focus::OFFSET >= 1);
    };

    #[test]
    fn scales_are_sorted_and_sized_at_runtime() {
        let mut space_scale = space::ALL.to_vec();
        let space_original = space_scale.clone();
        space_scale.sort_unstable();
        assert_eq!(space_scale, space_original, "space scale must ship sorted");

        let mut font_sizes = font::UI_SIZES.to_vec();
        let font_original = font_sizes.clone();
        font_sizes.sort_unstable();
        assert_eq!(font_sizes, font_original, "font sizes must ship sorted");

        let ansi: Vec<&str> = terminal::ANSI.to_vec();
        assert_eq!(ansi.len(), 16, "every theme must fill all 16 ANSI slots");
        assert!(ansi.iter().all(|c| c.len() == 7 && c.starts_with('#')));
    }

    #[test]
    fn scrollbar_spec_matches_the_design_system() {
        // §7.5 (CHG-040): 8px thumb, .16 at rest / .28 under the pointer, no
        // track. (f32/&str equality is not const-stable, so this runs.)
        assert_eq!(scrollbar::THUMB_PX, 8.);
        assert_eq!(scrollbar::THUMB, "rgba(255,255,255,0.16)");
        assert_eq!(scrollbar::THUMB_ACTIVE, "rgba(255,255,255,0.28)");
        assert_eq!(scrollbar::TRACK, "transparent");
    }

    #[test]
    fn glass_layer_is_marked_exploration_not_solid() {
        let alpha = material::SURFACE_OPACITY;
        assert!((0.0..1.0).contains(&alpha));
        assert!(
            material::TERMINAL_SURFACE_OPACITY > alpha,
            "readability first: terminal stays deeper than chrome glass"
        );
    }

    fn linear_channel(value: u8) -> f64 {
        let channel = f64::from(value) / 255.0;
        if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
    }

    fn relative_luminance(hex: &str) -> f64 {
        let rgb =
            u32::from_str_radix(hex.strip_prefix('#').expect("colors use #rrggbb notation"), 16)
                .expect("colors contain valid hexadecimal digits");
        let red = linear_channel(((rgb >> 16) & 0xff) as u8);
        let green = linear_channel(((rgb >> 8) & 0xff) as u8);
        let blue = linear_channel((rgb & 0xff) as u8);
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    fn contrast_ratio(foreground: &str, background: &str) -> f64 {
        let foreground = relative_luminance(foreground);
        let background = relative_luminance(background);
        let (lighter, darker) = if foreground > background {
            (foreground, background)
        } else {
            (background, foreground)
        };
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn semantic_colors_meet_wcag_contrast() {
        let backgrounds = [
            ("canvas", color::BG_CANVAS),
            ("panel", color::BG_PANEL),
            ("surface", color::BG_SURFACE),
            ("sunken", color::BG_SUNKEN),
        ];
        for (name, background) in backgrounds {
            let ratio = contrast_ratio(color::FG_FAINT, background);
            assert!(ratio >= 4.5, "faint text on {name} must reach 4.5:1, got {ratio:.2}:1");
        }

        let accent_fills = [
            ("default", color::ACCENT_FILL),
            ("hover", color::ACCENT_FILL_HOVER),
            ("active", color::ACCENT_FILL_ACTIVE),
        ];
        for (name, fill) in accent_fills {
            let ratio = contrast_ratio(color::FG_ON_ACCENT, fill);
            assert!(
                ratio >= 4.5,
                "white text on accent fill {name} must reach 4.5:1, got {ratio:.2}:1"
            );
        }

        let focus_ratio = contrast_ratio(color::ACCENT_DEFAULT, color::BG_CANVAS);
        assert!(
            focus_ratio >= 3.0,
            "accent focus/link color on canvas must reach 3:1, got {focus_ratio:.2}:1"
        );
    }
}
