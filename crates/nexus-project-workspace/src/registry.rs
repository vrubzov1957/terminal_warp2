use crate::model::{
    ProjectWorkspaceDefinition, ProjectWorkspaceId, ProjectWorkspaceSummary, WorkspaceTrustState,
};
use rusqlite::{Connection, OptionalExtension, params, types::Type};
use std::{fs, path::PathBuf};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub(crate) struct WorkspaceRegistry {
    path: PathBuf,
}

impl WorkspaceRegistry {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn list(&self) -> anyhow::Result<Vec<ProjectWorkspaceSummary>> {
        let connection = self.open()?;
        let mut statement = connection.prepare(
            "SELECT workspace_id, root_path, config_path, name_cache, trust_state,
                    last_opened_at_ms, invalid
             FROM project_workspace_registry
             ORDER BY pinned DESC, COALESCE(last_opened_at_ms, 0) DESC, name_cache COLLATE NOCASE",
        )?;
        let rows = statement.query_map([], |row| {
            let id: String = row.get(0)?;
            let id = Uuid::parse_str(&id).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(error))
            })?;
            Ok(ProjectWorkspaceSummary {
                id: ProjectWorkspaceId(id),
                root: PathBuf::from(row.get::<_, String>(1)?),
                config_path: PathBuf::from(row.get::<_, String>(2)?),
                name: row.get(3)?,
                trust: parse_trust(&row.get::<_, String>(4)?),
                last_opened_at_ms: row.get(5)?,
                invalid: row.get::<_, i64>(6)? != 0,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn trust_for(
        &self,
        workspace_id: ProjectWorkspaceId,
        execution_digest: &str,
        requires_trust: bool,
    ) -> anyhow::Result<WorkspaceTrustState> {
        if !requires_trust {
            return Ok(WorkspaceTrustState::Trusted);
        }
        let connection = self.open()?;
        let row = connection
            .query_row(
                "SELECT trust_state, execution_digest FROM project_workspace_registry
                 WHERE workspace_id=?1",
                [workspace_id.to_string()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
            )
            .optional()?;
        let Some((state, digest)) = row else {
            return Ok(WorkspaceTrustState::Untrusted);
        };
        let state = parse_trust(&state);
        if matches!(state, WorkspaceTrustState::Revoked) {
            return Ok(state);
        }
        if matches!(state, WorkspaceTrustState::Trusted)
            && digest.as_deref() != Some(execution_digest)
        {
            return Ok(WorkspaceTrustState::ExecutionChanged);
        }
        Ok(state)
    }

    pub fn register(&self, definition: &ProjectWorkspaceDefinition) -> anyhow::Result<()> {
        let connection = self.open()?;
        connection.execute(
            "INSERT INTO project_workspace_registry(
                 workspace_id, root_path, config_path, name_cache, icon_cache, trust_state,
                 execution_digest, last_opened_at_ms, last_seen_at_ms, invalid
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)
             ON CONFLICT(workspace_id) DO UPDATE SET
                 root_path=excluded.root_path,
                 config_path=excluded.config_path,
                 name_cache=excluded.name_cache,
                 icon_cache=excluded.icon_cache,
                 trust_state=CASE
                     WHEN project_workspace_registry.trust_state='trusted'
                          AND project_workspace_registry.execution_digest=excluded.execution_digest
                     THEN project_workspace_registry.trust_state
                     ELSE excluded.trust_state
                 END,
                 execution_digest=excluded.execution_digest,
                 last_opened_at_ms=excluded.last_opened_at_ms,
                 last_seen_at_ms=excluded.last_seen_at_ms,
                 invalid=excluded.invalid",
            params![
                definition.id.to_string(),
                definition.root.to_string_lossy().into_owned(),
                definition.config_path.to_string_lossy().into_owned(),
                definition.name,
                definition.icon,
                trust_name(definition.trust),
                definition.execution_digest,
                now_millis(),
                if definition.diagnostics.iter().any(|item| item.blocking) {
                    1_i64
                } else {
                    0_i64
                },
            ],
        )?;
        Ok(())
    }

    pub fn forget(&self, workspace_id: ProjectWorkspaceId) -> anyhow::Result<bool> {
        let connection = self.open()?;
        let changed = connection.execute(
            "DELETE FROM project_workspace_registry WHERE workspace_id=?1",
            [workspace_id.to_string()],
        )?;
        Ok(changed > 0)
    }

    pub fn set_trust(
        &self,
        definition: &ProjectWorkspaceDefinition,
        state: WorkspaceTrustState,
    ) -> anyhow::Result<()> {
        let connection = self.open()?;
        connection.execute(
            "INSERT INTO project_workspace_registry(
                 workspace_id, root_path, config_path, name_cache, icon_cache, trust_state,
                 execution_digest, last_opened_at_ms, last_seen_at_ms, invalid
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, 0)
             ON CONFLICT(workspace_id) DO UPDATE SET
                 root_path=excluded.root_path,
                 config_path=excluded.config_path,
                 name_cache=excluded.name_cache,
                 icon_cache=excluded.icon_cache,
                 trust_state=excluded.trust_state,
                 execution_digest=excluded.execution_digest,
                 last_opened_at_ms=excluded.last_opened_at_ms,
                 last_seen_at_ms=excluded.last_seen_at_ms,
                 invalid=0",
            params![
                definition.id.to_string(),
                definition.root.to_string_lossy().into_owned(),
                definition.config_path.to_string_lossy().into_owned(),
                definition.name,
                definition.icon,
                trust_name(state),
                definition.execution_digest,
                now_millis(),
            ],
        )?;
        Ok(())
    }

    fn open(&self) -> anyhow::Result<Connection> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(&self.path)?;
        connection.busy_timeout(std::time::Duration::from_secs(2))?;
        connection.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA secure_delete=FAST;
             CREATE TABLE IF NOT EXISTS project_workspace_registry (
                 workspace_id TEXT PRIMARY KEY NOT NULL,
                 root_path TEXT NOT NULL,
                 config_path TEXT NOT NULL,
                 name_cache TEXT NOT NULL,
                 icon_cache TEXT,
                 trust_state TEXT NOT NULL,
                 execution_digest TEXT,
                 pinned INTEGER NOT NULL DEFAULT 0,
                 last_opened_at_ms INTEGER,
                 last_seen_at_ms INTEGER,
                 invalid INTEGER NOT NULL DEFAULT 0
             );
             CREATE UNIQUE INDEX IF NOT EXISTS project_workspace_registry_root_idx
                 ON project_workspace_registry(root_path);",
        )?;
        Ok(connection)
    }
}

