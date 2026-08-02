use crate::manifest::{MiniAppUi, PackageKind, SkillArgument, SkillManifest};
use serde_json::Value as JsonValue;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_PACKAGE_FILES: usize = 256;
const MAX_PACKAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SOURCE_BYTES: u64 = 1024 * 1024;

pub(crate) fn ignored_package_entry(name: &OsStr) -> bool {
    matches!(name.to_str(), Some(".git" | ".DS_Store" | "cache" | "logs"))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PackageLoadMode {
    #[default]
    Verified,
    Development,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageDiagnosticLevel {
    Warning,
    Error,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageDiagnostic {
    pub level: PackageDiagnosticLevel,
    pub message: String,
}

impl PackageDiagnostic {
    fn warning(message: impl Into<String>) -> Self {
        Self {
            level: PackageDiagnosticLevel::Warning,
            message: message.into(),
        }
    }

    fn error(message: impl Into<String>) -> Self {
        Self {
            level: PackageDiagnosticLevel::Error,
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkillPackage {
    pub root: Arc<PathBuf>,
    pub manifest_path: Arc<PathBuf>,
    pub manifest: Arc<SkillManifest>,
    pub entrypoint: Arc<PathBuf>,
    pub readme: Option<Arc<String>>,
    pub compat: Option<Arc<JsonValue>>,
    pub content_hash: Arc<str>,
    pub diagnostics: Arc<[PackageDiagnostic]>,
    pub load_mode: PackageLoadMode,
    pub integrity_verified: bool,
}

impl SkillPackage {
    pub fn load(root: impl AsRef<Path>) -> anyhow::Result<Self> {
        Self::load_with_mode(root, PackageLoadMode::Verified)
    }

    pub fn load_development(root: impl AsRef<Path>) -> anyhow::Result<Self> {
        Self::load_with_mode(root, PackageLoadMode::Development)
    }

    fn load_with_mode(root: impl AsRef<Path>, load_mode: PackageLoadMode) -> anyhow::Result<Self> {
        let requested_root = root.as_ref();
        let root_metadata = fs::symlink_metadata(requested_root)?;
        anyhow::ensure!(
            root_metadata.is_dir(),
            "skill package root is not a directory"
        );
        anyhow::ensure!(
            !root_metadata.file_type().is_symlink(),
            "skill package root may not be a symlink"
        );
        let root = fs::canonicalize(requested_root)?;

        let manifest_path = root.join("skill.toml");
        let manifest_metadata = fs::symlink_metadata(&manifest_path)?;
        anyhow::ensure!(
            manifest_metadata.is_file() && !manifest_metadata.file_type().is_symlink(),
            "skill.toml must be a regular, non-symlink file"
        );
        anyhow::ensure!(
            manifest_metadata.len() <= MAX_SOURCE_BYTES,
            "skill.toml exceeds the source size limit"
        );
        let manifest_source = fs::read_to_string(&manifest_path)?;
        let manifest: SkillManifest = toml::from_str(&manifest_source)?;
        let mut diagnostics = Vec::new();
        let require_entrypoint_hash =
            load_mode == PackageLoadMode::Verified && manifest.kind == PackageKind::MiniApp;
        if let Err(errors) = manifest.validate_with_integrity(require_entrypoint_hash) {
            diagnostics.extend(errors.into_iter().map(PackageDiagnostic::error));
        }

        let entrypoint = root.join(&manifest.entrypoint);
        let mut integrity_verified = false;
        if manifest.kind == PackageKind::MiniApp {
            match validate_package_relative_file(
                &root,
                Path::new(&manifest.entrypoint),
                MAX_SOURCE_BYTES,
            ) {
                Ok(()) => match fs::read(&entrypoint) {
                    Ok(source) => {
                        let actual = hex_lower(&Sha256::digest(&source));
                        let expected = manifest.integrity.entrypoint_sha256.to_ascii_lowercase();
                        if actual == expected {
                            integrity_verified = true;
                        } else if load_mode == PackageLoadMode::Development {
                            diagnostics.push(PackageDiagnostic::warning(format!(
                                "development run bypassed entrypoint SHA-256 mismatch: manifest declares {expected}, actual is {actual}"
                            )));
                        } else {
                            diagnostics.push(PackageDiagnostic::error(format!(
                                "entrypoint SHA-256 mismatch: manifest declares {expected}, actual is {actual}"
                            )));
                        }
                    }
                    Err(error) => diagnostics.push(PackageDiagnostic::error(format!(
                        "entrypoint {} could not be hashed: {error}",
                        manifest.entrypoint
                    ))),
                },
                Err(error) => diagnostics.push(PackageDiagnostic::error(format!(
                    "entrypoint {} is invalid: {error}",
                    manifest.entrypoint
                ))),
            }
        }

        let readme =
            read_optional_text(&root.join("README.md"), MAX_SOURCE_BYTES, &mut diagnostics);
        if readme.is_none() {
            diagnostics.push(PackageDiagnostic::warning(
                "README.md is recommended for package inspection and support",
            ));
        }
        let compat = read_optional_json(&root.join("compat.json"), &mut diagnostics);
        let content_hash = hash_package(&root, &mut diagnostics)?;

        Ok(Self {
            root: Arc::new(root),
            manifest_path: Arc::new(manifest_path),
            manifest: Arc::new(manifest),
            entrypoint: Arc::new(entrypoint),
            readme: readme.map(Arc::new),
            compat: compat.map(Arc::new),
            content_hash: Arc::from(content_hash),
            diagnostics: diagnostics.into(),
            load_mode,
            integrity_verified,
        })
    }

    #[must_use]
    pub fn is_runnable(&self) -> bool {
        !self
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.level == PackageDiagnosticLevel::Error)
    }

    #[must_use]
    pub fn summary(&self) -> SkillSummary {
        let (minimum_argument_count, maximum_argument_count) = self.manifest.argument_bounds();
        SkillSummary {
            kind: self.manifest.kind,
            id: self.manifest.id.clone(),
            name: self.manifest.name.clone(),
            version: self.manifest.version.clone(),
            description: self.manifest.description.clone(),
            trigger: self
                .manifest
                .trigger
                .as_deref()
                .map(|trigger| trigger.trim_start_matches('/').to_owned())
                .unwrap_or_else(|| self.manifest.id.clone()),
            content_hash: self.content_hash.clone(),
            runnable: self.is_runnable(),
            warning_count: self
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.level == PackageDiagnosticLevel::Warning)
                .count(),
            error_count: self
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.level == PackageDiagnosticLevel::Error)
                .count(),
            package_root: Arc::clone(&self.root),
            arguments: self.manifest.args.clone().into(),
            minimum_argument_count,
            maximum_argument_count,
            ui: self.manifest.ui.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillSummary {
    pub kind: PackageKind,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub trigger: String,
    pub content_hash: Arc<str>,
    pub runnable: bool,
    pub warning_count: usize,
    pub error_count: usize,
    pub package_root: Arc<PathBuf>,
    pub arguments: Arc<[SkillArgument]>,
    pub minimum_argument_count: usize,
    pub maximum_argument_count: Option<usize>,
    pub ui: MiniAppUi,
}

fn validate_package_relative_file(root: &Path, relative: &Path, limit: u64) -> anyhow::Result<()> {
    let mut current = root.to_path_buf();
    let components = relative.components().collect::<Vec<_>>();
    anyhow::ensure!(
        !components.is_empty(),
        "package-relative file path is empty"
    );
    for (index, component) in components.iter().enumerate() {
        let std::path::Component::Normal(component) = component else {
            anyhow::bail!("package-relative file path is not normalized");
        };
        current.push(component);
        let metadata = fs::symlink_metadata(&current)?;
        anyhow::ensure!(
            !metadata.file_type().is_symlink(),
            "symbolic links are not allowed in package file paths"
        );
        if index + 1 == components.len() {
            anyhow::ensure!(metadata.is_file(), "target is not a regular file");
            anyhow::ensure!(
                metadata.len() <= limit,
                "file exceeds the supported size limit"
            );
        } else {
            anyhow::ensure!(
                metadata.is_dir(),
                "intermediate package path is not a directory"
            );
        }
    }
    let resolved = fs::canonicalize(&current)?;
    anyhow::ensure!(
        resolved.starts_with(root),
        "package file resolves outside package root"
    );
    Ok(())
}

fn read_optional_text(
    path: &Path,
    limit: u64,
    diagnostics: &mut Vec<PackageDiagnostic>,
) -> Option<String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            diagnostics.push(PackageDiagnostic::warning(format!(
                "could not inspect {}: {error}",
                path.display()
            )));
            return None;
        }
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        diagnostics.push(PackageDiagnostic::warning(format!(
            "{} must be a regular, non-symlink file",
            path.display()
        )));
        return None;
    }
    if metadata.len() > limit {
        diagnostics.push(PackageDiagnostic::warning(format!(
            "{} exceeds the supported size limit",
            path.display()
        )));
        return None;
    }
    match fs::read_to_string(path) {
        Ok(value) => Some(value),
        Err(error) => {
            diagnostics.push(PackageDiagnostic::warning(format!(
                "could not read {}: {error}",
                path.display()
            )));
            None
        }
    }
}

fn read_optional_json(path: &Path, diagnostics: &mut Vec<PackageDiagnostic>) -> Option<JsonValue> {
    let source = read_optional_text(path, MAX_SOURCE_BYTES, diagnostics)?;
    match serde_json::from_str(&source) {
        Ok(value) => Some(value),
        Err(error) => {
            diagnostics.push(PackageDiagnostic::warning(format!(
                "compat.json is invalid and will be ignored: {error}"
            )));
            None
        }
    }
}

fn hash_package(root: &Path, diagnostics: &mut Vec<PackageDiagnostic>) -> anyhow::Result<String> {
    let mut files = Vec::new();
    collect_package_files(root, root, &mut files, diagnostics)?;
    files.sort();
    anyhow::ensure!(
        files.len() <= MAX_PACKAGE_FILES,
        "package contains more than {MAX_PACKAGE_FILES} files"
    );

    let mut total = 0_u64;
    let mut package_hasher = Sha256::new();
    package_hasher.update(b"host-skill-package-v1\0");
    for relative in files {
        let full_path = root.join(&relative);
        let bytes = fs::read(&full_path)?;
        if relative.extension().and_then(|value| value.to_str()) == Some("lua")
            && std::str::from_utf8(&bytes).is_err()
        {
            diagnostics.push(PackageDiagnostic::error(format!(
                "Lua source must be valid UTF-8: {}",
                relative.display()
            )));
        }
        total = total.saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        anyhow::ensure!(
            total <= MAX_PACKAGE_BYTES,
            "package exceeds the 8 MiB content limit"
        );
        let file_hash = Sha256::digest(&bytes);
        let relative = relative
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("package paths must be valid UTF-8"))?;
        package_hasher.update(relative.as_bytes());
        package_hasher.update(b"\0");
        package_hasher.update(u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
        package_hasher.update(file_hash);
    }
    Ok(hex_lower(&package_hasher.finalize()))
}

fn collect_package_files(
    root: &Path,
    directory: &Path,
    files: &mut Vec<PathBuf>,
    diagnostics: &mut Vec<PackageDiagnostic>,
) -> anyhow::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        let relative = entry.path().strip_prefix(root)?.to_path_buf();
        let name = entry.file_name();
        if ignored_package_entry(&name) {
            continue;
        }
        if metadata.file_type().is_symlink() {
            diagnostics.push(PackageDiagnostic::error(format!(
                "package symlink is not allowed: {}",
                relative.display()
            )));
            continue;
        }
        if metadata.is_dir() {
            collect_package_files(root, &entry.path(), files, diagnostics)?;
        } else if metadata.is_file() {
            if relative.extension().and_then(|value| value.to_str()) == Some("lua")
                && metadata.len() > MAX_SOURCE_BYTES
            {
                diagnostics.push(PackageDiagnostic::error(format!(
                    "Lua source exceeds the 1 MiB source limit: {}",
                    relative.display()
                )));
            }
            files.push(relative);
        } else {
            diagnostics.push(PackageDiagnostic::warning(format!(
                "unsupported package entry ignored: {}",
                relative.display()
            )));
        }
    }
    Ok(())
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(root: &Path) {
        let source = "print('ok')";
        fs::write(root.join("main.lua"), source).expect("entrypoint");
        let hash = hex_lower(&Sha256::digest(source.as_bytes()));
        fs::write(
            root.join("skill.toml"),
            format!(
                r#"schema_version = 1
id = "workspace-inventory"
name = "Workspace Inventory"
version = "0.1.0"
description = "Lists files"
entrypoint = "main.lua"

[integrity]
entrypoint_sha256 = "{hash}"
"#
            ),
        )
        .expect("manifest");
    }

    #[test]
    fn content_hash_changes_with_package_content() {
        let directory = tempfile::tempdir().expect("tempdir");
        package(directory.path());
        let first = SkillPackage::load(directory.path()).expect("first package");
        fs::write(directory.path().join("README.md"), "changed docs").expect("change");
        let second = SkillPackage::load(directory.path()).expect("second package");
        assert_ne!(first.content_hash, second.content_hash);
    }

    #[test]
    fn entrypoint_hash_mismatch_blocks_execution() {
        let directory = tempfile::tempdir().expect("tempdir");
        package(directory.path());
        fs::write(directory.path().join("main.lua"), "print('changed')").expect("change");
        let package = SkillPackage::load(directory.path()).expect("package");
        assert!(!package.is_runnable());
    }

    #[cfg(unix)]
    #[test]
    fn manifest_symlink_is_rejected_before_reading() {
        use std::os::unix::fs::symlink;

        let parent = tempfile::tempdir().expect("parent");
        let package_root = parent.path().join("package");
        fs::create_dir(&package_root).expect("package directory");
        fs::write(package_root.join("main.lua"), "print('ok')").expect("entrypoint");
        let external_manifest = parent.path().join("external.toml");
        fs::write(&external_manifest, "schema_version = 1").expect("manifest");
        symlink(&external_manifest, package_root.join("skill.toml")).expect("manifest symlink");

        assert!(SkillPackage::load(package_root).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn package_root_symlink_is_rejected_before_canonicalization() {
        use std::os::unix::fs::symlink;

        let parent = tempfile::tempdir().expect("parent");
        let package_root = parent.path().join("package");
        fs::create_dir(&package_root).expect("package directory");
        package(&package_root);
        let package_link = parent.path().join("package-link");
        symlink(&package_root, &package_link).expect("package symlink");

        assert!(SkillPackage::load(package_link).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn entrypoint_rejects_symlinked_intermediate_directory_before_read() {
        use std::os::unix::fs::symlink;

        let parent = tempfile::tempdir().expect("parent");
        let package_root = parent.path().join("package");
        let external = parent.path().join("external");
        fs::create_dir(&package_root).expect("package");
        fs::create_dir(&external).expect("external");
        let source = "print('external')";
        fs::write(external.join("main.lua"), source).expect("external entrypoint");
        symlink(&external, package_root.join("src")).expect("intermediate symlink");
        let hash = hex_lower(&Sha256::digest(source.as_bytes()));
        fs::write(
            package_root.join("skill.toml"),
            format!(
                r#"schema_version = 1
id = "symlink-entrypoint"
name = "Symlink Entrypoint"
version = "0.1.0"
description = "Must be rejected"
entrypoint = "src/main.lua"
[integrity]
entrypoint_sha256 = "{hash}"
"#
            ),
        )
        .expect("manifest");

        let package = SkillPackage::load(&package_root).expect("diagnosed package");
        assert!(!package.is_runnable());
        assert!(package.diagnostics.iter().any(|diagnostic| {
            diagnostic
                .message
                .contains("symbolic links are not allowed")
        }));
    }

    #[test]
    fn oversized_package_local_lua_module_blocks_execution() {
        let directory = tempfile::tempdir().expect("tempdir");
        package(directory.path());
        fs::write(
            directory.path().join("helper.lua"),
            vec![b'a'; usize::try_from(MAX_SOURCE_BYTES + 1).expect("size")],
        )
        .expect("oversized module");
        let package = SkillPackage::load(directory.path()).expect("package");
        assert!(!package.is_runnable());
        assert!(package.diagnostics.iter().any(|diagnostic| {
            diagnostic
                .message
                .contains("Lua source exceeds the 1 MiB source limit")
        }));
    }

    #[test]
    fn invalid_utf8_package_local_lua_module_blocks_execution() {
        let directory = tempfile::tempdir().expect("tempdir");
        package(directory.path());
        fs::write(directory.path().join("helper.lua"), [0xff, 0xfe]).expect("module");
        let package = SkillPackage::load(directory.path()).expect("package");
        assert!(!package.is_runnable());
        assert!(package.diagnostics.iter().any(|diagnostic| {
            diagnostic
                .message
                .contains("Lua source must be valid UTF-8")
        }));
    }

    #[test]
    fn agent_skill_metadata_does_not_require_luau_entrypoint() {
        let directory = tempfile::tempdir().expect("tempdir");
        fs::write(
            directory.path().join("skill.toml"),
            r#"schema_version = 1
kind = "agent_skill"
id = "diagnose-build"
name = "Diagnose Build"
version = "0.1.0"
description = "Agent profile scaffold"
"#,
        )
        .expect("manifest");
        fs::write(directory.path().join("README.md"), "# Diagnose Build").expect("readme");
        let package = SkillPackage::load(directory.path()).expect("package");
        assert!(package.is_runnable());
        assert_eq!(package.manifest.kind, PackageKind::AgentSkill);
        assert!(!package.integrity_verified);
    }
}
