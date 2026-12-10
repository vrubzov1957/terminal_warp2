//! Runtime loading of the command completion dictionary.
//!
//! The dictionary is data, not Rust source:
//!
//! - `assets/completions/vendor/fig.toml` is generated from the MIT-licensed Fig autocomplete
//!   package by `tools/completion/fig-import.mjs` and provides the broad command tree.
//! - `assets/completions/commands.toml` is the small curated layer: platform filters, the
//!   argument policy (files, directories or none), Git-ref slots and named-task sources that
//!   Fig specs do not model.
//! - User files in `<config-dir>/completions/*.toml` (or `NEXUS_COMPLETIONS_DIR`) are merged last.
//!
//! Entries are path-based (`path = "docker compose up"`), so later files can override one node
//! without repeating its parent. The tree is built once at broker construction.

use crate::{ArgumentPolicy, StaticCommandSpec, TaskSource};
use serde::Deserialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const CURATED_DICTIONARY: &str = include_str!("../../../assets/completions/commands.toml");
const VENDORED_DICTIONARY: &str = include_str!("../../../assets/completions/vendor/fig.toml");

#[derive(Deserialize)]
struct SpecFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    command: Vec<SpecEntry>,
}

#[derive(Deserialize, Default)]
struct SpecEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    policy: Option<SpecPolicy>,
    #[serde(default)]
    platforms: Option<Vec<String>>,
    #[serde(default)]
    distros: Option<Vec<String>>,
    #[serde(default)]
    exclude: Option<Vec<String>>,
    /// The argument slot accepts Git branches, tags and revisions.
    #[serde(default)]
    refs: Option<bool>,
    #[serde(default)]
    subcommands: Option<Vec<String>>,
    #[serde(default)]
    options: Option<Vec<String>>,
    /// Named-task source for the argument slot: `node`, `just` or `make`.
    #[serde(default)]
    tasks: Option<SpecTask>,
    /// Replace the inherited lists instead of adding to them. Used only for a deliberate
    /// correction of vendor data.
    #[serde(default)]
    replace: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SpecPolicy {
    #[default]
    None,
    Entries,
    Directories,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SpecTask {
    #[default]
    None,
    Node,
    Just,
    Make,
}

impl From<SpecTask> for TaskSource {
    fn from(value: SpecTask) -> Self {
        match value {
            SpecTask::None => Self::None,
            SpecTask::Node => Self::Node,
            SpecTask::Just => Self::Just,
            SpecTask::Make => Self::Make,
        }
    }
}

impl From<SpecPolicy> for ArgumentPolicy {
    fn from(value: SpecPolicy) -> Self {
        match value {
            SpecPolicy::None => Self::None,
            SpecPolicy::Entries => Self::Entries,
            SpecPolicy::Directories => Self::Directories,
        }
    }
}

impl SpecEntry {
    fn path_words(&self) -> Vec<String> {
        let raw = if self.path.trim().is_empty() {
            self.name.as_str()
        } else {
            self.path.as_str()
        };
        raw.split_whitespace().map(str::to_owned).collect()
    }
}

fn builtin_entries() -> Vec<SpecEntry> {
    let mut entries = parse(VENDORED_DICTIONARY, "embedded Fig dictionary").unwrap_or_default();
    entries.extend(parse(CURATED_DICTIONARY, "embedded curated dictionary").unwrap_or_default());
    entries
}

/// The dictionary compiled into the binary. Tests use it directly so they do not depend on the
/// machine's config directory.
#[cfg(test)]
pub(crate) fn builtin_specs() -> Vec<StaticCommandSpec> {
    build_tree(builtin_entries())
}

/// Built-in dictionary plus packaged and user overrides.
pub(crate) fn load_specs() -> Vec<StaticCommandSpec> {
    let mut entries = builtin_entries();
    for directory in user_dirs() {
        load_directory(&directory, &mut entries);
    }
    build_tree(entries)
}

fn parse(source: &str, label: &str) -> Result<Vec<SpecEntry>, toml::de::Error> {
    match toml::from_str::<SpecFile>(source) {
        Ok(file) => {
            if file.version != 0 && file.version != 1 {
                tracing::warn!(
                    version = file.version,
                    dictionary = label,
                    "completion dictionary version is newer than this build; loading known fields"
                );
            }
            Ok(file.command)
        }
        Err(error) => {
            tracing::error!(%error, dictionary = label, "completion dictionary failed to parse");
            Err(error)
        }
    }
}

fn load_directory(directory: &Path, entries: &mut Vec<SpecEntry>) {
    // Vendor data is the base of a directory; top-level files and then user files override it.
    let vendor = directory.join("vendor");
    if vendor.is_dir() {
        load_files(&vendor, entries);
    }
    load_files(directory, entries);
}

fn load_files(directory: &Path, entries: &mut Vec<SpecEntry>) {
    let Ok(read) = fs::read_dir(directory) else {
        return;
    };
    let mut files = read
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "toml")
        })
        .collect::<Vec<_>>();
    files.sort();
    for path in files {
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(values) = parse(&source, &path.display().to_string()) {
            entries.extend(values);
        }
    }
}

fn build_tree(entries: Vec<SpecEntry>) -> Vec<StaticCommandSpec> {
    let mut roots = Vec::new();
    for entry in entries {
        let words = entry.path_words();
        insert_entry(&mut roots, &words, entry);
    }
    finalize(&mut roots);
    roots
}

