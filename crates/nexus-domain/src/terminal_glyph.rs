//! Shared terminal glyph/fallback policy derived from the supplied Warp reference snapshot.
//!
//! The authoritative emulator still owns PTY cursor and wrapping. Semantic block presentation may
//! narrow a plain, single-scalar fallback glyph when the emulator's Unicode table marks it wide but
//! the reference fallback is a monospace/symbol cell. This never rewrites the Unicode scalar and it
//! never applies to explicit VS16/ZWJ/keycap sequences or ordinary CJK/wide text.

use std::cmp::Ordering;

use crate::terminal_glyph_ranges::{WARP_EMOJI_RANGES, WARP_NERD_RANGES, WARP_SYMBOLS2_RANGES};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalFallbackRole {
    Emoji,
    Symbols2,
    Nerd,
}

fn scalar_in_ranges(scalar: u32, ranges: &[(u32, u32)]) -> bool {
    ranges
        .binary_search_by(|(start, end)| {
            if *end < scalar {
                Ordering::Less
            } else if *start > scalar {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

#[must_use]
pub fn fallback_role_for_scalar(character: char) -> Option<TerminalFallbackRole> {
    let scalar = u32::from(character);
    if scalar_in_ranges(scalar, WARP_EMOJI_RANGES) {
        Some(TerminalFallbackRole::Emoji)
    } else if scalar_in_ranges(scalar, WARP_SYMBOLS2_RANGES) {
        Some(TerminalFallbackRole::Symbols2)
    } else if scalar_in_ranges(scalar, WARP_NERD_RANGES) {
        Some(TerminalFallbackRole::Nerd)
    } else {
        // The supplied Warp table has additional families (for example Noto Sans Symbols and CJK
        // families) that Nexus does not bundle. Leaving those scalars unmapped is safer than
        // coercing them into Symbols2/Nerd and changing artwork or metrics unexpectedly.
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

/// Returns the cell span used by Nexus semantic-block presentation for a terminal grapheme.
///
/// Warp resolves many plain symbols (including U+26A1 HIGH VOLTAGE SIGN) to a terminal-oriented
/// fallback family, while the supplied Warp visual reference does not show the extra semantic-block
/// column observed in Nexus for those cases. Keep the emulator authoritative for PTY state,
/// but let the semantic block use one presentation cell for a *plain single scalar* that is covered
/// by one of the deterministic Warp-compatible fallback families Nexus actually bundles.
///
/// The glyph is painted at normal terminal font size and may overhang the cell. Explicit emoji
/// sequences and unmapped wide text keep the model width.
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
    if characters.next().is_none() && fallback_role_for_scalar(first).is_some() {
        1
    } else {
        model_cell_width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_problem_glyphs_match_exact_bundled_warp_fallback_arms() {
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
            fallback_role_for_grapheme("⚡"),
            Some(TerminalFallbackRole::Nerd)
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
    fn generated_ranges_do_not_force_unbundled_warp_families_into_symbols2() {
        // U+23B0 is in Warp's Noto Sans Symbols arm, not its Symbols2/Nerd/Emoji arms. Nexus does
        // not bundle Noto Sans Symbols, so this must stay on base/platform fallback rather than be
        // silently routed to the wrong deterministic family.
        assert_eq!(fallback_role_for_scalar('⎰'), None);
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
        // U+1F322 belongs to Warp's Symbols2 arm, not its Noto Color Emoji arm.
        assert_eq!(
            fallback_role_for_scalar('🌢'),
            Some(TerminalFallbackRole::Symbols2)
        );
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
    fn plain_reference_fallback_glyphs_compact_without_touching_wide_text_or_sequences() {
        assert_eq!(terminal_presentation_cell_width("✅", 2), 1);
        assert_eq!(terminal_presentation_cell_width("⏩", 2), 1);
        assert_eq!(terminal_presentation_cell_width("⏳", 2), 1);
        assert_eq!(terminal_presentation_cell_width("🔄", 2), 1);
        assert_eq!(terminal_presentation_cell_width("⚡", 2), 1);
        assert_eq!(terminal_presentation_cell_width("⌘", 2), 1);
        assert_eq!(terminal_presentation_cell_width("👩‍💻", 2), 2);
        assert_eq!(terminal_presentation_cell_width("✅\u{fe0f}", 2), 2);
        assert_eq!(terminal_presentation_cell_width("界", 2), 2);
        assert_eq!(terminal_presentation_cell_width("⎰", 2), 2);
        assert_eq!(terminal_presentation_cell_width("⠋", 1), 1);
    }

    #[test]
    fn plain_ascii_does_not_enter_the_fallback_pack() {
        assert_eq!(fallback_role_for_grapheme("A"), None);
        assert_eq!(fallback_role_for_grapheme("0"), None);
    }
}
