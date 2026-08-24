use std::{
    env,
    ffi::OsStr,
    fs,
    io::Write as _,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PathScope {
    Workspace,
    OutsideWorkspace,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ScopedPath {
    path: PathBuf,
    scope: PathScope,
}

impl ScopedPath {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn scope(&self) -> PathScope {
        self.scope
    }

    pub(crate) fn is_outside_workspace(&self) -> bool {
        self.scope == PathScope::OutsideWorkspace
    }
}

#[derive(Clone, Debug)]
pub(crate) struct WorkspacePathGuard {
    root: PathBuf,
}

#[allow(
    clippy::unused_self,
    reason = "guard methods remain instance-bound so filesystem authority is carried by the workspace-scoped guard"
)]
impl WorkspacePathGuard {
    pub(crate) fn new(root: impl AsRef<Path>) -> Result<Self, PathGuardError> {
        let root = fs::canonicalize(root.as_ref()).map_err(PathGuardError::Io)?;
        let metadata = fs::symlink_metadata(&root).map_err(PathGuardError::Io)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(PathGuardError::InvalidRoot);
        }
        Ok(Self { root })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn resolve_existing(&self, value: &str) -> Result<ScopedPath, PathGuardError> {
        let candidate = self.expand_input(value)?;
        let metadata = fs::symlink_metadata(&candidate).map_err(PathGuardError::Io)?;
        if metadata.file_type().is_symlink() {
            return Err(PathGuardError::Symlink(candidate));
        }
        if candidate.starts_with(&self.root) {
            self.reject_symlinks_under_root(&candidate)?;
        }
        let path = fs::canonicalize(candidate).map_err(PathGuardError::Io)?;
        Ok(self.scoped(path))
    }

    pub(crate) fn resolve_output(&self, value: &str) -> Result<ScopedPath, PathGuardError> {
        let candidate = self.expand_input(value)?;
        let file_name = candidate
            .file_name()
            .ok_or(PathGuardError::InvalidPath)?
            .to_owned();
        let parent_candidate = candidate.parent().ok_or(PathGuardError::InvalidPath)?;
        if parent_candidate.starts_with(&self.root) {
            self.reject_symlinks_under_root(parent_candidate)?;
        }
        let parent = fs::canonicalize(parent_candidate).map_err(PathGuardError::Io)?;
        let target = parent.join(file_name);
        if let Ok(metadata) = fs::symlink_metadata(&target)
            && metadata.file_type().is_symlink()
        {
            return Err(PathGuardError::Symlink(target));
        }
        Ok(self.scoped(target))
    }

    pub(crate) fn resolve_create_path(&self, value: &str) -> Result<ScopedPath, PathGuardError> {
        let candidate = self.expand_input(value)?;
        let mut existing = candidate.as_path();
        let mut suffix = Vec::new();
        while !existing.exists() {
            let name = existing
                .file_name()
                .ok_or(PathGuardError::InvalidPath)?
                .to_owned();
            suffix.push(name);
            existing = existing.parent().ok_or(PathGuardError::InvalidPath)?;
        }
        if existing.starts_with(&self.root) {
            self.reject_symlinks_under_root(existing)?;
        }
        let mut path = fs::canonicalize(existing).map_err(PathGuardError::Io)?;
        for component in suffix.into_iter().rev() {
            path.push(component);
        }
        Ok(self.scoped(path))
    }

    pub(crate) fn list(&self, path: &ScopedPath) -> Result<Vec<DirectoryEntry>, PathGuardError> {
        let metadata = fs::metadata(path.path()).map_err(PathGuardError::Io)?;
        if !metadata.is_dir() {
            return Err(PathGuardError::NotDirectory(
                path.path().display().to_string(),
            ));
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(path.path()).map_err(PathGuardError::Io)? {
            let entry = entry.map_err(PathGuardError::Io)?;
            let metadata = fs::symlink_metadata(entry.path()).map_err(PathGuardError::Io)?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            entries.push(DirectoryEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_directory: metadata.is_dir(),
                size: metadata.len(),
            });
        }
        entries.sort_by(|left, right| {
            right
                .is_directory
                .cmp(&left.is_directory)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });
        Ok(entries)
    }

    pub(crate) fn read_text(
        &self,
        path: &ScopedPath,
        max_bytes: usize,
    ) -> Result<String, PathGuardError> {
        let metadata = fs::metadata(path.path()).map_err(PathGuardError::Io)?;
        if !metadata.is_file() {
            return Err(PathGuardError::NotFile(path.path().display().to_string()));
        }
        let max_bytes = u64::try_from(max_bytes).unwrap_or(u64::MAX);
        if metadata.len() > max_bytes {
            return Err(PathGuardError::TooLarge {
                actual: metadata.len(),
                limit: max_bytes,
            });
        }
        fs::read_to_string(path.path()).map_err(PathGuardError::Io)
    }

