//! Versioned user settings (`product-ux.md` §4.3, settled CHG-022).
//!
//! Same load honesty as §3.6: a missing file is a normal first run, while a
//! corrupt or unknown-version file falls back to defaults **with a surfaced
//! failure** — never silently. Values are clamped to the approved ranges on
//! load and save. The terminal font family / default shell / default cwd are
//! `Option`: `None` means "use the design-system default" so the token
//! definition stays the single source (`design-system.md` §1.6).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const SETTINGS_VERSION: u32 = 1;
pub const THEME_VERSION: u32 = 1;
pub const FONT_SIZE_MIN: u16 = 8;
pub const FONT_SIZE_MAX: u16 = 32;
pub const SCROLLBACK_MIN: u16 = 100;
pub const SCROLLBACK_MAX: u16 = 10_000;
pub const SCROLLBACK_DEFAULT: u16 = 2_000;

/// The persisted settings document (versioned, §4.3).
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
    /// Active theme id (design-system §2.1); `None` = the built-in
    /// `ridge-dark`.
    #[serde(default)]
    pub theme: Option<String>,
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
            theme: None,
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

    #[test]
    fn settings_without_a_theme_field_still_load() {
        let legacy = br#"{"version":1,"font_size":13,"scrollback":2000,"font_family":null,"default_shell":null,"default_cwd":null}"#;
        let (loaded, note) = Settings::load(legacy);
        assert_eq!(note, None);
        assert_eq!(loaded.theme, None);
    }
}

// ---------------------------------------------------------------------------
// User theme files (`design-system.md` §2.1)
// ---------------------------------------------------------------------------

/// A theme's `type` (§2.1): `dark` or `light`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeKind {
    Dark,
    Light,
}

/// The optional per-theme background (§2.1): `image` is `null` or a
/// path/resource, `opacity` a 0–1 float.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ThemeBackground {
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub opacity: f32,
}

/// The first-frame loader's two colours (§2.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ThemeLoader {
    #[serde(default)]
    pub primary: Option<String>,
    #[serde(default)]
    pub secondary: Option<String>,
}

/// One theme in a theme file; `colors` keys are design-system token names
/// (§1) — the token table is the only source of names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeEntry {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: ThemeKind,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    #[serde(default)]
    pub background: ThemeBackground,
    #[serde(default)]
    pub loader: ThemeLoader,
}

/// A versioned theme document (§2.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeDocument {
    pub version: u32,
    #[serde(default)]
    pub themes: Vec<ThemeEntry>,
}

/// Every `color.*`, `state.*` and `terminal.*` token name design-system §1
/// defines (§1.2–§1.4) — the only keys a theme's `colors` may use.
pub const DESIGN_COLOR_TOKENS: &[&str] = &[
    "color.bg.canvas",
    "color.bg.panel",
    "color.bg.surface",
    "color.bg.sunken",
    "color.fg.default",
    "color.fg.muted",
    "color.fg.faint",
    "color.fg.on-accent",
    "color.border.default",
    "color.border.strong",
    "color.accent.default",
    "color.accent.hover",
    "color.accent.active",
    "color.accent.fill",
    "color.accent.fill-hover",
    "color.accent.fill-active",
    "color.accent.subtle",
    "color.status.info.fg",
    "color.status.info.bg",
    "color.status.success.fg",
    "color.status.success.bg",
    "color.status.warning.fg",
    "color.status.warning.bg",
    "color.status.danger.fg",
    "color.status.danger.bg",
    "color.overlay.scrim",
    "state.hover",
    "state.active",
    "state.selected",
    "state.disabled",
    "terminal.bg",
    "terminal.fg",
    "terminal.cursor",
    "terminal.cursor-text",
    "terminal.selection.bg",
    "terminal.scrollbar",
    "terminal.scrollbar.hover",
    "terminal.ansi.0",
    "terminal.ansi.1",
    "terminal.ansi.2",
    "terminal.ansi.3",
    "terminal.ansi.4",
    "terminal.ansi.5",
    "terminal.ansi.6",
    "terminal.ansi.7",
    "terminal.ansi.8",
    "terminal.ansi.9",
    "terminal.ansi.10",
    "terminal.ansi.11",
    "terminal.ansi.12",
    "terminal.ansi.13",
    "terminal.ansi.14",
    "terminal.ansi.15",
];

/// Whether `name` is a design-system color token (§1.2–§1.4).
pub fn is_design_color_token(name: &str) -> bool {
    DESIGN_COLOR_TOKENS.contains(&name)
}

impl ThemeEntry {
    /// Every §1.4 theme must supply all 16 ANSI entries.
    fn missing_ansi(&self) -> Vec<String> {
        (0..16)
            .map(|index| format!("terminal.ansi.{index}"))
            .filter(|name| !self.colors.contains_key(name))
            .collect()
    }

