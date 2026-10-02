use crate::{
    manifest::{BinaryAccess, BinaryRequirement, parse_lenient_version},
    process::run_command_bounded,
};
use parking_lot::Mutex;
use regex::Regex;
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, SystemTime},
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_OUTPUT_LIMIT: usize = 64 * 1024;
const BINARY_CHECK_CACHE_LIMIT: usize = 256;
const BINARY_FINGERPRINT_WINDOW: usize = 64 * 1024;

static BINARY_CHECK_CACHE: LazyLock<Mutex<BTreeMap<String, BinaryCheck>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BinaryFileIdentity {
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub fingerprint: String,
    #[cfg(unix)]
    pub device: u64,
    #[cfg(unix)]
    pub inode: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedBinary {
    pub id: String,
    pub program: String,
    pub path: PathBuf,
    pub identity: BinaryFileIdentity,
    pub version: Option<Version>,
    pub access: BinaryAccess,
    pub network: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BinaryState {
    Available,
    Missing,
    Rejected(String),
    ProbeFailed(String),
    VersionTooOld { found: Version, minimum: Version },
    VersionTooNew { found: Version, maximum: Version },
    CapabilitiesMissing(Vec<String>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BinaryCheck {
    pub id: String,
    pub program: String,
    pub state: BinaryState,
    pub resolved: Option<ResolvedBinary>,
    pub warning: Option<String>,
    pub install_hint: Option<String>,
    pub help: Option<String>,
    pub cache_hit: bool,
}

impl BinaryCheck {
    #[must_use]
    pub fn blocks_execution(&self, required: bool) -> bool {
        required && !matches!(self.state, BinaryState::Available)
    }
}

pub(crate) fn inspect_binary(
    requirement: &BinaryRequirement,
    workspace_root: &Path,
) -> BinaryCheck {
    let id = requirement.effective_id().to_owned();
    let program = requirement.effective_program().to_owned();
    let install_hint = platform_install_hint(requirement);
    let path = match resolve_program(&program, workspace_root) {
        Ok(Some(path)) => path,
        Ok(None) => {
            return BinaryCheck {
                id,
                program,
                state: BinaryState::Missing,
                resolved: None,
                warning: requirement.note.clone(),
                install_hint,
                help: requirement.help.clone(),
                cache_hit: false,
            };
        }
        Err(error) => {
            return BinaryCheck {
                id,
                program,
                state: BinaryState::Rejected(error),
                resolved: None,
                warning: requirement.note.clone(),
                install_hint,
                help: requirement.help.clone(),
                cache_hit: false,
            };
        }
    };
    let identity = match file_identity(&path) {
        Ok(identity) => identity,
        Err(error) => {
            return BinaryCheck {
                id,
                program,
                state: BinaryState::Rejected(error.to_string()),
                resolved: None,
                warning: requirement.note.clone(),
                install_hint,
                help: requirement.help.clone(),
                cache_hit: false,
            };
        }
    };
    let probe = match requirement.fixed_version_probe() {
        Ok(probe) => probe,
        Err(error) => {
            return BinaryCheck {
                id,
                program,
                state: BinaryState::Rejected(error),
                resolved: None,
                warning: requirement.note.clone(),
                install_hint,
                help: requirement.help.clone(),
                cache_hit: false,
            };
        }
    };

    let cache_key = binary_cache_key(requirement, &path, &identity, &probe);
    if let Some(cached) = BINARY_CHECK_CACHE.lock().get(&cache_key).cloned() {
        return BinaryCheck {
            cache_hit: true,
            ..cached
        };
    }

    let version = if probe.is_empty() {
        None
    } else {
        match probe_version(requirement, &path, &probe, workspace_root) {
            Ok(version) => version,
            Err(error) => {
                let check = BinaryCheck {
                    id: id.clone(),
                    program: program.clone(),
                    state: BinaryState::ProbeFailed(error),
                    resolved: Some(ResolvedBinary {
                        id,
                        program,
                        path,
                        identity,
                        version: None,
                        access: requirement.access,
                        network: requirement.network,
                    }),
                    warning: requirement.note.clone(),
                    install_hint,
                    help: requirement.help.clone(),
                    cache_hit: false,
                };
                cache_binary_check(cache_key, check.clone());
                return check;
            }
        }
    };
    let resolved = ResolvedBinary {
        id: id.clone(),
        program: program.clone(),
        path: path.clone(),
        identity,
        version: version.clone(),
        access: requirement.access,
        network: requirement.network,
    };

    let state = version_state(requirement, version.as_ref()).unwrap_or_else(|| {
        match probe_capabilities(requirement, &path, workspace_root) {
            Ok(missing) if missing.is_empty() => BinaryState::Available,
            Ok(missing) => BinaryState::CapabilitiesMissing(missing),
            Err(error) => BinaryState::ProbeFailed(error),
        }
    });
    let warning = tested_version_warning(requirement, &program, version.as_ref())
        .or_else(|| requirement.note.clone());
    let check = BinaryCheck {
        id,
        program,
        state,
        resolved: Some(resolved),
        warning,
        install_hint,
        help: requirement.help.clone(),
        cache_hit: false,
    };
    cache_binary_check(cache_key, check.clone());
    check
}

fn version_state(requirement: &BinaryRequirement, found: Option<&Version>) -> Option<BinaryState> {
    let found = found?;
    if let Some(minimum) = requirement
        .min_version
        .as_deref()
        .and_then(|value| parse_lenient_version(value).ok())
        && found < &minimum
    {
        return Some(BinaryState::VersionTooOld {
            found: found.clone(),
            minimum,
        });
    }
    if let Some(maximum) = requirement
        .max_version
        .as_deref()
        .and_then(|value| parse_lenient_version(value).ok())
        && found > &maximum
    {
        return Some(BinaryState::VersionTooNew {
            found: found.clone(),
            maximum,
        });
    }
    None
}

fn tested_version_warning(
    requirement: &BinaryRequirement,
    program: &str,
    found: Option<&Version>,
) -> Option<String> {
    let tested = requirement
        .tested_version
        .as_deref()
        .and_then(|value| parse_lenient_version(value).ok())?;
    let found = found?;
    (found > &tested).then(|| {
        format!(
            "{program} {found} is newer than the package-tested version {tested}; execution remains allowed"
        )
    })
}

fn probe_capabilities(
    requirement: &BinaryRequirement,
    executable: &Path,
    cwd: &Path,
) -> Result<Vec<String>, String> {
    if requirement.required_capabilities.is_empty() {
        return Ok(Vec::new());
    }
    let arguments = requirement
        .capability_probe
        .fixed_arguments(requirement.effective_program())?;
    let output = run_command_bounded(
        executable,
        &arguments,
        cwd,
        PROBE_TIMEOUT,
        PROBE_OUTPUT_LIMIT,
    )
    .map_err(|error| error.to_string())?;
    if output.timed_out {
        return Err("capability probe timed out".to_owned());
    }
    if !output.status_success {
        return Err(format!(
            "capability probe exited with status {:?}: {}",
            output.exit_code,
            output.stderr.trim()
        ));
    }
    let combined = format!("{}\n{}", output.stdout, output.stderr);
    Ok(requirement
        .required_capabilities
        .iter()
        .filter(|capability| !combined.contains(capability.as_str()))
        .cloned()
        .collect())
}

fn binary_cache_key(
    requirement: &BinaryRequirement,
    path: &Path,
    identity: &BinaryFileIdentity,
    probe: &[String],
) -> String {
    format!(
        "{}|{}|{}|{}|{:?}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
        requirement.effective_id(),
        path.display(),
        binary_identity_key(identity),
        identity.size,
        identity.modified,
        identity.fingerprint,
        probe,
        requirement.version_regex,
        requirement.min_version,
        requirement.tested_version,
        requirement.max_version,
        requirement.required_capabilities,
        requirement.capability_probe,
        requirement.access,
        requirement.network
    )
}

fn cache_binary_check(key: String, check: BinaryCheck) {
    let mut cache = BINARY_CHECK_CACHE.lock();
    if cache.len() >= BINARY_CHECK_CACHE_LIMIT
        && let Some(oldest_key) = cache.keys().next().cloned()
    {
        cache.remove(&oldest_key);
    }
    cache.insert(key, check);
}

#[cfg(unix)]
fn binary_identity_key(identity: &BinaryFileIdentity) -> String {
    format!("{}:{}", identity.device, identity.inode)
}

#[cfg(not(unix))]
fn binary_identity_key(_: &BinaryFileIdentity) -> String {
    "platform-metadata".to_owned()
}

fn resolve_program(program: &str, workspace_root: &Path) -> Result<Option<PathBuf>, String> {
    let path_value = env::var_os("PATH").unwrap_or_default();
    resolve_program_in_path(program, workspace_root, &path_value)
}

fn resolve_program_in_path(
    program: &str,
    workspace_root: &Path,
    path_value: &std::ffi::OsStr,
) -> Result<Option<PathBuf>, String> {
    let workspace_root = fs::canonicalize(workspace_root)
        .map_err(|error| format!("could not resolve workspace root: {error}"))?;
    for directory in env::split_paths(path_value) {
        if directory.as_os_str().is_empty() {
            continue;
        }
        for candidate in executable_candidates(&directory, program) {
            let metadata = match fs::metadata(&candidate) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.to_string()),
            };
            if !metadata.is_file() || !is_executable(&metadata) {
                continue;
            }
            let resolved = fs::canonicalize(&candidate).map_err(|error| error.to_string())?;
            if resolved.starts_with(&workspace_root) {
                return Err(format!(
                    "refusing workspace-shadowed executable {}",
                    resolved.display()
                ));
            }
            return Ok(Some(resolved));
        }
    }
    Ok(None)
}

fn executable_candidates(directory: &Path, program: &str) -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let path = directory.join(program);
        if path.extension().is_some() {
            return vec![path];
        }
        let extensions = env::var_os("PATHEXT").map_or_else(
            || vec![".EXE".to_owned(), ".CMD".to_owned(), ".BAT".to_owned()],
            |value| {
                value
                    .to_string_lossy()
                    .split(';')
                    .filter(|extension| !extension.is_empty())
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            },
        );
        extensions
            .into_iter()
            .map(|extension| directory.join(format!("{program}{extension}")))
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec![directory.join(program)]
    }
}