fn insert_entry(nodes: &mut Vec<StaticCommandSpec>, words: &[String], entry: SpecEntry) {
    let Some(name) = words.first() else {
        return;
    };
    let index = if let Some(index) = nodes.iter().position(|node| node.command == *name) {
        index
    } else {
        nodes.push(StaticCommandSpec {
            command: name.clone(),
            ..StaticCommandSpec::default()
        });
        nodes.len() - 1
    };
    if words.len() == 1 {
        apply_entry(&mut nodes[index], entry, &words.join(" "));
    } else {
        insert_entry(&mut nodes[index].children, &words[1..], entry);
    }
}

fn apply_entry(node: &mut StaticCommandSpec, entry: SpecEntry, path: &str) {
    if let Some(policy) = entry.policy {
        node.argument_policy = policy.into();
    }
    if let Some(value) = entry.refs {
        node.accepts_refs = value;
    }
    if let Some(value) = entry.tasks {
        node.task_source = value.into();
    }
    if let Some(values) = entry.platforms {
        node.platforms = values;
    }
    if let Some(values) = entry.distros {
        node.distros = values;
    }
    if let Some(values) = entry.exclude {
        node.exclude_platforms = values;
    }
    let replace = entry.replace.unwrap_or(false);
    if let Some(values) = entry.subcommands {
        let incoming = values
            .into_iter()
            .map(|value| (value.clone(), format!("{path} {value}")))
            .collect::<Vec<_>>();
        if replace {
            node.subcommands = incoming;
        } else {
            for (value, description) in incoming {
                if !node
                    .subcommands
                    .iter()
                    .any(|(existing, _)| existing == &value)
                {
                    node.subcommands.push((value, description));
                }
            }
        }
    }
    if let Some(values) = entry.options {
        let incoming = values
            .into_iter()
            .map(|value| (value.clone(), format!("{path} option {value}")))
            .collect::<Vec<_>>();
        if replace {
            node.options = incoming;
        } else {
            for (value, description) in incoming {
                if !node.options.iter().any(|(existing, _)| existing == &value) {
                    node.options.push((value, description));
                }
            }
        }
    }
}

fn finalize(nodes: &mut [StaticCommandSpec]) {
    for node in nodes {
        finalize(&mut node.children);
        for child in &node.children {
            if !node
                .subcommands
                .iter()
                .any(|(value, _)| value == &child.command)
            {
                node.subcommands.push((
                    child.command.clone(),
                    format!("{} {}", node.command, child.command),
                ));
            }
        }
    }
}

/// User overrides. `NEXUS_COMPLETIONS_DIR` is the explicit escape hatch; the config directory is
/// the normal place for a private dictionary.
fn user_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(config) = nexus_domain::paths::config_dir() {
        dirs.push(config.join("completions"));
    }
    if let Some(value) = env::var_os("NEXUS_COMPLETIONS_DIR") {
        dirs.extend(env::split_paths(&value));
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_dictionary_parses_and_covers_the_common_tools() {
        let specs = builtin_specs();
        assert!(
            specs.len() >= 100,
            "dictionary has {} commands",
            specs.len()
        );
        for command in ["git", "docker", "cargo", "kubectl", "npm", "touch", "cd"] {
            assert!(
                specs.iter().any(|spec| spec.command == command),
                "missing {command}"
            );
        }
        let docker = specs
            .iter()
            .find(|spec| spec.command == "docker")
            .expect("docker");
        assert!(
            docker
                .subcommands
                .iter()
                .any(|(value, _)| value == "compose")
        );
        let compose = docker.child("compose").expect("docker compose");
        assert!(compose.subcommands.iter().any(|(value, _)| value == "up"));
        let up = compose.child("up").expect("docker compose up");
        assert!(up.options.iter().any(|(value, _)| value == "-d"));
        let cd = specs.iter().find(|spec| spec.command == "cd").expect("cd");
        assert_eq!(cd.argument_policy, ArgumentPolicy::Directories);
        let touch = specs
            .iter()
            .find(|spec| spec.command == "touch")
            .expect("touch");
        assert_eq!(touch.argument_policy, ArgumentPolicy::Entries);
    }

    #[test]
    fn nested_paths_override_only_their_node() {
        let mut entries = vec![
            entry("docker", Some("none"), Some(&["compose", "run"]), None),
            entry("docker compose", Some("none"), Some(&["up", "down"]), None),
            entry("docker compose up", Some("entries"), None, Some(&["-d"])),
        ];
        let specs = build_tree(std::mem::take(&mut entries));
        let docker = &specs[0];
        let compose = docker.child("compose").expect("compose");
        assert!(compose.subcommands.iter().any(|(value, _)| value == "down"));
        let up = compose.child("up").expect("up");
        assert_eq!(up.argument_policy, ArgumentPolicy::Entries);
        assert!(up.options.iter().any(|(value, _)| value == "-d"));
        assert!(docker.subcommands.iter().any(|(value, _)| value == "run"));
    }

    fn entry(
        path: &str,
        policy: Option<&str>,
        subcommands: Option<&[&str]>,
        options: Option<&[&str]>,
    ) -> SpecEntry {
        SpecEntry {
            path: path.to_owned(),
            policy: policy.map(|value| match value {
                "entries" => SpecPolicy::Entries,
                "directories" => SpecPolicy::Directories,
                _ => SpecPolicy::None,
            }),
            subcommands: subcommands.map(|values| values.iter().map(|v| (*v).to_owned()).collect()),
            options: options.map(|values| values.iter().map(|v| (*v).to_owned()).collect()),
            ..SpecEntry::default()
        }
    }
}
