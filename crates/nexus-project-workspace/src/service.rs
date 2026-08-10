use crate::{
    environment::resolve_environment,
    model::{
        ActivationDetection, ProjectWorkspaceDefinition, ProjectWorkspaceId,
        ProjectWorkspaceSummary, SessionTemplateConfig, StartupFailurePolicy, StartupRunPolicy,
        WorkspaceDiagnostic, WorkspaceFile, WorkspacePaneContext, WorkspaceSessionPlan,
        WorkspaceStartupStep, WorkspaceTrustState,
    },
    registry::WorkspaceRegistry,
};
use directories::ProjectDirs;
use nexus_domain::AppConfig;
use nexus_session::ShellProfile;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::{Component, Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

const WORKSPACE_SCHEMA_VERSION: u32 = 1;
const CONFIG_RELATIVE_PATH: &str = ".nexus/workspace.toml";

#[derive(Clone, Debug)]
pub struct ProjectWorkspaceService {
    registry: WorkspaceRegistry,
}

impl ProjectWorkspaceService {
    #[must_use]
    pub fn open_default() -> Self {
        let registry_path = ProjectDirs::from("dev", "nexus", "NexusTerminal").map_or_else(
            || std::env::temp_dir().join("nexus-project-workspaces.sqlite3"),
            |dirs| dirs.data_local_dir().join("project-workspaces.sqlite3"),
        );
        Self {
            registry: WorkspaceRegistry::new(registry_path),
        }
    }

    #[must_use]
    pub fn with_registry_path(path: PathBuf) -> Self {
        Self {
            registry: WorkspaceRegistry::new(path),
        }
    }

    pub fn list_known(&self) -> anyhow::Result<Vec<ProjectWorkspaceSummary>> {
        self.registry.list()
    }

    /// Removes only the device-local registry entry. The project-owned
    /// `.nexus/workspace.toml` file is deliberately left untouched.
    pub fn forget(&self, workspace_id: ProjectWorkspaceId) -> anyhow::Result<bool> {
        self.registry.forget(workspace_id)
    }

    /// Updates only the user-visible workspace name while preserving the complete
    /// project-owned configuration file.
    pub fn rename(
        &self,
        workspace_id: ProjectWorkspaceId,
        name: &str,
    ) -> anyhow::Result<ProjectWorkspaceDefinition> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!("workspace name is required");
        }
        let summary = self
            .registry
            .list()?
            .into_iter()
            .find(|workspace| workspace.id == workspace_id)
            .ok_or_else(|| anyhow::anyhow!("workspace is not present in the local registry"))?;
        let source = fs::read_to_string(&summary.config_path)?;
        if has_conflict_markers(&source) {
            anyhow::bail!("workspace config contains unresolved merge conflict markers");
        }
        let mut file: WorkspaceFile = toml::from_str(&source)?;
        if file.workspace_id != Some(workspace_id) {
            anyhow::bail!("workspace config identity does not match the registry entry");
        }
        name.clone_into(&mut file.name);
        atomic_write_toml(&summary.config_path, &file)?;
        self.open_folder(summary.root)
    }

    /// Deletes the Nexus-owned workspace definition and its rebuildable registry
    /// entry. The project directory and all non-Nexus files are never removed.
    ///
    /// The config is first moved to a same-directory tombstone. Registry failure
    /// restores it; tombstone removal failure also restores and re-registers the
    /// definition, avoiding a half-deleted workspace.
    pub fn delete_definition(&self, workspace_id: ProjectWorkspaceId) -> anyhow::Result<bool> {
        let Some(summary) = self
            .registry
            .list()?
            .into_iter()
            .find(|workspace| workspace.id == workspace_id)
        else {
            return Ok(false);
        };
        let source = fs::read_to_string(&summary.config_path)?;
        let file: WorkspaceFile = toml::from_str(&source)?;
        if file.workspace_id != Some(workspace_id) {
            anyhow::bail!("workspace config identity does not match the registry entry");
        }
        let file_name = summary
            .config_path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("workspace.toml");
        let tombstone = summary
            .config_path
            .with_file_name(format!(".{file_name}.nexus-delete-{}", Uuid::new_v4()));
        fs::rename(&summary.config_path, &tombstone)?;
        if let Err(error) = self.registry.forget(workspace_id) {
            let _ = fs::rename(&tombstone, &summary.config_path);
            return Err(error);
        }
        if let Err(error) = fs::remove_file(&tombstone) {
            let _ = fs::rename(&tombstone, &summary.config_path);
            let _ = self.open_folder(&summary.root);
            return Err(error.into());
        }
        if let Some(directory) = summary.config_path.parent()
            && directory
                .read_dir()
                .is_ok_and(|mut entries| entries.next().is_none())
        {
            let _ = fs::remove_dir(directory);
        }
        Ok(true)
    }

    pub fn create_minimal(
        &self,
        folder: impl AsRef<Path>,
        name: Option<&str>,
    ) -> anyhow::Result<ProjectWorkspaceDefinition> {
        let root = canonical_directory(folder.as_ref())?;
        let config_path = root.join(CONFIG_RELATIVE_PATH);
        if config_path.exists() {
            return self.open_folder(root);
        }
        let default_name = root
            .file_name()
            .and_then(|value| value.to_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("Project Workspace");
        let mut file = WorkspaceFile {
            workspace_id: Some(ProjectWorkspaceId::new()),
            name: name
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(default_name)
                .to_owned(),
            ..WorkspaceFile::default()
        };
        file.sessions.push(SessionTemplateConfig::default());
        atomic_write_toml(&config_path, &file)?;
        self.open_folder(root)
    }

    pub fn open_folder(
        &self,
        folder: impl AsRef<Path>,
    ) -> anyhow::Result<ProjectWorkspaceDefinition> {
        let selected = canonical_directory(folder.as_ref())?;
        let config_path = locate_config(&selected).ok_or_else(|| {
            anyhow::anyhow!(
                "no {CONFIG_RELATIVE_PATH} found at {} or its parents",
                selected.display()
            )
        })?;
        let root = config_path
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| anyhow::anyhow!("workspace config has no project root"))?
            .to_path_buf();
        let source = fs::read_to_string(&config_path)?;
        if has_conflict_markers(&source) {
            anyhow::bail!("workspace config contains unresolved merge conflict markers");
        }
        let mut file: WorkspaceFile = toml::from_str(&source)?;
        let mut diagnostics = Vec::new();
        normalize_legacy_fields(&mut file, &mut diagnostics);
        validate_file(&file, &root, &mut diagnostics)?;
        let id = file
            .workspace_id
            .ok_or_else(|| anyhow::anyhow!("workspace_id is required"))?;
        let activation_detection = detect_activation(&root);
        append_activation_diagnostics(&file, &activation_detection, &mut diagnostics);
        let execution_digest = execution_digest(&file)?;
        let generation = generation_from_source(&source);
        let sessions = if file.sessions.is_empty() {
            vec![SessionTemplateConfig::default()]
        } else {
            file.sessions.clone()
        };
        let mut definition = ProjectWorkspaceDefinition {
            id,
            schema_version: file.schema_version,
            root,
            config_path,
            name: file.name,
            description: file.description,
            icon: file.icon,
            shell: file.shell,
            history: file.history,
            restore: file.restore,
            environment: file.environment,
            activation: file.activation,
            startup: file.startup,
            sessions,
            activation_detection,
            execution_digest,
            generation,
            trust: WorkspaceTrustState::Untrusted,
            diagnostics,
        };
        definition.trust = self.registry.trust_for(
            definition.id,
            &definition.execution_digest,
            definition.requires_execution_trust(),
        )?;
        self.registry.register(&definition)?;
        Ok(definition)
    }

    pub fn trust(&self, definition: &mut ProjectWorkspaceDefinition) -> anyhow::Result<()> {
        if definition
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.blocking)
        {
            anyhow::bail!("workspace has blocking diagnostics and cannot be trusted");
        }
        self.registry
            .set_trust(definition, WorkspaceTrustState::Trusted)?;
        definition.trust = WorkspaceTrustState::Trusted;
        Ok(())
    }

    pub fn restrict(&self, definition: &mut ProjectWorkspaceDefinition) -> anyhow::Result<()> {
        self.registry
            .set_trust(definition, WorkspaceTrustState::Restricted)?;
        definition.trust = WorkspaceTrustState::Restricted;
        Ok(())
    }

    pub fn build_restricted_entry_session(
        &self,
        app_config: &AppConfig,
        definition: &ProjectWorkspaceDefinition,
    ) -> anyhow::Result<WorkspaceSessionPlan> {
        let session = definition
            .entry_session()
            .ok_or_else(|| anyhow::anyhow!("workspace has no local entry session"))?;
        if session.kind != "local_shell" {
            anyhow::bail!("restricted workspace requires a local_shell entry session");
        }
        let cwd = resolve_session_cwd(&definition.root, &session.cwd)?;
        let command = ShellProfile::local_workspace(
            &app_config.shell,
            cwd,
            Vec::<(std::ffi::OsString, std::ffi::OsString)>::new(),
            Vec::<std::ffi::OsString>::new(),
        )?;
        Ok(WorkspaceSessionPlan {
            command,
            context: WorkspacePaneContext {
                workspace_id: definition.id,
                workspace_name: definition.name.clone(),
                workspace_root: definition.root.clone(),
                workspace_generation: definition.generation,
                environment_digest: "restricted".to_owned(),
                path_environment: None,
                session_template_id: session.id.clone(),
                startup: Vec::new(),
                startup_visibility: definition.startup.visibility,
                history_record: definition.history.record,
                include_startup_history: false,
            },
            environment: crate::model::EnvironmentSnapshot {
                variables: Vec::new(),
                unset: Vec::new(),
                digest: "restricted".to_owned(),
                sources: Vec::new(),
            },
        })
    }

    pub fn build_entry_session(
        &self,
        app_config: &AppConfig,
        definition: &ProjectWorkspaceDefinition,
    ) -> anyhow::Result<WorkspaceSessionPlan> {
        if !definition.trust.allows_execution() && definition.requires_execution_trust() {
            anyhow::bail!("workspace execution is not trusted");
        }
        if definition
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.blocking)
        {
            anyhow::bail!("workspace has blocking diagnostics");
        }
        let session = definition
            .entry_session()
            .ok_or_else(|| anyhow::anyhow!("workspace has no local entry session"))?;
        if session.kind != "local_shell" {
            anyhow::bail!(
                "entry session {} has unsupported kind {}; only local_shell is available in this iteration",
                session.id,
                session.kind
            );
        }
        let cwd = resolve_session_cwd(&definition.root, &session.cwd)?;
        let environment = resolve_environment(definition, session)?;
        let command = ShellProfile::local_workspace(
            &app_config.shell,
            cwd,
            environment.variables.clone(),
            environment.unset.clone(),
        )?;
        let startup = if matches!(
            definition.startup.run,
            StartupRunPolicy::Never | StartupRunPolicy::Manual
        ) {
            Vec::new()
        } else {
            definition
                .startup
                .steps
                .iter()
                .map(|step| WorkspaceStartupStep {
                    id: step.id.clone(),
                    label: if step.label.trim().is_empty() {
                        step.id.clone()
                    } else {
                        step.label.clone()
                    },
                    command: step.command.clone(),
                    timeout: Duration::from_secs(
                        step.timeout_seconds
                            .unwrap_or(definition.startup.step_timeout_seconds)
                            .clamp(1, 3_600),
                    ),
                    failure: step.failure.unwrap_or(definition.startup.failure_policy),
                    history: step.history,
                })
                .collect()
        };
        let path_environment = environment
            .variables
            .iter()
            .find(|(name, _)| name.as_os_str() == std::ffi::OsStr::new("PATH"))
            .map(|(_, value)| value.clone());
        Ok(WorkspaceSessionPlan {
            command,
            context: WorkspacePaneContext {
                workspace_id: definition.id,
                workspace_name: definition.name.clone(),
                workspace_root: definition.root.clone(),
                workspace_generation: definition.generation,
                environment_digest: environment.digest.clone(),
                path_environment,
                session_template_id: session.id.clone(),
                startup,
                startup_visibility: definition.startup.visibility,
                history_record: definition.history.record,
                include_startup_history: definition.history.include_startup,
            },
            environment,
        })
    }
}

