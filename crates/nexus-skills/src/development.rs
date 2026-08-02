use crate::package::SkillPackage;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillDevInitResult {
    pub directory: PathBuf,
    pub package_id: String,
    pub package_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillDevHashResult {
    pub directory: PathBuf,
    pub entrypoint: String,
    pub sha256: String,
    pub declared_binaries: Vec<String>,
    pub permission_ceiling: String,
}

pub fn initialize_skill_project(
    working_directory: &Path,
    requested_directory: &str,
) -> anyhow::Result<SkillDevInitResult> {
    let directory = resolve_directory(working_directory, requested_directory);
    if let Ok(metadata) = fs::symlink_metadata(&directory) {
        anyhow::ensure!(
            !metadata.file_type().is_symlink(),
            "skill directory may not be a symlink"
        );
    }
    if let Ok(metadata) = fs::symlink_metadata(&directory) {
        anyhow::ensure!(metadata.is_dir(), "skill destination must be a directory");
        anyhow::ensure!(
            fs::read_dir(&directory)?.next().is_none(),
            "skill destination must be absent or empty"
        );
    }
    let folder_name = directory
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| anyhow::anyhow!("skill directory must have a UTF-8 name"))?;
    let package_id = package_id_from_folder(folder_name);
    anyhow::ensure!(
        !package_id.is_empty() && package_id != "catalog",
        "skill directory name is not a valid or available package id"
    );
    let package_name = display_name_from_id(&package_id);
    let main_source = r#"-- A host-compatible trusted-local mini-app.
-- Standard Lua/Luau code remains portable; host.* is available only in the terminal runtime.
local context = host.context.current()
print("Hello from " .. context.skill_name)
print("Working directory: " .. context.cwd)

-- Add every external executable used by host.process.run/os.execute/io.popen
-- to [[binaries]] in skill.toml before signing with /skill-dev-hash.
"#;
    let entrypoint_hash = sha256_hex(main_source.as_bytes());
    let manifest = format!(
        r#"schema_version = 1
kind = "mini_app"
id = "{package_id}"
name = "{package_name}"
version = "0.1.0"
description = "Describe what this mini-app does."
runtime = "luau"
entrypoint = "main.lua"
min_api_version = "1.0"

# Declare positional arguments shown by `/skill ` and passed through the global
# `arg` array plus host.context.arguments().
# [[args]]
# name = "inputs"
# type = "path"
# description = "Files or directories to process."
# required = false
# multiple = true

# The host always provides a generic path-list launcher. These fields customize it.
[ui]
enabled = false
# title = "Custom launch title"
# description = "Short instructions shown above the host-rendered form."
# run_label = "Process"
# drop_label = "Drop inputs here"
accepts_files = true
accepts_directories = true
allow_multiple = true

[capabilities]
context_read = true
ui = true

[permissions]
fs_scope = "cwd_recursive"
max_level = "read"
network = false

[limits]
memory_mib = 16
wall_time_ms = 5000
instruction_budget = 5000000
max_host_calls = 100
max_processes = 4
max_output_kib = 512

[integrity]
entrypoint_sha256 = "{entrypoint_hash}"

# Declare every executable before using it. The runtime knows no binary-specific
# business logic; it checks only this manifest declaration and compatibility data.
# [[binaries]]
# id = "example"
# program = "example"
# required = true
# access = "read"
# network = false
# check_cmd = "example --version"
# version_regex = '([0-9]+(?:\\.[0-9]+)+)'
# min_version = "1.0.0"
# tested_version = "1.2.0"
# help = "Explain how to diagnose incompatible builds."
# [binaries.install]
# macos = "brew install example"
# debian = "sudo apt install example"
"#
    );
    let readme = format!(
        "# {package_name}\n\nTrusted-local Luau mini-app.\n\n## Development\n\n```text\n/skill-dev {}\n/skill-dev-hash {}\n/skill {}\n```\n\nBefore hashing, verify that `skill.toml` declares every executable and the lowest sufficient permission ceiling.\n",
        directory.display(),
        directory.display(),
        directory.display()
    );
    let compat = "{\n  \"skill_version\": \"0.1.0\",\n  \"verified\": []\n}\n".to_owned();
    let parent = directory
        .parent()
        .ok_or_else(|| anyhow::anyhow!("skill directory has no parent"))?;
    fs::create_dir_all(parent)?;
    let staging = parent.join(format!(
        ".{}.skill-init-{}",
        directory
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("package"),
        uuid::Uuid::new_v4()
    ));
    let prepared = (|| -> anyhow::Result<()> {
        fs::create_dir(&staging)?;
        write_new_file(&staging.join("main.lua"), main_source.as_bytes())?;
        write_new_file(&staging.join("skill.toml"), manifest.as_bytes())?;
        write_new_file(&staging.join("README.md"), readme.as_bytes())?;
        write_new_file(&staging.join("compat.json"), compat.as_bytes())?;
        SkillPackage::load(&staging)?;
        Ok(())
    })();
    if let Err(error) = prepared {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    if directory.exists() {
        fs::remove_dir(&directory)?;
    }
    if let Err(error) = fs::rename(&staging, &directory) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error.into());
    }

    SkillPackage::load(&directory)?;
    Ok(SkillDevInitResult {
        directory,
        package_id,
        package_name,
    })
}