#[cfg(unix)]
fn is_executable(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(windows)]
fn is_executable(_: &fs::Metadata) -> bool {
    true
}

#[cfg(not(any(unix, windows)))]
fn is_executable(_: &fs::Metadata) -> bool {
    true
}

pub(crate) fn file_identity(path: &Path) -> Result<BinaryFileIdentity, std::io::Error> {
    let mut file = fs::File::open(path)?;
    let metadata = file.metadata()?;
    let mut hasher = Sha256::new();
    hasher.update(metadata.len().to_le_bytes());
    let mut first = vec![0_u8; BINARY_FINGERPRINT_WINDOW];
    let first_read = file.read(&mut first)?;
    hasher.update(&first[..first_read]);
    if metadata.len() > u64::try_from(BINARY_FINGERPRINT_WINDOW).unwrap_or(u64::MAX) {
        let offset = i64::try_from(BINARY_FINGERPRINT_WINDOW).unwrap_or(i64::MAX);
        file.seek(SeekFrom::End(-offset))?;
        let mut last = vec![0_u8; BINARY_FINGERPRINT_WINDOW];
        let last_read = file.read(&mut last)?;
        hasher.update(&last[..last_read]);
    }
    let fingerprint = format!("{:x}", hasher.finalize());

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        Ok(BinaryFileIdentity {
            size: metadata.len(),
            modified: metadata.modified().ok(),
            fingerprint,
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        Ok(BinaryFileIdentity {
            size: metadata.len(),
            modified: metadata.modified().ok(),
            fingerprint,
        })
    }
}

fn probe_version(
    requirement: &BinaryRequirement,
    executable: &Path,
    arguments: &[String],
    cwd: &Path,
) -> Result<Option<Version>, String> {
    let output = run_command_bounded(
        executable,
        arguments,
        cwd,
        PROBE_TIMEOUT,
        PROBE_OUTPUT_LIMIT,
    )
    .map_err(|error| error.to_string())?;
    if output.timed_out {
        return Err("version probe timed out".to_owned());
    }
    if !output.status_success {
        return Err(format!(
            "version probe exited with status {:?}: {}",
            output.exit_code,
            output.stderr.trim()
        ));
    }
    let combined = format!("{}\n{}", output.stdout, output.stderr);
    if let Some(pattern) = requirement.version_regex.as_deref() {
        let regex = Regex::new(pattern).map_err(|error| error.to_string())?;
        let captures = regex
            .captures(&combined)
            .ok_or_else(|| "version_regex did not match probe output".to_owned())?;
        let value = captures
            .get(1)
            .or_else(|| captures.name("version"))
            .ok_or_else(|| "version_regex must contain a capture group".to_owned())?
            .as_str();
        return parse_lenient_version(value).map(Some);
    }
    parse_lenient_version(&combined).map(Some)
}

fn platform_install_hint(requirement: &BinaryRequirement) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        requirement.install.macos.clone()
    }
    #[cfg(target_os = "windows")]
    {
        requirement.install.windows.clone()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        requirement
            .install
            .linux
            .clone()
            .or_else(|| requirement.install.debian.clone())
            .or_else(|| requirement.install.arch.clone())
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_executable_shadow_is_rejected() {
        let workspace = tempfile::tempdir().expect("workspace");
        let bin = workspace.path().join("bin");
        fs::create_dir(&bin).expect("bin");
        // Windows resolves only known executable extensions, so an extensionless file there is
        // simply not an executable and would never be a shadow. Use the platform's real form.
        let program = if cfg!(windows) {
            "fake-tool.exe"
        } else {
            "fake-tool"
        };
        let executable = bin.join(program);
        fs::write(&executable, "tool").expect("tool");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))
                .expect("permissions");
        }
        let path = env::join_paths([bin]).expect("PATH");
        assert!(resolve_program_in_path(program, workspace.path(), &path).is_err());
    }
    #[test]
    fn binary_fingerprint_changes_for_same_length_content() {
        let directory = tempfile::tempdir().expect("directory");
        let executable = directory.path().join("tool");
        fs::write(&executable, b"first-content").expect("first");
        let first = file_identity(&executable).expect("first identity");
        fs::write(&executable, b"other-content").expect("second");
        let second = file_identity(&executable).expect("second identity");
        assert_eq!(first.size, second.size);
        assert_ne!(first.fingerprint, second.fingerprint);
    }
}
