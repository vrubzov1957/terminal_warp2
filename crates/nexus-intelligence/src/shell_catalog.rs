use nexus_domain::ShellFamily;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_ITEMS_PER_KIND: usize = 10_000;
const MAX_NAME_BYTES: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellSymbolKind {
    Alias,
    Function,
    Builtin,
    Option,
    Environment,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct ShellSymbol {
    pub name: String,
    pub kind: ShellSymbolKind,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ShellCatalog {
    pub shell_family: ShellFamily,
    pub integration_version: Option<String>,
    pub symbols: Vec<ShellSymbol>,
    pub truncated: bool,
}

impl ShellCatalog {
    #[must_use]
    pub fn from_lists(
        shell_family: ShellFamily,
        integration_version: Option<String>,
        aliases: impl IntoIterator<Item = String>,
        functions: impl IntoIterator<Item = String>,
        builtins: impl IntoIterator<Item = String>,
        options: impl IntoIterator<Item = String>,
        environment: impl IntoIterator<Item = String>,
    ) -> Self {
        let mut catalog = Self {
            shell_family,
            integration_version,
            symbols: Vec::new(),
            truncated: false,
        };
        catalog.extend(ShellSymbolKind::Alias, aliases);
        catalog.extend(ShellSymbolKind::Function, functions);
        catalog.extend(ShellSymbolKind::Builtin, builtins);
        catalog.extend(ShellSymbolKind::Option, options);
        catalog.extend(ShellSymbolKind::Environment, environment);
        catalog.symbols.sort();
        catalog.symbols.dedup();
        catalog
    }

    pub fn merge(&mut self, other: &Self) {
        let mut symbols = self.symbols.iter().cloned().collect::<BTreeSet<_>>();
        symbols.extend(other.symbols.iter().cloned());
        self.symbols = symbols.into_iter().take(MAX_ITEMS_PER_KIND * 5).collect();
        self.truncated |= other.truncated || symbols_len_exceeds(&self.symbols);
        if self.integration_version.is_none() {
            self.integration_version
                .clone_from(&other.integration_version);
        }
    }

    #[must_use]
    pub fn names_by_kind(&self, kind: ShellSymbolKind) -> impl Iterator<Item = &str> {
        self.symbols
            .iter()
            .filter(move |symbol| symbol.kind == kind)
            .map(|symbol| symbol.name.as_str())
    }

    #[must_use]
    pub fn parse_private_payload(payload: &str) -> Option<Self> {
        // Private OSC 633 payload emitted by Nexus integration:
        // Catalog;shell=zsh;version=2;aliases=a,b;functions=f;builtins=cd;options=x;env=PATH
        let mut fields = payload.split(';');
        if fields.next()? != "Catalog" {
            return None;
        }
        let mut shell = ShellFamily::Unknown;
        let mut version = None;
        let mut aliases = Vec::new();
        let mut functions = Vec::new();
        let mut builtins = Vec::new();
        let mut options = Vec::new();
        let mut environment = Vec::new();
        for field in fields {
            let Some((key, value)) = field.split_once('=') else {
                continue;
            };
            match key {
                "shell" => shell = ShellFamily::from_executable_name(value),
                "version" => version = sanitize_name(value),
                "aliases" => aliases = parse_names(value),
                "functions" => functions = parse_names(value),
                "builtins" => builtins = parse_names(value),
                "options" => options = parse_names(value),
                "env" => environment = parse_names(value),
                _ => {}
            }
        }
        Some(Self::from_lists(
            shell,
            version,
            aliases,
            functions,
            builtins,
            options,
            environment,
        ))
    }

    fn extend(&mut self, kind: ShellSymbolKind, values: impl IntoIterator<Item = String>) {
        let mut count = 0usize;
        for value in values {
            if count >= MAX_ITEMS_PER_KIND {
                self.truncated = true;
                break;
            }
            if let Some(name) = sanitize_name(&value) {
                self.symbols.push(ShellSymbol { name, kind });
                count = count.saturating_add(1);
            }
        }
    }
}

fn parse_names(value: &str) -> Vec<String> {
    value
        .split(',')
        .filter_map(sanitize_name)
        .take(MAX_ITEMS_PER_KIND)
        .collect()
}

fn sanitize_name(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > MAX_NAME_BYTES {
        return None;
    }
    if value
        .bytes()
        .any(|byte| byte.is_ascii_control() || matches!(byte, b';' | b',' | b'='))
    {
        return None;
    }
    Some(value.to_owned())
}

fn symbols_len_exceeds(symbols: &[ShellSymbol]) -> bool {
    symbols.len() >= MAX_ITEMS_PER_KIND * 5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_catalog_payload_is_sanitized() {
        let catalog = ShellCatalog::parse_private_payload(
            "Catalog;shell=zsh;version=2;aliases=ll,g;functions=mkcd;builtins=cd;options=interactivecomments;env=PATH,HOME",
        )
        .expect("catalog");
        assert_eq!(catalog.shell_family, ShellFamily::Zsh);
        assert!(
            catalog
                .names_by_kind(ShellSymbolKind::Alias)
                .any(|name| name == "ll")
        );
        assert!(
            catalog
                .names_by_kind(ShellSymbolKind::Environment)
                .any(|name| name == "PATH")
        );
    }

    #[test]
    fn control_characters_are_rejected() {
        assert!(sanitize_name("bad\nname").is_none());
    }
}