fn normalize_legacy_fields(file: &mut WorkspaceFile, diagnostics: &mut Vec<WorkspaceDiagnostic>) {
    if !file.env.is_empty() {
        diagnostics.push(WorkspaceDiagnostic {
            code: "deprecated.env_table".to_owned(),
            message: "[env] is deprecated; use [environment.variables]".to_owned(),
            blocking: false,
        });
        for (name, value) in std::mem::take(&mut file.env) {
            file.environment.variables.entry(name).or_insert(value);
        }
    }
    if let Some(command) = file
        .init_command
        .take()
        .filter(|command| !command.trim().is_empty())
    {
        diagnostics.push(WorkspaceDiagnostic {
            code: "deprecated.init_command".to_owned(),
            message: "init_command is converted to a visible startup step; hidden eval is not used"
                .to_owned(),
            blocking: false,
        });
        file.startup.steps.insert(
            0,
            crate::model::WorkspaceStartupStepConfig {
                id: "legacy-init-command".to_owned(),
                label: "Legacy init command".to_owned(),
                kind: "shell".to_owned(),
                command,
                timeout_seconds: None,
                failure: Some(StartupFailurePolicy::Stop),
                history: false,
            },
        );
    }
    if let Some(mode) = file.delegate_to_direnv.take() {
        diagnostics.push(WorkspaceDiagnostic {
            code: "deprecated.delegate_to_direnv".to_owned(),
            message: format!("delegate_to_direnv={mode:?} is deprecated; use [activation].direnv"),
            blocking: false,
        });
    }
}

