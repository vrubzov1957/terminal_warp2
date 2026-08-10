//! File-backed Project Workspace definitions, trust, environment resolution and
//! session planning. Workspace files are the source of truth; the `SQLite` registry
//! is a rebuildable convenience index and never stores executable configuration.

mod environment;
mod model;
mod registry;
mod service;

pub use model::{
    ActivationDetection, ActivationMode, EnvironmentSnapshot, EnvironmentSourceRecord,
    ProjectWorkspaceDefinition, ProjectWorkspaceId, ProjectWorkspaceSummary, SessionTemplateConfig,
    StartupFailurePolicy, StartupRunPolicy, StartupVisibility, WorkspaceDiagnostic,
    WorkspaceEnvironmentConfig, WorkspaceHistoryConfig, WorkspacePaneContext,
    WorkspaceRestoreConfig, WorkspaceSessionPlan, WorkspaceShellConfig, WorkspaceStartupConfig,
    WorkspaceStartupStep, WorkspaceStartupStepConfig, WorkspaceTrustState,
};
pub use service::ProjectWorkspaceService;
