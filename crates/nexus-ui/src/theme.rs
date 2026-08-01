use gpui::{Rgba, rgb};
use nexus_domain::RgbColor;

pub struct Palette;

impl Palette {
    pub const BACKGROUND_HEX: u32 = 0x2b4054;
    pub const SURFACE_HEX: u32 = 0x30465a;
    pub const SURFACE_RAISED_HEX: u32 = 0x384d60;
    pub const SURFACE_MUTED_HEX: u32 = 0x273b4e;
    pub const PRIVATE_SURFACE_HEX: u32 = 0x343941;
    pub const FOREGROUND_HEX: u32 = 0xd7dde4;
    pub const MUTED_HEX: u32 = 0x9aa9b6;
    pub const FAINT_HEX: u32 = 0x708393;
    pub const ACCENT_HEX: u32 = 0x1dd6d3;
    pub const ACCENT_SOFT_HEX: u32 = 0x327a83;
    pub const PASTEL_TEAL_HEX: u32 = 0x8fcfc9;
    pub const IP_ADDRESS_HEX: u32 = 0xcba6f7;
    pub const SUCCESS_HEX: u32 = 0x83e178;
    pub const WARNING_HEX: u32 = 0xf0c46c;
    pub const DANGER_HEX: u32 = 0xff6d7a;
    pub const DANGER_SOFT_HEX: u32 = 0x4b3545;
    pub const BORDER_HEX: u32 = 0x42586b;
    pub const BLOCK_TINT_HEX: u32 = 0x33757c;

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
pub fn terminal_palette() -> gpui_terminal::ColorPalette {
    gpui_terminal::ColorPalette::builder()
        .background(0x2b, 0x40, 0x54)
        .foreground(0xd7, 0xdd, 0xe4)
        .cursor(0x1d, 0xd6, 0xd3)
        .black(0x1d, 0x2b, 0x3a)
        .red(0xff, 0x6d, 0x7a)
        .green(0x83, 0xe1, 0x78)
        .yellow(0xf0, 0xc4, 0x6c)
        .blue(0x8f, 0xcf, 0xc9)
        .magenta(0xbb, 0x9a, 0xf7)
        .cyan(0x2a, 0xc3, 0xde)
        .white(0xc0, 0xca, 0xf5)
        .bright_black(0x70, 0x83, 0x93)
        .bright_red(0xff, 0x89, 0x9d)
        .bright_green(0xb9, 0xf2, 0x7c)
        .bright_yellow(0xff, 0xc7, 0x77)
        .bright_blue(0xa6, 0xde, 0xd8)
        .bright_magenta(0xcb, 0xa6, 0xf7)
        .bright_cyan(0x7d, 0xcf, 0xff)
        .bright_white(0xff, 0xff, 0xff)
        .build()
}

#[must_use]
pub fn domain_color(value: RgbColor) -> Rgba {
    rgb(((value.r as u32) << 16) | ((value.g as u32) << 8) | value.b as u32)
}