pub fn update_skill_entrypoint_hash(
    working_directory: &Path,
    requested_directory: &str,
) -> anyhow::Result<SkillDevHashResult> {
    let requested = resolve_directory(working_directory, requested_directory);
    let metadata = fs::symlink_metadata(&requested)?;
    anyhow::ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "skill path must be a regular directory, not a symlink"
    );
    let directory = fs::canonicalize(requested)?;
    let manifest_path = directory.join("skill.toml");
    let manifest_metadata = fs::symlink_metadata(&manifest_path)?;
    anyhow::ensure!(
        manifest_metadata.is_file() && !manifest_metadata.file_type().is_symlink(),
        "skill.toml must be a regular, non-symlink file"
    );
    anyhow::ensure!(
        manifest_metadata.len() <= 1024 * 1024,
        "skill.toml exceeds the 1 MiB source limit"
    );
    let manifest_source = fs::read_to_string(&manifest_path)?;
    let development_package = SkillPackage::load_development(&directory)?;
    anyhow::ensure!(
        development_package.is_runnable(),
        "package contains validation errors and cannot be rehashed"
    );
    let entrypoint = development_package.manifest.entrypoint.clone();
    let entrypoint_path = development_package.entrypoint.as_ref();
    let metadata = fs::symlink_metadata(entrypoint_path)?;
    anyhow::ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink(),
        "entrypoint must be a regular non-symlink file"
    );
    anyhow::ensure!(
        metadata.len() <= 1024 * 1024,
        "entrypoint exceeds the 1 MiB source limit"
    );
    let sha256 = sha256_hex(&fs::read(entrypoint_path)?);
    let updated = replace_integrity_hash(&manifest_source, &sha256);
    atomic_replace(&manifest_path, updated.as_bytes())?;

    let package = SkillPackage::load(&directory)?;
    let declared_binaries = package
        .manifest
        .all_binaries()
        .into_iter()
        .map(|binary| binary.effective_program().to_owned())
        .collect::<Vec<_>>();
    Ok(SkillDevHashResult {
        directory,
        entrypoint,
        sha256,
        declared_binaries,
        permission_ceiling: format!("{:?}", package.manifest.permissions.max_level).to_lowercase(),
    })
}

fn resolve_directory(working_directory: &Path, requested: &str) -> PathBuf {
    let requested = Path::new(requested);
    if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        working_directory.join(requested)
    }
}

fn package_id_from_folder(folder: &str) -> String {
    let mut output = String::new();
    let mut separator = false;
    for character in folder.chars() {
        if character.is_ascii_alphanumeric() {
            if separator && !output.is_empty() {
                output.push('-');
            }
            output.push(character.to_ascii_lowercase());
            separator = false;
        } else {
            separator = true;
        }
    }
    output.trim_matches('-').to_owned()
}

