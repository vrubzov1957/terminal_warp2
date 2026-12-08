//! Product theme registry shared by the GPUI chrome and the terminal surface.
//!
//! The UI used to own a block of `const` colors and the terminal owned a second static ANSI
//! array. Iteration 148 needs both to switch together, so the registry lives in `nexus-domain`:
//! [`active_theme`] is cheap (an atomic index into a static table), and callers on both sides
//! read one source of truth.
//!
//! Iteration 154 ports the 41 Rex themes (`theme_rex`) and keeps the three historical palettes as
//! compatibility entries. New installs default to the Merino pair; a stored legacy `theme` value
//! migrates into the matching Dark/Light slot without silently recoloring an existing install.

use crate::style::RgbColor;
use serde::Deserialize;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

/// Default pair for a fresh config and the System appearance mode.
pub const DEFAULT_DARK_THEME: &str = "merino-dark";
pub const DEFAULT_LIGHT_THEME: &str = "merino-light";

const THEMES_JSON: &str = include_str!("../../../assets/themes/nexus-themes.json");
/// Number of historical palettes kept ahead of the Rex themes in the data file.
const LEGACY_THEME_COUNT: usize = 3;

/// Whether a theme is meant for a dark or a light appearance.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeAppearance {
    #[default]
    Dark,
    Light,
}

impl ThemeAppearance {
    #[must_use]
    pub const fn config_name(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

/// Selectable historical product theme. Kept as a compatibility alias for the three pre-154
/// palettes; the Rex registry is keyed by string.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ThemeId {
    /// The pre-148 Nexus Eva Dim palette.
    #[default]
    Legacy,
    /// Horizon by Jolaleye (`jolaleye/horizon-theme-vscode`).
    Horizon,
    /// The light sibling of Horizon, exposed as its own selectable theme rather than a
    /// light/dark switch inside one theme.
    HorizonBright,
}

impl ThemeId {
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "horizon" => Self::Horizon,
            "horizon-bright" => Self::HorizonBright,
            // `nexus-eva-dim` is the historical stored value. Empty/unknown values also stay
            // on Legacy so an upgrade never recolors an existing install silently.
            _ => Self::Legacy,
        }
    }

    /// Stable value written to the legacy `AppearanceConfig.theme` field.
    #[must_use]
    pub const fn config_name(self) -> &'static str {
        match self {
            Self::Legacy => "nexus-eva-dim",
            Self::Horizon => "horizon",
            Self::HorizonBright => "horizon-bright",
        }
    }

    #[must_use]
    pub const fn key(self) -> &'static str {
        self.config_name()
    }
}

/// Opaque UI colors. Consumers convert them into their renderer's color type.
#[derive(Clone, Copy, Debug)]
pub struct UiPalette {
    pub background: RgbColor,
    pub surface: RgbColor,
    pub surface_raised: RgbColor,
    pub surface_muted: RgbColor,
    pub foreground: RgbColor,
    pub muted: RgbColor,
    pub faint: RgbColor,
    pub accent: RgbColor,
    pub accent_soft: RgbColor,
    pub pastel_teal: RgbColor,
    pub ip_address: RgbColor,
    pub success: RgbColor,
    pub semantic_command_valid: RgbColor,
    pub semantic_command_invalid: RgbColor,
    pub semantic_subcommand: RgbColor,
    pub semantic_existing_path: RgbColor,
    pub warning: RgbColor,
    pub danger: RgbColor,
    pub danger_soft: RgbColor,
    pub border: RgbColor,
    /// Active pane outline: a neutral gray that is brighter than `border` on dark themes
    /// and darker on light themes. It deliberately does not use the accent.
    pub active_border: RgbColor,
    pub block_tint: RgbColor,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub key: &'static str,
    pub name: &'static str,
    pub appearance: ThemeAppearance,
    pub ui: UiPalette,
    pub terminal_background: RgbColor,
    pub terminal_foreground: RgbColor,
    pub terminal_cursor: RgbColor,
    pub terminal_cursor_text: RgbColor,
    pub terminal_selection: RgbColor,
    pub terminal_selection_foreground: RgbColor,
    /// ANSI 0..15 in terminal order.
    pub ansi: [RgbColor; 16],
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);
static THEMES: OnceLock<Vec<&'static Theme>> = OnceLock::new();

