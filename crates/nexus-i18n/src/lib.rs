//! Small, dependency-light localization layer for Nexus Terminal.
//!
//! The English source text is the message id. There is no `en.json`: the identity mapping is
//! the English string itself, so an untranslated message can never render blank. A catalog is a
//! JSON object from English text to translated text and is embedded at build time; parsing is
//! lazy and a malformed catalog falls back to English instead of failing startup.
//!
//! The crate deliberately has no GPUI or domain dependency: settings, menus and the terminal
//! chrome all use the same `tr` function, and tests can exercise it without a window.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};

/// Languages Nexus Terminal can display.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// English is the source language and the identity catalog.
    #[default]
    En,
    /// Russian catalog (`assets/locales/ru.json`).
    Ru,
}

impl Language {
    /// Stable configuration code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
        }
    }

    /// Native language name for the settings picker.
    #[must_use]
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Ru => "Русский",
        }
    }

    /// Parse a configuration code. Unknown codes fall back to `None` so validation can report
    /// them instead of silently switching the interface language.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en-gb" => Some(Self::En),
            "ru" | "ru-ru" => Some(Self::Ru),
            _ => None,
        }
    }

    const fn index(self) -> u8 {
        match self {
            Self::En => 0,
            Self::Ru => 1,
        }
    }

    const fn from_index(index: u8) -> Self {
        match index {
            1 => Self::Ru,
            _ => Self::En,
        }
    }
}

static ACTIVE_LANGUAGE: AtomicU8 = AtomicU8::new(Language::En.index());

/// Parsed catalog. Keys and values are leaked once: the catalog is embedded, bounded and lives
/// for the whole process, which is exactly the lifetime `tr` promises.
struct Catalog {
    entries: HashMap<&'static str, &'static str>,
}

fn catalog(language: Language) -> Option<&'static Catalog> {
    match language {
        Language::En => None,
        Language::Ru => Some(RU_CATALOG.get_or_init(|| {
            parse_catalog(include_str!("../assets/locales/ru.json")).unwrap_or_else(|error| {
                tracing_fallback(&error);
                Catalog {
                    entries: HashMap::new(),
                }
            })
        })),
    }
}

fn tracing_fallback(error: &str) {
    // This crate has no tracing dependency on purpose. A malformed catalog is a build/data
    // defect, not a user-facing failure; keep the English identity and let the audit script
    // catch it before release.
    eprintln!("[nexus-i18n] invalid ru catalog, falling back to English: {error}");
}

fn parse_catalog(source: &str) -> Result<Catalog, String> {
    let raw: HashMap<String, String> =
        serde_json::from_str(source).map_err(|error| error.to_string())?;
    let mut entries = HashMap::with_capacity(raw.len());
    for (key, value) in raw {
        if key.trim().is_empty() || value.trim().is_empty() {
            return Err("catalog contains an empty id or value".to_owned());
        }
        let key: &'static str = Box::leak(key.into_boxed_str());
        let value: &'static str = Box::leak(value.into_boxed_str());
        entries.insert(key, value);
    }
    Ok(Catalog { entries })
}

static RU_CATALOG: OnceLock<Catalog> = OnceLock::new();

/// Currently selected language.
#[must_use]
pub fn language() -> Language {
    Language::from_index(ACTIVE_LANGUAGE.load(Ordering::Relaxed))
}

/// Switch the active language. The caller is responsible for repainting the UI.
pub fn set_language(language: Language) {
    ACTIVE_LANGUAGE.store(language.index(), Ordering::Relaxed);
}

/// Languages that have a non-empty catalog and may be offered in Settings.
///
/// English is always available; a language whose embedded catalog is empty is hidden instead of
/// presenting a picker that does nothing.
#[must_use]
pub fn available() -> Vec<Language> {
    let mut languages = vec![Language::En];
    if catalog(Language::Ru).is_some_and(|catalog| !catalog.entries.is_empty()) {
        languages.push(Language::Ru);
    }
    languages
}

/// Number of translated messages in a catalog, used by the coverage report.
#[must_use]
pub fn catalog_len(language: Language) -> usize {
    catalog(language).map_or(0, |catalog| catalog.entries.len())
}

/// Translate a static English message id.
///
/// A missing translation returns the English id; an empty or malformed catalog also returns the
/// English id. The result is always non-empty.
#[must_use]
pub fn tr(message: &'static str) -> &'static str {
    match language() {
        Language::En => message,
        Language::Ru => catalog(Language::Ru)
            .and_then(|catalog| catalog.entries.get(message).copied())
            .unwrap_or(message),
    }
}

/// Translate a message and replace `{name}` placeholders.
///
/// Placeholder parity is checked by `scripts/i18n_catalog.py`; at runtime an unknown placeholder
/// is left untouched so a translator mistake is visible rather than dropping text.
#[must_use]
pub fn tr_args(message: &'static str, args: &[(&str, &str)]) -> String {
    let mut text = tr(message).to_owned();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests share one process-wide language; serialize the ones that change it.
    fn with_language<T>(language: Language, run: impl FnOnce() -> T) -> T {
        // The comment above says "serialize", but there was no lock: two tests could observe each
        // other's language between `set_language` and the assertion. A poisoned lock still hands
        // the guard over, because the failure we care about is the language race, not a panic in
        // another test body.
        static LANGUAGE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LANGUAGE_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let previous = super::language();
        set_language(language);
        let result = run();
        set_language(previous);
        result
    }

    #[test]
    fn english_is_the_identity_and_never_empty() {
        with_language(Language::En, || {
            assert_eq!(tr("Settings"), "Settings");
            assert_eq!(
                tr("test-only: a message with no catalog entry"),
                "test-only: a message with no catalog entry"
            );
        });
    }

    #[test]
    fn russian_catalog_translates_known_messages() {
        assert!(available().contains(&Language::Ru));
        with_language(Language::Ru, || {
            assert_eq!(tr("Settings"), "Настройки");
            assert_eq!(tr("Cancel"), "Отмена");
        });
    }

    #[test]
    fn missing_translation_falls_back_to_english() {
        with_language(Language::Ru, || {
            assert_eq!(
                tr("test-only: this sentence is not translated yet"),
                "test-only: this sentence is not translated yet"
            );
        });
    }

    #[test]
    fn arguments_replace_placeholders_in_the_active_catalog() {
        with_language(Language::Ru, || {
            let text = tr_args("test-only: hello {name}", &[("name", "Мир")]);
            assert_eq!(text, "test-only: hello Мир");
        });
    }

    #[test]
    fn language_codes_round_trip() {
        for language in [Language::En, Language::Ru] {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        assert_eq!(Language::from_code("klingon"), None);
    }

    #[test]
    fn russian_catalog_has_no_empty_values() {
        assert!(catalog_len(Language::Ru) > 20);
    }
}
