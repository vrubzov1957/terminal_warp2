use std::{collections::BTreeSet, fs, path::Path};

/// Discovers concrete aliases from `Host` declarations. OpenSSH remains the
/// source of truth for resolving every imported alias at connection time.
pub(crate) fn discover_aliases(path: &Path) -> anyhow::Result<Vec<String>> {
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut aliases = BTreeSet::new();
    let mut logical_line = String::new();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let continued = trimmed.ends_with('\\');
        logical_line.push_str(trimmed.trim_end_matches('\\'));
        if continued {
            logical_line.push(' ');
            continue;
        }
        let line = strip_comment(&logical_line).to_owned();
        logical_line.clear();
        let mut fields = line.split_whitespace();
        let Some(keyword) = fields.next() else {
            continue;
        };
        if !keyword.eq_ignore_ascii_case("host") {
            continue;
        }
        for alias in fields {
            if is_concrete_alias(alias) {
                aliases.insert(alias.to_owned());
            }
        }
    }
    Ok(aliases.into_iter().collect())
}

fn strip_comment(value: &str) -> &str {
    value.split_once('#').map_or(value, |(before, _)| before)
}

fn is_concrete_alias(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('!')
        && !value
            .chars()
            .any(|character| matches!(character, '*' | '?' | '[' | ']'))
        && !value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_only_concrete_host_aliases() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config");
        fs::write(
            &path,
            "Host prod staging *.internal !blocked\n  User deploy\nHost jump\\\n backup # comment\n",
        )
        .unwrap();
        assert_eq!(
            discover_aliases(&path).unwrap(),
            vec!["backup", "jump", "prod", "staging"]
        );
    }
}
