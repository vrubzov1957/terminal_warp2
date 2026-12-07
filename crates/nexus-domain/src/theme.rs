//! Product theme registry shared by the GPUI chrome and the terminal surface.
//!
//! The UI used to own a block of `const` colors and the terminal owned a second static ANSI
//! array. Iteration 148 needs both to switch together, so the registry lives in `nexus-domain`:
//! [`active_theme`] is cheap (an atomic index into a static table), and callers on both sides
//! read one source of truth.
//!
//! Legacy values are byte-identical to the previous Eva/Dim palette. Existing configs map
//! `"nexus-eva-dim"` to [`ThemeId::Legacy`]; new installs default to Horizon.

use crate::style::RgbColor;
use std::sync::atomic::{AtomicU8, Ordering};

/// Selectable product theme.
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

    /// Stable value written to `AppearanceConfig.theme`.
    #[must_use]
    pub const fn config_name(self) -> &'static str {
        match self {
            Self::Legacy => "nexus-eva-dim",
            Self::Horizon => "horizon",
            Self::HorizonBright => "horizon-bright",
        }
    }

    #[must_use]
    const fn index(self) -> usize {
        match self {
            Self::Legacy => 0,
            Self::Horizon => 1,
            Self::HorizonBright => 2,
        }
    }

    #[must_use]
    const fn atomic_value(self) -> u8 {
        match self {
            Self::Legacy => 0,
            Self::Horizon => 1,
            Self::HorizonBright => 2,
        }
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
    pub id: ThemeId,
    pub name: &'static str,
    pub ui: UiPalette,
    pub terminal_background: RgbColor,
    pub terminal_foreground: RgbColor,
    pub terminal_cursor: RgbColor,
    /// ANSI 0..15 in terminal order.
    pub ansi: [RgbColor; 16],
}

const fn rgb(hex: u32) -> RgbColor {
    RgbColor::from_hex(hex)
}

const LEGACY: Theme = Theme {
    id: ThemeId::Legacy,
    name: "Nexus Eva Dim (Legacy)",
    ui: UiPalette {
        background: rgb(0x002a_3b4d),
        surface: rgb(0x0030_465a),
        surface_raised: rgb(0x0038_4d60),
        surface_muted: rgb(0x0027_3b4e),
        foreground: rgb(0x00d7_dde4),
        muted: rgb(0x009a_a9b6),
        faint: rgb(0x0070_8393),
        accent: rgb(0x001d_d6d3),
        accent_soft: rgb(0x0032_7a83),
        pastel_teal: rgb(0x008f_cfc9),
        ip_address: rgb(0x00cb_a6f7),
        success: rgb(0x0083_e178),
        semantic_command_valid: rgb(0x005e_e561),
        semantic_command_invalid: rgb(0x00f0_5f68),
        semantic_subcommand: rgb(0x0017_e1dc),
        semantic_existing_path: rgb(0x007b_ad9b),
        warning: rgb(0x00f0_c46c),
        danger: rgb(0x00ff_6d7a),
        danger_soft: rgb(0x004b_3545),
        border: rgb(0x0042_586b),
        active_border: rgb(0x005c_7a91),
        block_tint: rgb(0x0033_757c),
    },
    terminal_background: rgb(0x002a_3b4d),
    terminal_foreground: rgb(0x009f_a3a7),
    terminal_cursor: rgb(0x0017_e1dc),
    ansi: [
        rgb(0x001d_2b3a),
        rgb(0x00d9_7d8b),
        rgb(0x005e_e561),
        rgb(0x00c8_c858),
        rgb(0x0017_e1dc),
        rgb(0x00b6_9ad8),
        rgb(0x007b_ad9b),
        rgb(0x009f_a3a7),
        rgb(0x0070_8393),
        rgb(0x00ff_899d),
        rgb(0x005e_e561),
        rgb(0x00e7_d36f),
        rgb(0x008f_b8c9),
        rgb(0x00cb_a6f7),
        rgb(0x0017_e1dc),
        rgb(0x00d7_dde4),
    ],
};