fn display_name_from_id(id: &str) -> String {
    id.split(['-', '_', '.'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut characters = part.chars();
            let Some(first) = characters.next() else {
                return String::new();
            };
            format!("{}{}", first.to_ascii_uppercase(), characters.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn replace_integrity_hash(source: &str, sha256: &str) -> String {
    let had_trailing_newline = source.ends_with('\n');
    let mut lines = source.lines().map(str::to_owned).collect::<Vec<_>>();
    let integrity_start = lines.iter().position(|line| line.trim() == "[integrity]");
    match integrity_start {
        Some(start) => {
            let end = lines
                .iter()
                .enumerate()
                .skip(start + 1)
                .find_map(|(index, line)| {
                    let trimmed = line.trim();
                    (trimmed.starts_with('[') && trimmed.ends_with(']')).then_some(index)
                })
                .unwrap_or(lines.len());
            if let Some(index) = (start + 1..end).find(|index| {
                lines[*index]
                    .split_once('=')
                    .is_some_and(|(key, _)| key.trim() == "entrypoint_sha256")
            }) {
                lines[index] = format!("entrypoint_sha256 = \"{sha256}\"");
            } else {
                lines.insert(start + 1, format!("entrypoint_sha256 = \"{sha256}\""));
            }
        }
        None => {
            if !lines.is_empty() && !lines.last().is_some_and(String::is_empty) {
                lines.push(String::new());
            }
            lines.push("[integrity]".to_owned());
            lines.push(format!("entrypoint_sha256 = \"{sha256}\""));
        }
    }
    let mut result = lines.join("\n");
    if had_trailing_newline || !result.is_empty() {
        result.push('\n');
    }
    result
}

fn write_new_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write as _;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn atomic_replace(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write as _;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("manifest has no parent directory"))?;
    let transaction_id = uuid::Uuid::new_v4();
    let temporary = parent.join(format!(".skill.toml.tmp-{transaction_id}"));
    let backup = parent.join(format!(".skill.toml.previous-{transaction_id}"));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    drop(file);

    if let Err(error) = fs::rename(path, &backup) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let rollback = fs::rename(&backup, path);
        let _ = fs::remove_file(&temporary);
        return match rollback {
            Ok(()) => Err(error.into()),
            Err(rollback_error) => Err(anyhow::anyhow!(
                "failed to activate updated manifest: {error}; failed to restore original manifest: {rollback_error}"
            )),
        };
    }
    if let Err(error) = fs::remove_file(&backup) {
        tracing::warn!(
            backup = %backup.display(),
            error = %error,
            "updated manifest is active but its transaction backup could not be removed"
        );
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(digest.len() * 2);
    for byte in digest {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_and_rehashes_project() {
        let root = tempfile::tempdir().expect("root");
        let initialized = initialize_skill_project(root.path(), "Media Tool").expect("init");
        assert_eq!(initialized.package_id, "media-tool");
        fs::write(initialized.directory.join("main.lua"), "print('changed')").expect("edit");
        let result = update_skill_entrypoint_hash(root.path(), "Media Tool").expect("hash");
        assert_eq!(result.entrypoint, "main.lua");
        SkillPackage::load(initialized.directory).expect("verified package");
    }
    #[test]
    fn init_refuses_nonempty_destination_without_partial_writes() {
        let root = tempfile::tempdir().expect("root");
        let destination = root.path().join("existing");
        fs::create_dir(&destination).expect("destination");
        fs::write(destination.join("keep.txt"), "keep").expect("keep");
        assert!(initialize_skill_project(root.path(), "existing").is_err());
        assert_eq!(
            fs::read_to_string(destination.join("keep.txt")).expect("preserved"),
            "keep"
        );
        assert!(!destination.join("skill.toml").exists());
    }
}
