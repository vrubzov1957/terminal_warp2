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
    pub fn terminal_background() -> Rgba {
        from_rgb(active_theme().terminal_background)
    }

    #[must_use]
    pub fn terminal_foreground() -> Rgba {
        from_rgb(active_theme().terminal_foreground)
    }

    /// Theme cursor color for the terminal grid. Beam/Block/Underline all use this token so the
    /// caret follows the active theme instead of the plain foreground.
    #[must_use]
    pub fn terminal_cursor() -> Rgba {
        from_rgb(active_theme().terminal_cursor)
    }

    /// Text color drawn on top of a block cursor.
    #[must_use]
    pub fn terminal_cursor_text() -> Rgba {
        from_rgb(active_theme().terminal_cursor_text)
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

    /// Low-alpha failure wash for a block card.
    ///
    /// `danger_soft` is a theme-provided solid (Horizon's is `#4a2330`) and reads as a flat red
    /// fill. The block needs the theme's `danger` hue at a low alpha over the block surface, so
    /// text contrast stays the same across all bundled themes.
    #[must_use]
    pub fn danger_surface() -> Rgba {
        let mut color = Self::danger();
        color.a *= 0.07;
        color
    }

    /// Failure border at a strength that is visible but not louder than the text.
    #[must_use]
    pub fn danger_border() -> Rgba {
        let mut color = Self::danger();
        color.a *= 0.45;
        color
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

/// Push the active product palette into gpui-component's global theme.
///
/// Widgets such as the command palette paint their popover, dividers and selection rows from
/// `cx.theme()`, not from [`Palette`]. Without this sync the palette stayed the library's default
/// near-black even on Horizon Bright and ignored the product accent. Call after every product
/// theme switch, before the next frame.
pub fn apply_component_theme(cx: &mut gpui::App) {
    // Light Rex themes need the component library's light mode for the widgets whose
    // defaults are not overwritten below (focus rings, disabled states, text selection).
    let mode = if nexus_domain::theme::active_theme().appearance
        == nexus_domain::theme::ThemeAppearance::Light
    {
        gpui_component::ThemeMode::Light
    } else {
        gpui_component::ThemeMode::Dark
    };
    gpui_component::Theme::change(mode, None, cx);
    let surface = Palette::surface();
    let foreground = Palette::foreground();
    let accent = Palette::accent();
    let background = Palette::background();
    let muted = Palette::surface_muted();
    let theme = gpui_component::Theme::global_mut(cx);
    // Rex reads rounder than the component library default (6 px). Input fields and the other
    // library surfaces share this token, so raising it here rounds every text field at once
    // instead of overriding each `Input` call site.
    theme.radius = gpui::px(10.0);
    theme.radius_lg = gpui::px(14.0);
    let colors = &mut theme.colors;
    colors.background = background.into();
    colors.foreground = foreground.into();
    colors.border = Palette::border().into();
    colors.popover = surface.into();
    colors.popover_foreground = foreground.into();
    colors.accent = accent.into();
    colors.accent_foreground = background.into();
    colors.primary = accent.into();
    colors.primary_foreground = background.into();
    colors.secondary = Palette::surface_raised().into();
    colors.secondary_foreground = foreground.into();
    colors.muted = muted.into();
    colors.muted_foreground = Palette::muted().into();
    colors.input = surface.into();
    colors.selection = Palette::accent_soft().into();
    colors.caret = accent.into();
    colors.list = surface.into();
    colors.list_hover = Palette::surface_raised().into();
    colors.list_active = Palette::accent_soft().into();
    colors.list_active_border = accent.into();
    colors.ring = accent.into();
    colors.danger = Palette::danger().into();
    colors.success = Palette::success().into();
    colors.warning = Palette::warning().into();
    colors.scrollbar = muted.into();
    colors.scrollbar_thumb = Palette::border().into();
    colors.scrollbar_thumb_hover = Palette::muted().into();
    colors.title_bar = muted.into();
    colors.title_bar_border = Palette::border().into();
    colors.tab_bar = muted.into();
    colors.tab = muted.into();
    colors.tab_active = surface.into();
    colors.tab_foreground = Palette::muted().into();
    colors.tab_active_foreground = foreground.into();
    // `ThemeTokens` is the legacy parallel surface (Kbd badges, gradients). Keep it in step with
    // `colors` so every component reads the same product palette.
    theme.tokens = (*colors).into();
    theme.muted_foreground = Palette::muted().into();
}

#[must_use]
pub fn domain_color(value: RgbColor) -> Rgba {
    rgb((u32::from(value.r) << 16) | (u32::from(value.g) << 8) | u32::from(value.b))
}

/// Resolve a terminal color through the *currently active* theme at paint time. This is the
/// client-side half of 156D: ANSI indices arrive unresolved, so switching the theme repaints
/// historic output without re-reading the daemon or rewriting the archive.
pub fn terminal_color(value: nexus_domain::TerminalColor) -> Rgba {
    domain_color(value.resolve())
}

fn from_rgb(value: RgbColor) -> Rgba {
    domain_color(value)
}

/// One type scale for the application chrome.
///
/// The root font size, the GPUI rem size (which drives `text_sm`/`text_xs` inside
/// gpui-component, including tooltips) and the explicit chrome sizes all derive from the
/// effective UI font size, so the `ui_font_size` and `zoom` settings move every surface
/// together instead of leaving literals behind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextScale {
    base: f32,
}

impl TextScale {
    #[must_use]
    pub fn from_ui_font_size(size: f32) -> Self {
        Self {
            base: size.clamp(6.0, 72.0),
        }
    }

    /// Base size used by the workspace root and settings body text.
    #[must_use]
    pub fn body(self) -> f32 {
        self.base
    }

    /// GPUI rem size. `text_sm()` (tooltips, component inputs) resolves to 0.875 × this.
    #[must_use]
    pub fn rem(self) -> f32 {
        self.base * 1.1
    }

    /// Tab labels are one step larger than body text, matching Rex.
    #[must_use]
    pub fn tab(self) -> f32 {
        self.base * 1.1
    }

    /// Pane header title, slightly smaller than the tab strip.
    #[must_use]
    pub fn pane_header(self) -> f32 {
        self.base * 0.95
    }

    /// Settings section title.
    #[must_use]
    pub fn settings_title(self) -> f32 {
        self.base * 1.5
    }

    /// Settings row label and description.
    #[must_use]
    pub fn settings(self) -> f32 {
        self.base
    }
}
