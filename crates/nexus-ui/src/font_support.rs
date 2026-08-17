use crate::font_fallback_map::{TerminalFallbackRole, fallback_role_for_grapheme};

const RUNTIME_MONOSPACE_FALLBACKS: [&str; 7] = [
    "Hack",
    "Menlo",
    "Monaco",
    "Andale Mono",
    "Courier New",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

const TERMINAL_SYMBOL_FALLBACKS: [&str; 5] = [
    "Noto Sans Symbols 2",
    "Noto Sans Symbols",
    "Apple Symbols",
    "Segoe UI Symbol",
    "DejaVu Sans",
];
const TERMINAL_EMOJI_FALLBACKS: [&str; 4] = [
    "Noto Color Emoji",
    "Apple Color Emoji",
    "Segoe UI Emoji",
    "Twemoji Mozilla",
];
const TERMINAL_NERD_FALLBACKS: [&str; 4] = [
    "Hack Nerd Font",
    "Hack Nerd Font Mono",
    "Symbols Nerd Font Mono",
    "Symbols Nerd Font",
];

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TerminalFallbackFontFamilies {
    pub symbols: Option<String>,
    pub emoji: Option<String>,
    pub nerd: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalGlyphPresentation {
    Base,
    TextSymbol,
    Emoji,
    NerdSymbol,
}

impl TerminalGlyphPresentation {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::TextSymbol => "text-symbol",
            Self::Emoji => "emoji",
            Self::NerdSymbol => "nerd-symbol",
        }
    }
}

#[must_use]
pub fn normalized_font_family_names<I>(families: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let mut families = families.into_iter().collect::<Vec<_>>();
    families.sort_by_key(|name| name.to_lowercase());
    families.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    families
}

#[must_use]
pub fn font_family_available(families: &[String], requested: &str) -> bool {
    families
        .iter()
        .any(|family| family.eq_ignore_ascii_case(requested.trim()))
}

fn first_available_family(families: &[String], candidates: &[&str]) -> Option<String> {
    candidates.iter().find_map(|candidate| {
        families
            .iter()
            .find(|family| family.eq_ignore_ascii_case(candidate))
            .cloned()
    })
}

#[must_use]
pub fn resolve_terminal_fallback_font_families(
    families: &[String],
) -> TerminalFallbackFontFamilies {
    TerminalFallbackFontFamilies {
        symbols: first_available_family(families, &TERMINAL_SYMBOL_FALLBACKS),
        emoji: first_available_family(families, &TERMINAL_EMOJI_FALLBACKS),
        nerd: first_available_family(families, &TERMINAL_NERD_FALLBACKS),
    }
}

#[must_use]
pub fn resolve_runtime_terminal_font_family(requested: &str, families: &[String]) -> String {
    let requested = requested.trim();
    if let Some(family) = families
        .iter()
        .find(|family| family.eq_ignore_ascii_case(requested))
    {
        return family.clone();
    }
    for fallback in RUNTIME_MONOSPACE_FALLBACKS {
        if let Some(family) = families
            .iter()
            .find(|family| family.eq_ignore_ascii_case(fallback))
        {
            return family.clone();
        }
    }
    if requested.is_empty() {
        "monospace".to_owned()
    } else {
        requested.to_owned()
    }
}

#[must_use]
pub fn terminal_glyph_presentation(grapheme: &str, _cell_width: u8) -> TerminalGlyphPresentation {
    match fallback_role_for_grapheme(grapheme) {
        Some(TerminalFallbackRole::Emoji) => TerminalGlyphPresentation::Emoji,
        Some(TerminalFallbackRole::Symbols2) => TerminalGlyphPresentation::TextSymbol,
        Some(TerminalFallbackRole::Nerd) => TerminalGlyphPresentation::NerdSymbol,
        None => TerminalGlyphPresentation::Base,
    }
}

#[must_use]
pub fn terminal_text_presentation_candidate(grapheme: &str, cell_width: u8) -> bool {
    cell_width == 1
        && !grapheme.contains('\u{fe0f}')
        && !grapheme.contains('\u{200d}')
        && !grapheme.contains('\u{fe0e}')
        && grapheme.chars().count() == 1
        && grapheme.chars().next().is_some_and(|character| {
            !character.is_alphanumeric() && !character.is_whitespace() && !character.is_control()
        })
}