    pub(crate) fn write_text(
        &self,
        target: &ScopedPath,
        contents: &str,
        overwrite: bool,
    ) -> Result<(), PathGuardError> {
        let target_exists = target.path().exists();
        if target_exists {
            let metadata = fs::symlink_metadata(target.path()).map_err(PathGuardError::Io)?;
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err(PathGuardError::AlreadyExists(
                    target.path().display().to_string(),
                ));
            }
            if !overwrite {
                return Err(PathGuardError::AlreadyExists(
                    target.path().display().to_string(),
                ));
            }
        }
        let parent = target.path().parent().ok_or(PathGuardError::InvalidPath)?;
        let transaction_id = uuid::Uuid::new_v4();
        let temporary = parent.join(format!(
            ".{}.host-tmp-{transaction_id}",
            target
                .path()
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or("output")
        ));
        let backup = parent.join(format!(
            ".{}.host-previous-{transaction_id}",
            target
                .path()
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or("output")
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(PathGuardError::Io)?;
        if let Err(error) = file
            .write_all(contents.as_bytes())
            .and_then(|()| file.sync_all())
        {
            let _ = fs::remove_file(&temporary);
            return Err(PathGuardError::Io(error));
        }
        drop(file);
        activate_temporary_file(&temporary, target.path(), &backup, target_exists)
    }

    pub(crate) fn create_directory(&self, path: &ScopedPath) -> Result<(), PathGuardError> {
        fs::create_dir_all(path.path()).map_err(PathGuardError::Io)
    }

    pub(crate) fn copy(
        &self,
        source: &ScopedPath,
        destination: &ScopedPath,
        overwrite: bool,
    ) -> Result<u64, PathGuardError> {
        if source.path() == destination.path() {
            return Err(PathGuardError::AlreadyExists(
                destination.path().display().to_string(),
            ));
        }
        let source_metadata = fs::symlink_metadata(source.path()).map_err(PathGuardError::Io)?;
        if !source_metadata.is_file() || source_metadata.file_type().is_symlink() {
            return Err(PathGuardError::NotFile(source.path().display().to_string()));
        }
        let destination_exists = destination.path().exists();
        if destination_exists {
            let metadata = fs::symlink_metadata(destination.path()).map_err(PathGuardError::Io)?;
            if !metadata.is_file() || metadata.file_type().is_symlink() || !overwrite {
                return Err(PathGuardError::AlreadyExists(
                    destination.path().display().to_string(),
                ));
            }
        }
        let parent = destination
            .path()
            .parent()
            .ok_or(PathGuardError::InvalidPath)?;
        let transaction_id = uuid::Uuid::new_v4();
        let temporary = parent.join(format!(
            ".{}.host-copy-{transaction_id}",
            destination
                .path()
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or("output")
        ));
        let backup = parent.join(format!(
            ".{}.host-previous-{transaction_id}",
            destination
                .path()
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or("output")
        ));
        let copied = fs::copy(source.path(), &temporary).map_err(PathGuardError::Io)?;
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&temporary)
            .map_err(PathGuardError::Io)?;
        if let Err(error) = file.sync_all() {
            let _ = fs::remove_file(&temporary);
            return Err(PathGuardError::Io(error));
        }
        activate_temporary_file(&temporary, destination.path(), &backup, destination_exists)?;
        Ok(copied)
    }

    pub(crate) fn move_path(
        &self,
        source: &ScopedPath,
        destination: &ScopedPath,
        overwrite: bool,
    ) -> Result<(), PathGuardError> {
        if source.path() == destination.path() {
            return Ok(());
        }

        let destination_exists = destination.path().exists();
        if destination_exists && !overwrite {
            return Err(PathGuardError::AlreadyExists(
                destination.path().display().to_string(),
            ));
        }
        if destination_exists {
            let metadata = fs::symlink_metadata(destination.path()).map_err(PathGuardError::Io)?;
            if metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err(PathGuardError::AlreadyExists(
                    destination.path().display().to_string(),
                ));
            }
        }

        let backup = destination.path().with_file_name(format!(
            ".{}.host-move-backup-{}",
            destination
                .path()
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or("destination"),
            uuid::Uuid::new_v4()
        ));
        if destination_exists {
            fs::rename(destination.path(), &backup).map_err(PathGuardError::Io)?;
        }

        let move_result = match fs::rename(source.path(), destination.path()) {
            Ok(()) => Ok(()),
            Err(error) if error.raw_os_error() == Some(18) => {
                let metadata = fs::metadata(source.path()).map_err(PathGuardError::Io)?;
                if metadata.is_dir() {
                    Err(PathGuardError::CrossDeviceDirectoryMove)
                } else {
                    fs::copy(source.path(), destination.path())
                        .map_err(PathGuardError::Io)
                        .and_then(|_| fs::remove_file(source.path()).map_err(PathGuardError::Io))
                }
            }
            Err(error) => Err(PathGuardError::Io(error)),
        };

