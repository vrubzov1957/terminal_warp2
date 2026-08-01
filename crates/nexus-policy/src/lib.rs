//! Shared capability and permission contracts for AI agents, MCP integrations,
//! and future platform plugins.
//!
//! The policy layer is intentionally independent from GPUI, PTY, providers,
//! and plugin runtimes. It classifies requested effects before an adapter is
//! allowed to call an application service.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    Deny,
    Read,
    Write,
    Execute,
    Admin,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityClass {
    ContextMetadata,
    CommandHistory,
    WorkspaceSearch,
    BlockOutput,
    WorkspaceFiles,
    PatchProposal,
    Git,
    Process,
    Network,
    RemoteSession,
    Credentials,
    DestructiveFilesystem,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    UserAction,
    AiAgent,
    McpIntegration,
    PlatformPlugin,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum ResourceScope {
    ActiveContext,
    Workspace(String),
    WorkspaceSet(BTreeSet<String>),
    Device,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CapabilityGrant {
    pub class: CapabilityClass,
    pub max_level: AccessLevel,
    pub scope: ResourceScope,
    pub approval_required: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityRequest {
    pub request_id: Uuid,
    pub actor: ActorKind,
    pub class: CapabilityClass,
    pub level: AccessLevel,
    pub workspace_id: Option<String>,
    pub action_digest: Option<String>,
}

impl CapabilityRequest {
    #[must_use]
    pub fn new(actor: ActorKind, class: CapabilityClass, level: AccessLevel) -> Self {
        Self {
            request_id: Uuid::new_v4(),
            actor,
            class,
            level,
            workspace_id: None,
            action_digest: None,
        }
    }

    #[must_use]
    pub fn in_workspace(mut self, workspace_id: impl Into<String>) -> Self {
        self.workspace_id = Some(workspace_id.into());
        self
    }

    #[must_use]
    pub fn with_action_digest(mut self, digest: impl Into<String>) -> Self {
        self.action_digest = Some(digest.into());
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyDecision {
    Allow,
    RequireApproval,
    Deny,
}

#[derive(Clone, Debug, Default)]
pub struct PolicyEngine;

impl PolicyEngine {
    #[must_use]
    pub fn decide(
        &self,
        request: &CapabilityRequest,
        grants: &[CapabilityGrant],
    ) -> PolicyDecision {
        if request.level == AccessLevel::Deny {
            return PolicyDecision::Deny;
        }
        let Some(grant) = grants.iter().find(|grant| {
            grant.class == request.class
                && access_allows(grant.max_level, request.level)
                && scope_allows(&grant.scope, request.workspace_id.as_deref())
        }) else {
            return PolicyDecision::Deny;
        };

        if grant.approval_required || inherently_requires_approval(request) {
            PolicyDecision::RequireApproval
        } else {
            PolicyDecision::Allow
        }
    }
}

fn access_allows(granted: AccessLevel, requested: AccessLevel) -> bool {
    match (granted, requested) {
        (_, AccessLevel::Deny) => false,
        (AccessLevel::Admin, _) => true,
        (AccessLevel::Write, AccessLevel::Read | AccessLevel::Write)
        | (AccessLevel::Execute, AccessLevel::Read | AccessLevel::Execute)
        | (AccessLevel::Read, AccessLevel::Read) => true,
        _ => false,
    }
}

fn scope_allows(scope: &ResourceScope, workspace_id: Option<&str>) -> bool {
    match scope {
        ResourceScope::ActiveContext | ResourceScope::Device => true,
        ResourceScope::Workspace(granted) => workspace_id.is_some_and(|id| id == granted),
        ResourceScope::WorkspaceSet(granted) => workspace_id.is_some_and(|id| granted.contains(id)),
    }
}

fn inherently_requires_approval(request: &CapabilityRequest) -> bool {
    if request.actor == ActorKind::UserAction {
        return false;
    }
    matches!(
        (request.class, request.level),
        (
            CapabilityClass::Process,
            AccessLevel::Execute | AccessLevel::Admin
        ) | (
            CapabilityClass::WorkspaceFiles,
            AccessLevel::Write | AccessLevel::Admin
        ) | (
            CapabilityClass::Git,
            AccessLevel::Write | AccessLevel::Admin
        ) | (
            CapabilityClass::Network,
            AccessLevel::Execute | AccessLevel::Admin
        ) | (
            CapabilityClass::RemoteSession,
            AccessLevel::Execute | AccessLevel::Admin
        ) | (CapabilityClass::Credentials, _)
            | (CapabilityClass::DestructiveFilesystem, _)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_grant(class: CapabilityClass) -> CapabilityGrant {
        CapabilityGrant {
            class,
            max_level: AccessLevel::Read,
            scope: ResourceScope::ActiveContext,
            approval_required: false,
        }
    }

    #[test]
    fn read_only_mcp_grant_cannot_be_escalated_to_write() {
        let engine = PolicyEngine;
        let grants = [read_grant(CapabilityClass::WorkspaceFiles)];
        let request = CapabilityRequest::new(
            ActorKind::McpIntegration,
            CapabilityClass::WorkspaceFiles,
            AccessLevel::Write,
        );
        assert_eq!(engine.decide(&request, &grants), PolicyDecision::Deny);
    }

    #[test]
    fn agent_process_execution_always_requires_approval() {
        let engine = PolicyEngine;
        let grants = [CapabilityGrant {
            class: CapabilityClass::Process,
            max_level: AccessLevel::Execute,
            scope: ResourceScope::ActiveContext,
            approval_required: false,
        }];
        let request = CapabilityRequest::new(
            ActorKind::AiAgent,
            CapabilityClass::Process,
            AccessLevel::Execute,
        )
        .with_action_digest("sha256:command");
        assert_eq!(
            engine.decide(&request, &grants),
            PolicyDecision::RequireApproval
        );
    }

    #[test]
    fn execute_access_does_not_implicitly_grant_write_access() {
        let engine = PolicyEngine;
        let grants = [CapabilityGrant {
            class: CapabilityClass::WorkspaceFiles,
            max_level: AccessLevel::Execute,
            scope: ResourceScope::ActiveContext,
            approval_required: false,
        }];
        let request = CapabilityRequest::new(
            ActorKind::PlatformPlugin,
            CapabilityClass::WorkspaceFiles,
            AccessLevel::Write,
        );
        assert_eq!(engine.decide(&request, &grants), PolicyDecision::Deny);
    }

    #[test]
    fn workspace_scope_is_checked_before_allowing_plugin_read() {
        let engine = PolicyEngine;
        let grants = [CapabilityGrant {
            class: CapabilityClass::WorkspaceSearch,
            max_level: AccessLevel::Read,
            scope: ResourceScope::Workspace("workspace-a".to_owned()),
            approval_required: false,
        }];
        let allowed = CapabilityRequest::new(
            ActorKind::PlatformPlugin,
            CapabilityClass::WorkspaceSearch,
            AccessLevel::Read,
        )
        .in_workspace("workspace-a");
        let denied = CapabilityRequest::new(
            ActorKind::PlatformPlugin,
            CapabilityClass::WorkspaceSearch,
            AccessLevel::Read,
        )
        .in_workspace("workspace-b");
        assert_eq!(engine.decide(&allowed, &grants), PolicyDecision::Allow);
        assert_eq!(engine.decide(&denied, &grants), PolicyDecision::Deny);
    }
}