fn now_millis() -> i64 {
    OffsetDateTime::now_utc()
        .unix_timestamp_nanos()
        .div_euclid(1_000_000) as i64
}

fn trust_name(state: WorkspaceTrustState) -> &'static str {
    match state {
        WorkspaceTrustState::Untrusted => "untrusted",
        WorkspaceTrustState::Restricted => "restricted",
        WorkspaceTrustState::Trusted => "trusted",
        WorkspaceTrustState::ExecutionChanged => "execution_changed",
        WorkspaceTrustState::Revoked => "revoked",
    }
}

fn parse_trust(value: &str) -> WorkspaceTrustState {
    match value {
        "restricted" => WorkspaceTrustState::Restricted,
        "trusted" => WorkspaceTrustState::Trusted,
        "execution_changed" => WorkspaceTrustState::ExecutionChanged,
        "revoked" => WorkspaceTrustState::Revoked,
        _ => WorkspaceTrustState::Untrusted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        ActivationConfig, ActivationDetection, ProjectWorkspaceDefinition, SessionTemplateConfig,
        WorkspaceEnvironmentConfig, WorkspaceHistoryConfig, WorkspaceRestoreConfig,
        WorkspaceShellConfig, WorkspaceStartupConfig,
    };
    use std::path::Path;

    fn definition(root: &Path) -> ProjectWorkspaceDefinition {
        ProjectWorkspaceDefinition {
            id: ProjectWorkspaceId::new(),
            schema_version: 1,
            root: root.to_path_buf(),
            config_path: root.join(".nexus/workspace.toml"),
            name: "Example".to_owned(),
            description: String::new(),
            icon: None,
            shell: WorkspaceShellConfig::default(),
            history: WorkspaceHistoryConfig::default(),
            restore: WorkspaceRestoreConfig::default(),
            environment: WorkspaceEnvironmentConfig::default(),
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
            execution_digest: "abc".to_owned(),
            generation: 1,
            trust: WorkspaceTrustState::Untrusted,
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn trust_is_bound_to_execution_digest() {
        let temp = tempfile::tempdir().unwrap();
        let registry = WorkspaceRegistry::new(temp.path().join("registry.sqlite3"));
        let mut definition = definition(temp.path());
        registry
            .set_trust(&definition, WorkspaceTrustState::Trusted)
            .unwrap();
        assert_eq!(
            registry.trust_for(definition.id, "abc", true).unwrap(),
            WorkspaceTrustState::Trusted
        );
        definition.execution_digest = "changed".to_owned();
        assert_eq!(
            registry.trust_for(definition.id, "changed", true).unwrap(),
            WorkspaceTrustState::ExecutionChanged
        );
    }
    #[test]
    fn forgetting_registry_entry_does_not_touch_workspace_files() {
        let temp = tempfile::tempdir().unwrap();
        let registry = WorkspaceRegistry::new(temp.path().join("registry.sqlite3"));
        let definition = definition(temp.path());
        std::fs::create_dir_all(definition.config_path.parent().unwrap()).unwrap();
        std::fs::write(&definition.config_path, "name = \"Example\"\n").unwrap();
        registry.register(&definition).unwrap();
        assert_eq!(registry.list().unwrap().len(), 1);
        assert!(registry.forget(definition.id).unwrap());
        assert!(registry.list().unwrap().is_empty());
        assert!(definition.config_path.is_file());
    }
}