        match move_result {
            Ok(()) => {
                if destination_exists && let Err(error) = fs::remove_file(&backup) {
                    tracing::warn!(
                        backup = %backup.display(),
                        error = %error,
                        "move completed but its transaction backup could not be removed"
                    );
                }
                Ok(())
            }
            Err(error) => {
                if destination.path().exists() {
                    let _ = fs::remove_file(destination.path());
                }
                if destination_exists
                    && let Err(rollback_error) = fs::rename(&backup, destination.path())
                {
                    return Err(PathGuardError::TransactionRollback {
                        operation: error.to_string(),
                        rollback: rollback_error.to_string(),
                    });
                }
                Err(error)
            }
        }
    }

    pub(crate) fn remove_file(&self, path: &ScopedPath) -> Result<(), PathGuardError> {
        let metadata = fs::symlink_metadata(path.path()).map_err(PathGuardError::Io)?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(PathGuardError::NotFile(path.path().display().to_string()));
        }
        fs::remove_file(path.path()).map_err(PathGuardError::Io)
    }

    fn expand_input(&self, value: &str) -> Result<PathBuf, PathGuardError> {
        if value.contains('\0') || value.contains('\n') || value.contains('\r') {
            return Err(PathGuardError::InvalidPath);
        }
        if value == "~" || value.starts_with("~/") || value.starts_with("~\\") {
            let home = env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or(PathGuardError::HomeUnavailable)?;
            return Ok(if value == "~" {
                home
            } else {
                home.join(&value[2..])
            });
        }
        let path = Path::new(value);
        if path.is_absolute() {
            return Ok(path.to_path_buf());
        }
        Ok(self.root.join(path))
    }

    fn scoped(&self, path: PathBuf) -> ScopedPath {
        let scope = if path.starts_with(&self.root) {
            PathScope::Workspace
        } else {
            PathScope::OutsideWorkspace
        };
        ScopedPath { path, scope }
    }

    fn reject_symlinks_under_root(&self, absolute: &Path) -> Result<(), PathGuardError> {
        let relative = absolute
            .strip_prefix(&self.root)
            .map_err(|_| PathGuardError::OutsideWorkspace)?;
        let mut current = self.root.clone();
        for component in relative.components() {
            let Component::Normal(part) = component else {
                continue;
            };
            current.push(part);
            if let Ok(metadata) = fs::symlink_metadata(&current)
                && metadata.file_type().is_symlink()
            {
                return Err(PathGuardError::Symlink(current));
            }
        }
        Ok(())
    }
}

