use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    fs,
    path::{Component, Path, PathBuf},
};

const MAX_CATALOG_BYTES: u64 = 8 * 1024 * 1024;
const MAX_CATALOG_PACKAGES: usize = 50_000;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillCatalogIndex {
    pub schema_version: u32,
    pub generated_at: Option<String>,
    pub packages: Vec<SkillCatalogEntry>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillCatalogEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// `mini_app` or `agent_skill`; unknown values remain catalog metadata only.
    pub kind: Option<String>,
    pub source: Option<String>,
    /// Optional local package directory used by file-based mirrors and tests.
    pub local_path: Option<PathBuf>,
    pub aliases: Vec<String>,
}

impl SkillCatalogEntry {
    #[must_use]
    pub fn install_command(&self) -> String {
        format!("/skill install {}", self.id)
    }

    #[must_use]
    pub fn search_terms(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.id.as_str())
            .chain(std::iter::once(self.name.as_str()))
            .chain(self.aliases.iter().map(String::as_str))
    }

    #[must_use]
    pub fn parsed_version(&self) -> Option<Version> {
        Version::parse(&self.version).ok()
    }

    #[must_use]
    pub fn is_agent_skill(&self) -> bool {
        self.kind
            .as_deref()
            .is_some_and(|kind| matches!(kind, "agent_skill" | "agent-skill" | "agent"))
    }
}

impl SkillCatalogIndex {
    pub fn load_from_directory(directory: &Path) -> anyhow::Result<Self> {
        let path = directory.join("index.json");
        if !path.is_file() {
            return Ok(Self {
                schema_version: 1,
                ..Self::default()
            });
        }
        let metadata = fs::metadata(&path)?;
        anyhow::ensure!(
            metadata.len() <= MAX_CATALOG_BYTES,
            "skill catalog index exceeds the 8 MiB limit"
        );
        let source = fs::read_to_string(&path)?;
        let mut index: Self = serde_json::from_str(&source)?;
        anyhow::ensure!(
            matches!(index.schema_version, 0 | 1),
            "unsupported skill catalog schema {}",
            index.schema_version
        );
        anyhow::ensure!(
            index.packages.len() <= MAX_CATALOG_PACKAGES,
            "skill catalog contains too many packages"
        );
        if index.schema_version == 0 {
            index.schema_version = 1;
        }
        index.packages.retain(valid_catalog_entry);
        index.packages.sort_by(|left, right| left.id.cmp(&right.id));
        index.packages.dedup_by(|left, right| left.id == right.id);
        Ok(index)
    }

    #[must_use]
    pub fn exact(&self, query: &str) -> Option<&SkillCatalogEntry> {
        let query = normalize_lookup(query);
        self.packages.iter().find(|entry| {
            entry
                .search_terms()
                .any(|term| normalize_lookup(term) == query)
        })
    }

    #[must_use]
    pub fn suggestions(&self, query: &str, limit: usize) -> Vec<SkillCatalogEntry> {
        ranked_catalog_entries(&self.packages, query, limit)
    }
}

pub(crate) fn resolve_catalog_local_path(
    cache_directory: &Path,
    entry: &SkillCatalogEntry,
) -> Option<PathBuf> {
    let path = entry.local_path.as_ref()?;
    if !valid_catalog_local_path(path) {
        return None;
    }
    Some(if path.is_absolute() {
        path.clone()
    } else {
        cache_directory.join(path)
    })
}

