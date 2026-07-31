use crate::model::{
    EnvironmentSnapshot, EnvironmentSourceRecord, ProjectWorkspaceDefinition, SessionTemplateConfig,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsString,
    path::Path,
};

const MAX_VARIABLES: usize = 1_024;
const MAX_VALUE_BYTES: usize = 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 8 * 1024 * 1024;
const MAX_EXPANSION_DEPTH: usize = 32;

pub(crate) fn resolve_environment(
    definition: &ProjectWorkspaceDefinition,
    session: &SessionTemplateConfig,
) -> anyhow::Result<EnvironmentSnapshot> {
    let inherited = std::env::vars_os().collect::<BTreeMap<_, _>>();
    let mut raw = definition.environment.variables.clone();
    for (name, value) in &session.env {
        raw.insert(name.clone(), value.clone());
    }
    if raw.len() > MAX_VARIABLES {
        anyhow::bail!("workspace defines more than {MAX_VARIABLES} environment variables");
    }

    let inherited_strings = inherited
        .iter()
        .filter_map(|(name, value)| Some((name.to_str()?.to_owned(), value.to_str()?.to_owned())))
        .collect::<BTreeMap<_, _>>();
    let context = ExpansionContext {
        workspace_root: &definition.root,
        config_dir: definition
            .config_path
            .parent()
            .unwrap_or(definition.root.as_path()),
        workspace_id: definition.id.to_string(),
        workspace_name: &definition.name,
        home: std::env::var("HOME").unwrap_or_default(),
        missing_is_error: definition.environment.missing_variable != "empty",
    };
    let mut cache = HashMap::new();
    let mut stack = HashSet::new();
    for name in raw.keys() {
        resolve_named(
            name,
            &raw,
            &inherited_strings,
            &context,
            &mut cache,
            &mut stack,
            0,
        )?;
    }

    let mut resolved = if definition.environment.inherit {
        inherited
    } else {
        BTreeMap::new()
    };
    let mut sources = Vec::new();
    for (name, value) in cache {
        validate_environment_name(&name)?;
        if value.len() > MAX_VALUE_BYTES {
            anyhow::bail!("environment variable {name} exceeds the value size limit");
        }
        resolved.insert(OsString::from(&name), OsString::from(&value));
        sources.push(EnvironmentSourceRecord {
            name,
            source: "project_workspace".to_owned(),
            secret: false,
        });
    }

    let mut unset = Vec::new();
    for name in &definition.environment.unset {
        validate_environment_name(name)?;
        resolved.remove(&OsString::from(name));
        unset.push(OsString::from(name));
        sources.push(EnvironmentSourceRecord {
            name: name.clone(),
            source: "project_workspace_unset".to_owned(),
            secret: false,
        });
    }

    if !definition.environment.secret_variables.is_empty() {
        anyhow::bail!(
            "workspace contains secret references, but no device-local secret binding is configured"
        );
    }

    let total = resolved
        .iter()
        .map(|(name, value)| name.len().saturating_add(value.len()))
        .sum::<usize>();
    if total > MAX_TOTAL_BYTES {
        anyhow::bail!("resolved workspace environment exceeds the total size limit");
    }

    let mut hasher = Sha256::new();
    for (name, value) in &resolved {
        hasher.update(name.as_encoded_bytes());
        hasher.update([0]);
        hasher.update(value.as_encoded_bytes());
        hasher.update([0xff]);
    }
    for name in &unset {
        hasher.update(b"unset:");
        hasher.update(name.as_encoded_bytes());
        hasher.update([0]);
    }
    let digest_bytes = hasher.finalize();
    let digest = hex_digest(&digest_bytes);
    Ok(EnvironmentSnapshot {
        variables: resolved.into_iter().collect(),
        unset,
        digest,
        sources,
    })
}

struct ExpansionContext<'a> {
    workspace_root: &'a Path,
    config_dir: &'a Path,
    workspace_id: String,
    workspace_name: &'a str,
    home: String,
    missing_is_error: bool,
}

fn resolve_named(
    name: &str,
    raw: &BTreeMap<String, String>,
    inherited: &BTreeMap<String, String>,
    context: &ExpansionContext<'_>,
    cache: &mut HashMap<String, String>,
    stack: &mut HashSet<String>,
    depth: usize,
) -> anyhow::Result<String> {
    if let Some(value) = cache.get(name) {
        return Ok(value.clone());
    }
    if depth > MAX_EXPANSION_DEPTH {
        anyhow::bail!("environment expansion exceeded {MAX_EXPANSION_DEPTH} levels");
    }
    if !stack.insert(name.to_owned()) {
        anyhow::bail!("environment expansion cycle detected at {name}");
    }
    let source = raw
        .get(name)
        .ok_or_else(|| anyhow::anyhow!("workspace environment variable {name} is missing"))?;
    let value = expand_value(
        source,
        raw,
        inherited,
        context,
        cache,
        stack,
        depth.saturating_add(1),
    )?;
    stack.remove(name);
    cache.insert(name.to_owned(), value.clone());
    Ok(value)
}