fn activate_temporary_file(
    temporary: &Path,
    destination: &Path,
    backup: &Path,
    had_previous: bool,
) -> Result<(), PathGuardError> {
    if had_previous && let Err(error) = fs::rename(destination, backup) {
        let _ = fs::remove_file(temporary);
        return Err(PathGuardError::Io(error));
    }
    if let Err(error) = fs::rename(temporary, destination) {
        let rollback = if had_previous {
            fs::rename(backup, destination)
        } else {
            Ok(())
        };
        let _ = fs::remove_file(temporary);
        return match rollback {
            Ok(()) => Err(PathGuardError::Io(error)),
            Err(rollback_error) => Err(PathGuardError::TransactionRollback {
                operation: error.to_string(),
                rollback: rollback_error.to_string(),
            }),
        };
    }
    if had_previous && let Err(error) = fs::remove_file(backup) {
        tracing::warn!(
            backup = %backup.display(),
            error = %error,
            "file replacement completed but its transaction backup could not be removed"
        );
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DirectoryEntry {
    pub name: String,
    pub is_directory: bool,
    pub size: u64,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum PathGuardError {
    #[error("workspace root is not a regular directory")]
    InvalidRoot,
    #[error("path is invalid")]
    InvalidPath,
    #[error("path resolves outside the active workspace")]
    OutsideWorkspace,
    #[error("the user home directory is unavailable")]
    HomeUnavailable,
    #[error("symbolic links are not followed by the trusted-local mini-app runtime: {0}")]
    Symlink(PathBuf),
    #[error("not a directory: {0}")]
    NotDirectory(String),
    #[error("not a regular file: {0}")]
    NotFile(String),
    #[error("path already exists: {0}")]
    AlreadyExists(String),
    #[error("file exceeds limit ({actual} bytes > {limit} bytes)")]
    TooLarge { actual: u64, limit: u64 },
    #[error("cross-device directory move is not supported")]
    CrossDeviceDirectoryMove,
    #[error("file transaction failed ({operation}); rollback also failed ({rollback})")]
    TransactionRollback { operation: String, rollback: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_path_is_classified_as_outside_workspace() {
        let parent = tempfile::tempdir().expect("parent");
        let root = parent.path().join("workspace");
        fs::create_dir(&root).expect("workspace");
        fs::write(parent.path().join("outside.txt"), "outside").expect("outside");
        let guard = WorkspacePathGuard::new(&root).expect("guard");
        let path = guard.resolve_existing("../outside.txt").expect("path");
        assert!(path.is_outside_workspace());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_is_rejected() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().expect("root");
        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("secret"), "secret").expect("secret");
        symlink(outside.path(), root.path().join("link")).expect("symlink");
        let guard = WorkspacePathGuard::new(root.path()).expect("guard");
        assert!(matches!(
            guard.resolve_existing("link/secret"),
            Err(PathGuardError::Symlink(_))
        ));
    }

    #[test]
    fn move_to_same_path_is_a_noop() {
        let root = tempfile::tempdir().expect("root");
        fs::write(root.path().join("same.txt"), "preserve").expect("file");
        let guard = WorkspacePathGuard::new(root.path()).expect("guard");
        let path = guard.resolve_existing("same.txt").expect("path");
        guard.move_path(&path, &path, true).expect("no-op move");
        assert_eq!(
            fs::read_to_string(root.path().join("same.txt")).expect("preserved"),
            "preserve"
        );
    }

    #[test]
    fn move_overwrite_never_removes_destination_directory() {
        let root = tempfile::tempdir().expect("root");
        let source_path = root.path().join("source.txt");
        let destination_path = root.path().join("destination");
        fs::write(&source_path, "source").expect("source");
        fs::create_dir(&destination_path).expect("destination");
        fs::write(destination_path.join("keep.txt"), "keep").expect("keep");

        let guard = WorkspacePathGuard::new(root.path()).expect("guard");
        let source = guard.resolve_existing("source.txt").expect("source path");
        let destination = guard
            .resolve_existing("destination")
            .expect("destination path");

        assert!(matches!(
            guard.move_path(&source, &destination, true),
            Err(PathGuardError::AlreadyExists(_))
        ));
        assert_eq!(
            fs::read_to_string(destination_path.join("keep.txt")).expect("preserved"),
            "keep"
        );
        assert!(source_path.exists());
    }

    #[test]
    fn write_and_copy_refuse_to_replace_destination_directories() {
        let root = tempfile::tempdir().expect("root");
        fs::write(root.path().join("source.txt"), "source").expect("source");
        fs::create_dir(root.path().join("destination")).expect("destination");
        let guard = WorkspacePathGuard::new(root.path()).expect("guard");
        let source = guard.resolve_existing("source.txt").expect("source path");
        let destination = guard
            .resolve_existing("destination")
            .expect("destination path");
        assert!(guard.write_text(&destination, "replacement", true).is_err());
        assert!(guard.copy(&source, &destination, true).is_err());
        assert!(root.path().join("destination").is_dir());
    }

    #[test]
    fn overwrite_copy_replaces_regular_file_without_touching_source() {
        let root = tempfile::tempdir().expect("root");
        fs::write(root.path().join("source.txt"), "source").expect("source");
        fs::write(root.path().join("destination.txt"), "old").expect("destination");
        let guard = WorkspacePathGuard::new(root.path()).expect("guard");
        let source = guard.resolve_existing("source.txt").expect("source path");
        let destination = guard
            .resolve_existing("destination.txt")
            .expect("destination path");
        guard.copy(&source, &destination, true).expect("copy");
        assert_eq!(
            fs::read_to_string(root.path().join("source.txt")).unwrap(),
            "source"
        );
        assert_eq!(
            fs::read_to_string(root.path().join("destination.txt")).unwrap(),
            "source"
        );
    }

    #[test]
    fn nonexistent_output_is_validated_through_parent() {
        let root = tempfile::tempdir().expect("root");
        fs::create_dir(root.path().join("out")).expect("out");
        let guard = WorkspacePathGuard::new(root.path()).expect("guard");
        let target = guard.resolve_output("out/result.txt").expect("target");
        // The guard canonicalizes the workspace root, so on macOS the tempdir prefix gains
        // its /private alias. Compare against the canonical existing parent instead.
        let expected_parent = root
            .path()
            .join("out")
            .canonicalize()
            .expect("canonical output parent");
        assert_eq!(target.path(), expected_parent.join("result.txt"));
    }
    #[test]
    fn nested_nonexistent_parent_path_is_classified_outside_workspace() {
        let parent = tempfile::tempdir().expect("parent");
        let root = parent.path().join("workspace");
        fs::create_dir(&root).expect("workspace");
        let guard = WorkspacePathGuard::new(&root).expect("guard");
        let path = guard
            .resolve_create_path("../future/nested/output.txt")
            .expect("path");
        assert!(path.is_outside_workspace());
    }
}