#[derive(Deserialize)]
struct ThemeFile {
    #[allow(dead_code)]
    schema: String,
    themes: Vec<ThemeSpec>,
}

#[derive(Deserialize)]
struct ThemeSpec {
    key: String,
    name: String,
    appearance: ThemeAppearance,
    ui: UiPaletteSpec,
    terminal: TerminalSpec,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UiPaletteSpec {
    background: HexColor,
    surface: HexColor,
    surface_raised: HexColor,
    surface_muted: HexColor,
    foreground: HexColor,
    muted: HexColor,
    faint: HexColor,
    accent: HexColor,
    accent_soft: HexColor,
    pastel_teal: HexColor,
    ip_address: HexColor,
    success: HexColor,
    semantic_command_valid: HexColor,
    semantic_command_invalid: HexColor,
    semantic_subcommand: HexColor,
    semantic_existing_path: HexColor,
    warning: HexColor,
    danger: HexColor,
    danger_soft: HexColor,
    border: HexColor,
    active_border: HexColor,
    block_tint: HexColor,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TerminalSpec {
    background: HexColor,
    foreground: HexColor,
    cursor: HexColor,
    cursor_text: HexColor,
    selection: HexColor,
    selection_foreground: HexColor,
    ansi: Vec<HexColor>,
}

#[derive(Clone, Copy, Debug)]
struct HexColor(RgbColor);

impl<'de> Deserialize<'de> for HexColor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        let hex = value.trim().strip_prefix('#').unwrap_or(value.trim());
        if hex.len() != 6 {
            return Err(serde::de::Error::custom(format!(
                "expected a #rrggbb color, got {value:?}"
            )));
        }
        u32::from_str_radix(hex, 16)
            .map(|hex| Self(RgbColor::from_hex(hex)))
            .map_err(|error| serde::de::Error::custom(format!("invalid color {value:?}: {error}")))
    }
}

impl UiPaletteSpec {
    fn into_palette(self) -> UiPalette {
        UiPalette {
            background: self.background.0,
            surface: self.surface.0,
            surface_raised: self.surface_raised.0,
            surface_muted: self.surface_muted.0,
            foreground: self.foreground.0,
            muted: self.muted.0,
            faint: self.faint.0,
            accent: self.accent.0,
            accent_soft: self.accent_soft.0,
            pastel_teal: self.pastel_teal.0,
            ip_address: self.ip_address.0,
            success: self.success.0,
            semantic_command_valid: self.semantic_command_valid.0,
            semantic_command_invalid: self.semantic_command_invalid.0,
            semantic_subcommand: self.semantic_subcommand.0,
            semantic_existing_path: self.semantic_existing_path.0,
            warning: self.warning.0,
            danger: self.danger.0,
            danger_soft: self.danger_soft.0,
            border: self.border.0,
            active_border: self.active_border.0,
            block_tint: self.block_tint.0,
        }
    }
}

impl ThemeSpec {
    fn into_theme(self) -> Result<Theme, String> {
        let mut ansi = [RgbColor::new(0, 0, 0); 16];
        if self.terminal.ansi.len() != ansi.len() {
            return Err(format!(
                "theme {} has {} ANSI colors, expected 16",
                self.key,
                self.terminal.ansi.len()
            ));
        }
        for (slot, color) in ansi.iter_mut().zip(self.terminal.ansi) {
            *slot = color.0;
        }
        Ok(Theme {
            key: leak(self.key),
            name: leak(self.name),
            appearance: self.appearance,
            ui: self.ui.into_palette(),
            terminal_background: self.terminal.background.0,
            terminal_foreground: self.terminal.foreground.0,
            terminal_cursor: self.terminal.cursor.0,
            terminal_cursor_text: self.terminal.cursor_text.0,
            terminal_selection: self.terminal.selection.0,
            terminal_selection_foreground: self.terminal.selection_foreground.0,
            ansi,
        })
    }
}