// Values from `themes/horizon.json` in `jolaleye/horizon-theme-vscode`. ANSI normal/bright
// entries use the theme's terminal.ansi* colors; UI surfaces use editor/dropdown colors.
const HORIZON: Theme = Theme {
    id: ThemeId::Horizon,
    name: "Horizon",
    ui: UiPalette {
        background: rgb(0x001c_1e26),
        surface: rgb(0x0023_2530),
        surface_raised: rgb(0x002e_303e),
        // Horizon's sidebar/inactive-tab ground: darker than the editor background.
        surface_muted: rgb(0x0016_161c),
        foreground: rgb(0x00d5_d8da),
        // Chrome/icon gray and the softer secondary text from the InkVault Horizon
        // adaptation (`text.chrome`, `text.muted`).
        muted: rgb(0x00a6_a9b8),
        faint: rgb(0x008a_8d97),
        // Accent taken from the installed Zed Horizon terminal (`text.accent` family).
        // `#EC697A` is the warm coral the user selected; it is distinct from the danger red.
        accent: rgb(0x00ec_697a),
        accent_soft: rgb(0x005a_2a33),
        pastel_teal: rgb(0x0059_e1e3),
        ip_address: rgb(0x0026_bbd9),
        success: rgb(0x0027_d797),
        semantic_command_valid: rgb(0x0027_d797),
        semantic_command_invalid: rgb(0x00f4_3e5c),
        semantic_subcommand: rgb(0x00b8_77db),
        semantic_existing_path: rgb(0x0027_d797),
        warning: rgb(0x00fa_b795),
        danger: rgb(0x00f4_3e5c),
        danger_soft: rgb(0x004a_2330),
        border: rgb(0x002e_303e),
        active_border: rgb(0x006c_6f93),
        block_tint: rgb(0x0023_2530),
    },
    terminal_background: rgb(0x001c_1e26),
    terminal_foreground: rgb(0x00d5_d8da),
    terminal_cursor: rgb(0x00ec_697a),
    ansi: [
        rgb(0x0016_161c),
        rgb(0x00e9_5678),
        rgb(0x0029_d398),
        rgb(0x00fa_b795),
        rgb(0x0026_bbd9),
        rgb(0x00ee_64ac),
        rgb(0x0059_e1e3),
        rgb(0x00d5_d8da),
        rgb(0x006c_6f93),
        rgb(0x00ec_6a88),
        rgb(0x003f_daa4),
        rgb(0x00fb_c3a7),
        rgb(0x003f_c4de),
        rgb(0x00f0_75b5),
        rgb(0x006b_e4e6),
        rgb(0x00fd_f0ed),
    ],
};

// Light sibling values from `inkvault-horizon.json` ("Horizon Bright") in
// `inkvault_obsidian1`, with the product's lilac accent carried across both variants.
const HORIZON_BRIGHT: Theme = Theme {
    id: ThemeId::HorizonBright,
    name: "Horizon Bright",
    ui: UiPalette {
        background: rgb(0x00ff_ffff),
        surface: rgb(0x00fa_fafb),
        surface_raised: rgb(0x00ec_ecef),
        surface_muted: rgb(0x00ed_edef),
        foreground: rgb(0x0014_141a),
        muted: rgb(0x006b_6b75),
        faint: rgb(0x008a_8d97),
        accent: rgb(0x00ec_697a),
        accent_soft: rgb(0x00fb_e0e4),
        pastel_teal: rgb(0x001d_8991),
        ip_address: rgb(0x0026_bbd9),
        success: rgb(0x001e_b980),
        semantic_command_valid: rgb(0x001e_b980),
        semantic_command_invalid: rgb(0x00f4_3e5c),
        semantic_subcommand: rgb(0x008a_31b9),
        semantic_existing_path: rgb(0x001e_b980),
        warning: rgb(0x00b4_5309),
        danger: rgb(0x00f4_3e5c),
        danger_soft: rgb(0x00fb_e3e6),
        border: rgb(0x00e3_e3e7),
        active_border: rgb(0x00b7_bac7),
        block_tint: rgb(0x00f7_f7f8),
    },
    terminal_background: rgb(0x00ff_ffff),
    terminal_foreground: rgb(0x0014_141a),
    terminal_cursor: rgb(0x008a_31b9),
    ansi: [
        rgb(0x0014_141a),
        rgb(0x00da_103f),
        rgb(0x001e_b980),
        rgb(0x00b4_5309),
        rgb(0x001d_8991),
        rgb(0x008a_31b9),
        rgb(0x000e_7490),
        rgb(0x006b_6b75),
        rgb(0x008a_8d97),
        rgb(0x00f4_3e5c),
        rgb(0x0027_d797),
        rgb(0x00d9_7706),
        rgb(0x0026_bbd9),
        rgb(0x00b8_77db),
        rgb(0x000e_7490),
        rgb(0x0014_141a),
    ],
};

static THEMES: [Theme; 3] = [LEGACY, HORIZON, HORIZON_BRIGHT];
static ACTIVE: AtomicU8 = AtomicU8::new(0);

#[must_use]
pub fn theme(id: ThemeId) -> &'static Theme {
    &THEMES[id.index()]
}

/// Currently active theme. The process starts on Legacy so unit tests and tools that never
/// install a config see the historical colors; the app sets Horizon for a new install.
#[must_use]
pub fn active_theme() -> &'static Theme {
    theme(active_theme_id())
}

#[must_use]
pub fn active_theme_id() -> ThemeId {
    match ACTIVE.load(Ordering::Relaxed) {
        1 => ThemeId::Horizon,
        2 => ThemeId::HorizonBright,
        _ => ThemeId::Legacy,
    }
}

pub fn set_active_theme(id: ThemeId) {
    ACTIVE.store(id.atomic_value(), Ordering::Relaxed);
}

pub fn set_active_theme_by_name(name: &str) {
    set_active_theme(ThemeId::from_name(name));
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
}