pub(crate) fn normalize_lookup(value: &str) -> String {
    value
        .trim()
        .trim_matches('/')
        .chars()
        .filter_map(|character| {
            if character.is_ascii_alphanumeric() {
                Some(character.to_ascii_lowercase())
            } else if matches!(character, '-' | '_' | '.' | ' ') {
                Some('-')
            } else {
                None
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

pub(crate) fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    let query = normalize_lookup(query);
    let candidate = normalize_lookup(candidate);
    if query.is_empty() || candidate.is_empty() {
        return None;
    }
    if query == candidate {
        return Some(20_000);
    }
    if candidate.starts_with(&query) {
        return Some(15_000 - i64::try_from(candidate.len()).unwrap_or(i64::MAX));
    }
    if candidate.contains(&query) {
        return Some(12_000 - i64::try_from(candidate.len()).unwrap_or(i64::MAX));
    }

    let mut query_chars = query.chars();
    let mut expected = query_chars.next()?;
    let mut gaps = 0_i64;
    let mut matched = 0_i64;
    for character in candidate.chars() {
        if character == expected {
            matched += 1;
            if let Some(next) = query_chars.next() {
                expected = next;
            } else {
                return Some(8_000 + matched * 32 - gaps);
            }
        } else if matched > 0 {
            gaps += 1;
        }
    }
    None
}

fn ranked_catalog_entries(
    entries: &[SkillCatalogEntry],
    query: &str,
    limit: usize,
) -> Vec<SkillCatalogEntry> {
    let mut ranked = entries
        .iter()
        .filter_map(|entry| {
            entry
                .search_terms()
                .filter_map(|term| fuzzy_score(query, term))
                .max()
                .map(|score| (Reverse(score), entry))
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.id.cmp(&right.1.id))
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, entry)| entry.clone())
        .collect()
}

fn valid_catalog_entry(entry: &SkillCatalogEntry) -> bool {
    let id = entry.id.trim();
    let bytes = id.as_bytes();
    !id.is_empty()
        && id.len() <= 160
        && id != "catalog"
        && id.bytes().all(|byte| !byte.is_ascii_uppercase())
        && !id.contains("..")
        && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && !entry.name.trim().is_empty()
        && entry.name.chars().count() <= 160
        && entry.description.chars().count() <= 1_024
        && !entry.name.chars().any(char::is_control)
        && !entry.description.chars().any(char::is_control)
        && entry
            .source
            .as_deref()
            .is_none_or(|source| source.len() <= 2_048 && !source.chars().any(char::is_control))
        && entry
            .local_path
            .as_deref()
            .is_none_or(valid_catalog_local_path)
        && entry.kind.as_deref().is_none_or(|kind| {
            matches!(
                kind,
                "mini_app" | "mini-app" | "miniapp" | "agent_skill" | "agent-skill" | "agent"
            )
        })
        && entry.aliases.len() <= 64
        && entry.aliases.iter().all(|alias| {
            !alias.trim().is_empty()
                && alias.chars().count() <= 160
                && !alias.chars().any(|character| character.is_control())
        })
        && Version::parse(&entry.version).is_ok()
}

fn valid_catalog_local_path(path: &Path) -> bool {
    let display = path.to_string_lossy();
    display.len() <= 4_096
        && !display.chars().any(char::is_control)
        && (path.is_absolute()
            || path
                .components()
                .all(|component| matches!(component, Component::Normal(_))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_lookup_accepts_display_name_and_alias() {
        let index = SkillCatalogIndex {
            schema_version: 1,
            packages: vec![SkillCatalogEntry {
                id: "media-batch-converter".to_owned(),
                name: "Media Batch Converter".to_owned(),
                version: "1.0.0".to_owned(),
                aliases: vec!["media-conv".to_owned()],
                ..SkillCatalogEntry::default()
            }],
            ..SkillCatalogIndex::default()
        };
        assert!(index.exact("Media Batch Converter").is_some());
        assert!(index.exact("media-conv").is_some());
    }

    #[test]
    fn fuzzy_suggestion_matches_subsequence() {
        assert!(fuzzy_score("mbc", "media-batch-converter").is_some());
    }
    #[test]
    fn catalog_filters_path_like_and_reserved_package_ids() {
        for id in ["..", ".hidden", "a..b", "catalog", "Uppercase"] {
            let entry = SkillCatalogEntry {
                id: id.to_owned(),
                name: "Invalid".to_owned(),
                version: "1.0.0".to_owned(),
                ..SkillCatalogEntry::default()
            };
            assert!(!valid_catalog_entry(&entry), "{id:?} must be rejected");
        }
        let unknown_kind = SkillCatalogEntry {
            id: "valid-id".to_owned(),
            name: "Invalid kind".to_owned(),
            version: "1.0.0".to_owned(),
            kind: Some("future-runtime".to_owned()),
            ..SkillCatalogEntry::default()
        };
        assert!(!valid_catalog_entry(&unknown_kind));
    }

    #[test]
    fn catalog_local_paths_cannot_escape_with_parent_components() {
        let entry = SkillCatalogEntry {
            id: "valid-id".to_owned(),
            name: "Valid".to_owned(),
            version: "1.0.0".to_owned(),
            local_path: Some(PathBuf::from("../outside")),
            ..SkillCatalogEntry::default()
        };
        assert!(!valid_catalog_entry(&entry));
        assert!(resolve_catalog_local_path(Path::new("/cache"), &entry).is_none());
    }
}