fn expand_value(
    source: &str,
    raw: &BTreeMap<String, String>,
    inherited: &BTreeMap<String, String>,
    context: &ExpansionContext<'_>,
    cache: &mut HashMap<String, String>,
    stack: &mut HashSet<String>,
    depth: usize,
) -> anyhow::Result<String> {
    let mut output = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        let Some(relative) = source[cursor..].find("${") else {
            output.push_str(&source[cursor..]);
            break;
        };
        let start = cursor + relative;
        output.push_str(&source[cursor..start]);
        let expression_start = start + 2;
        let Some(relative_end) = source[expression_start..].find('}') else {
            anyhow::bail!("unterminated environment placeholder in {source:?}");
        };
        let end = expression_start + relative_end;
        let expression = &source[expression_start..end];
        if expression.contains("${") || expression.is_empty() {
            anyhow::bail!("invalid nested or empty environment placeholder");
        }
        output.push_str(&resolve_expression(
            expression, raw, inherited, context, cache, stack, depth,
        )?);
        cursor = end + 1;
    }
    if output.as_bytes().contains(&0) {
        anyhow::bail!("environment expansion produced a NUL byte");
    }
    Ok(output)
}

fn resolve_expression(
    expression: &str,
    raw: &BTreeMap<String, String>,
    inherited: &BTreeMap<String, String>,
    context: &ExpansionContext<'_>,
    cache: &mut HashMap<String, String>,
    stack: &mut HashSet<String>,
    depth: usize,
) -> anyhow::Result<String> {
    match expression {
        "workspaceRoot" => return Ok(context.workspace_root.to_string_lossy().into_owned()),
        "workspaceConfigDir" => return Ok(context.config_dir.to_string_lossy().into_owned()),
        "workspaceId" => return Ok(context.workspace_id.clone()),
        "workspaceName" => return Ok(context.workspace_name.to_owned()),
        "pathSeparator" => return Ok(std::path::MAIN_SEPARATOR.to_string()),
        "home" => return Ok(context.home.clone()),
        _ => {}
    }

    if let Some(value) = expression.strip_prefix("env:") {
        let (name, default) = value
            .split_once('|')
            .map_or((value, None), |(name, default)| (name, Some(default)));
        validate_environment_name(name)?;
        if raw.contains_key(name) {
            return resolve_named(name, raw, inherited, context, cache, stack, depth);
        }
        if let Some(value) = inherited.get(name) {
            return Ok(value.clone());
        }
        if let Some(default) = default {
            return Ok(default.to_owned());
        }
        if context.missing_is_error {
            anyhow::bail!("environment variable {name} is not defined");
        }
        return Ok(String::new());
    }

    validate_environment_name(expression)?;
    if raw.contains_key(expression) {
        return resolve_named(expression, raw, inherited, context, cache, stack, depth);
    }
    if let Some(value) = inherited.get(expression) {
        return Ok(value.clone());
    }
    if context.missing_is_error {
        anyhow::bail!("environment variable {expression} is not defined");
    }
    Ok(String::new())
}

fn validate_environment_name(name: &str) -> anyhow::Result<()> {
    if name.is_empty()
        || name.contains('=')
        || name.as_bytes().contains(&0)
        || !name
            .chars()
            .all(|character| character == '_' || character.is_ascii_alphanumeric())
        || name
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
    {
        anyhow::bail!("invalid environment variable name {name:?}");
    }
    Ok(())
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        ActivationConfig, ActivationDetection, ProjectWorkspaceDefinition, ProjectWorkspaceId,
        SessionTemplateConfig, WorkspaceEnvironmentConfig, WorkspaceHistoryConfig,
        WorkspaceRestoreConfig, WorkspaceShellConfig, WorkspaceStartupConfig, WorkspaceTrustState,
    };
    use std::path::PathBuf;

    fn definition(variables: BTreeMap<String, String>) -> ProjectWorkspaceDefinition {
        ProjectWorkspaceDefinition {
            id: ProjectWorkspaceId::new(),
            schema_version: 1,
            root: PathBuf::from("/tmp/example"),
            config_path: PathBuf::from("/tmp/example/.nexus/workspace.toml"),
            name: "Example".to_owned(),
            description: String::new(),
            icon: None,
            shell: WorkspaceShellConfig::default(),
            history: WorkspaceHistoryConfig::default(),
            restore: WorkspaceRestoreConfig::default(),
            environment: WorkspaceEnvironmentConfig {
                inherit: false,
                missing_variable: "error".to_owned(),
                variables,
                secret_variables: BTreeMap::new(),
                unset: Vec::new(),
            },
            activation: ActivationConfig::default(),
            startup: WorkspaceStartupConfig::default(),
            sessions: vec![SessionTemplateConfig::default()],
            activation_detection: ActivationDetection {
                direnv_file: false,
                direnv_executable: false,
                mise_file: false,
                mise_executable: false,
                asdf_file: false,
                asdf_executable: false,
            },
            execution_digest: String::new(),
            generation: 1,
            trust: WorkspaceTrustState::Trusted,
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn expands_workspace_and_variable_references() {
        let variables = BTreeMap::from([
            ("BASE".to_owned(), "${workspaceRoot}".to_owned()),
            ("BIN".to_owned(), "${env:BASE}/bin".to_owned()),
        ]);
        let snapshot =
            resolve_environment(&definition(variables), &SessionTemplateConfig::default())
                .expect("resolved environment");
        let values = snapshot
            .variables
            .into_iter()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        assert_eq!(
            values.get("BIN").map(String::as_str),
            Some("/tmp/example/bin")
        );
    }

    #[test]
    fn rejects_cycles() {
        let variables = BTreeMap::from([
            ("A".to_owned(), "${env:B}".to_owned()),
            ("B".to_owned(), "${env:A}".to_owned()),
        ]);
        assert!(
            resolve_environment(&definition(variables), &SessionTemplateConfig::default()).is_err()
        );
    }
}