fn validate_file(
    file: &WorkspaceFile,
    root: &Path,
    diagnostics: &mut Vec<WorkspaceDiagnostic>,
) -> anyhow::Result<()> {
    if file.schema_version != WORKSPACE_SCHEMA_VERSION {
        anyhow::bail!(
            "unsupported workspace schema version {}; expected {}",
            file.schema_version,
            WORKSPACE_SCHEMA_VERSION
        );
    }
    if file.name.trim().is_empty() {
        anyhow::bail!("workspace name is required");
    }
    if file.workspace_id.is_none() {
        anyhow::bail!("workspace_id is required");
    }
    let project_root = resolve_relative_inside(root, &file.project.root)?;
    if project_root != root {
        diagnostics.push(WorkspaceDiagnostic {
            code: "project.root_subdirectory".to_owned(),
            message: format!(
                "project.root resolves to {}; sessions remain attached to workspace {}",
                project_root.display(),
                root.display()
            ),
            blocking: false,
        });
    }
    let mut ids = std::collections::HashSet::new();
    let mut entry_count = 0usize;
    for session in &file.sessions {
        if session.id.trim().is_empty() {
            anyhow::bail!("session template id cannot be empty");
        }
        if !ids.insert(session.id.clone()) {
            anyhow::bail!("duplicate session template id {}", session.id);
        }
        if session.entry {
            entry_count = entry_count.saturating_add(1);
        }
        if session.kind == "local_shell" {
            resolve_session_cwd(root, &session.cwd)?;
        } else {
            diagnostics.push(WorkspaceDiagnostic {
                code: "session.kind_not_active".to_owned(),
                message: format!(
                    "session {} uses kind {}; it is parsed but not auto-opened in this iteration",
                    session.id, session.kind
                ),
                blocking: false,
            });
        }
    }
    if entry_count > 1 {
        anyhow::bail!("workspace defines more than one entry session");
    }
    let mut step_ids = std::collections::HashSet::new();
    for step in &file.startup.steps {
        if step.id.trim().is_empty() || step.command.trim().is_empty() {
            anyhow::bail!("startup steps require non-empty id and command");
        }
        if !step_ids.insert(step.id.clone()) {
            anyhow::bail!("duplicate startup step id {}", step.id);
        }
        if step.kind != "shell" {
            anyhow::bail!(
                "startup step {} has unsupported kind {}",
                step.id,
                step.kind
            );
        }
        if looks_long_running(&step.command) {
            diagnostics.push(WorkspaceDiagnostic {
                code: "startup.possibly_long_running".to_owned(),
                message: format!(
                    "startup step {} may be long-running; prefer a task session",
                    step.id
                ),
                blocking: false,
            });
        }
    }
    Ok(())
}

