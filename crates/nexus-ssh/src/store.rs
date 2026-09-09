use crate::model::{
    AuthMode, HostKeyPolicy, RemoteMode, RemotePath, SshHost, SshHostDraft, SshHostId,
    SshHostPlatform,
};
use directories::ProjectDirs;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};
use time::OffsetDateTime;
use uuid::Uuid;

const HOST_SCHEMA_VERSION: u32 = 1;
const WORKSPACE_SCHEMA_VERSION: u32 = 1;
const MANIFEST_NAME: &str = "nexus.workspace.toml";
const DEFAULT_WORKSPACE_NAME: &str = "Nexus SSH Hosts";

#[derive(Clone, Copy, Debug)]
enum RuntimeBeforeDelete {
    Missing,
    Present(Option<i64>),
}

pub fn default_infrastructure_workspace_root() -> anyhow::Result<PathBuf> {
    let dirs = ProjectDirs::from("dev", "nexus", "NexusTerminal")
        .ok_or_else(|| anyhow::anyhow!("unable to determine Nexus data directory"))?;
    let data_directory = dirs.data_local_dir();
    Ok(std::env::var_os("NEXUS_INFRA_WORKSPACE").map_or_else(
        || data_directory.join("infrastructure").join("default"),
        PathBuf::from,
    ))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct InfrastructureManifest {
    schema_version: u32,
    workspace_id: Uuid,
    name: String,
    #[serde(default)]
    paths: InfrastructurePaths,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct InfrastructurePaths {
    hosts: String,
}

impl Default for InfrastructurePaths {
    fn default() -> Self {
        Self {
            hosts: "hosts".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct HostFile {
    schema_version: u32,
    id: SshHostId,
    label: String,
    #[serde(default)]
    hostname: String,
    #[serde(default = "default_ssh_port")]
    port: u16,
    #[serde(default)]
    username: String,
    #[serde(default)]
    ssh_config_alias: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    platform: SshHostPlatform,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    auth_mode: AuthMode,
    #[serde(default)]
    identity_file: Option<PathBuf>,
    #[serde(default)]
    proxy_jump: Option<String>,
    #[serde(default)]
    initial_remote_path: Option<RemotePath>,
    #[serde(default)]
    remote_shell: Option<String>,
    #[serde(default)]
    remote_mode: RemoteMode,
    #[serde(default)]
    host_key_policy: HostKeyPolicy,
    #[serde(default)]
    color: Option<String>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl HostFile {
    fn from_draft(draft: SshHostDraft, created_at: OffsetDateTime) -> Self {
        Self {
            schema_version: HOST_SCHEMA_VERSION,
            id: draft.id.unwrap_or_default(),
            label: draft.label.trim().to_owned(),
            hostname: draft.hostname.trim().to_owned(),
            port: draft.port,
            username: draft.username.trim().to_owned(),
            ssh_config_alias: normalized_optional(draft.ssh_config_alias),
            tags: draft
                .tags
                .into_iter()
                .map(|tag| tag.trim().to_owned())
                .filter(|tag| !tag.is_empty())
                .collect(),
            platform: draft.platform,
            favorite: draft.favorite,
            auth_mode: draft.auth_mode,
            identity_file: draft.identity_file,
            proxy_jump: normalized_optional(draft.proxy_jump),
            initial_remote_path: draft.initial_remote_path,
            remote_shell: normalized_optional(draft.remote_shell),
            remote_mode: draft.remote_mode,
            host_key_policy: draft.host_key_policy,
            color: normalized_optional(draft.color),
            created_at,
            updated_at: OffsetDateTime::now_utc(),
        }
    }

    fn into_host(
        self,
        folder: Option<String>,
        last_connected_at: Option<OffsetDateTime>,
        keychain_ref: Option<String>,
    ) -> SshHost {
        SshHost {
            id: self.id,
            label: self.label,
            hostname: self.hostname,
            port: self.port,
            username: self.username,
            ssh_config_alias: self.ssh_config_alias,
            folder,
            tags: self.tags,
            platform: self.platform,
            favorite: self.favorite,
            auth_mode: self.auth_mode,
            identity_file: self.identity_file,
            keychain_ref,
            proxy_jump: self.proxy_jump,
            initial_remote_path: self.initial_remote_path,
            remote_shell: self.remote_shell,
            remote_mode: self.remote_mode,
            host_key_policy: self.host_key_policy,
            color: self.color,
            last_connected_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct DeviceBindings {
    schema_version: u32,
    credentials: HashMap<String, String>,
}

#[derive(Debug)]
pub(crate) struct HostStore {
    workspace_root: PathBuf,
    hosts_root: PathBuf,
    bindings_path: PathBuf,
    runtime: Connection,
    fingerprint: [u8; 32],
    diagnostics: Vec<String>,
}

impl HostStore {
    pub fn open_default() -> anyhow::Result<Self> {
        let dirs = ProjectDirs::from("dev", "nexus", "NexusTerminal")
            .ok_or_else(|| anyhow::anyhow!("unable to determine Nexus data directory"))?;
        let data_directory = dirs.data_local_dir();
        fs::create_dir_all(data_directory)?;
        let workspace_root = default_infrastructure_workspace_root()?;
        let runtime_path = data_directory.join("ssh-runtime.sqlite3");
        let legacy_path = data_directory.join("ssh.sqlite3");
        Self::open_paths(workspace_root, runtime_path, Some(legacy_path))
    }

    #[cfg(test)]
    pub fn open(workspace_root: PathBuf) -> anyhow::Result<Self> {
        let runtime_path = workspace_root.join(".test-runtime.sqlite3");
        Self::open_paths(workspace_root, runtime_path, None)
    }

    fn open_paths(
        workspace_root: PathBuf,
        runtime_path: PathBuf,
        legacy_path: Option<PathBuf>,
    ) -> anyhow::Result<Self> {
        fs::create_dir_all(&workspace_root)?;
        let manifest = ensure_manifest(&workspace_root)?;
        let hosts_relative = validate_relative_directory(&manifest.paths.hosts)?;
        let hosts_root = workspace_root.join(hosts_relative);
        fs::create_dir_all(&hosts_root)?;
        let bindings_path = runtime_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("workspace-bindings")
            .join(format!("{}.toml", manifest.workspace_id));

        if let Some(parent) = runtime_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let runtime = Connection::open(runtime_path)?;
        runtime.busy_timeout(std::time::Duration::from_secs(2))?;
        runtime.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA secure_delete=FAST;
             CREATE TABLE IF NOT EXISTS ssh_host_runtime (
                 host_id TEXT PRIMARY KEY NOT NULL,
                 last_connected_at INTEGER
             );
             CREATE TABLE IF NOT EXISTS ssh_store_meta (
                 key TEXT PRIMARY KEY NOT NULL,
                 value TEXT NOT NULL
             );",
        )?;

        let mut store = Self {
            workspace_root,
            hosts_root,
            bindings_path,
            runtime,
            fingerprint: [0; 32],
            diagnostics: Vec::new(),
        };
        if let Some(legacy_path) = legacy_path {
            store.migrate_legacy_sqlite(&legacy_path)?;
        }
        store.fingerprint = store.compute_fingerprint()?;
        Ok(store)
    }

    pub fn list_hosts(&mut self) -> anyhow::Result<Vec<SshHost>> {
        self.diagnostics.clear();
        let runtime = self.runtime_timestamps()?;
        let bindings = self.device_bindings()?;
        let mut hosts = Vec::new();
        for path in collect_host_files(&self.hosts_root)? {
            match self.read_host_file(&path, &runtime, &bindings) {
                Ok(host) => hosts.push(host),
                Err(error) => self.diagnostics.push(format!(
                    "{}: {error}",
                    path.strip_prefix(&self.workspace_root)
                        .unwrap_or(&path)
                        .display()
                )),
            }
        }
        hosts.sort_by(|left, right| {
            right
                .favorite
                .cmp(&left.favorite)
                .then_with(|| right.last_connected_at.cmp(&left.last_connected_at))
                .then_with(|| left.label.to_lowercase().cmp(&right.label.to_lowercase()))
        });
        self.fingerprint = self.compute_fingerprint()?;
        Ok(hosts)
    }

    pub fn take_diagnostics(&mut self) -> Vec<String> {
        std::mem::take(&mut self.diagnostics)
    }

    pub fn refresh_if_changed(&mut self) -> anyhow::Result<Option<Vec<SshHost>>> {
        let next = self.compute_fingerprint()?;
        if next == self.fingerprint {
            return Ok(None);
        }
        let hosts = self.list_hosts()?;
        Ok(Some(hosts))
    }

    pub fn get_host(&mut self, id: SshHostId) -> anyhow::Result<Option<SshHost>> {
        Ok(self.list_hosts()?.into_iter().find(|host| host.id == id))
    }

    pub fn upsert(&mut self, draft: SshHostDraft) -> anyhow::Result<SshHost> {
        draft.validate().map_err(anyhow::Error::msg)?;
        let id = draft.id.unwrap_or_default();
        let existing = self.find_host_path(id)?;
        let created_at = existing
            .as_ref()
            .and_then(|path| Self::read_host_file_raw(path).ok())
            .map_or_else(OffsetDateTime::now_utc, |host| host.created_at);
        let requested_folder = validate_optional_folder(draft.folder.as_deref())?;
        let keychain_ref = normalized_optional(draft.keychain_ref.clone());
        let file = HostFile::from_draft(
            SshHostDraft {
                id: Some(id),
                ..draft
            },
            created_at,
        );
        let destination = self.host_file_path(&file, requested_folder.as_deref());
        atomic_write_toml(&destination, &file)?;
        self.set_device_credential(id, keychain_ref)?;
        if let Some(old_path) = existing
            && old_path != destination
        {
            let _ = fs::remove_file(old_path);
        }
        self.fingerprint = self.compute_fingerprint()?;
        self.get_host(id)?
            .ok_or_else(|| anyhow::anyhow!("SSH host disappeared after file save"))
    }

    pub fn import_aliases(&mut self, aliases: &[String]) -> anyhow::Result<usize> {
        let existing = self.list_hosts()?;
        let mut imported = 0usize;
        for alias in aliases {
            if existing
                .iter()
                .any(|host| host.ssh_config_alias.as_deref() == Some(alias.as_str()))
            {
                continue;
            }
            self.upsert(SshHostDraft {
                label: alias.clone(),
                hostname: alias.clone(),
                username: String::new(),
                ssh_config_alias: Some(alias.clone()),
                auth_mode: AuthMode::SshConfig,
                folder: Some("imported-ssh-config".to_owned()),
                ..SshHostDraft::default()
            })?;
            imported = imported.saturating_add(1);
        }
        Ok(imported)
    }

    pub fn delete(&mut self, id: SshHostId) -> anyhow::Result<bool> {
        let Some(path) = self.find_host_path(id)? else {
            return Ok(false);
        };
        let host_contents = fs::read(&path)?;
        let bindings_before = match fs::read(&self.bindings_path) {
            Ok(contents) => Some(contents),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let runtime_before = match self
            .runtime
            .query_row(
                "SELECT last_connected_at FROM ssh_host_runtime WHERE host_id = ?1",
                [id.to_string()],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
        {
            Some(timestamp) => RuntimeBeforeDelete::Present(timestamp),
            None => RuntimeBeforeDelete::Missing,
        };
        let parent = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("SSH host path has no parent"))?;
        let tombstone = parent.join(format!(
            ".{}.{}.deleting",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("nexus-host"),
            Uuid::new_v4()
        ));
        fs::rename(&path, &tombstone)?;

        if let Err(error) = self.set_device_credential(id, None) {
            return Err(self.delete_failure(
                "remove device credential binding",
                error,
                &path,
                &tombstone,
                &host_contents,
                bindings_before.as_deref(),
                runtime_before,
                id,
            ));
        }
        if let Err(error) = self.runtime.execute(
            "DELETE FROM ssh_host_runtime WHERE host_id = ?1",
            [id.to_string()],
        ) {
            return Err(self.delete_failure(
                "remove SSH runtime metadata",
                error.into(),
                &path,
                &tombstone,
                &host_contents,
                bindings_before.as_deref(),
                runtime_before,
                id,
            ));
        }
        if let Err(error) = fs::remove_file(&tombstone) {
            return Err(self.delete_failure(
                "finalize SSH host file deletion",
                error.into(),
                &path,
                &tombstone,
                &host_contents,
                bindings_before.as_deref(),
                runtime_before,
                id,
            ));
        }

        match self.compute_fingerprint() {
            Ok(fingerprint) => self.fingerprint = fingerprint,
            Err(error) => {
                self.fingerprint = [0; 32];
                self.diagnostics.push(format!(
                    "SSH host was deleted, but the workspace fingerprint could not be refreshed: {error}"
                ));
            }
        }
        Ok(true)
    }

    #[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
    fn delete_failure(
        &mut self,
        operation: &str,
        error: anyhow::Error,
        path: &Path,
        tombstone: &Path,
        host_contents: &[u8],
        bindings_before: Option<&[u8]>,
        runtime_before: RuntimeBeforeDelete,
        id: SshHostId,
    ) -> anyhow::Error {
        let rollback = self.rollback_host_delete(
            path,
            tombstone,
            host_contents,
            bindings_before,
            runtime_before,
            id,
        );
        if rollback.is_empty() {
            anyhow::anyhow!("failed to {operation}: {error}; deletion was rolled back")
        } else {
            anyhow::anyhow!(
                "failed to {operation}: {error}; rollback also reported: {}",
                rollback.join("; ")
            )
        }
    }

    fn rollback_host_delete(
        &mut self,
        path: &Path,
        tombstone: &Path,
        host_contents: &[u8],
        bindings_before: Option<&[u8]>,
        runtime_before: RuntimeBeforeDelete,
        id: SshHostId,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        let host_result = if path.is_file() {
            if tombstone.is_file() {
                fs::remove_file(tombstone)
            } else {
                Ok(())
            }
        } else if tombstone.is_file() {
            fs::rename(tombstone, path)
        } else {
            atomic_write_bytes(path, host_contents)
                .map_err(|error| io::Error::other(error.to_string()))
        };
        if let Err(error) = host_result {
            errors.push(format!("restore host file: {error}"));
        }
        if let Err(error) = restore_optional_file(&self.bindings_path, bindings_before) {
            errors.push(format!("restore device bindings: {error}"));
        }
        let runtime_result = match runtime_before {
            RuntimeBeforeDelete::Present(timestamp) => self.runtime.execute(
                "INSERT INTO ssh_host_runtime(host_id, last_connected_at) VALUES(?1, ?2)
                 ON CONFLICT(host_id) DO UPDATE SET last_connected_at=excluded.last_connected_at",
                params![id.to_string(), timestamp],
            ),
            RuntimeBeforeDelete::Missing => self.runtime.execute(
                "DELETE FROM ssh_host_runtime WHERE host_id = ?1",
                [id.to_string()],
            ),
        };
        if let Err(error) = runtime_result {
            errors.push(format!("restore runtime metadata: {error}"));
        }
        match self.compute_fingerprint() {
            Ok(fingerprint) => self.fingerprint = fingerprint,
            Err(error) => errors.push(format!("refresh workspace fingerprint: {error}")),
        }
        errors
    }

    pub fn mark_connected(&mut self, id: SshHostId) -> anyhow::Result<()> {
        self.runtime.execute(
            "INSERT INTO ssh_host_runtime(host_id, last_connected_at) VALUES(?1, ?2)
             ON CONFLICT(host_id) DO UPDATE SET last_connected_at=excluded.last_connected_at",
            params![id.to_string(), OffsetDateTime::now_utc().unix_timestamp()],
        )?;
        Ok(())
    }

    fn read_host_file(
        &self,
        path: &Path,
        runtime: &HashMap<SshHostId, OffsetDateTime>,
        bindings: &HashMap<SshHostId, String>,
    ) -> anyhow::Result<SshHost> {
        let file = Self::read_host_file_raw(path)?;
        let folder = path
            .parent()
            .and_then(|parent| parent.strip_prefix(&self.hosts_root).ok())
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| parent.to_string_lossy().replace('\\', "/"));
        let last_connected_at = runtime.get(&file.id).copied();
        let keychain_ref = bindings.get(&file.id).cloned();
        Ok(file.into_host(folder, last_connected_at, keychain_ref))
    }

    fn read_host_file_raw(path: &Path) -> anyhow::Result<HostFile> {
        let content = fs::read_to_string(path)?;
        if content.contains("<<<<<<<") || content.contains("=======") || content.contains(">>>>>>>")
        {
            anyhow::bail!("contains unresolved merge conflict markers");
        }
        let file: HostFile = toml::from_str(&content)?;
        if file.schema_version != HOST_SCHEMA_VERSION {
            anyhow::bail!(
                "unsupported host schema version {}; expected {}",
                file.schema_version,
                HOST_SCHEMA_VERSION
            );
        }
        SshHostDraft {
            id: Some(file.id),
            label: file.label.clone(),
            hostname: file.hostname.clone(),
            port: file.port,
            username: file.username.clone(),
            ssh_config_alias: file.ssh_config_alias.clone(),
            folder: None,
            tags: file.tags.clone(),
            platform: file.platform,
            favorite: file.favorite,
            auth_mode: file.auth_mode,
            identity_file: file.identity_file.clone(),
            keychain_ref: None,
            proxy_jump: file.proxy_jump.clone(),
            initial_remote_path: file.initial_remote_path.clone(),
            remote_shell: file.remote_shell.clone(),
            remote_mode: file.remote_mode,
            host_key_policy: file.host_key_policy,
            color: file.color.clone(),
        }
        .validate()
        .map_err(anyhow::Error::msg)?;
        Ok(file)
    }

    fn device_bindings(&self) -> anyhow::Result<HashMap<SshHostId, String>> {
        if !self.bindings_path.is_file() {
            return Ok(HashMap::new());
        }
        let content = fs::read_to_string(&self.bindings_path)?;
        let bindings: DeviceBindings = toml::from_str(&content)?;
        if bindings.schema_version != 1 {
            anyhow::bail!(
                "unsupported SSH device bindings schema version {}",
                bindings.schema_version
            );
        }
        Ok(bindings
            .credentials
            .into_iter()
            .filter_map(|(id, reference)| {
                Uuid::parse_str(&id)
                    .ok()
                    .map(SshHostId)
                    .map(|id| (id, reference))
            })
            .collect())
    }

    fn set_device_credential(
        &self,
        id: SshHostId,
        keychain_ref: Option<String>,
    ) -> anyhow::Result<()> {
        let mut bindings = if self.bindings_path.is_file() {
            toml::from_str::<DeviceBindings>(&fs::read_to_string(&self.bindings_path)?)?
        } else {
            DeviceBindings {
                schema_version: 1,
                credentials: HashMap::new(),
            }
        };
        bindings.schema_version = 1;
        match keychain_ref {
            Some(reference) => {
                bindings.credentials.insert(id.to_string(), reference);
            }
            None => {
                bindings.credentials.remove(&id.to_string());
            }
        }
        if bindings.credentials.is_empty() {
            match fs::remove_file(&self.bindings_path) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error.into()),
            }
        }
        atomic_write_toml(&self.bindings_path, &bindings)
    }

    fn find_host_path(&self, id: SshHostId) -> anyhow::Result<Option<PathBuf>> {
        for path in collect_host_files(&self.hosts_root)? {
            if Self::read_host_file_raw(&path).is_ok_and(|host| host.id == id) {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }

    fn host_file_path(&self, file: &HostFile, folder: Option<&Path>) -> PathBuf {
        let parent = folder.map_or_else(
            || self.hosts_root.clone(),
            |folder| self.hosts_root.join(folder),
        );
        let slug = slugify(&file.label);
        let short_id = file.id.0.simple().to_string();
        parent.join(format!("{slug}.{}.host.toml", &short_id[..8]))
    }

    fn runtime_timestamps(&self) -> anyhow::Result<HashMap<SshHostId, OffsetDateTime>> {
        let mut statement = self
            .runtime
            .prepare("SELECT host_id, last_connected_at FROM ssh_host_runtime")?;
        let rows = statement.query_map([], |row| {
            let id: String = row.get(0)?;
            let timestamp: Option<i64> = row.get(1)?;
            Ok((id, timestamp))
        })?;
        let mut timestamps = HashMap::new();
        for row in rows {
            let (id, timestamp) = row?;
            let Some(id) = Uuid::parse_str(&id).ok().map(SshHostId) else {
                continue;
            };
            let Some(timestamp) = timestamp.and_then(timestamp_from_seconds) else {
                continue;
            };
            timestamps.insert(id, timestamp);
        }
        Ok(timestamps)
    }

    fn compute_fingerprint(&self) -> anyhow::Result<[u8; 32]> {
        let mut hasher = Sha256::new();
        for path in collect_host_files(&self.hosts_root)? {
            let relative = path.strip_prefix(&self.hosts_root).unwrap_or(&path);
            hasher.update(relative.to_string_lossy().as_bytes());
            let metadata = fs::metadata(&path)?;
            hasher.update(metadata.len().to_le_bytes());
            if let Ok(modified) = metadata.modified()
                && let Ok(duration) = modified.duration_since(UNIX_EPOCH)
            {
                hasher.update(duration.as_nanos().to_le_bytes());
            }
        }
        Ok(hasher.finalize().into())
    }

    fn migrate_legacy_sqlite(&mut self, legacy_path: &Path) -> anyhow::Result<()> {
        if !legacy_path.is_file() {
            return Ok(());
        }
        let migrated = self
            .runtime
            .query_row(
                "SELECT value FROM ssh_store_meta WHERE key='legacy_sqlite_migrated'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .is_some_and(|value| value == "1");
        if migrated {
            return Ok(());
        }

        let legacy = Connection::open_with_flags(
            legacy_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let has_table = legacy
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='ssh_hosts'",
                [],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !has_table {
            return Ok(());
        }

        let existing_ids = self
            .list_hosts()?
            .into_iter()
            .map(|host| host.id)
            .collect::<std::collections::HashSet<_>>();
        let mut statement = legacy.prepare(
            "SELECT id, label, hostname, port, username, ssh_config_alias, folder,
                    tags_json, favorite, auth_mode, identity_file, keychain_ref,
                    proxy_jump, initial_remote_path, remote_shell, remote_mode,
                    host_key_policy, color, created_at, updated_at
             FROM ssh_hosts",
        )?;
        let rows = statement.query_map([], read_legacy_host)?;
        let mut migrated_count = 0usize;
        for row in rows {
            let (mut draft, created_at, updated_at) = row?;
            let id = draft.id.unwrap_or_default();
            if existing_ids.contains(&id) {
                continue;
            }
            let folder = validate_optional_folder(draft.folder.as_deref())?;
            let keychain_ref = normalized_optional(draft.keychain_ref.take());
            let mut file = HostFile::from_draft(draft, created_at);
            file.updated_at = updated_at;
            let destination = self.host_file_path(&file, folder.as_deref());
            atomic_write_toml(&destination, &file)?;
            self.set_device_credential(id, keychain_ref)?;
            migrated_count = migrated_count.saturating_add(1);
        }
        self.runtime.execute(
            "INSERT INTO ssh_store_meta(key, value) VALUES('legacy_sqlite_migrated', '1')
             ON CONFLICT(key) DO UPDATE SET value='1'",
            [],
        )?;
        if migrated_count > 0 {
            tracing::info!(
                migrated_count,
                workspace = %self.workspace_root.display(),
                "migrated legacy SQLite SSH hosts into file-backed infrastructure workspace"
            );
        }
        Ok(())
    }
}

fn ensure_manifest(root: &Path) -> anyhow::Result<InfrastructureManifest> {
    let path = root.join(MANIFEST_NAME);
    if path.is_file() {
        let content = fs::read_to_string(&path)?;
        let manifest: InfrastructureManifest = toml::from_str(&content)?;
        if manifest.schema_version != WORKSPACE_SCHEMA_VERSION {
            anyhow::bail!(
                "unsupported infrastructure workspace schema version {}; expected {}",
                manifest.schema_version,
                WORKSPACE_SCHEMA_VERSION
            );
        }
        return Ok(manifest);
    }
    let manifest = InfrastructureManifest {
        schema_version: WORKSPACE_SCHEMA_VERSION,
        workspace_id: Uuid::new_v4(),
        name: DEFAULT_WORKSPACE_NAME.to_owned(),
        paths: InfrastructurePaths::default(),
    };
    atomic_write_toml(&path, &manifest)?;
    Ok(manifest)
}

fn collect_host_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    if !root.is_dir() {
        return Ok(files);
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let mut entries = fs::read_dir(&directory)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(".host.toml"))
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn atomic_write_toml(path: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    let content = toml::to_string_pretty(value)?;
    atomic_write_bytes(path, content.as_bytes())
}

fn atomic_write_bytes(path: &Path, content: &[u8]) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("configuration path has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("nexus-config"),
        Uuid::new_v4()
    ));
    let mut file = File::create(&temporary)?;
    file.write_all(content)?;
    file.sync_all()?;
    fs::rename(&temporary, path)?;
    #[cfg(unix)]
    {
        let directory = File::open(parent)?;
        directory.sync_all()?;
    }
    Ok(())
}

fn restore_optional_file(path: &Path, content: Option<&[u8]>) -> anyhow::Result<()> {
    if let Some(content) = content {
        return atomic_write_bytes(path, content);
    }
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn validate_relative_directory(value: &str) -> anyhow::Result<PathBuf> {
    let value = Path::new(value);
    if value.as_os_str().is_empty() || value.is_absolute() {
        anyhow::bail!("workspace directory must be a non-empty relative path");
    }
    if value
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        anyhow::bail!("workspace directory contains path traversal");
    }
    Ok(value.to_path_buf())
}

fn validate_optional_folder(value: Option<&str>) -> anyhow::Result<Option<PathBuf>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    Ok(Some(validate_relative_directory(value)?))
}

fn normalized_optional(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn slugify(value: &str) -> String {
    let mut slug = String::with_capacity(value.len().min(48));
    let mut separator = false;
    for character in value.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
            slug.push(character);
            separator = false;
        } else if !separator && !slug.is_empty() {
            slug.push('-');
            separator = true;
        }
        if slug.len() >= 48 {
            break;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "host".to_owned()
    } else {
        slug
    }
}

const fn default_ssh_port() -> u16 {
    22
}

fn timestamp_from_seconds(value: i64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(value).ok()
}

fn read_legacy_host(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<(SshHostDraft, OffsetDateTime, OffsetDateTime)> {
    let id: String = row.get(0)?;
    let tags_json: String = row.get(7)?;
    let initial_remote_path: Option<String> = row.get(13)?;
    let created_at = row
        .get::<_, i64>(18)
        .ok()
        .and_then(timestamp_from_seconds)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let updated_at = row
        .get::<_, i64>(19)
        .ok()
        .and_then(timestamp_from_seconds)
        .unwrap_or(created_at);
    let port_value = row.get::<_, i64>(3)?.clamp(1, 65_535);
    let port = u16::try_from(port_value).unwrap_or(22);
    let draft = SshHostDraft {
        id: Uuid::parse_str(&id).ok().map(SshHostId),
        label: row.get(1)?,
        hostname: row.get(2)?,
        port,
        username: row.get(4)?,
        ssh_config_alias: row.get(5)?,
        folder: row.get(6)?,
        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
        platform: SshHostPlatform::Auto,
        favorite: row.get::<_, i64>(8)? != 0,
        auth_mode: parse_auth_mode(&row.get::<_, String>(9)?),
        identity_file: row.get::<_, Option<String>>(10)?.map(PathBuf::from),
        keychain_ref: row.get(11)?,
        proxy_jump: row.get(12)?,
        initial_remote_path: initial_remote_path.and_then(|value| RemotePath::new(value).ok()),
        remote_shell: row.get(14)?,
        remote_mode: parse_remote_mode(&row.get::<_, String>(15)?),
        host_key_policy: parse_host_key_policy(&row.get::<_, String>(16)?),
        color: row.get(17)?,
    };
    Ok((draft, created_at, updated_at))
}

fn parse_auth_mode(value: &str) -> AuthMode {
    match value {
        "agent" => AuthMode::Agent,
        "identity_file" => AuthMode::IdentityFile,
        "hardware_key" => AuthMode::HardwareKey,
        "password" => AuthMode::Password,
        "keyboard_interactive" => AuthMode::KeyboardInteractive,
        "ssh_config" => AuthMode::SshConfig,
        _ => AuthMode::Auto,
    }
}

fn parse_remote_mode(value: &str) -> RemoteMode {
    if value == "enhanced" {
        RemoteMode::Enhanced
    } else {
        RemoteMode::Classic
    }
}

fn parse_host_key_policy(value: &str) -> HostKeyPolicy {
    match value {
        "accept_new" => HostKeyPolicy::AcceptNew,
        "strict" => HostKeyPolicy::Strict,
        _ => HostKeyPolicy::Ask,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_host_as_toml_without_runtime_data() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = HostStore::open(temp.path().join("infra")).unwrap();
        let host = store
            .upsert(SshHostDraft {
                label: "Production".to_owned(),
                hostname: "example.com".to_owned(),
                port: 22,
                username: "deploy".to_owned(),
                folder: Some("production/web".to_owned()),
                platform: SshHostPlatform::Ubuntu,
                ..SshHostDraft::default()
            })
            .unwrap();
        assert_eq!(host.display_address(), "deploy@example.com:22");
        assert_eq!(host.folder.as_deref(), Some("production/web"));
        assert_eq!(host.platform, SshHostPlatform::Ubuntu);
        assert_eq!(store.list_hosts().unwrap().len(), 1);
        let files = collect_host_files(&temp.path().join("infra/hosts")).unwrap();
        assert_eq!(files.len(), 1);
        let content = fs::read_to_string(&files[0]).unwrap();
        assert!(content.contains("platform = \"ubuntu\""));
        assert!(!content.contains("last_connected_at"));
    }

    #[test]
    fn host_file_without_platform_remains_backward_compatible() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = HostStore::open(temp.path().join("infra")).unwrap();
        store
            .upsert(SshHostDraft {
                label: "Legacy host".to_owned(),
                hostname: "legacy.example.com".to_owned(),
                username: "deploy".to_owned(),
                platform: SshHostPlatform::Ubuntu,
                ..SshHostDraft::default()
            })
            .unwrap();
        let files = collect_host_files(&temp.path().join("infra/hosts")).unwrap();
        let content = fs::read_to_string(&files[0]).unwrap();
        let legacy = content.replace("platform = \"ubuntu\"\n", "");
        assert_ne!(legacy, content);
        fs::write(&files[0], legacy).unwrap();

        let hosts = store.list_hosts().unwrap();
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].platform, SshHostPlatform::Auto);
    }

    #[test]
    fn credential_reference_is_device_local() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = HostStore::open(temp.path().join("infra")).unwrap();
        let host = store
            .upsert(SshHostDraft {
                label: "Password host".to_owned(),
                hostname: "example.com".to_owned(),
                username: "deploy".to_owned(),
                keychain_ref: Some("nexus://credential/password-host".to_owned()),
                ..SshHostDraft::default()
            })
            .unwrap();
        let files = collect_host_files(&temp.path().join("infra/hosts")).unwrap();
        let content = fs::read_to_string(&files[0]).unwrap();
        assert!(!content.contains("keychain_ref"));
        assert!(!content.contains("nexus://credential/password-host"));
        assert_eq!(
            store
                .get_host(host.id)
                .unwrap()
                .unwrap()
                .keychain_ref
                .as_deref(),
            Some("nexus://credential/password-host")
        );
        let bindings = fs::read_to_string(&store.bindings_path).unwrap();
        assert!(bindings.contains("nexus://credential/password-host"));
    }

    #[test]
    fn delete_removes_host_runtime_and_device_binding() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("infra");
        let mut store = HostStore::open(workspace.clone()).unwrap();
        let host = store
            .upsert(SshHostDraft {
                label: "Disposable".to_owned(),
                hostname: "192.0.2.10".to_owned(),
                username: "deploy".to_owned(),
                keychain_ref: Some("nexus://credential/disposable".to_owned()),
                ..SshHostDraft::default()
            })
            .unwrap();
        store.mark_connected(host.id).unwrap();
        assert!(
            store
                .get_host(host.id)
                .unwrap()
                .unwrap()
                .last_connected_at
                .is_some()
        );
        assert!(store.bindings_path.is_file());

        assert!(store.delete(host.id).unwrap());
        assert!(store.get_host(host.id).unwrap().is_none());
        assert!(
            collect_host_files(&workspace.join("hosts"))
                .unwrap()
                .is_empty()
        );
        let runtime_rows: i64 = store
            .runtime
            .query_row(
                "SELECT COUNT(*) FROM ssh_host_runtime WHERE host_id = ?1",
                [host.id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(runtime_rows, 0);
        assert!(!store.bindings_path.is_file());
        assert!(workspace.join(MANIFEST_NAME).is_file());
        assert!(workspace.is_dir());
    }

    #[test]
    fn rejects_parent_directory_in_folder() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = HostStore::open(temp.path().join("infra")).unwrap();
        let result = store.upsert(SshHostDraft {
            label: "Unsafe".to_owned(),
            hostname: "example.com".to_owned(),
            folder: Some("../outside".to_owned()),
            ..SshHostDraft::default()
        });
        assert!(result.is_err());
    }
}
