//! Deterministic terminal fallback policy, modeled after Warp's generated Unicode fallback map.
//!
//! This layer selects artwork only. Terminal cell occupancy remains owned by the authoritative
//! `alacritty_terminal` grid. The bundled fallback pack is intentionally small: Noto Color Emoji,
//! Noto Sans Symbols 2 and Hack Nerd Font cover emoji, technical/Braille symbols and PUA
//! terminal icons without turning every terminal font choice into a bundled mega-font stack.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalFallbackRole {
    Emoji,
    Symbols2,
    Nerd,
}

const WARP_EMOJI_BMP_RANGES: &[(u32, u32)] = &[
    (0x200D, 0x200D),
    (0x20E3, 0x20E3),
    (0x2139, 0x2139),
    (0x231A, 0x231B),
    (0x2328, 0x2328),
    (0x23CF, 0x23CF),
    (0x23E9, 0x23F3),
    (0x23F8, 0x23FA),
    (0x24C2, 0x24C2),
    (0x2600, 0x2604),
    (0x260E, 0x260E),
    (0x2611, 0x2611),
    (0x2614, 0x2615),
    (0x2618, 0x2618),
    (0x261D, 0x261D),
    (0x2620, 0x2620),
    (0x2622, 0x2623),
    (0x2626, 0x2626),
    (0x262A, 0x262A),
    (0x262E, 0x262F),
    (0x2638, 0x263A),
    (0x2640, 0x2640),
    (0x2642, 0x2642),
    (0x2648, 0x2653),
    (0x265F, 0x2660),
    (0x2663, 0x2663),
    (0x2666, 0x2666),
    (0x2668, 0x2668),
    (0x267B, 0x267B),
    (0x267E, 0x267F),
    (0x2692, 0x2697),
    (0x2699, 0x2699),
    (0x269B, 0x269C),
    (0x26A0, 0x26A0),
    (0x26A7, 0x26A7),
    (0x26AA, 0x26AB),
    (0x26B0, 0x26B1),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26C8, 0x26C8),
    (0x26CE, 0x26CF),
    (0x26D1, 0x26D1),
    (0x26D3, 0x26D4),
    (0x26E9, 0x26EA),
    (0x26F0, 0x26F5),
    (0x26F7, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2702, 0x2702),
    (0x2705, 0x2705),
    (0x2708, 0x270D),
    (0x270F, 0x270F),
    (0x2712, 0x2712),
    (0x2714, 0x2714),
    (0x2716, 0x2716),
    (0x271D, 0x271D),
    (0x2721, 0x2721),
    (0x2728, 0x2728),
    (0x2733, 0x2734),
    (0x2744, 0x2744),
    (0x2747, 0x2747),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2763, 0x2764),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2934, 0x2935),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x3030, 0x3030),
    (0x303D, 0x303D),
    (0x3297, 0x3297),
    (0x3299, 0x3299),
];

const SYMBOLS2_RANGES: &[(u32, u32)] = &[
    // Arrows, mathematical/technical glyphs and control pictures. Emoji-specific scalars are
    // checked first, so e.g. U+23E9 still resolves to Noto Color Emoji.
    (0x2190, 0x22FF),
    (0x2300, 0x27FF),
    (0x2800, 0x28FF), // Braille spinner/dots.
    (0x2900, 0x2BFF),
    (0x1D300, 0x1D35F),
    (0x1FB00, 0x1FBFF),
];

const NERD_RANGES: &[(u32, u32)] = &[
    // Nerd Fonts primarily occupy the BMP private-use area, with newer generated glyphs in the
    // supplementary PUA. Keep this bounded to the ranges used by Nerd Fonts rather than mapping
    // all future private-use space to a single family.
    (0xE000, 0xF8FF),
    (0xF0000, 0xF1AFF),
];

fn scalar_in_ranges(scalar: u32, ranges: &[(u32, u32)]) -> bool {
    ranges
        .iter()
        .any(|(start, end)| scalar >= *start && scalar <= *end)
}