/// Theme keys and names live for the whole process. The registry is built once from the
/// embedded JSON, so leaking two short strings per theme is bounded and keeps `Theme` `Copy`
/// and every accessor allocation-free.
fn leak(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}

fn load_themes() -> Result<Vec<Theme>, String> {
    let file: ThemeFile = serde_json::from_str(THEMES_JSON)
        .map_err(|error| format!("embedded Rex theme JSON is invalid: {error}"))?;
    if file.schema != "nexus-terminal-themes/1" {
        return Err(format!("unexpected theme schema {:?}", file.schema));
    }
    file.themes.into_iter().map(ThemeSpec::into_theme).collect()
}

fn registry() -> &'static [&'static Theme] {
    THEMES
        .get_or_init(|| {
            match load_themes() {
                Ok(themes) => {
                    let themes: &'static [Theme] = Box::leak(themes.into_boxed_slice());
                    themes.iter().collect()
                }
                Err(error) => {
                    // The data is embedded and covered by tests; this keeps a broken resource
                    // from taking the whole application down if a future edit slips through.
                    eprintln!("nexus-domain: embedded themes failed to load: {error}");
                    Vec::new()
                }
            }
        })
        .as_slice()
}

/// Every selectable theme: the three historical palettes followed by the 41 Rex themes.
#[must_use]
pub fn theme_list() -> &'static [&'static Theme] {
    registry()
}

#[must_use]
pub fn rex_theme_count() -> usize {
    registry().len().saturating_sub(LEGACY_THEME_COUNT)
}

#[must_use]
pub fn theme_by_key(key: &str) -> Option<&'static Theme> {
    let key = key.trim();
    registry()
        .iter()
        .copied()
        .find(|theme| theme.key.eq_ignore_ascii_case(key))
}

#[must_use]
pub fn theme_key_exists(key: &str) -> bool {
    theme_by_key(key).is_some()
}

fn theme_index(key: &str) -> Option<usize> {
    let key = key.trim();
    registry()
        .iter()
        .position(|theme| theme.key.eq_ignore_ascii_case(key))
}

#[must_use]
pub fn theme(id: ThemeId) -> &'static Theme {
    theme_by_key(id.key()).expect("historical theme is present in nexus-themes.json")
}

/// Currently active theme. The process starts on Legacy so unit tests and tools that never
/// install a config see the historical colors; the app selects the configured key at startup.
#[must_use]
pub fn active_theme() -> &'static Theme {
    let themes = registry();
    themes
        .get(usize::from(ACTIVE.load(Ordering::Relaxed)))
        .copied()
        .or_else(|| themes.first().copied())
        .expect("the embedded theme registry must contain at least one theme")
}

#[must_use]
pub fn active_theme_key() -> &'static str {
    active_theme().key
}

#[must_use]
pub fn active_theme_appearance() -> ThemeAppearance {
    active_theme().appearance
}

#[must_use]
pub fn active_theme_id() -> ThemeId {
    match active_theme_key() {
        "horizon" => ThemeId::Horizon,
        "horizon-bright" => ThemeId::HorizonBright,
        _ => ThemeId::Legacy,
    }
}

/// Switch by stable key. Returns `false` and keeps the current theme for an unknown key.
pub fn set_active_theme_key(key: &str) -> bool {
    let Some(index) = theme_index(key) else {
        return false;
    };
    ACTIVE.store(u8::try_from(index).unwrap_or(0), Ordering::Relaxed);
    true
}

pub fn set_active_theme(id: ThemeId) {
    let _ = set_active_theme_key(id.key());
}

