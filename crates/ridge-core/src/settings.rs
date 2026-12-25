//! Versioned user settings (`product-ux.md` §4.3, settled CHG-022).
//!
//! Same load honesty as §3.6: a missing file is a normal first run, while a
//! corrupt or unknown-version file falls back to defaults **with a surfaced
//! failure** — never silently. Values are clamped to the approved ranges on
//! load and save. The terminal font family / default shell / default cwd are
//! `Option`: `None` means "use the design-system default" so the token
//! definition stays the single source (`design-system.md` §1.6).

use serde::{Deserialize, Serialize};

pub const SETTINGS_VERSION: u32 = 1;
pub const FONT_SIZE_MIN: u16 = 8;
pub const FONT_SIZE_MAX: u16 = 32;
pub const SCROLLBACK_MIN: u16 = 100;
pub const SCROLLBACK_MAX: u16 = 10_000;
pub const SCROLLBACK_DEFAULT: u16 = 2_000;

/// The persisted settings document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub version: u32,
    /// Terminal font size in points, 8–32 (§4.3).
    pub font_size: u16,
    /// Scrollback lines, 100–10000 (§4.3).
    pub scrollback: u16,
    /// Terminal font family; `None` = `font.code.family` (design-system §1.6).
    pub font_family: Option<String>,
    /// Default shell command line; `None` = the login shell.
    pub default_shell: Option<String>,
    /// Default working directory; `None` = the home directory.
    pub default_cwd: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            font_size: 13,
            scrollback: SCROLLBACK_DEFAULT,
            font_family: None,
            default_shell: None,
            default_cwd: None,
        }
    }
}

impl Settings {
    /// Clamp every numeric field into the approved range (§4.3) and pin the
    /// version. Used on both load and save so a hostile file can never carry
    /// a setting the product rejects.
    pub fn clamped(mut self) -> Self {
        self.version = SETTINGS_VERSION;
        self.font_size = self.font_size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
        self.scrollback = self.scrollback.clamp(SCROLLBACK_MIN, SCROLLBACK_MAX);
        self
    }

    /// Load settings from raw bytes.
    ///
    /// - empty/whitespace -> defaults, no report (first run at the byte level)
    /// - corrupt JSON -> defaults **plus** a surfaced failure string
    /// - unknown version -> defaults **plus** a surfaced failure string
    ///
    /// The caller handles `NotFound` as a normal first run (no report).
    pub fn load(raw: &[u8]) -> (Self, Option<String>) {
        if raw.iter().all(u8::is_ascii_whitespace) {
            return (Self::default(), None);
        }
        let text = match std::str::from_utf8(raw) {
            Ok(text) => text,
            Err(error) => {
                return (Self::default(), Some(format!("设置读取失败：{error} → 默认")));
            }
        };
        match serde_json::from_str::<Settings>(text) {
            Ok(settings) if settings.version == SETTINGS_VERSION => (settings.clamped(), None),
            Ok(settings) => (
                Self::default(),
                Some(format!("设置版本 {} 未知 → 默认（已备份原文）", settings.version)),
            ),
            Err(error) => (Self::default(), Some(format!("设置损坏：{error} → 默认"))),
        }
    }

    /// Serialize the clamped settings as pretty versioned JSON.
    pub fn save(&self) -> Vec<u8> {
        let clamped = self.clone().clamped();
        serde_json::to_string_pretty(&clamped).unwrap_or_else(|_| "{}".to_string()).into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_approved_ranges() {
        let settings = Settings::default();
        assert_eq!(settings.version, SETTINGS_VERSION);
        assert_eq!(settings.font_size, 13);
        assert_eq!(settings.scrollback, SCROLLBACK_DEFAULT);
        assert_eq!(settings.font_family, None);
        assert_eq!(settings.default_shell, None);
        assert_eq!(settings.default_cwd, None);
    }

    #[test]
    fn clamping_pins_out_of_range_values() {
        let hostile = Settings { font_size: 900, scrollback: 1, ..Default::default() }.clamped();
        assert_eq!(hostile.font_size, FONT_SIZE_MAX);
        assert_eq!(hostile.scrollback, SCROLLBACK_MIN);
        let low = Settings { font_size: 1, scrollback: 65_000, ..Default::default() }.clamped();
        assert_eq!(low.font_size, FONT_SIZE_MIN);
        assert_eq!(low.scrollback, SCROLLBACK_MAX);
    }

    #[test]
    fn roundtrip_preserves_values_and_pretty_shape() {
        let settings = Settings {
            font_size: 17,
            scrollback: 5_000,
            font_family: Some("JetBrains Mono".into()),
            default_shell: Some("pwsh".into()),
            default_cwd: Some("D:/work".into()),
            ..Default::default()
        };
        let bytes = settings.save();
        let text = String::from_utf8(bytes).expect("utf8 json");
        assert!(text.contains('\n'), "pretty json");
        let (loaded, note) = Settings::load(text.as_bytes());
        assert_eq!(loaded, settings);
        assert_eq!(note, None);
    }

    #[test]
    fn corrupt_and_unknown_version_surface_a_report() {
        let (fallback, note) = Settings::load(b"{ not json");
        assert_eq!(fallback, Settings::default());
        assert!(note.is_some(), "corrupt must be reported");

        let future = br#"{"version":99,"font_size":13,"scrollback":2000,"font_family":null,"default_shell":null,"default_cwd":null}"#;
        let (fallback, note) = Settings::load(future);
        assert_eq!(fallback, Settings::default());
        assert!(note.is_some(), "unknown version must be reported");
    }

    #[test]
    fn empty_bytes_are_a_silent_first_run() {
        assert_eq!(Settings::load(b""), (Settings::default(), None));
        assert_eq!(Settings::load(b"   \n"), (Settings::default(), None));
    }
}
