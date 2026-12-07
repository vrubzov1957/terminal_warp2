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
            desktop_notifications,
        }
    }
}