fn detect_activation(root: &Path) -> ActivationDetection {
    ActivationDetection {
        direnv_file: root.join(".envrc").is_file(),
        direnv_executable: executable_on_path("direnv"),
        mise_file: root.join("mise.toml").is_file()
            || root.join(".mise.toml").is_file()
            || root.join(".tool-versions").is_file(),
        mise_executable: executable_on_path("mise"),
        asdf_file: root.join(".tool-versions").is_file(),
        asdf_executable: executable_on_path("asdf"),
    }
}

fn append_activation_diagnostics(
    file: &WorkspaceFile,
    detection: &ActivationDetection,
    diagnostics: &mut Vec<WorkspaceDiagnostic>,
) {
    if detection.direnv_file && !detection.direnv_executable {
        diagnostics.push(WorkspaceDiagnostic {
            code: "activation.direnv_missing".to_owned(),
            message: ".envrc exists, but direnv is not available; Nexus will not source .envrc"
                .to_owned(),
            blocking: matches!(
                file.activation.direnv,
                crate::model::ActivationMode::Require
            ),
        });
    }
    if detection.mise_file && !detection.mise_executable && !detection.asdf_executable {
        diagnostics.push(WorkspaceDiagnostic {
            code: "activation.tool_manager_missing".to_owned(),
            message: "mise/.tool-versions metadata exists, but neither mise nor asdf is available"
                .to_owned(),
            blocking: matches!(file.activation.mise, crate::model::ActivationMode::Require)
                || matches!(file.activation.asdf, crate::model::ActivationMode::Require),
        });
    }
}