fn scalar_prefers_emoji(scalar: u32) -> bool {
    scalar_in_ranges(scalar, WARP_EMOJI_BMP_RANGES)
        // Warp's generated map routes the modern pictographic planes to Noto Color Emoji. The
        // exact generated file is much larger; this compact supplementary span covers the terminal
        // emoji workloads while the BMP table above preserves the important text/emoji boundary.
        || (0x1F000..=0x1FAFF).contains(&scalar)
        || (0xE0020..=0xE007F).contains(&scalar)
}

#[must_use]
pub fn fallback_role_for_scalar(character: char) -> Option<TerminalFallbackRole> {
    let scalar = u32::from(character);
    if scalar_prefers_emoji(scalar) {
        Some(TerminalFallbackRole::Emoji)
    } else if scalar_in_ranges(scalar, SYMBOLS2_RANGES) {
        Some(TerminalFallbackRole::Symbols2)
    } else if scalar_in_ranges(scalar, NERD_RANGES) {
        Some(TerminalFallbackRole::Nerd)
    } else {
        None
    }
}

#[must_use]
pub fn fallback_role_for_grapheme(grapheme: &str) -> Option<TerminalFallbackRole> {
    // Explicit Unicode presentation has priority over scalar defaults.
    if grapheme.contains('\u{fe0e}') {
        return Some(TerminalFallbackRole::Symbols2);
    }
    if grapheme.contains('\u{fe0f}')
        || grapheme.contains('\u{200d}')
        || grapheme.contains('\u{20e3}')
    {
        return Some(TerminalFallbackRole::Emoji);
    }
    if grapheme.chars().any(|character| {
        matches!(
            fallback_role_for_scalar(character),
            Some(TerminalFallbackRole::Nerd)
        )
    }) {
        return Some(TerminalFallbackRole::Nerd);
    }
    if grapheme.chars().any(|character| {
        matches!(
            fallback_role_for_scalar(character),
            Some(TerminalFallbackRole::Emoji)
        )
    }) {
        return Some(TerminalFallbackRole::Emoji);
    }

    let mut characters = grapheme.chars();
    let first = characters.next()?;
    if characters.next().is_none() {
        fallback_role_for_scalar(first)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_problem_glyphs_resolve_like_warp() {
        assert_eq!(
            fallback_role_for_grapheme("⏩"),
            Some(TerminalFallbackRole::Emoji)
        );
        assert_eq!(
            fallback_role_for_grapheme("⏳"),
            Some(TerminalFallbackRole::Emoji)
        );
        assert_eq!(
            fallback_role_for_grapheme("⚠"),
            Some(TerminalFallbackRole::Emoji)
        );
        assert_eq!(
            fallback_role_for_grapheme("✅"),
            Some(TerminalFallbackRole::Emoji)
        );
        assert_eq!(
            fallback_role_for_grapheme("🔄"),
            Some(TerminalFallbackRole::Emoji)
        );
        assert_eq!(
            fallback_role_for_grapheme("⠋"),
            Some(TerminalFallbackRole::Symbols2)
        );
        assert_eq!(
            fallback_role_for_grapheme("⌘"),
            Some(TerminalFallbackRole::Symbols2)
        );
        assert_eq!(
            fallback_role_for_grapheme("\u{e0b0}"),
            Some(TerminalFallbackRole::Nerd)
        );
    }

    #[test]
    fn variation_selectors_override_plain_scalar_mapping() {
        assert_eq!(
            fallback_role_for_grapheme("⏩\u{fe0e}"),
            Some(TerminalFallbackRole::Symbols2)
        );
        assert_eq!(
            fallback_role_for_grapheme("⏩\u{fe0f}"),
            Some(TerminalFallbackRole::Emoji)
        );
        assert_eq!(
            fallback_role_for_grapheme("👩‍💻"),
            Some(TerminalFallbackRole::Emoji)
        );
    }

    #[test]
    fn plain_ascii_does_not_enter_the_fallback_pack() {
        assert_eq!(fallback_role_for_grapheme("A"), None);
        assert_eq!(fallback_role_for_grapheme("0"), None);
    }
}
