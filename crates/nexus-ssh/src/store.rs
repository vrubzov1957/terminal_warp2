use crate::model::{
    AuthMode, HostKeyPolicy, RemoteMode, RemotePath, SshHost, SshHostDraft, SshHostId,
};
use directories::ProjectDirs;
use rusqlite::{Connection, OptionalExtension, params};
use std::{fs, path::PathBuf};
use time::OffsetDateTime;

#[derive(Debug)]
pub(crate) struct HostStore {
    connection: Connection,
}

impl HostStore {
    pub fn open_default() -> anyhow::Result<Self> {
        let dirs = ProjectDirs::from("dev", "nexus", "NexusTerminal")
            .ok_or_else(|| anyhow::anyhow!("unable to determine Nexus data directory"))?;
        let directory = dirs.data_local_dir();
        fs::create_dir_all(directory)?;
        Self::open(directory.join("ssh.sqlite3"))
    }

    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
        let connection = Connection::open(path)?;
        connection.busy_timeout(std::time::Duration::from_secs(2))?;
        connection.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA secure_delete=FAST;
             CREATE TABLE IF NOT EXISTS ssh_hosts (
                 id TEXT PRIMARY KEY NOT NULL,
                 label TEXT NOT NULL,
                 hostname TEXT NOT NULL,
                 port INTEGER NOT NULL,
                 username TEXT NOT NULL,
                 ssh_config_alias TEXT,
                 folder TEXT,
                 tags_json TEXT NOT NULL,
                 favorite INTEGER NOT NULL DEFAULT 0,
                 auth_mode TEXT NOT NULL,
                 identity_file TEXT,
                 keychain_ref TEXT,
                 proxy_jump TEXT,
                 initial_remote_path TEXT,
                 remote_shell TEXT,
                 remote_mode TEXT NOT NULL,
                 host_key_policy TEXT NOT NULL,
                 color TEXT,
                 last_connected_at INTEGER,
                 created_at INTEGER NOT NULL,
                 updated_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_ssh_hosts_label ON ssh_hosts(label COLLATE NOCASE);
             CREATE INDEX IF NOT EXISTS idx_ssh_hosts_last_connected ON ssh_hosts(last_connected_at DESC);",
        )?;
        Ok(Self { connection })
    }

    pub fn list_hosts(&self) -> anyhow::Result<Vec<SshHost>> {
        let mut statement = self.connection.prepare(
            "SELECT id, label, hostname, port, username, ssh_config_alias, folder,
                    tags_json, favorite, auth_mode, identity_file, keychain_ref,
                    proxy_jump, initial_remote_path, remote_shell, remote_mode,
                    host_key_policy, color, last_connected_at, created_at, updated_at
             FROM ssh_hosts
             ORDER BY favorite DESC, COALESCE(last_connected_at, 0) DESC, label COLLATE NOCASE",
        )?;
        let rows = statement.query_map([], read_host)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn get_host(&self, id: SshHostId) -> anyhow::Result<Option<SshHost>> {
        self.connection
            .query_row(
                "SELECT id, label, hostname, port, username, ssh_config_alias, folder,
                        tags_json, favorite, auth_mode, identity_file, keychain_ref,
                        proxy_jump, initial_remote_path, remote_shell, remote_mode,
                        host_key_policy, color, last_connected_at, created_at, updated_at
                 FROM ssh_hosts WHERE id = ?1",
                [id.to_string()],
                read_host,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn upsert(&mut self, draft: SshHostDraft) -> anyhow::Result<SshHost> {
        draft.validate().map_err(anyhow::Error::msg)?;
        let now = OffsetDateTime::now_utc();
        let id = draft.id.unwrap_or_default();
        let created_at = self
            .connection
            .query_row(
                "SELECT created_at FROM ssh_hosts WHERE id = ?1",
                [id.to_string()],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .and_then(timestamp)
            .unwrap_or(now);
        let tags_json = serde_json::to_string(&draft.tags)?;
        self.connection.execute(
            "INSERT INTO ssh_hosts (
                 id, label, hostname, port, username, ssh_config_alias, folder,
                 tags_json, favorite, auth_mode, identity_file, keychain_ref,
                 proxy_jump, initial_remote_path, remote_shell, remote_mode,
                 host_key_policy, color, created_at, updated_at
             ) VALUES (
                 ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                 ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20
             )
             ON CONFLICT(id) DO UPDATE SET
                 label=excluded.label,
                 hostname=excluded.hostname,
                 port=excluded.port,
                 username=excluded.username,
                 ssh_config_alias=excluded.ssh_config_alias,
                 folder=excluded.folder,
                 tags_json=excluded.tags_json,
                 favorite=excluded.favorite,
                 auth_mode=excluded.auth_mode,
                 identity_file=excluded.identity_file,
                 keychain_ref=excluded.keychain_ref,
                 proxy_jump=excluded.proxy_jump,
                 initial_remote_path=excluded.initial_remote_path,
                 remote_shell=excluded.remote_shell,
                 remote_mode=excluded.remote_mode,
                 host_key_policy=excluded.host_key_policy,
                 color=excluded.color,
                 updated_at=excluded.updated_at",
            params![
                id.to_string(),
                draft.label.trim(),
                draft.hostname.trim(),
                i64::from(draft.port),
                draft.username.trim(),
                draft.ssh_config_alias.as_deref(),
                draft.folder.as_deref(),
                tags_json,
                if draft.favorite { 1_i64 } else { 0_i64 },
                auth_mode_text(draft.auth_mode),
                draft
                    .identity_file
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned()),
                draft.keychain_ref.as_deref(),
                draft.proxy_jump.as_deref(),
                draft.initial_remote_path.as_ref().map(RemotePath::as_str),
                draft.remote_shell.as_deref(),
                remote_mode_text(draft.remote_mode),
                host_key_policy_text(draft.host_key_policy),
                draft.color.as_deref(),
                created_at.unix_timestamp(),
                now.unix_timestamp(),
            ],
        )?;
        self.get_host(id)?
            .ok_or_else(|| anyhow::anyhow!("SSH host disappeared after upsert"))
    }

    pub fn import_aliases(&mut self, aliases: &[String]) -> anyhow::Result<usize> {
        let mut imported = 0usize;
        for alias in aliases {
            let existing = self
                .connection
                .query_row(
                    "SELECT 1 FROM ssh_hosts WHERE ssh_config_alias = ?1 LIMIT 1",
                    [alias],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if existing {
                continue;
            }
            self.upsert(SshHostDraft {
                label: alias.clone(),
                hostname: alias.clone(),
                username: String::new(),
                ssh_config_alias: Some(alias.clone()),
                auth_mode: AuthMode::SshConfig,
                ..SshHostDraft::default()
            })?;
            imported = imported.saturating_add(1);
        }
        Ok(imported)
    }

    pub fn delete(&mut self, id: SshHostId) -> anyhow::Result<bool> {
        Ok(self
            .connection
            .execute("DELETE FROM ssh_hosts WHERE id = ?1", [id.to_string()])?
            > 0)
    }

    pub fn mark_connected(&mut self, id: SshHostId) -> anyhow::Result<()> {
        self.connection.execute(
            "UPDATE ssh_hosts SET last_connected_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), OffsetDateTime::now_utc().unix_timestamp()],
        )?;
        Ok(())
    }
}

fn read_host(row: &rusqlite::Row<'_>) -> rusqlite::Result<SshHost> {
    let id: String = row.get(0)?;
    let initial_remote_path: Option<String> = row.get(13)?;
    let tags_json: String = row.get(7)?;
    Ok(SshHost {
        id: SshHostId(uuid::Uuid::parse_str(&id).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?),
        label: row.get(1)?,
        hostname: row.get(2)?,
        port: row.get::<_, i64>(3)?.clamp(1, 65_535) as u16,
        username: row.get(4)?,
        ssh_config_alias: row.get(5)?,
        folder: row.get(6)?,
        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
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
        last_connected_at: row.get::<_, Option<i64>>(18)?.and_then(timestamp),
        created_at: timestamp(row.get(19)?).unwrap_or(OffsetDateTime::UNIX_EPOCH),
        updated_at: timestamp(row.get(20)?).unwrap_or(OffsetDateTime::UNIX_EPOCH),
    })
}

fn timestamp(value: i64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(value).ok()
}

fn auth_mode_text(value: AuthMode) -> &'static str {
    match value {
        AuthMode::Auto => "auto",
        AuthMode::Agent => "agent",
        AuthMode::IdentityFile => "identity_file",
        AuthMode::HardwareKey => "hardware_key",
        AuthMode::Password => "password",
        AuthMode::KeyboardInteractive => "keyboard_interactive",
        AuthMode::SshConfig => "ssh_config",
    }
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

fn remote_mode_text(value: RemoteMode) -> &'static str {
    match value {
        RemoteMode::Classic => "classic",
        RemoteMode::Enhanced => "enhanced",
    }
}

fn parse_remote_mode(value: &str) -> RemoteMode {
    if value == "enhanced" {
        RemoteMode::Enhanced
    } else {
        RemoteMode::Classic
    }
}

fn host_key_policy_text(value: HostKeyPolicy) -> &'static str {
    match value {
        HostKeyPolicy::Ask => "ask",
        HostKeyPolicy::AcceptNew => "accept_new",
        HostKeyPolicy::Strict => "strict",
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
    fn round_trip_host_without_secrets() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = HostStore::open(temp.path().join("ssh.sqlite3")).unwrap();
        let host = store
            .upsert(SshHostDraft {
                label: "Production".to_owned(),
                hostname: "example.com".to_owned(),
                port: 22,
                username: "deploy".to_owned(),
                ..SshHostDraft::default()
            })
            .unwrap();
        assert_eq!(host.display_address(), "deploy@example.com:22");
        assert_eq!(store.list_hosts().unwrap().len(), 1);
    }
}