fn execution_digest(file: &WorkspaceFile) -> anyhow::Result<String> {
    #[derive(Serialize)]
    struct ExecutionFields<'a> {
        shell: &'a crate::model::WorkspaceShellConfig,
        environment: &'a crate::model::WorkspaceEnvironmentConfig,
        activation: &'a crate::model::ActivationConfig,
        startup: &'a crate::model::WorkspaceStartupConfig,
        sessions: &'a [SessionTemplateConfig],
    }
    let content = toml::to_string(&ExecutionFields {
        shell: &file.shell,
        environment: &file.environment,
        activation: &file.activation,
        startup: &file.startup,
        sessions: &file.sessions,
    })?;
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    let digest = hasher.finalize();
    Ok(hex_digest(&digest))
}

fn generation_from_source(source: &str) -> u64 {
    let digest = Sha256::digest(source.as_bytes());
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    u64::from_le_bytes(bytes)
}

fn resolve_session_cwd(root: &Path, cwd: &Path) -> anyhow::Result<PathBuf> {
    resolve_relative_inside(root, cwd)
}

fn resolve_relative_inside(root: &Path, relative: &Path) -> anyhow::Result<PathBuf> {
    if relative.is_absolute() {
        anyhow::bail!("absolute workspace paths require an explicit external-path policy");
    }
    if relative.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        anyhow::bail!("workspace path contains traversal outside the project root");
    }
    let candidate = root.join(relative);
    let canonical = if candidate.exists() {
        candidate.canonicalize()?
    } else {
        candidate
    };
    if !canonical.starts_with(root) {
        anyhow::bail!("workspace path escapes the project root");
    }
    Ok(canonical)
}