#[must_use]
pub fn terminal_font_family_name_is_usable(family: &str) -> bool {
    let normalized = family.trim().to_lowercase();
    !normalized.is_empty()
        && ![
            "symbol",
            "symbols",
            "icon",
            "icons",
            "emoji",
            "dingbat",
            "wingding",
            "webding",
            "nerd font symbols",
        ]
        .iter()
        .any(|token| normalized.contains(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requested_family_wins_case_insensitively() {
        let families = vec!["Menlo".to_owned(), "PT Mono".to_owned()];
        assert_eq!(
            resolve_runtime_terminal_font_family("pt mono", &families),
            "PT Mono"
        );
    }

    #[test]
    fn unavailable_hack_uses_a_real_installed_monospace_fallback() {
        let families = vec!["Courier New".to_owned(), "Menlo".to_owned()];
        assert_eq!(
            resolve_runtime_terminal_font_family("Hack", &families),
            "Menlo"
        );
    }

    #[test]
    fn terminal_fallback_stack_prefers_warp_compatible_symbol_and_emoji_families() {
        let families = vec![
            "Apple Color Emoji".to_owned(),
            "Apple Symbols".to_owned(),
            "Noto Sans Symbols 2".to_owned(),
            "Noto Color Emoji".to_owned(),
            "Hack Nerd Font Mono".to_owned(),
            "Hack Nerd Font".to_owned(),
        ];
        assert_eq!(
            resolve_terminal_fallback_font_families(&families),
            TerminalFallbackFontFamilies {
                symbols: Some("Noto Sans Symbols 2".to_owned()),
                emoji: Some("Noto Color Emoji".to_owned()),
                nerd: Some("Hack Nerd Font".to_owned()),
            }
        );
    }

    #[test]
    fn terminal_glyph_presentation_matches_reference_fallback_ranges() {
        assert_eq!(
            terminal_glyph_presentation("⏩", 1),
            TerminalGlyphPresentation::Emoji
        );
        assert_eq!(
            terminal_glyph_presentation("⏳", 1),
            TerminalGlyphPresentation::Emoji
        );
        assert_eq!(
            terminal_glyph_presentation("⚡", 1),
            TerminalGlyphPresentation::NerdSymbol
        );
        assert_eq!(
            terminal_glyph_presentation("⠋", 1),
            TerminalGlyphPresentation::TextSymbol
        );
        assert_eq!(
            terminal_glyph_presentation("⏩\u{fe0f}", 2),
            TerminalGlyphPresentation::Emoji
        );
        assert_eq!(
            terminal_glyph_presentation("⏩\u{fe0e}", 1),
            TerminalGlyphPresentation::TextSymbol
        );
        assert_eq!(
            terminal_glyph_presentation("👩‍💻", 2),
            TerminalGlyphPresentation::Emoji
        );
        assert_eq!(
            terminal_glyph_presentation("\u{e0b0}", 1),
            TerminalGlyphPresentation::NerdSymbol
        );
    }

    #[test]
    fn terminal_text_presentation_policy_respects_explicit_emoji_sequences() {
        assert!(terminal_text_presentation_candidate("⏩", 1));
        assert!(!terminal_text_presentation_candidate("⏩\u{fe0f}", 1));
        assert!(!terminal_text_presentation_candidate("⏩\u{fe0e}", 1));
        assert!(!terminal_text_presentation_candidate("👩‍💻", 2));
        assert!(!terminal_text_presentation_candidate("A", 1));
    }

    #[test]
    fn terminal_font_family_name_gate_rejects_symbol_only_families() {
        assert!(terminal_font_family_name_is_usable("Hack"));
        assert!(terminal_font_family_name_is_usable("PT Mono"));
        assert!(!terminal_font_family_name_is_usable("Apple Symbols"));
        assert!(!terminal_font_family_name_is_usable("Nerd Font Symbols"));
        assert!(!terminal_font_family_name_is_usable("Color Emoji"));
    }

    #[test]
    fn normalization_deduplicates_family_names_without_hiding_system_fonts() {
        let families = normalized_font_family_names(vec![
            "PT Mono".to_owned(),
            "pt mono".to_owned(),
            "Andale Mono".to_owned(),
        ]);
        assert_eq!(families.len(), 2);
        assert!(font_family_available(&families, "PT Mono"));
        assert!(font_family_available(&families, "Andale Mono"));
    }
}
