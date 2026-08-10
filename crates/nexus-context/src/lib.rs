//! Shared bounded context gateway used by Nexus UI, AI, MCP, and future
//! platform plugins. The gateway exposes immutable snapshots and typed search
//! requests; it never exposes `GPUI` entities, `PTY` handles, or `SQLite` connections.

use nexus_domain::{PaneKind, SessionId, TabLineageId};
use nexus_history::{
    HistoryEntry, HistoryError, HistoryPrivacyClass, HistorySearchRequest, HistoryService,
};
use nexus_policy::{
    AccessLevel, ActorKind, CapabilityClass, CapabilityGrant, CapabilityRequest, PolicyDecision,
    PolicyEngine,
};
use nexus_workspace_search::{
    SearchCompletionState, WorkspaceSearchBatch, WorkspaceSearchRequest, WorkspaceSearchService,
};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use thiserror::Error;
use time::OffsetDateTime;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    PublicMetadata,
    LocalContext,
    PotentiallySensitive,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Freshness {
    Live,
    Fresh,
    Stale,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContextProvenance {
    pub source: String,
    pub workspace_id: Option<String>,
    pub generated_at_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContextEnvelope<T> {
    pub data: T,
    pub provenance: ContextProvenance,
    pub sensitivity: Sensitivity,
    pub redacted: bool,
    pub truncated: bool,
    pub freshness: Freshness,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActiveContextSnapshot {
    pub session_id: Option<SessionId>,
    pub tab_lineage_id: Option<TabLineageId>,
    pub workspace_id: Option<String>,
    pub workspace_name: Option<String>,
    pub workspace_root: Option<PathBuf>,
    pub cwd: Option<PathBuf>,
    pub pane_kind: Option<PaneKind>,
    pub shell_family: Option<String>,
    pub terminal_mode: Option<String>,
    pub last_command: Option<String>,
    pub last_exit_code: Option<i32>,
    pub last_failure_summary: Option<String>,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct ContextLimits {
    pub max_items: usize,
    pub max_bytes: usize,
    pub timeout: Duration,
}

impl Default for ContextLimits {
    fn default() -> Self {
        Self {
            max_items: 50,
            max_bytes: 1024 * 1024,
            timeout: Duration::from_secs(2),
        }
    }
}

#[derive(Clone, Debug)]
pub enum HistoryScope {
    ActiveSession,
    ActiveTabLineage,
    ActiveWorkspace,
}

#[derive(Clone, Debug)]
pub struct RecentHistoryRequest {
    pub actor: ActorKind,
    pub scope: HistoryScope,
    pub query: String,
    pub failures_only: bool,
    pub user_commands_only: bool,
    pub limits: ContextLimits,
    pub grants: Vec<CapabilityGrant>,
    pub disclose_absolute_paths: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryItem {
    pub command: String,
    pub cwd: Option<PathBuf>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub occurred_at_ms: i64,
    pub workspace_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceSearchItem {
    pub relative_path: PathBuf,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub preview: String,
    pub source: String,
}

#[derive(Clone, Debug, Error)]
pub enum ContextError {
    #[error("context capability is not granted")]
    PermissionDenied,
    #[error("there is no active Nexus context")]
    NoActiveContext,
    #[error("history service failed: {0}")]
    History(String),
    #[error("workspace search failed: {0}")]
    WorkspaceSearch(String),
    #[error("context request timed out")]
    Timeout,
}

#[derive(Clone, Debug)]
pub struct ContextGateway {
    active: Arc<RwLock<ActiveContextSnapshot>>,
    history: HistoryService,
    workspace_search: WorkspaceSearchService,
    policy: PolicyEngine,
}

impl ContextGateway {
    #[must_use]
    pub fn new(history: HistoryService, workspace_search: WorkspaceSearchService) -> Self {
        Self {
            active: Arc::new(RwLock::new(ActiveContextSnapshot::default())),
            history,
            workspace_search,
            policy: PolicyEngine,
        }
    }

    pub fn update_active_context(&self, snapshot: ActiveContextSnapshot) {
        if *self.active.read() == snapshot {
            return;
        }
        let mut active = self.active.write();
        if *active != snapshot {
            *active = snapshot;
        }
    }

    pub fn active_context(
        &self,
        actor: ActorKind,
        grants: &[CapabilityGrant],
        disclose_absolute_paths: bool,
        disclose_host_labels: bool,
    ) -> Result<ContextEnvelope<ActiveContextSnapshot>, ContextError> {
        self.require(
            actor,
            CapabilityClass::ContextMetadata,
            AccessLevel::Read,
            self.active.read().workspace_id.as_deref(),
            grants,
        )?;
        let mut snapshot = self.active.read().clone();
        if snapshot.session_id.is_none() {
            return Err(ContextError::NoActiveContext);
        }
        // Active-context metadata deliberately excludes command text and failure
        // output. Those data classes require the dedicated history/failure grants.
        snapshot.last_command = None;
        snapshot.last_failure_summary = None;
        let mut host_redacted = false;
        if !disclose_host_labels
            && let Some(PaneKind::Ssh {
                host_id,
                connection_id,
                ..
            }) = snapshot.pane_kind.as_mut()
        {
            "redacted".clone_into(host_id);
            "redacted".clone_into(connection_id);
            host_redacted = true;
        }
        if !disclose_absolute_paths {
            let original_root = snapshot.workspace_root.clone();
            let display_root = original_root
                .as_ref()
                .and_then(|path| path.file_name().map(PathBuf::from));
            snapshot.cwd = match (original_root.as_ref(), snapshot.cwd.as_ref()) {
                (Some(root), Some(cwd)) => cwd
                    .strip_prefix(root)
                    .ok()
                    .map(|relative| {
                        display_root
                            .as_deref()
                            .map_or_else(|| relative.to_path_buf(), |base| base.join(relative))
                    })
                    .or_else(|| cwd.file_name().map(PathBuf::from)),
                (None, Some(cwd)) => cwd.file_name().map(PathBuf::from),
                _ => None,
            };
            snapshot.workspace_root = display_root;
        }
        Ok(ContextEnvelope {
            provenance: provenance("active_context", snapshot.workspace_id.clone()),
            data: snapshot,
            sensitivity: Sensitivity::LocalContext,
            redacted: !disclose_absolute_paths || host_redacted,
            truncated: false,
            freshness: Freshness::Live,
        })
    }

    pub fn recent_history(
        &self,
        request: RecentHistoryRequest,
    ) -> Result<ContextEnvelope<Vec<HistoryItem>>, ContextError> {
        let active = self.active.read().clone();
        self.require(
            request.actor,
            CapabilityClass::CommandHistory,
            AccessLevel::Read,
            active.workspace_id.as_deref(),
            &request.grants,
        )?;
        let mut history_request = HistorySearchRequest {
            request_generation: active.generation,
            query: request.query,
            limit: request.limits.max_items.clamp(1, 500),
            failures_only: request.failures_only,
            user_commands_only: request.user_commands_only,
            ..HistorySearchRequest::default()
        };
        match request.scope {
            HistoryScope::ActiveSession => history_request.session_id = active.session_id,
            HistoryScope::ActiveTabLineage => {
                history_request.tab_lineage_id = active.tab_lineage_id;
            }
            HistoryScope::ActiveWorkspace => {
                history_request
                    .project_workspace_id
                    .clone_from(&active.workspace_id);
            }
        }
        let result = self
            .history
            .search(history_request)
            .recv_timeout(request.limits.timeout)
            .map_err(|_| ContextError::Timeout)?
            .map_err(|error| map_history_error(&error))?;
        let mut bytes = 0_usize;
        let mut truncated = false;
        let mut redacted = false;
        let mut items = Vec::new();
        let display_root = active
            .workspace_root
            .as_ref()
            .and_then(|path| path.file_name().map(PathBuf::from));
        for mut entry in result.entries {
            redacted |= entry.privacy_class != HistoryPrivacyClass::Normal;
            if !request.disclose_absolute_paths {
                entry.cwd = redact_context_path(
                    entry.cwd.as_deref(),
                    active.workspace_root.as_deref(),
                    display_root.as_deref(),
                );
            }
            let estimate =
                entry.command.len() + entry.cwd.as_ref().map_or(0, |path| path.as_os_str().len());
            if bytes.saturating_add(estimate) > request.limits.max_bytes {
                truncated = true;
                break;
            }
            bytes = bytes.saturating_add(estimate);
            items.push(history_item(entry));
        }
        Ok(ContextEnvelope {
            provenance: provenance("history", active.workspace_id),
            data: items,
            sensitivity: Sensitivity::PotentiallySensitive,
            redacted: redacted || !request.disclose_absolute_paths,
            truncated: truncated || result.degraded,
            freshness: Freshness::Fresh,
        })
    }

    pub fn search_workspace(
        &self,
        actor: ActorKind,
        grants: &[CapabilityGrant],
        mut request: WorkspaceSearchRequest,
        limits: ContextLimits,
    ) -> Result<ContextEnvelope<Vec<WorkspaceSearchItem>>, ContextError> {
        let active = self.active.read().clone();
        self.require(
            actor,
            CapabilityClass::WorkspaceSearch,
            AccessLevel::Read,
            active.workspace_id.as_deref(),
            grants,
        )?;
        // External callers never choose an arbitrary root. The active Project
        // Workspace snapshot is the authoritative scope for this gateway.
        request.root = active
            .workspace_root
            .clone()
            .ok_or(ContextError::NoActiveContext)?;
        request.workspace_id.clone_from(&active.workspace_id);
        request.workspace_generation = active.generation;
        request.max_results = request.max_results.min(limits.max_items);
        request.max_preview_bytes = request.max_preview_bytes.min(limits.max_bytes);
        request.timeout = request.timeout.min(limits.timeout);
        let receiver = self
            .workspace_search
            .search(request)
            .map_err(|error| ContextError::WorkspaceSearch(error.to_string()))?;
        let mut items = Vec::new();
        let mut truncated = false;
        let mut final_state = None;
        while let Ok(batch) = receiver.recv_timeout(limits.timeout) {
            append_search_batch(&mut items, &batch);
            truncated |= batch.truncated;
            if let Some(state) = batch.final_state {
                final_state = Some(state);
                break;
            }
            if items.len() >= limits.max_items {
                truncated = true;
                break;
            }
        }
        if final_state.is_none() && items.is_empty() {
            return Err(ContextError::Timeout);
        }
        if final_state == Some(SearchCompletionState::Failed) {
            return Err(ContextError::WorkspaceSearch(
                "workspace search provider failed".to_owned(),
            ));
        }
        Ok(ContextEnvelope {
            provenance: provenance("workspace_search", active.workspace_id),
            data: items,
            sensitivity: Sensitivity::PotentiallySensitive,
            redacted: false,
            truncated,
            freshness: Freshness::Fresh,
        })
    }

    fn require(
        &self,
        actor: ActorKind,
        class: CapabilityClass,
        level: AccessLevel,
        workspace_id: Option<&str>,
        grants: &[CapabilityGrant],
    ) -> Result<(), ContextError> {
        let mut request = CapabilityRequest::new(actor, class, level);
        if let Some(workspace_id) = workspace_id {
            request = request.in_workspace(workspace_id);
        }
        match self.policy.decide(&request, grants) {
            PolicyDecision::Allow => Ok(()),
            PolicyDecision::RequireApproval | PolicyDecision::Deny => {
                Err(ContextError::PermissionDenied)
            }
        }
    }
}

fn append_search_batch(items: &mut Vec<WorkspaceSearchItem>, batch: &WorkspaceSearchBatch) {
    items.extend(batch.matches.iter().map(|found| WorkspaceSearchItem {
        relative_path: found.relative_path.clone(),
        line: found.line,
        column: found.column,
        preview: found.preview.clone(),
        source: format!("{:?}", found.source).to_lowercase(),
    }));
}

fn redact_context_path(
    path: Option<&Path>,
    workspace_root: Option<&Path>,
    display_root: Option<&Path>,
) -> Option<PathBuf> {
    let path = path?;
    if let Some(root) = workspace_root
        && let Ok(relative) = path.strip_prefix(root)
    {
        return Some(
            display_root
                .map(Path::to_path_buf)
                .map_or_else(|| relative.to_path_buf(), |base| base.join(relative)),
        );
    }
    path.file_name().map(PathBuf::from)
}

fn history_item(entry: HistoryEntry) -> HistoryItem {
    HistoryItem {
        command: entry.command,
        cwd: entry.cwd,
        exit_code: entry.exit_code,
        duration_ms: entry.duration_ms,
        occurred_at_ms: timestamp_millis(entry.last_seen_at),
        workspace_id: entry.project_workspace_id,
    }
}

fn provenance(source: &str, workspace_id: Option<String>) -> ContextProvenance {
    ContextProvenance {
        source: source.to_owned(),
        workspace_id,
        generated_at_ms: timestamp_millis(OffsetDateTime::now_utc()),
    }
}

fn timestamp_millis(value: OffsetDateTime) -> i64 {
    value
        .unix_timestamp()
        .saturating_mul(1_000)
        .saturating_add(i64::from(value.millisecond()))
}

fn map_history_error(error: &HistoryError) -> ContextError {
    ContextError::History(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::HistoryConfig;
    use nexus_policy::{CapabilityGrant, ResourceScope};

    fn grant(class: CapabilityClass) -> CapabilityGrant {
        CapabilityGrant {
            class,
            max_level: AccessLevel::Read,
            scope: ResourceScope::ActiveContext,
            approval_required: false,
        }
    }

    #[test]
    fn active_context_redacts_absolute_paths_for_external_integrations() {
        let gateway = ContextGateway::new(
            HistoryService::open(HistoryConfig {
                record: false,
                ..HistoryConfig::default()
            }),
            WorkspaceSearchService,
        );
        gateway.update_active_context(ActiveContextSnapshot {
            session_id: Some(SessionId::new()),
            workspace_root: Some(PathBuf::from("/Users/test/project")),
            cwd: Some(PathBuf::from("/Users/test/project/src")),
            pane_kind: Some(PaneKind::Ssh {
                host_id: "production".to_owned(),
                connection_id: "connection-1".to_owned(),
                remote_mode: nexus_domain::RemoteInteractionMode::Classic,
            }),
            ..ActiveContextSnapshot::default()
        });
        let result = gateway
            .active_context(
                ActorKind::McpIntegration,
                &[grant(CapabilityClass::ContextMetadata)],
                false,
                false,
            )
            .expect("context");
        assert_eq!(result.data.workspace_root, Some(PathBuf::from("project")));
        assert_eq!(result.data.cwd, Some(PathBuf::from("project/src")));
        assert!(matches!(
            result.data.pane_kind,
            Some(PaneKind::Ssh { ref host_id, ref connection_id, .. })
                if host_id == "redacted" && connection_id == "redacted"
        ));
        assert!(result.redacted);
    }

    #[test]
    fn history_paths_are_reduced_to_workspace_relative_context() {
        assert_eq!(
            redact_context_path(
                Some(&PathBuf::from("/Users/test/project/src/lib.rs")),
                Some(&PathBuf::from("/Users/test/project")),
                Some(&PathBuf::from("project")),
            ),
            Some(PathBuf::from("project/src/lib.rs"))
        );
    }
}
