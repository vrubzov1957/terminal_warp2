use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, ffi::OsString, fmt, path::PathBuf, time::Duration};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectWorkspaceId(pub Uuid);

impl ProjectWorkspaceId {
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for ProjectWorkspaceId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for ProjectWorkspaceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceTrustState {
    #[default]
    Untrusted,
    Restricted,
    Trusted,
    ExecutionChanged,
    Revoked,
}

impl WorkspaceTrustState {
    #[must_use]
    pub const fn allows_execution(self) -> bool {
        matches!(self, Self::Trusted)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupRunPolicy {
    Never,
    Manual,
    #[default]
    OnNewContext,
    OnNewEntrySession,
    AlwaysNewSession,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupFailurePolicy {
    #[default]
    Stop,
    Continue,
    Ask,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupVisibility {
    Visible,
    #[default]
    Collapsed,
    SummaryOnly,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivationMode {
    #[default]
    Auto,
    Delegate,
    Ignore,
    Require,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    pub root: PathBuf,
    pub git_context: bool,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            root: PathBuf::from("."),
            git_context: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceShellConfig {
    pub profile: String,
    pub integration_required_for_startup: bool,
}

impl Default for WorkspaceShellConfig {
    fn default() -> Self {
        Self {
            profile: "default".to_owned(),
            integration_required_for_startup: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceHistoryConfig {
    pub default_scope: String,
    pub record: bool,
    pub include_startup: bool,
}

impl Default for WorkspaceHistoryConfig {
    fn default() -> Self {
        Self {
            default_scope: "workspace".to_owned(),
            record: true,
            include_startup: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceRestoreConfig {
    pub layout: String,
    pub startup_after_clean_exit: String,
    pub startup_after_crash: String,
}

impl Default for WorkspaceRestoreConfig {
    fn default() -> Self {
        Self {
            layout: "last".to_owned(),
            startup_after_clean_exit: "ask".to_owned(),
            startup_after_crash: "never".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceEnvironmentConfig {
    pub inherit: bool,
    pub missing_variable: String,
    pub variables: BTreeMap<String, String>,
    pub secret_variables: BTreeMap<String, String>,
    pub unset: Vec<String>,
}

impl Default for WorkspaceEnvironmentConfig {
    fn default() -> Self {
        Self {
            inherit: true,
            missing_variable: "error".to_owned(),
            variables: BTreeMap::new(),
            secret_variables: BTreeMap::new(),
            unset: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ActivationConfig {
    pub direnv: ActivationMode,
    pub mise: ActivationMode,
    pub asdf: ActivationMode,
    pub order: Vec<String>,
    pub missing_tool: String,
}

impl Default for ActivationConfig {
    fn default() -> Self {
        Self {
            direnv: ActivationMode::Auto,
            mise: ActivationMode::Auto,
            asdf: ActivationMode::Auto,
            order: vec!["direnv".to_owned(), "mise".to_owned(), "asdf".to_owned()],
            missing_tool: "warn".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceStartupStepConfig {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub command: String,
    pub timeout_seconds: Option<u64>,
    pub failure: Option<StartupFailurePolicy>,
    pub history: bool,
}

impl Default for WorkspaceStartupStepConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            kind: "shell".to_owned(),
            command: String::new(),
            timeout_seconds: None,
            failure: None,
            history: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceStartupConfig {
    pub run: StartupRunPolicy,
    pub failure_policy: StartupFailurePolicy,
    pub visibility: StartupVisibility,
    pub step_timeout_seconds: u64,
    pub steps: Vec<WorkspaceStartupStepConfig>,
}

impl Default for WorkspaceStartupConfig {
    fn default() -> Self {
        Self {
            run: StartupRunPolicy::OnNewContext,
            failure_policy: StartupFailurePolicy::Stop,
            visibility: StartupVisibility::Collapsed,
            step_timeout_seconds: 30,
            steps: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionTemplateConfig {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub auto_open: bool,
    pub entry: bool,
    pub cwd: PathBuf,
    pub shell_profile: String,
    pub command: Option<String>,
    pub host: Option<String>,
    pub env: BTreeMap<String, String>,
}

impl Default for SessionTemplateConfig {
    fn default() -> Self {
        Self {
            id: "shell".to_owned(),
            label: "Shell".to_owned(),
            kind: "local_shell".to_owned(),
            auto_open: true,
            entry: true,
            cwd: PathBuf::from("."),
            shell_profile: "default".to_owned(),
            command: None,
            host: None,
            env: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceFile {
    pub schema_version: u32,
    pub workspace_id: Option<ProjectWorkspaceId>,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub minimum_nexus_version: Option<String>,
    pub project: ProjectConfig,
    pub shell: WorkspaceShellConfig,
    pub history: WorkspaceHistoryConfig,
    pub restore: WorkspaceRestoreConfig,
    pub environment: WorkspaceEnvironmentConfig,
    pub activation: ActivationConfig,
    pub startup: WorkspaceStartupConfig,
    pub sessions: Vec<SessionTemplateConfig>,
    pub init_command: Option<String>,
    pub env: BTreeMap<String, String>,
    pub delegate_to_direnv: Option<String>,
}

impl Default for WorkspaceFile {
    fn default() -> Self {
        Self {
            schema_version: 1,
            workspace_id: None,
            name: String::new(),
            description: String::new(),
            icon: None,
            minimum_nexus_version: None,
            project: ProjectConfig::default(),
            shell: WorkspaceShellConfig::default(),
            history: WorkspaceHistoryConfig::default(),
            restore: WorkspaceRestoreConfig::default(),
            environment: WorkspaceEnvironmentConfig::default(),
            activation: ActivationConfig::default(),
            startup: WorkspaceStartupConfig::default(),
            sessions: Vec::new(),
            init_command: None,
            env: BTreeMap::new(),
            delegate_to_direnv: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WorkspaceDiagnostic {
    pub code: String,
    pub message: String,
    pub blocking: bool,
}

// Independent file/executable probes intentionally form a capability matrix.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug)]
pub struct ActivationDetection {
    pub direnv_file: bool,
    pub direnv_executable: bool,
    pub mise_file: bool,
    pub mise_executable: bool,
    pub asdf_file: bool,
    pub asdf_executable: bool,
}

#[derive(Clone, Debug)]
pub struct ProjectWorkspaceDefinition {
    pub id: ProjectWorkspaceId,
    pub schema_version: u32,
    pub root: PathBuf,
    pub config_path: PathBuf,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub shell: WorkspaceShellConfig,
    pub history: WorkspaceHistoryConfig,
    pub restore: WorkspaceRestoreConfig,
    pub environment: WorkspaceEnvironmentConfig,
    pub activation: ActivationConfig,
    pub startup: WorkspaceStartupConfig,
    pub sessions: Vec<SessionTemplateConfig>,
    pub activation_detection: ActivationDetection,
    pub execution_digest: String,
    pub generation: u64,
    pub trust: WorkspaceTrustState,
    pub diagnostics: Vec<WorkspaceDiagnostic>,
}

impl ProjectWorkspaceDefinition {
    #[must_use]
    pub fn entry_session(&self) -> Option<&SessionTemplateConfig> {
        self.sessions
            .iter()
            .find(|session| session.entry)
            .or_else(|| {
                self.sessions
                    .iter()
                    .find(|session| session.kind == "local_shell")
            })
    }

    #[must_use]
    pub fn requires_execution_trust(&self) -> bool {
        !self.environment.variables.is_empty()
            || !self.environment.secret_variables.is_empty()
            || !self.environment.unset.is_empty()
            || !self.startup.steps.is_empty()
            || self.sessions.iter().any(|session| {
                session.kind != "local_shell"
                    || session
                        .command
                        .as_deref()
                        .is_some_and(|value| !value.trim().is_empty())
                    || !session.env.is_empty()
                    || session.shell_profile != "default"
            })
    }
}

#[derive(Clone, Debug)]
pub struct ProjectWorkspaceSummary {
    pub id: ProjectWorkspaceId,
    pub name: String,
    pub root: PathBuf,
    pub config_path: PathBuf,
    pub trust: WorkspaceTrustState,
    pub last_opened_at_ms: Option<i64>,
    pub invalid: bool,
}

#[derive(Clone, Debug)]
pub struct EnvironmentSourceRecord {
    pub name: String,
    pub source: String,
    pub secret: bool,
}

#[derive(Clone, Debug)]
pub struct EnvironmentSnapshot {
    pub variables: Vec<(OsString, OsString)>,
    pub unset: Vec<OsString>,
    pub digest: String,
    pub sources: Vec<EnvironmentSourceRecord>,
}

#[derive(Clone, Debug)]
pub struct WorkspaceStartupStep {
    pub id: String,
    pub label: String,
    pub command: String,
    pub timeout: Duration,
    pub failure: StartupFailurePolicy,
    pub history: bool,
}

#[derive(Clone, Debug)]
pub struct WorkspacePaneContext {
    pub workspace_id: ProjectWorkspaceId,
    pub workspace_name: String,
    pub workspace_root: PathBuf,
    pub workspace_generation: u64,
    pub environment_digest: String,
    pub path_environment: Option<OsString>,
    pub session_template_id: String,
    pub startup: Vec<WorkspaceStartupStep>,
    pub startup_visibility: StartupVisibility,
    pub history_record: bool,
    pub include_startup_history: bool,
}

#[derive(Clone, Debug)]
pub struct WorkspaceSessionPlan {
    pub command: nexus_session::SessionCommand,
    pub context: WorkspacePaneContext,
    pub environment: EnvironmentSnapshot,
}