pub fn set_active_theme_by_name(name: &str) {
    let _ = set_active_theme_key(name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_values_match_the_pre_148_palette() {
        let theme = theme(ThemeId::Legacy);
        assert_eq!(theme.ui.background.to_hex(), 0x002a_3b4d);
        assert_eq!(theme.ui.accent.to_hex(), 0x001d_d6d3);
        assert_eq!(theme.ansi[4].to_hex(), 0x0017_e1dc);
        assert_eq!(theme.terminal_foreground.to_hex(), 0x009f_a3a7);
    }

    #[test]
    fn horizon_matches_the_upstream_theme() {
        let theme = theme(ThemeId::Horizon);
        assert_eq!(theme.ui.background.to_hex(), 0x001c_1e26);
        assert_eq!(theme.ui.foreground.to_hex(), 0x00d5_d8da);
        assert_eq!(theme.ui.accent.to_hex(), 0x00ec_697a);
        assert_eq!(theme.ansi[1].to_hex(), 0x00e9_5678);
        assert_eq!(theme.ansi[2].to_hex(), 0x0029_d398);
        assert_eq!(theme.terminal_cursor.to_hex(), 0x00ec_697a);
    }

    #[test]
    fn bright_variant_is_light_and_uses_the_horizon_accent() {
        let theme = theme(ThemeId::HorizonBright);
        assert_eq!(theme.ui.background.to_hex(), 0x00ff_ffff);
        assert_eq!(theme.ui.foreground.to_hex(), 0x0014_141a);
        assert_eq!(theme.ui.accent.to_hex(), 0x00ec_697a);
        assert_eq!(theme.terminal_background.to_hex(), 0x00ff_ffff);
        assert_eq!(theme.appearance, ThemeAppearance::Light);
    }

    #[test]
    fn config_names_round_trip_and_unknown_falls_back_to_legacy() {
        assert_eq!(ThemeId::from_name("horizon"), ThemeId::Horizon);
        assert_eq!(ThemeId::from_name("horizon-bright"), ThemeId::HorizonBright);
        assert_eq!(
            ThemeId::from_name(ThemeId::Legacy.config_name()),
            ThemeId::Legacy
        );
        assert_eq!(ThemeId::from_name("nexus-eva-dim"), ThemeId::Legacy);
        assert_eq!(ThemeId::from_name(""), ThemeId::Legacy);
        assert_eq!(ThemeId::from_name("unknown"), ThemeId::Legacy);
    }

    #[test]
    fn rex_registry_has_all_41_themes_with_unique_keys() {
        assert_eq!(rex_theme_count(), 41);
        let mut keys = std::collections::HashSet::new();
        for theme in theme_list() {
            assert!(keys.insert(theme.key), "duplicate theme key {}", theme.key);
        }
        assert_eq!(theme_list().len(), 3 + 41);
    }

    #[test]
    fn merino_pair_is_present_with_the_expected_appearances() {
        let dark = theme_by_key("merino-dark").expect("merino-dark is registered");
        let light = theme_by_key("merino-light").expect("merino-light is registered");
        assert_eq!(dark.appearance, ThemeAppearance::Dark);
        assert_eq!(light.appearance, ThemeAppearance::Light);
        assert_ne!(dark.terminal_background, light.terminal_background);
    }

    #[test]
    fn every_rex_theme_has_16_ansi_colors_and_a_visible_accent() {
        for theme in theme_list()
            .iter()
            .filter(|theme| theme.key != "nexus-eva-dim")
        {
            assert_eq!(theme.ansi.len(), 16, "{}", theme.key);
            assert_ne!(theme.ui.accent, theme.ui.background, "{}", theme.key);
            assert_ne!(theme.ui.foreground, theme.ui.background, "{}", theme.key);
        }
    }

    #[test]
    fn key_switch_round_trips_and_rejects_unknown_keys() {
        let previous = active_theme_key();
        assert!(set_active_theme_key("merino-dark"));
        assert_eq!(active_theme_key(), "merino-dark");
        assert!(!set_active_theme_key("no-such-theme"));
        assert_eq!(active_theme_key(), "merino-dark");
        assert!(set_active_theme_key(previous));
    }
}
