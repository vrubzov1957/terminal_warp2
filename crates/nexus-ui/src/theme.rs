use gpui::{Rgba, rgb};
use nexus_domain::{RgbColor, TerminalPalette};

pub struct Palette;

impl Palette {
    pub const BACKGROUND_HEX: u32 = TerminalPalette::BACKGROUND.to_hex();
    pub const SURFACE_HEX: u32 = 0x0030_465a;
    pub const SURFACE_RAISED_HEX: u32 = 0x0038_4d60;
    pub const SURFACE_MUTED_HEX: u32 = 0x0027_3b4e;
    pub const PRIVATE_SURFACE_HEX: u32 = 0x0020_2a35;
    pub const FOREGROUND_HEX: u32 = 0x00d7_dde4;
    pub const TERMINAL_FOREGROUND_HEX: u32 = TerminalPalette::FOREGROUND.to_hex();
    pub const MUTED_HEX: u32 = 0x009a_a9b6;
    pub const FAINT_HEX: u32 = 0x0070_8393;
    pub const ACCENT_HEX: u32 = 0x001d_d6d3;
    pub const ACCENT_SOFT_HEX: u32 = 0x0032_7a83;
    pub const PASTEL_TEAL_HEX: u32 = 0x008f_cfc9;
    pub const IP_ADDRESS_HEX: u32 = 0x00cb_a6f7;
    pub const SUCCESS_HEX: u32 = 0x0083_e178;
    pub const SEMANTIC_COMMAND_VALID_HEX: u32 = 0x005e_e561;
    pub const SEMANTIC_COMMAND_INVALID_HEX: u32 = 0x00f0_5f68;
    pub const SEMANTIC_SUBCOMMAND_HEX: u32 = 0x0017_e1dc;
    pub const SEMANTIC_EXISTING_PATH_HEX: u32 = 0x007b_ad9b;
    pub const WARNING_HEX: u32 = 0x00f0_c46c;
    pub const DANGER_HEX: u32 = 0x00ff_6d7a;
    pub const DANGER_SOFT_HEX: u32 = 0x004b_3545;
    pub const BORDER_HEX: u32 = 0x0042_586b;
    pub const BLOCK_TINT_HEX: u32 = 0x0033_757c;

    #[must_use]
    pub fn background() -> Rgba {
        rgb(Self::BACKGROUND_HEX)
    }

    #[must_use]
    pub fn surface() -> Rgba {
        rgb(Self::SURFACE_HEX)
    }

    #[must_use]
    pub fn surface_raised() -> Rgba {
        rgb(Self::SURFACE_RAISED_HEX)
    }

    #[must_use]
    pub fn surface_muted() -> Rgba {
        rgb(Self::SURFACE_MUTED_HEX)
    }

    #[must_use]
    pub fn private_surface() -> Rgba {
        rgb(Self::PRIVATE_SURFACE_HEX)
    }

    #[must_use]
    pub fn foreground() -> Rgba {
        rgb(Self::FOREGROUND_HEX)
    }

    #[must_use]
    pub fn terminal_foreground() -> Rgba {
        rgb(Self::TERMINAL_FOREGROUND_HEX)
    }

    #[must_use]
    pub fn muted() -> Rgba {
        rgb(Self::MUTED_HEX)
    }

    #[must_use]
    pub fn faint() -> Rgba {
        rgb(Self::FAINT_HEX)
    }

    #[must_use]
    pub fn accent() -> Rgba {
        rgb(Self::ACCENT_HEX)
    }

    #[must_use]
    pub fn accent_soft() -> Rgba {
        rgb(Self::ACCENT_SOFT_HEX)
    }

    #[must_use]
    pub fn pastel_teal() -> Rgba {
        rgb(Self::PASTEL_TEAL_HEX)
    }

    #[must_use]
    pub fn ip_address() -> Rgba {
        rgb(Self::IP_ADDRESS_HEX)
    }

    #[must_use]
    pub fn success() -> Rgba {
        rgb(Self::SUCCESS_HEX)
    }

    #[must_use]
    pub fn semantic_command_valid() -> Rgba {
        rgb(Self::SEMANTIC_COMMAND_VALID_HEX)
    }

    #[must_use]
    pub fn semantic_command_invalid() -> Rgba {
        rgb(Self::SEMANTIC_COMMAND_INVALID_HEX)
    }

    #[must_use]
    pub fn semantic_subcommand() -> Rgba {
        rgb(Self::SEMANTIC_SUBCOMMAND_HEX)
    }

    #[must_use]
    pub fn semantic_existing_path() -> Rgba {
        rgb(Self::SEMANTIC_EXISTING_PATH_HEX)
    }

    #[must_use]
    pub fn warning() -> Rgba {
        rgb(Self::WARNING_HEX)
    }

    #[must_use]
    pub fn danger() -> Rgba {
        rgb(Self::DANGER_HEX)
    }

    #[must_use]
    pub fn danger_soft() -> Rgba {
        rgb(Self::DANGER_SOFT_HEX)
    }

    #[must_use]
    pub fn border() -> Rgba {
        rgb(Self::BORDER_HEX)
    }

    #[must_use]
    pub fn block_tint() -> Rgba {
        rgb(Self::BLOCK_TINT_HEX)
    }
}

#[must_use]
pub fn domain_color(value: RgbColor) -> Rgba {
    rgb((u32::from(value.r) << 16) | (u32::from(value.g) << 8) | u32::from(value.b))
}
