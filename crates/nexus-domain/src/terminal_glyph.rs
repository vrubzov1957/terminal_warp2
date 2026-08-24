//! Shared terminal glyph/fallback policy derived from the supplied Warp reference snapshot.
//!
//! The authoritative emulator still owns PTY cursor, wrapping, and every cell width: fallback
//! roles decide only WHICH bundled font draws a grapheme, never how many grid cells it occupies.
//! Presentation concerns (font choice, glyph overhang) must not rewrite layout — programs pad
//! their rows against their own width tables, so any producer-side narrowing shifts every later
//! column exactly like the emoji-width bug this module's old compaction policy caused.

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
    fn plain_ascii_does_not_enter_the_fallback_pack() {
        assert_eq!(fallback_role_for_grapheme("A"), None);
        assert_eq!(fallback_role_for_grapheme("0"), None);
    }
}
