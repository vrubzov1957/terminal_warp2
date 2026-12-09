//! Typed, side-effect-bounded application update foundation.
//!
//! Iteration 113 deliberately provides no production network source and no
//! self-overwriting installer. UI code can inspect state and configuration,
//! while a future release channel must supply signed manifests and platform
//! verification behind the traits in this crate.

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, fs::File, io::Read, path::Path};
use thiserror::Error;

pub const UPDATE_MANIFEST_SCHEMA: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub schema_version: u32,
    pub version: Version,
    pub build: String,
    pub channel: String,
    pub release_notes: Option<String>,
    pub minimum_os: Option<String>,
    pub minimum_schema: Option<u32>,
    pub assets: Vec<UpdateAsset>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UpdateAsset {
    pub platform: String,
    pub arch: String,
    pub url: String,
    pub byte_size: u64,
    pub sha256: String,
    pub signing: SigningMetadata,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SigningMetadata {
    pub manifest_signature: Option<String>,
    pub artifact_identity: Option<String>,
    pub team_identifier: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateMetadata {
    pub version: Version,
    pub build: String,
    pub channel: String,
    pub release_notes: Option<String>,
    pub asset: UpdateAsset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DownloadProgress {
    pub received_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    Available(UpdateMetadata),
    Downloading(DownloadProgress),
    Staged(UpdateMetadata),
    Applying(UpdateMetadata),
    RestartRequired(UpdateMetadata),
    Failed(UpdateError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstallMode {
    AppBundle,
    Portable,
    ManagedPackage,
    Unknown,
}

/// Conservatively classifies the current executable location without invoking a
/// package manager. Managed locations are notification-only: the built-in
/// updater must never overwrite files owned by Homebrew, Nix or a system package.
#[must_use]
pub fn detect_install_mode(executable: &Path) -> InstallMode {
    let normalized = executable.to_string_lossy().replace('\\', "/");
    if normalized.contains(".app/Contents/MacOS/") {
        return InstallMode::AppBundle;
    }
    if normalized.contains("/Cellar/")
        || normalized.starts_with("/nix/store/")
        || normalized.starts_with("/usr/bin/")
        || normalized.starts_with("/usr/local/bin/")
    {
        return InstallMode::ManagedPackage;
    }
    if executable.is_absolute() {
        InstallMode::Portable
    } else {
        InstallMode::Unknown
    }
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum UpdateError {
    #[error("update source is not configured")]
    SourceUnavailable,
    #[error("update manifest schema {0} is unsupported")]
    UnsupportedSchema(u32),
    #[error("update channel mismatch: expected {expected}, got {actual}")]
    ChannelMismatch { expected: String, actual: String },
    #[error("update does not contain an asset for {platform}/{arch}")]
    AssetUnavailable { platform: String, arch: String },
    #[error("downgrade from {current} to {candidate} is not allowed")]
    Downgrade {
        current: Version,
        candidate: Version,
    },
    #[error("update asset has an invalid SHA-256 digest")]
    InvalidHash,
    #[error("update asset size mismatch: expected {expected} bytes, got {actual}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("update asset integrity check failed")]
    HashMismatch,
    #[error("update artifact signing metadata is insufficient for this installer")]
    SigningMetadataMissing,
    #[error("managed-package installations cannot self-overwrite")]
    ManagedInstall,
    #[error("update source failed: {0}")]
    Source(String),
    #[error("update installer failed: {0}")]
    Installer(String),
    #[error("update state transition is not valid")]
    InvalidState,
}

pub trait UpdateSource: Send + Sync {
    fn fetch_manifest(&self) -> Result<UpdateManifest, UpdateError>;
    fn fetch_asset(&self, asset: &UpdateAsset, destination: &Path) -> Result<(), UpdateError>;
}

pub trait UpdateInstaller: Send + Sync {
    fn install_mode(&self) -> InstallMode;
    fn verify_platform_signature(
        &self,
        asset: &UpdateAsset,
        downloaded: &Path,
    ) -> Result<(), UpdateError>;
    fn stage(&self, asset: &UpdateAsset, downloaded: &Path) -> Result<(), UpdateError>;
    fn apply(&self, metadata: &UpdateMetadata) -> Result<(), UpdateError>;
    fn cleanup_stale_stage(&self) -> Result<(), UpdateError>;
}

#[derive(Debug)]
pub struct UpdateCoordinator<S, I> {
    source: S,
    installer: I,
    state: UpdateState,
    current_version: Version,
    channel: String,
    platform: String,
    arch: String,
}

impl<S: UpdateSource, I: UpdateInstaller> UpdateCoordinator<S, I> {
    #[must_use]
    pub fn new(
        source: S,
        installer: I,
        current_version: Version,
        channel: impl Into<String>,
        platform: impl Into<String>,
        arch: impl Into<String>,
    ) -> Self {
        Self {
            source,
            installer,
            state: UpdateState::Idle,
            current_version,
            channel: channel.into(),
            platform: platform.into(),
            arch: arch.into(),
        }
    }

    #[must_use]
    pub fn state(&self) -> &UpdateState {
        &self.state
    }

    /// Remove an interrupted/obsolete staged payload through the platform installer.
    /// This is explicit so ordinary terminal startup never performs updater I/O.
    pub fn cleanup_stale_stage(&mut self) -> Result<(), UpdateError> {
        if !matches!(&self.state, UpdateState::Idle | UpdateState::Failed(_)) {
            return Err(UpdateError::InvalidState);
        }
        if let Err(error) = self.installer.cleanup_stale_stage() {
            self.state = UpdateState::Failed(error.clone());
            return Err(error);
        }
        self.state = UpdateState::Idle;
        Ok(())
    }

    pub fn check(&mut self) -> Result<Option<UpdateMetadata>, UpdateError> {
        if !matches!(&self.state, UpdateState::Idle | UpdateState::Failed(_)) {
            return Err(UpdateError::InvalidState);
        }
        self.state = UpdateState::Checking;
        let result = self
            .source
            .fetch_manifest()
            .and_then(|manifest| self.validate_manifest(manifest));
        match result {
            Ok(Some(metadata)) => {
                self.state = UpdateState::Available(metadata.clone());
                Ok(Some(metadata))
            }
            Ok(None) => {
                self.state = UpdateState::Idle;
                Ok(None)
            }
            Err(error) => {
                self.state = UpdateState::Failed(error.clone());
                Err(error)
            }
        }
    }

    pub fn download_and_stage(
        &mut self,
        metadata: &UpdateMetadata,
        destination: &Path,
    ) -> Result<(), UpdateError> {
        if !matches!(&self.state, UpdateState::Available(current) if current == metadata) {
            return Err(UpdateError::InvalidState);
        }
        if self.installer.install_mode() == InstallMode::ManagedPackage {
            let error = UpdateError::ManagedInstall;
            self.state = UpdateState::Failed(error.clone());
            return Err(error);
        }
        self.state = UpdateState::Downloading(DownloadProgress {
            received_bytes: 0,
            total_bytes: metadata.asset.byte_size,
        });
        let result = self
            .source
            .fetch_asset(&metadata.asset, destination)
            .and_then(|()| verify_byte_size(destination, metadata.asset.byte_size))
            .and_then(|()| verify_sha256(destination, &metadata.asset.sha256))
            .and_then(|()| {
                self.installer
                    .verify_platform_signature(&metadata.asset, destination)
            })
            .and_then(|()| self.installer.stage(&metadata.asset, destination));
        match result {
            Ok(()) => {
                self.state = UpdateState::Staged(metadata.clone());
                Ok(())
            }
            Err(error) => {
                self.state = UpdateState::Failed(error.clone());
                Err(error)
            }
        }
    }

    pub fn apply_staged(&mut self) -> Result<(), UpdateError> {
        let UpdateState::Staged(metadata) = self.state.clone() else {
            return Err(UpdateError::InvalidState);
        };
        self.state = UpdateState::Applying(metadata.clone());
        match self.installer.apply(&metadata) {
            Ok(()) => {
                self.state = UpdateState::RestartRequired(metadata);
                Ok(())
            }
            Err(error) => {
                self.state = UpdateState::Failed(error.clone());
                Err(error)
            }
        }
    }

    fn validate_manifest(
        &self,
        manifest: UpdateManifest,
    ) -> Result<Option<UpdateMetadata>, UpdateError> {
        if manifest.schema_version != UPDATE_MANIFEST_SCHEMA {
            return Err(UpdateError::UnsupportedSchema(manifest.schema_version));
        }
        if manifest.channel != self.channel {
            return Err(UpdateError::ChannelMismatch {
                expected: self.channel.clone(),
                actual: manifest.channel,
            });
        }
        if manifest.version < self.current_version {
            return Err(UpdateError::Downgrade {
                current: self.current_version.clone(),
                candidate: manifest.version,
            });
        }
        if manifest.version == self.current_version {
            return Ok(None);
        }
        let asset = manifest
            .assets
            .into_iter()
            .find(|asset| asset.platform == self.platform && asset.arch == self.arch)
            .ok_or_else(|| UpdateError::AssetUnavailable {
                platform: self.platform.clone(),
                arch: self.arch.clone(),
            })?;
        validate_sha256_text(&asset.sha256)?;
        Ok(Some(UpdateMetadata {
            version: manifest.version,
            build: manifest.build,
            channel: self.channel.clone(),
            release_notes: manifest.release_notes,
            asset,
        }))
    }
}

pub fn verify_byte_size(path: &Path, expected: u64) -> Result<(), UpdateError> {
    let actual = fs::metadata(path)
        .map_err(|error| UpdateError::Source(error.to_string()))?
        .len();
    if actual == expected {
        Ok(())
    } else {
        Err(UpdateError::SizeMismatch { expected, actual })
    }
}

pub fn verify_sha256(path: &Path, expected: &str) -> Result<(), UpdateError> {
    validate_sha256_text(expected)?;
    let mut file = File::open(path).map_err(|error| UpdateError::Source(error.to_string()))?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024].into_boxed_slice();
    loop {
        let amount = file
            .read(&mut buffer)
            .map_err(|error| UpdateError::Source(error.to_string()))?;
        if amount == 0 {
            break;
        }
        digest.update(&buffer[..amount]);
    }
    let actual = format!("{:x}", digest.finalize());
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(UpdateError::HashMismatch)
    }
}

fn validate_sha256_text(value: &str) -> Result<(), UpdateError> {
    if value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(UpdateError::InvalidHash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::Mutex};
    use tempfile::tempdir;

    #[derive(Debug)]
    struct MemorySource {
        manifest: UpdateManifest,
        asset: Vec<u8>,
    }

    impl UpdateSource for MemorySource {
        fn fetch_manifest(&self) -> Result<UpdateManifest, UpdateError> {
            Ok(self.manifest.clone())
        }

        fn fetch_asset(&self, _: &UpdateAsset, destination: &Path) -> Result<(), UpdateError> {
            fs::write(destination, &self.asset)
                .map_err(|error| UpdateError::Source(error.to_string()))
        }
    }

    #[derive(Debug)]
    struct FakeInstaller {
        mode: InstallMode,
        signature_valid: bool,
        staged: Mutex<bool>,
        applied: Mutex<bool>,
        cleanup_called: Mutex<bool>,
    }

    impl UpdateInstaller for FakeInstaller {
        fn install_mode(&self) -> InstallMode {
            self.mode
        }

        fn verify_platform_signature(
            &self,
            asset: &UpdateAsset,
            _: &Path,
        ) -> Result<(), UpdateError> {
            if asset.signing.artifact_identity.is_none() {
                return Err(UpdateError::SigningMetadataMissing);
            }
            if !self.signature_valid {
                return Err(UpdateError::Installer(
                    "platform signature rejected".to_owned(),
                ));
            }
            Ok(())
        }

        fn stage(&self, _: &UpdateAsset, _: &Path) -> Result<(), UpdateError> {
            *self.staged.lock().expect("stage lock") = true;
            Ok(())
        }

        fn apply(&self, _: &UpdateMetadata) -> Result<(), UpdateError> {
            *self.applied.lock().expect("apply lock") = true;
            Ok(())
        }

        fn cleanup_stale_stage(&self) -> Result<(), UpdateError> {
            *self.cleanup_called.lock().expect("cleanup lock") = true;
            Ok(())
        }
    }

    fn fixture() -> (MemorySource, FakeInstaller) {
        let bytes = b"signed update fixture".to_vec();
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        let manifest = UpdateManifest {
            schema_version: UPDATE_MANIFEST_SCHEMA,
            version: Version::new(0, 4, 0),
            build: "400".to_owned(),
            channel: "stable".to_owned(),
            release_notes: Some("fixture".to_owned()),
            minimum_os: None,
            minimum_schema: None,
            assets: vec![UpdateAsset {
                platform: "macos".to_owned(),
                arch: "aarch64".to_owned(),
                url: "memory://update".to_owned(),
                byte_size: u64::try_from(bytes.len()).expect("fixture length"),
                sha256,
                signing: SigningMetadata {
                    artifact_identity: Some("Developer ID Application: Nexus".to_owned()),
                    team_identifier: Some("NEXUSTEAM".to_owned()),
                    manifest_signature: Some("fixture-signature".to_owned()),
                },
            }],
        };
        (
            MemorySource {
                manifest,
                asset: bytes,
            },
            FakeInstaller {
                mode: InstallMode::AppBundle,
                signature_valid: true,
                staged: Mutex::new(false),
                applied: Mutex::new(false),
                cleanup_called: Mutex::new(false),
            },
        )
    }

    #[test]
    fn check_stage_apply_uses_typed_states() {
        let (source, installer) = fixture();
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        let metadata = coordinator.check().expect("check").expect("available");
        assert!(matches!(coordinator.state(), UpdateState::Available(_)));
        let temp = tempdir().expect("tempdir");
        let download = temp.path().join("update.bin");
        coordinator
            .download_and_stage(&metadata, &download)
            .expect("stage");
        assert!(matches!(coordinator.state(), UpdateState::Staged(_)));
        coordinator.apply_staged().expect("apply");
        assert!(matches!(
            coordinator.state(),
            UpdateState::RestartRequired(_)
        ));
    }

    #[test]
    fn wrong_channel_and_downgrade_are_rejected() {
        let (mut source, installer) = fixture();
        source.manifest.channel = "beta".to_owned();
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        assert!(matches!(
            coordinator.check(),
            Err(UpdateError::ChannelMismatch { .. })
        ));

        let (mut source, installer) = fixture();
        source.manifest.version = Version::new(0, 2, 0);
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        assert!(matches!(
            coordinator.check(),
            Err(UpdateError::Downgrade { .. })
        ));
    }

    #[test]
    fn invalid_hash_and_wrong_platform_are_rejected_before_download() {
        let (mut source, installer) = fixture();
        source.manifest.assets[0].sha256 = "not-a-sha256".to_owned();
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        assert_eq!(coordinator.check(), Err(UpdateError::InvalidHash));

        let (source, installer) = fixture();
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "linux",
            "x86_64",
        );
        assert_eq!(
            coordinator.check(),
            Err(UpdateError::AssetUnavailable {
                platform: "linux".to_owned(),
                arch: "x86_64".to_owned(),
            })
        );
    }

    #[test]
    fn byte_size_mismatch_is_rejected_before_hashing_or_staging() {
        let (mut source, installer) = fixture();
        source.manifest.assets[0].byte_size = source.manifest.assets[0].byte_size.saturating_add(1);
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        let metadata = coordinator.check().expect("check").expect("available");
        let temp = tempdir().expect("tempdir");
        let expected = metadata.asset.byte_size;
        assert_eq!(
            coordinator.download_and_stage(&metadata, &temp.path().join("update.bin")),
            Err(UpdateError::SizeMismatch {
                expected,
                actual: expected.saturating_sub(1),
            })
        );
    }

    #[test]
    fn hash_mismatch_and_platform_signature_failure_never_stage() {
        let (mut source, installer) = fixture();
        // Keep the declared byte size: size validation runs before hashing by contract
        // (`byte_size_mismatch_is_rejected_before_hashing_or_staging`), so a resized
        // payload would report SizeMismatch and never reach the hash stage under test.
        source.asset = b"tigned update fixture".to_vec();
        debug_assert_eq!(source.asset.len(), b"signed update fixture".len());
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        let metadata = coordinator.check().expect("check").expect("available");
        let temp = tempdir().expect("tempdir");
        assert_eq!(
            coordinator.download_and_stage(&metadata, &temp.path().join("update.bin")),
            Err(UpdateError::HashMismatch)
        );

        let (source, mut installer) = fixture();
        installer.signature_valid = false;
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        let metadata = coordinator.check().expect("check").expect("available");
        assert_eq!(
            coordinator.download_and_stage(&metadata, &temp.path().join("signature.bin")),
            Err(UpdateError::Installer(
                "platform signature rejected".to_owned()
            ))
        );
    }

    #[test]
    fn interrupted_stage_cleanup_is_explicit_and_does_not_contact_source() {
        let (source, installer) = fixture();
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        coordinator.cleanup_stale_stage().expect("cleanup");
        assert!(
            *coordinator
                .installer
                .cleanup_called
                .lock()
                .expect("cleanup lock")
        );
        assert_eq!(coordinator.state(), &UpdateState::Idle);
    }

    #[test]
    fn managed_install_never_self_overwrites() {
        let (source, mut installer) = fixture();
        installer.mode = InstallMode::ManagedPackage;
        let mut coordinator = UpdateCoordinator::new(
            source,
            installer,
            Version::new(0, 3, 0),
            "stable",
            "macos",
            "aarch64",
        );
        let metadata = coordinator.check().expect("check").expect("available");
        let temp = tempdir().expect("tempdir");
        assert_eq!(
            coordinator.download_and_stage(&metadata, &temp.path().join("update.bin")),
            Err(UpdateError::ManagedInstall)
        );
    }
    #[test]
    fn install_mode_detection_never_marks_managed_paths_portable() {
        assert_eq!(
            detect_install_mode(Path::new(
                "/Applications/Nexus Terminal.app/Contents/MacOS/nexus-terminal"
            )),
            InstallMode::AppBundle
        );
        assert_eq!(
            detect_install_mode(Path::new(
                "/opt/homebrew/Cellar/nexus-terminal/1.2.3/bin/nexus-terminal"
            )),
            InstallMode::ManagedPackage
        );
        assert_eq!(
            detect_install_mode(Path::new("/nix/store/hash-nexus/bin/nexus-terminal")),
            InstallMode::ManagedPackage
        );
        // A POSIX path like `/Users/me/bin/...` is only *rooted*, not absolute, on Windows; use an
        // absolute path for the host platform so the portable case is actually exercised there.
        let portable = if cfg!(windows) {
            Path::new("C:\\Users\\me\\bin\\nexus-terminal.exe")
        } else {
            Path::new("/Users/me/bin/nexus-terminal")
        };
        assert_eq!(detect_install_mode(portable), InstallMode::Portable);
    }
}
