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
    /// A `nexus-daemon` on a remote host reached through the user's `ssh` tunnel. The protocol is
    /// identical; only the transport and the host inventory entry differ. The host id travels
    /// with the client so a dropped pane can find its host again and reconnect.
    Remote {
        host_id: String,
        client: nexus_client::DaemonClient,
    },
}

impl SessionBackend {
    #[must_use]
    pub fn daemon(&self) -> Option<&nexus_client::DaemonClient> {
        match self {
            Self::InProc => None,
            Self::Daemon(client) | Self::Remote { client, .. } => Some(client),
        }
    }

    #[must_use]
    pub fn is_daemon(&self) -> bool {
        !matches!(self, Self::InProc)
    }

    #[must_use]
    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Remote { .. })
    }

    #[must_use]
    pub fn remote_host_id(&self) -> Option<&str> {
        match self {
            Self::Remote { host_id, .. } => Some(host_id),
            Self::InProc | Self::Daemon(_) => None,
        }
    }
}

/// A workspace-owned alert requested by a pane or another service.
///
/// The pane owns the reconnect state machine, but the bottom-right toast surface belongs to the
/// workspace. This small message bus keeps that direction explicit instead of letting a pane
/// paint a second, competing alert.
#[derive(Clone, Debug)]
pub enum AppToast {
    Reconnecting {
        host_id: String,
        host_label: String,
        attempt: u32,
        attempts: u32,
    },
    GaveUp {
        host_id: String,
        host_label: String,
        pane_key: String,
        detail: String,
    },
    Restored {
        host_id: String,
    },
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
    /// Remote host inventory shared with the `nexus hosts` CLI.
    pub remote_hosts: nexus_client::RemoteHostStore,
    /// One tunnel/client per remote host id. A failed client is replaced on the next attempt.
    remote_clients: std::sync::Arc<
        parking_lot::Mutex<std::collections::HashMap<String, nexus_client::DaemonClient>>,
    >,
    /// One blocking connect lock per host. Several panes in the same session see `ReaderClosed`
    /// at once; without this they would race to start two ssh tunnels for one host.
    remote_connect_locks: std::sync::Arc<
        parking_lot::Mutex<
            std::collections::HashMap<String, std::sync::Arc<parking_lot::Mutex<()>>>,
        >,
    >,
    /// Workspace toast surface. `None` in headless tests or before the first window attaches.
    toast_tx: std::sync::Arc<parking_lot::Mutex<Option<flume::Sender<AppToast>>>>,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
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
        let remote_hosts = nexus_client::RemoteHostStore::open_default().unwrap_or_else(|error| {
            tracing::warn!(%error, "remote host inventory is unavailable");
            nexus_client::RemoteHostStore::at(nexus_domain::AppConfig::data_dir().map_or_else(
                |_| std::path::PathBuf::from("hosts.json"),
                |directory| directory.join("hosts.json"),
            ))
        });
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
            remote_hosts,
            remote_clients: std::sync::Arc::new(parking_lot::Mutex::new(
                std::collections::HashMap::new(),
            )),
            remote_connect_locks: std::sync::Arc::new(parking_lot::Mutex::new(
                std::collections::HashMap::new(),
            )),
            toast_tx: std::sync::Arc::new(parking_lot::Mutex::new(None)),
            desktop_notifications,
        }
    }

    /// Return a live remote client for `host`, opening a fresh `ssh -L` tunnel when the cached
    /// one is closed or dead. This blocks on ssh and must run off the UI thread.
    pub fn remote_client(
        &self,
        host: &nexus_client::RemoteHost,
    ) -> Result<nexus_client::DaemonClient, nexus_client::DaemonError> {
        let connect_lock = {
            let mut locks = self.remote_connect_locks.lock();
            std::sync::Arc::clone(
                locks
                    .entry(host.id.clone())
                    .or_insert_with(|| std::sync::Arc::new(parking_lot::Mutex::new(()))),
            )
        };
        // Held across ssh setup so only one tunnel per host can exist. The second caller then
        // finds the fresh client in `remote_clients` instead of starting another ssh.
        let _connect_guard = connect_lock.lock();
        if let Some(client) = self.remote_clients.lock().get(&host.id).cloned()
            && client.status().is_ok()
        {
            return Ok(client);
        }
        self.remote_clients.lock().remove(&host.id);
        let endpoint = host.endpoint().ok_or_else(|| {
            nexus_client::DaemonError::Unavailable(format!("host {} has no endpoint", host.label))
        })?;
        let client = nexus_client::connect_endpoint(endpoint, "nexus-terminal")?;
        self.remote_clients
            .lock()
            .insert(host.id.clone(), client.clone());
        Ok(client)
    }

    /// Forget a cached tunnel so the next attempt opens a new one.
    pub fn invalidate_remote(&self, host_id: &str) {
        self.remote_clients.lock().remove(host_id);
    }

    /// Connect the workspace's bottom-right toast surface to pane notifications.
    pub fn install_toast_sender(&self, sender: flume::Sender<AppToast>) {
        *self.toast_tx.lock() = Some(sender);
    }

    /// Best-effort alert: a pane must never block on the UI surface, and a headless test simply
    /// has nowhere to show it.
    pub fn emit_toast(&self, toast: AppToast) {
        if let Some(sender) = self.toast_tx.lock().as_ref() {
            let _ = sender.try_send(toast);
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
