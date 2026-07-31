use nexus_domain::AppConfig;
use nexus_ergonomics::CompletionBroker;
use nexus_history::HistoryService;
use nexus_intelligence::{
    FileScanner, GitContextService, PathIntelligenceService, ShellHistoryService,
};
use nexus_project_workspace::ProjectWorkspaceService;
use nexus_ssh::SshService;

#[derive(Clone, Debug)]
pub struct AppServices {
    pub history: HistoryService,
    pub filesystem: FileScanner,
    pub git: GitContextService,
    pub paths: PathIntelligenceService,
    pub shell_history: ShellHistoryService,
    pub completion: CompletionBroker,
    pub ssh: SshService,
    pub project_workspaces: ProjectWorkspaceService,
}

impl AppServices {
    #[must_use]
    pub fn new(config: &AppConfig) -> Self {
        let history = HistoryService::open(config.ergonomics.history.clone());
        let filesystem = FileScanner::default();
        let git = GitContextService::default();
        let paths = PathIntelligenceService::default();
        let shell_history = ShellHistoryService::default();
        let completion = CompletionBroker::new(history.clone(), filesystem.clone(), git.clone());
        let ssh = SshService::open(config.ssh.clone());
        let project_workspaces = ProjectWorkspaceService::open_default();
        Self {
            history,
            filesystem,
            git,
            paths,
            shell_history,
            completion,
            ssh,
            project_workspaces,
        }
    }
}