    /// The token table is the only source of names (§2.1): an unknown key or
    /// a missing ANSI slot is reported, never silently accepted.
    fn validate(&mut self) -> Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("主题缺少 id".to_string());
        }
        if let Some(unknown) = self.colors.keys().find(|key| !is_design_color_token(key)) {
            return Err(format!("未知 token：{unknown}"));
        }
        let missing = self.missing_ansi();
        if !missing.is_empty() {
            return Err(format!("缺少 ANSI 槽位：{}", missing.join(", ")));
        }
        Ok(())
    }
}

impl ThemeDocument {
    /// Load a theme file with the same honesty as settings: empty bytes are
    /// silent, while corrupt JSON and unknown versions are reported with the
    /// original byte count preserved (the file is never rewritten).
    ///
    /// Returns the valid theme entries and the surfaced failure notes.
    pub fn load(raw: &[u8]) -> (Vec<ThemeEntry>, Vec<String>) {
        if raw.iter().all(u8::is_ascii_whitespace) {
            return (Vec::new(), Vec::new());
        }
        let bytes = raw.len();
        let text = match std::str::from_utf8(raw) {
            Ok(text) => text,
            Err(error) => {
                return (
                    Vec::new(),
                    vec![format!("主题文件损坏：{error} → 跳过（保留原始 {bytes} 字节）")],
                );
            }
        };
        let document = match serde_json::from_str::<ThemeDocument>(text) {
            Ok(document) => document,
            Err(error) => {
                return (
                    Vec::new(),
                    vec![format!("主题文件损坏：{error} → 跳过（保留原始 {bytes} 字节）")],
                );
            }
        };
        if document.version != THEME_VERSION {
            return (
                Vec::new(),
                vec![format!(
                    "主题文件版本 {} 未知 → 跳过（保留原始 {bytes} 字节）",
                    document.version
                )],
            );
        }
        let mut entries = Vec::new();
        let mut notes = Vec::new();
        for mut entry in document.themes {
            match entry.validate() {
                Ok(()) => entries.push(entry),
                Err(error) => notes.push(format!("主题 {} 无效：{error} → 跳过", entry.id)),
            }
        }
        (entries, notes)
    }

    /// Serialize the document as pretty versioned JSON.
    pub fn save(&self) -> Vec<u8> {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string()).into_bytes()
    }
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    fn entry(id: &str) -> ThemeEntry {
        let mut colors = BTreeMap::new();
        colors.insert("color.bg.canvas".to_string(), "#101010".to_string());
        colors.insert("terminal.ansi.0".to_string(), "#000000".to_string());
        for index in 1..16 {
            colors.insert(format!("terminal.ansi.{index}"), format!("#{index:02x}0000"));
        }
        ThemeEntry {
            id: id.to_string(),
            label: "Test".to_string(),
            kind: ThemeKind::Dark,
            colors,
            background: ThemeBackground::default(),
            loader: ThemeLoader { primary: Some("#4f8cff".into()), secondary: None },
        }
    }

    #[test]
    fn theme_document_roundtrips() {
        let document = ThemeDocument { version: THEME_VERSION, themes: vec![entry("ridge-test")] };
        let bytes = document.save();
        let text = String::from_utf8(bytes).expect("utf8 json");
        assert!(text.contains('\n'), "pretty json");
        let (loaded, notes) = ThemeDocument::load(text.as_bytes());
        assert_eq!(notes, Vec::<String>::new());
        assert_eq!(loaded, document.themes);
    }

    #[test]
    fn corrupt_and_unknown_version_are_reported_with_raw_bytes() {
        let (themes, notes) = ThemeDocument::load(b"{ not json");
        assert!(themes.is_empty());
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("10 字节"), "raw byte count surfaced: {notes:?}");

        let future = br#"{"version":99,"themes":[]}"#;
        let (themes, notes) = ThemeDocument::load(future);
        assert!(themes.is_empty());
        assert!(notes[0].contains("99"), "unknown version surfaced: {notes:?}");
    }

    #[test]
    fn missing_and_unknown_tokens_are_rejected() {
        let mut bad = entry("ridge-bad");
        bad.colors.insert("color.not.a.token".to_string(), "#ffffff".to_string());
        let document = ThemeDocument { version: THEME_VERSION, themes: vec![bad] };
        let (themes, notes) = ThemeDocument::load(&document.save());
        assert!(themes.is_empty(), "unknown token skips the theme");
        assert!(notes[0].contains("color.not.a.token"));

        let mut short = entry("ridge-short");
        short.colors.remove("terminal.ansi.15");
        let document = ThemeDocument { version: THEME_VERSION, themes: vec![short] };
        let (themes, notes) = ThemeDocument::load(&document.save());
        assert!(themes.is_empty(), "all 16 ANSI slots are required");
        assert!(notes[0].contains("terminal.ansi.15"));
    }

    #[test]
    fn empty_theme_file_is_a_silent_no_op() {
        assert_eq!(ThemeDocument::load(b""), (Vec::new(), Vec::new()));
        assert_eq!(ThemeDocument::load(b"  \n"), (Vec::new(), Vec::new()));
    }
}
