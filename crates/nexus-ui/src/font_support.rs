const RUNTIME_MONOSPACE_FALLBACKS: [&str; 7] = [
    "Hack",
    "Menlo",
    "Monaco",
    "Andale Mono",
    "Courier New",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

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
