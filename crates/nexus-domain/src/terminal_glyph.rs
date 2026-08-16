//! Shared terminal glyph policy derived from the supplied Warp source/fallback ranges.
//!
//! The authoritative emulator still owns PTY cursor/wrap semantics. The GPUI block presentation
//! layer has an explicit compatibility rule for *plain single-scalar* emoji whose observed Nexus
//! layout occupied one column more than the supplied Warp reference: presentation may compact that
//! span to one cell while leaving PTY bytes/model state untouched. Explicit VS16/ZWJ/keycap-style
//! sequences keep their model width. This policy is shared by session snapshots and UI fallback
//! selection so paint, selection, hit-testing and completed history agree on one presentation grid.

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
const WARP_EMOJI_SUPPLEMENTARY_RANGES: &[(u32, u32)] = &[
    (0x1F004, 0x1F004),
    (0x1F0CF, 0x1F0CF),
    (0x1F170, 0x1F171),
    (0x1F17E, 0x1F17F),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F1E6, 0x1F1FF),
    (0x1F201, 0x1F202),
    (0x1F21A, 0x1F21A),
    (0x1F22F, 0x1F22F),
    (0x1F232, 0x1F23A),
    (0x1F250, 0x1F251),
    (0x1F300, 0x1F321),
    (0x1F324, 0x1F393),
    (0x1F396, 0x1F397),
    (0x1F399, 0x1F39B),
    (0x1F39E, 0x1F3F0),
    (0x1F3F3, 0x1F3F5),
    (0x1F3F7, 0x1F4FD),
    (0x1F4FF, 0x1F53D),
    (0x1F549, 0x1F54E),
    (0x1F550, 0x1F567),
    (0x1F56F, 0x1F570),
    (0x1F573, 0x1F57A),
    (0x1F587, 0x1F587),
    (0x1F58A, 0x1F58D),
    (0x1F590, 0x1F590),
    (0x1F595, 0x1F596),
    (0x1F5A4, 0x1F5A5),
    (0x1F5A8, 0x1F5A8),
    (0x1F5B1, 0x1F5B2),
    (0x1F5BC, 0x1F5BC),
    (0x1F5C2, 0x1F5C4),
    (0x1F5D1, 0x1F5D3),
    (0x1F5DC, 0x1F5DE),
    (0x1F5E1, 0x1F5E1),
    (0x1F5E3, 0x1F5E3),
    (0x1F5E8, 0x1F5E8),
    (0x1F5EF, 0x1F5EF),
    (0x1F5F3, 0x1F5F3),
    (0x1F5FA, 0x1F64F),
    (0x1F680, 0x1F6C5),
    (0x1F6CB, 0x1F6D2),
    (0x1F6D5, 0x1F6D7),
    (0x1F6DC, 0x1F6E5),
    (0x1F6E9, 0x1F6E9),
    (0x1F6EB, 0x1F6EC),
    (0x1F6F0, 0x1F6F0),
    (0x1F6F3, 0x1F6FC),
    (0x1F7E0, 0x1F7EB),
    (0x1F7F0, 0x1F7F0),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1F9FF),
    (0x1FA70, 0x1FA7C),
    (0x1FA80, 0x1FA88),
    (0x1FA90, 0x1FABD),
    (0x1FABF, 0x1FAC5),
    (0x1FACE, 0x1FADB),
    (0x1FAE0, 0x1FAE8),
    (0x1FAF0, 0x1FAF8),
    (0xE0030, 0xE0039),
    (0xE0061, 0xE007A),
    (0xE007F, 0xE007F),
    (0xFE4E5, 0xFE4EE),
    (0xFE82C, 0xFE82C),
    (0xFE82E, 0xFE837),
];

const SYMBOLS2_RANGES: &[(u32, u32)] = &[
    // Arrows, mathematical/technical glyphs and control pictures. Emoji-preferred subranges are
    // resolved first, exactly as in Warp's generated fallback table; Braille remains Symbols 2.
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
        || scalar_in_ranges(scalar, WARP_EMOJI_SUPPLEMENTARY_RANGES)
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

/// Returns the cell span used by Nexus block presentation for a terminal grapheme.
///
/// Warp's supplied renderer demonstrates the key invariant that glyph raster metrics do not move
/// following terminal cells. Nexus additionally needs a GPUI presentation-compatibility rule for
/// the plain emoji scalars that are one column wider than the supplied visual reference. Keep
/// complex emoji sequences at their model width, but compact a plain single-scalar emoji to one
/// presentation cell. The glyph itself is not scaled or substituted and may visually overhang.
#[must_use]
pub fn terminal_presentation_cell_width(grapheme: &str, model_cell_width: u8) -> u8 {
    if model_cell_width <= 1 {
        return model_cell_width.max(1);
    }
    if grapheme.contains('\u{fe0f}')
        || grapheme.contains('\u{200d}')
        || grapheme.contains('\u{20e3}')
    {
        return model_cell_width;
    }
    let mut characters = grapheme.chars();
    let Some(first) = characters.next() else {
        return model_cell_width;
    };
    if characters.next().is_none()
        && matches!(
            fallback_role_for_scalar(first),
            Some(TerminalFallbackRole::Emoji)
        )
    {
        1
    } else {
        model_cell_width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_problem_glyphs_match_warp_fallback_policy() {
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
    fn supplementary_emoji_ranges_follow_the_reference_instead_of_a_broad_plane_catch_all() {
        assert_eq!(
            fallback_role_for_scalar('🔄'),
            Some(TerminalFallbackRole::Emoji)
        );
        assert_eq!(
            fallback_role_for_scalar('🀄'),
            Some(TerminalFallbackRole::Emoji)
        );
        // U+1F322 is deliberately absent from the supplied Warp Noto Color Emoji map.
        assert_eq!(fallback_role_for_scalar('🌢'), None);
    }

    #[test]
    fn fallback_policy_never_substitutes_one_scalar_for_another() {
        assert_eq!(
            fallback_role_for_grapheme("🔄"),
            Some(TerminalFallbackRole::Emoji)
        );
        assert_eq!(
            fallback_role_for_grapheme("⏳"),
            Some(TerminalFallbackRole::Emoji)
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
    fn plain_emoji_presentation_compacts_only_simple_scalars() {
        assert_eq!(terminal_presentation_cell_width("✅", 2), 1);
        assert_eq!(terminal_presentation_cell_width("⏩", 2), 1);
        assert_eq!(terminal_presentation_cell_width("⏳", 2), 1);
        assert_eq!(terminal_presentation_cell_width("🔄", 2), 1);
        assert_eq!(terminal_presentation_cell_width("👩‍💻", 2), 2);
        assert_eq!(terminal_presentation_cell_width("✅\u{fe0f}", 2), 2);
        assert_eq!(terminal_presentation_cell_width("界", 2), 2);
        assert_eq!(terminal_presentation_cell_width("⠋", 1), 1);
    }

    #[test]
    fn plain_ascii_does_not_enter_the_fallback_pack() {
        assert_eq!(fallback_role_for_grapheme("A"), None);
        assert_eq!(fallback_role_for_grapheme("0"), None);
    }
}
