use gpui::{Rgba, rgb};
use nexus_domain::{RgbColor, theme::active_theme};

/// UI color accessor over the active product theme.
///
/// The hundreds of `Palette::surface()` call sites stay unchanged; only the source of truth
/// moved to `nexus_domain::theme` so the chrome and the terminal ANSI palette switch together.
pub struct Palette;

impl Palette {
    #[must_use]
    pub fn background() -> Rgba {
        from_rgb(active_theme().ui.background)
    }

    #[must_use]
    pub fn surface() -> Rgba {
        from_rgb(active_theme().ui.surface)
    }

    #[must_use]
    pub fn surface_raised() -> Rgba {
        from_rgb(active_theme().ui.surface_raised)
    }

    #[must_use]
    pub fn surface_muted() -> Rgba {
        from_rgb(active_theme().ui.surface_muted)
    }

    #[must_use]
    pub fn foreground() -> Rgba {
        from_rgb(active_theme().ui.foreground)
    }

    #[must_use]
    pub fn terminal_foreground() -> Rgba {
        from_rgb(active_theme().terminal_foreground)
    }

    #[must_use]
    pub fn muted() -> Rgba {
        from_rgb(active_theme().ui.muted)
    }

    #[must_use]
    pub fn faint() -> Rgba {
        from_rgb(active_theme().ui.faint)
    }

    #[must_use]
    pub fn accent() -> Rgba {
        from_rgb(active_theme().ui.accent)
    }

    #[must_use]
    pub fn accent_soft() -> Rgba {
        from_rgb(active_theme().ui.accent_soft)
    }

    #[cfg_attr(not(feature = "mascot"), allow(dead_code))]
    #[must_use]
    pub fn pastel_teal() -> Rgba {
        from_rgb(active_theme().ui.pastel_teal)
    }

    #[must_use]
    pub fn ip_address() -> Rgba {
        from_rgb(active_theme().ui.ip_address)
    }

    #[must_use]
    pub fn success() -> Rgba {
        from_rgb(active_theme().ui.success)
    }

    #[must_use]
    pub fn semantic_command_valid() -> Rgba {
        from_rgb(active_theme().ui.semantic_command_valid)
    }

    #[must_use]
    pub fn semantic_command_invalid() -> Rgba {
        from_rgb(active_theme().ui.semantic_command_invalid)
    }

    #[must_use]
    pub fn semantic_subcommand() -> Rgba {
        from_rgb(active_theme().ui.semantic_subcommand)
    }

    #[must_use]
    pub fn semantic_existing_path() -> Rgba {
        from_rgb(active_theme().ui.semantic_existing_path)
    }

    #[must_use]
    pub fn warning() -> Rgba {
        from_rgb(active_theme().ui.warning)
    }

    #[must_use]
    pub fn danger() -> Rgba {
        from_rgb(active_theme().ui.danger)
    }

    #[must_use]
    pub fn danger_soft() -> Rgba {
        from_rgb(active_theme().ui.danger_soft)
    }

    #[must_use]
    pub fn border() -> Rgba {
        from_rgb(active_theme().ui.border)
    }

    #[must_use]
    pub fn active_border() -> Rgba {
        from_rgb(active_theme().ui.active_border)
    }

    #[must_use]
    pub fn block_tint() -> Rgba {
        from_rgb(active_theme().ui.block_tint)
    }
}

#[must_use]
pub fn domain_color(value: RgbColor) -> Rgba {
    rgb((u32::from(value.r) << 16) | (u32::from(value.g) << 8) | u32::from(value.b))
}

fn from_rgb(value: RgbColor) -> Rgba {
    domain_color(value)
}