fn locate_config(selected: &Path) -> Option<PathBuf> {
    let mut current = Some(selected);
    while let Some(directory) = current {
        let candidate = directory.join(CONFIG_RELATIVE_PATH);
        if candidate.is_file() {
            return Some(candidate);
        }
        if directory.join(".git").exists() {
            break;
        }
        current = directory.parent();
    }
    None
}

fn canonical_directory(path: &Path) -> anyhow::Result<PathBuf> {
    let canonical = path.canonicalize()?;
    if !canonical.is_dir() {
        anyhow::bail!("{} is not a directory", canonical.display());
    }
    Ok(canonical)
}

fn executable_on_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|directory| directory.join(name).is_file())
}

fn looks_long_running(command: &str) -> bool {
    let normalized = command.to_lowercase();
    [
        "cargo watch",
        "npm run dev",
        "pnpm dev",
        "yarn dev",
        "tail -f",
        "journalctl -f",
    ]
    .iter()
    .any(|pattern| normalized.contains(pattern))
}

fn has_conflict_markers(source: &str) -> bool {
    source.contains("<<<<<<<") && source.contains("=======") && source.contains(">>>>>>>")
}

fn atomic_write_toml(path: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("workspace config path has no parent"))?;
    fs::create_dir_all(parent)?;
    let content = toml::to_string_pretty(value)?;
    let temporary = parent.join(format!(".workspace.{}.tmp", Uuid::new_v4()));
    let mut file = File::create(&temporary)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    fs::rename(&temporary, path)?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_and_loads_minimal_workspace() {
        let temp = tempfile::tempdir().unwrap();
        let service =
            ProjectWorkspaceService::with_registry_path(temp.path().join("registry.sqlite3"));
        let definition = service
            .create_minimal(temp.path(), Some("Test Workspace"))
            .unwrap();
        assert_eq!(definition.name, "Test Workspace");
        assert!(temp.path().join(CONFIG_RELATIVE_PATH).is_file());
        assert_eq!(service.list_known().unwrap().len(), 1);
    }

    #[test]
    fn executable_workspace_requires_local_trust() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join(".nexus")).unwrap();
        fs::write(
            temp.path().join(CONFIG_RELATIVE_PATH),
            format!(
                "schema_version = 1\nworkspace_id = \"{}\"\nname = \"Executable\"\n[environment.variables]\nRUST_LOG = \"debug\"\n",
                Uuid::new_v4()
            ),
        )
        .unwrap();
        let service =
            ProjectWorkspaceService::with_registry_path(temp.path().join("registry.sqlite3"));
        let mut definition = service.open_folder(temp.path()).unwrap();
        assert_eq!(definition.trust, WorkspaceTrustState::Untrusted);
        assert!(
            service
                .build_entry_session(&AppConfig::default(), &definition)
                .is_err()
        );
        service.trust(&mut definition).unwrap();
        let plan = service
            .build_entry_session(&AppConfig::default(), &definition)
            .unwrap();
        assert_eq!(plan.context.workspace_id, definition.id);
        assert!(plan.environment.variables.iter().any(|(name, value)| {
            name.to_string_lossy() == "RUST_LOG" && value.to_string_lossy() == "debug"
        }));
    }

    #[test]
    fn restricted_session_ignores_executable_configuration() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join(".nexus")).unwrap();
        fs::write(
            temp.path().join(CONFIG_RELATIVE_PATH),
            format!(
                "schema_version = 1\nworkspace_id = \"{}\"\nname = \"Restricted\"\n[environment.variables]\nTOKEN = \"not-applied\"\n[[startup.steps]]\nid = \"probe\"\ncommand = \"echo unsafe\"\n",
                Uuid::new_v4()
            ),
        )
        .unwrap();
        let service =
            ProjectWorkspaceService::with_registry_path(temp.path().join("registry.sqlite3"));
        let mut definition = service.open_folder(temp.path()).unwrap();
        service.restrict(&mut definition).unwrap();
        let plan = service
            .build_restricted_entry_session(&AppConfig::default(), &definition)
            .unwrap();
        assert!(plan.context.startup.is_empty());
        assert!(plan.environment.variables.is_empty());
        assert_eq!(plan.environment.digest, "restricted");
    }

    #[test]
    fn legacy_init_command_becomes_visible_startup_step() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join(".nexus")).unwrap();
        fs::write(
            temp.path().join(CONFIG_RELATIVE_PATH),
            format!(
                "schema_version = 1\nworkspace_id = \"{}\"\nname = \"Legacy\"\ninit_command = \"source .venv/bin/activate\"\n",
                Uuid::new_v4()
            ),
        )
        .unwrap();
        let service =
            ProjectWorkspaceService::with_registry_path(temp.path().join("registry.sqlite3"));
        let definition = service.open_folder(temp.path()).unwrap();
        assert_eq!(definition.startup.steps.len(), 1);
        assert!(
            definition
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "deprecated.init_command")
        );
    }
    #[test]
    fn rename_updates_only_the_display_name() {
        let temp = tempfile::tempdir().unwrap();
        let service =
            ProjectWorkspaceService::with_registry_path(temp.path().join("registry.sqlite3"));
        let definition = service
            .create_minimal(temp.path(), Some("Before Rename"))
            .unwrap();
        let config_path = temp.path().join(CONFIG_RELATIVE_PATH);
        let mut file: WorkspaceFile =
            toml::from_str(&fs::read_to_string(&config_path).unwrap()).unwrap();
        file.description = "preserve me".to_owned();
        atomic_write_toml(&config_path, &file).unwrap();

        let renamed = service.rename(definition.id, "After Rename").unwrap();
        assert_eq!(renamed.name, "After Rename");
        let persisted: WorkspaceFile =
            toml::from_str(&fs::read_to_string(config_path).unwrap()).unwrap();
        assert_eq!(persisted.name, "After Rename");
        assert_eq!(persisted.description, "preserve me");
        assert_eq!(service.list_known().unwrap()[0].name, "After Rename");
    }

    #[test]
    fn delete_definition_removes_only_nexus_owned_config_and_registry_record() {
        let temp = tempfile::tempdir().unwrap();
        let service =
            ProjectWorkspaceService::with_registry_path(temp.path().join("registry.sqlite3"));
        let definition = service
            .create_minimal(temp.path(), Some("Delete Me"))
            .unwrap();
        let unrelated = temp.path().join("README.md");
        fs::write(&unrelated, "keep").unwrap();

        assert!(service.delete_definition(definition.id).unwrap());
        assert!(service.list_known().unwrap().is_empty());
        assert!(!temp.path().join(CONFIG_RELATIVE_PATH).exists());
        assert!(temp.path().is_dir());
        assert_eq!(fs::read_to_string(unrelated).unwrap(), "keep");
        assert!(!service.delete_definition(definition.id).unwrap());
    }

    #[test]
    fn forget_removes_only_the_local_registry_entry() {
        let temp = tempfile::tempdir().unwrap();
        let service =
            ProjectWorkspaceService::with_registry_path(temp.path().join("registry.sqlite3"));
        let definition = service
            .create_minimal(temp.path(), Some("Forget Me"))
            .unwrap();
        assert!(service.forget(definition.id).unwrap());
        assert!(service.list_known().unwrap().is_empty());
        assert!(temp.path().join(CONFIG_RELATIVE_PATH).is_file());
    }
}
