use crate::desktop_notifications::DesktopNotificationService;
use nexus_activity::SessionTopologyStore;
use nexus_ai::AiService;
use nexus_context::ContextGateway;
use nexus_domain::AppConfig;
use nexus_ergonomics::CompletionBroker;
use nexus_git_review::GitReviewService;
use nexus_history::HistoryService;
use nexus_intelligence::{
    FileScanner, GitContextService, PathIntelligenceService, ShellHistoryService,
};
use nexus_local_intent::IntentTipService;
use nexus_mcp::{McpRuntimeHandle, start_local_server};
use nexus_project_workspace::ProjectWorkspaceService;
#[cfg(feature = "skills")]
use nexus_skills::{SkillService, SkillServiceConfig};
use nexus_ssh::SshService;
use nexus_workspace_search::WorkspaceSearchService;
use parking_lot::RwLock;

/// Which process owns PTYs and the authoritative VT model for new panes.
#[derive(Clone, Debug)]
pub enum SessionBackend {
    /// Parity/debug mode: every pane runs inside the GUI process.
    InProc,
    /// Background daemon: the GUI attaches by stable `pane_key`.
    Daemon(nexus_client::DaemonClient),
}

impl SessionBackend {
    #[must_use]
    pub fn daemon(&self) -> Option<&nexus_client::DaemonClient> {
        match self {
            Self::InProc => None,
            Self::Daemon(client) => Some(client),
        }
    }

    #[must_use]
    pub fn is_daemon(&self) -> bool {
        matches!(self, Self::Daemon(_))
    }
}

#[derive(Clone, Debug)]
pub struct AppServices {
    pub history: HistoryService,
    pub filesystem: FileScanner,
    pub workspace_search: WorkspaceSearchService,
    pub context: ContextGateway,
    pub git: GitContextService,
    pub git_review: GitReviewService,
    pub ai: AiService,
    pub paths: PathIntelligenceService,
    pub shell_history: ShellHistoryService,
    pub completion: CompletionBroker,
    pub intent_tips: IntentTipService,
    pub ssh: SshService,
    pub project_workspaces: ProjectWorkspaceService,
    #[cfg(feature = "skills")]
    pub skills: SkillService,
    pub mcp_runtime: Option<McpRuntimeHandle>,
    pub session_topology: SessionTopologyStore,
    /// Mutable so the in-app Background Sessions commands can switch between inproc and a live
    /// daemon without restarting the GUI. Existing panes keep the backend they attached with.
    session_backend: std::sync::Arc<RwLock<SessionBackend>>,
    pub(crate) desktop_notifications: DesktopNotificationService,
}

impl AppServices {
    #[must_use]
    pub fn new(config: &AppConfig) -> Self {
        let history = HistoryService::open(config.ergonomics.history.clone());
        let filesystem = FileScanner::default();
        let workspace_search = WorkspaceSearchService;
        let context = ContextGateway::new(history.clone(), workspace_search.clone());
        let git = GitContextService::default();
        let git_review = GitReviewService::default();
        let ai = AiService::default();
        let paths = PathIntelligenceService::default();
        let shell_history = ShellHistoryService::default();
        let completion = CompletionBroker::new(history.clone(), filesystem.clone(), git.clone());
        let intent_tips = IntentTipService::global();
        let ssh = SshService::open(config.ssh.clone());
        let project_workspaces = ProjectWorkspaceService::open_default();
        #[cfg(feature = "skills")]
        let skills = SkillService::open(SkillServiceConfig {
            enabled: config.skills.enabled,
            catalog_url: (!config.skills.catalog_url.trim().is_empty())
                .then(|| config.skills.catalog_url.trim().to_owned()),
            catalog_cache_dir: config.skills.catalog_cache_dir.clone(),
            additional_roots: config.skills.additional_roots.clone(),
        });
        let session_topology = SessionTopologyStore::open_default();
        let session_backend =
            nexus_client::global().map_or(SessionBackend::InProc, SessionBackend::Daemon);
        let desktop_notifications = DesktopNotificationService::new();
        let mcp_runtime = match start_local_server(config.mcp.server.clone(), context.clone()) {
            Ok(runtime) => runtime,
            Err(error) => {
                tracing::warn!(%error, "read-only MCP server is unavailable");
                None
            }
        };
        Self {
            history,
            filesystem,
            workspace_search,
            context,
            git,
            git_review,
            ai,
            paths,
            shell_history,
            completion,
            intent_tips,
            ssh,
            project_workspaces,
            #[cfg(feature = "skills")]
            skills,
            mcp_runtime,
            session_topology,
            session_backend: std::sync::Arc::new(RwLock::new(session_backend)),
            desktop_notifications,
        }
    }

    /// Snapshot the backend for a new pane. Existing panes keep their own handles, so switching
    /// the backend never rewires a live session.
    #[must_use]
    pub fn session_backend(&self) -> SessionBackend {
        self.session_backend.read().clone()
    }

    pub fn set_session_backend(&self, backend: SessionBackend) {
        *self.session_backend.write() = backend;
    }

    #[must_use]
    pub fn daemon_client(&self) -> Option<nexus_client::DaemonClient> {
        self.session_backend.read().daemon().cloned()
    }
}
