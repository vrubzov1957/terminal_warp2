use crate::{PaneView, actions::*, services::AppServices, theme::Palette};
use gpui::{
    Context, Entity, IntoElement, Render, SharedString, Task, Window, WindowControlArea, div,
    prelude::*, px,
};
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement;
use nexus_domain::{AppConfig, SessionStatus, TabId};
use nexus_history::HistoryClearScope;
use nexus_session::{IntegrationInstaller, IntegrationPlan};
use nexus_ssh::{
    AuthPrompt, AuthPromptKind, ConnectionStatus, RemotePath, SshEvent, SshHost, SshHostDraft,
    SshHostId, TransferId, TransferRequest, TransferSnapshot, session_command,
};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkspaceScreen {
    Terminal,
    Settings,
}

struct Tab {
    id: TabId,
    pane: Entity<PaneView>,
    pinned: bool,
    ssh_host_id: Option<SshHostId>,
}

#[derive(Clone, Debug)]
struct ClosedTab {
    title: String,
    pinned: bool,
}

pub struct WorkspaceView {
    config: AppConfig,
    services: Arc<AppServices>,
    tabs: Vec<Tab>,
    active_tab: usize,
    recently_closed: VecDeque<ClosedTab>,
    screen: WorkspaceScreen,
    menu_open: bool,
    settings_search: Entity<InputState>,
    settings_notice: Option<String>,
    pending_integration_plan: Option<IntegrationPlan>,
    history_clear_pending: bool,
    close_confirmation: Option<usize>,
    ssh_panel_open: bool,
    ssh_hosts: Vec<SshHost>,
    ssh_status: HashMap<SshHostId, ConnectionStatus>,
    ssh_status_detail: HashMap<SshHostId, String>,
    ssh_filter: Entity<InputState>,
    ssh_form_open: bool,
    ssh_label: Entity<InputState>,
    ssh_hostname: Entity<InputState>,
    ssh_port: Entity<InputState>,
    ssh_username: Entity<InputState>,
    ssh_auth_prompt: Option<AuthPrompt>,
    ssh_auth_response: Entity<InputState>,
    ssh_remember_password: bool,
    ssh_connecting: Option<SshHostId>,
    transfers: HashMap<TransferId, TransferSnapshot>,
    remote_browser_host: Option<SshHostId>,
    remote_browser_path: Option<RemotePath>,
    remote_entries: Vec<nexus_ssh::RemoteEntry>,
    remote_history: Vec<RemotePath>,
    remote_history_index: Option<usize>,
    remote_browser_loading: bool,
    remote_browser_error: Option<String>,
    remote_browser_generation: u64,
    _tasks: Vec<Task<()>>,
}

impl std::fmt::Debug for WorkspaceView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceView")
            .field("tab_count", &self.tabs.len())
            .field("active_tab", &self.active_tab)
            .field("recently_closed_count", &self.recently_closed.len())
            .field("screen", &self.screen)
            .field("menu_open", &self.menu_open)
            .field(
                "integration_plan_pending",
                &self.pending_integration_plan.is_some(),
            )
            .field("history_clear_pending", &self.history_clear_pending)
            .field("close_confirmation", &self.close_confirmation)
            .finish_non_exhaustive()
    }
}

impl WorkspaceView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = AppConfig::load_or_default().unwrap_or_else(|error| {
            tracing::warn!(%error, "using default configuration");
            AppConfig::default()
        });
        Self::new_with_config(window, cx, config)
    }

    pub fn new_with_config(window: &mut Window, cx: &mut Context<Self>, config: AppConfig) -> Self {
        let services = Arc::new(AppServices::new(&config));
        let pane = cx.new(|cx| PaneView::new(window, cx, config.clone(), Arc::clone(&services)));
        let settings_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search settings")
                .clean_on_escape()
        });
        let ssh_filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search hosts")
                .clean_on_escape()
        });
        let ssh_label = cx.new(|cx| InputState::new(window, cx).placeholder("Production API"));
        let ssh_hostname =
            cx.new(|cx| InputState::new(window, cx).placeholder("server.example.com"));
        let ssh_port = cx.new(|cx| InputState::new(window, cx).placeholder("22"));
        let ssh_username = cx.new(|cx| InputState::new(window, cx).placeholder("deploy"));
        let ssh_auth_response = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Authentication response")
                .masked(true)
                .clean_on_escape()
        });
        let mut view = Self {
            config,
            services: Arc::clone(&services),
            tabs: vec![Tab {
                id: TabId::new(),
                pane,
                pinned: false,
                ssh_host_id: None,
            }],
            active_tab: 0,
            recently_closed: VecDeque::with_capacity(20),
            screen: WorkspaceScreen::Terminal,
            menu_open: false,
            settings_search,
            settings_notice: None,
            pending_integration_plan: None,
            history_clear_pending: false,
            close_confirmation: None,
            ssh_panel_open: false,
            ssh_hosts: Vec::new(),
            ssh_status: HashMap::new(),
            ssh_status_detail: HashMap::new(),
            ssh_filter,
            ssh_form_open: false,
            ssh_label,
            ssh_hostname,
            ssh_port,
            ssh_username,
            ssh_auth_prompt: None,
            ssh_auth_response,
            ssh_remember_password: false,
            ssh_connecting: None,
            transfers: HashMap::new(),
            remote_browser_host: None,
            remote_browser_path: None,
            remote_entries: Vec::new(),
            remote_history: Vec::new(),
            remote_history_index: None,
            remote_browser_loading: false,
            remote_browser_error: None,
            remote_browser_generation: 0,
            _tasks: Vec::new(),
        };

        let events = services.ssh.events();
        let event_task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv_async().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        this.handle_ssh_event(event, window, cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        view._tasks.push(event_task);

        if let Ok(hosts) = services.ssh.list_hosts() {
            let host_task = cx.spawn_in(window, async move |this, cx| {
                if let Ok(result) = hosts.recv_async().await {
                    let _ = this.update_in(cx, |this, _, cx| {
                        match result {
                            Ok(hosts) => this.ssh_hosts = hosts,
                            Err(error) => this.settings_notice = Some(error.to_string()),
                        }
                        cx.notify();
                    });
                }
            });
            view._tasks.push(host_task);
        }
        view
    }

    fn create_tab(
        &mut self,
        index: usize,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane =
            cx.new(|cx| PaneView::new(window, cx, self.config.clone(), Arc::clone(&self.services)));
        let index = index.min(self.tabs.len());
        self.tabs.insert(
            index,
            Tab {
                id: TabId::new(),
                pane,
                pinned,
                ssh_host_id: None,
            },
        );
        self.active_tab = index;
        self.screen = WorkspaceScreen::Terminal;
        self.menu_open = false;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn create_ssh_tab(
        &mut self,
        host_id: SshHostId,
        spec: nexus_ssh::SshTerminalSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let command = session_command(&spec);
        let pane = cx.new(|cx| {
            PaneView::new_ssh(
                window,
                cx,
                self.config.clone(),
                Arc::clone(&self.services),
                command,
            )
        });
        self.tabs.push(Tab {
            id: TabId::new(),
            pane,
            pinned: false,
            ssh_host_id: Some(host_id),
        });
        self.active_tab = self.tabs.len().saturating_sub(1);
        self.screen = WorkspaceScreen::Terminal;
        self.ssh_connecting = None;
        self.ssh_status.insert(host_id, ConnectionStatus::Connected);
        self.ssh_status_detail.remove(&host_id);
        self.focus_active(window, cx);
        cx.notify();
    }

    fn toggle_ssh_manager_action(
        &mut self,
        _: &ToggleSshManager,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ssh_panel_open = !self.ssh_panel_open;
        self.screen = WorkspaceScreen::Terminal;
        self.menu_open = false;
        cx.notify();
    }

    fn connect_ssh_host(
        &mut self,
        host_id: SshHostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ssh_connecting.is_some() {
            return;
        }
        self.ssh_connecting = Some(host_id);
        self.ssh_status
            .insert(host_id, ConnectionStatus::Authenticating);
        self.ssh_status_detail.remove(&host_id);
        let receiver = match self.services.ssh.open_terminal(host_id) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.ssh_connecting = None;
                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
                self.ssh_status_detail.insert(host_id, error.to_string());
                self.settings_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(Ok(spec)) => this.create_ssh_tab(host_id, spec, window, cx),
                Ok(Err(error)) => {
                    let detail = error.to_string();
                    this.ssh_connecting = None;
                    this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                    this.ssh_status_detail.insert(host_id, detail.clone());
                    this.settings_notice = Some(detail);
                    cx.notify();
                }
                Err(_) => {
                    let detail = "SSH service stopped before returning a connection".to_owned();
                    this.ssh_connecting = None;
                    this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                    this.ssh_status_detail.insert(host_id, detail.clone());
                    this.settings_notice = Some(detail);
                    cx.notify();
                }
            });
        });
        self._tasks.push(task);
    }

    fn disconnect_ssh_host(
        &mut self,
        host_id: SshHostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ssh_status.insert(host_id, ConnectionStatus::Closing);
        self.ssh_status_detail.remove(&host_id);
        let receiver = match self.services.ssh.disconnect(host_id) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
                self.ssh_status_detail.insert(host_id, error.to_string());
                self.settings_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _window, cx| {
                match result {
                    Ok(Ok(_)) => {
                        this.ssh_status.insert(host_id, ConnectionStatus::Offline);
                        this.ssh_status_detail.remove(&host_id);
                    }
                    Ok(Err(error)) => {
                        let detail = error.to_string();
                        this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                        this.ssh_status_detail.insert(host_id, detail.clone());
                        this.settings_notice = Some(detail);
                    }
                    Err(_) => {
                        let detail = "SSH service stopped before disconnect completed".to_owned();
                        this.ssh_status.insert(host_id, ConnectionStatus::Failed);
                        this.ssh_status_detail.insert(host_id, detail.clone());
                        this.settings_notice = Some(detail);
                    }
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    fn save_ssh_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let label = self.ssh_label.read(cx).value().trim().to_owned();
        let hostname = self.ssh_hostname.read(cx).value().trim().to_owned();
        let username = self.ssh_username.read(cx).value().trim().to_owned();
        let port_text = self.ssh_port.read(cx).value().trim().to_owned();
        let port = if port_text.is_empty() {
            22
        } else {
            match port_text.parse::<u16>() {
                Ok(port) if port != 0 => port,
                _ => {
                    self.settings_notice =
                        Some("SSH port must be an integer from 1 to 65535.".to_owned());
                    cx.notify();
                    return;
                }
            }
        };
        let draft = SshHostDraft {
            label,
            hostname,
            username,
            port,
            ..SshHostDraft::default()
        };
        let receiver = match self.services.ssh.save_host(draft) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.settings_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(result) = receiver.recv_async().await {
                let _ = this.update_in(cx, |this, window, cx| match result {
                    Ok(host) => {
                        this.ssh_form_open = false;
                        this.ssh_hosts.retain(|item| item.id != host.id);
                        this.ssh_hosts.push(host.clone());
                        this.ssh_hosts
                            .sort_by(|left, right| left.label.cmp(&right.label));
                        clear_input(&this.ssh_label, window, cx);
                        clear_input(&this.ssh_hostname, window, cx);
                        clear_input(&this.ssh_port, window, cx);
                        clear_input(&this.ssh_username, window, cx);
                        this.settings_notice = Some("SSH host saved locally.".to_owned());
                        cx.notify();
                    }
                    Err(error) => {
                        this.settings_notice = Some(error.to_string());
                        cx.notify();
                    }
                });
            }
        });
        self._tasks.push(task);
    }

    fn import_ssh_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".ssh/config");
        let receiver = match self.services.ssh.import_ssh_config(path) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.settings_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(result) = receiver.recv_async().await {
                let _ = this.update_in(cx, |this, _, cx| {
                    this.settings_notice = Some(match result {
                        Ok(0) => "No new concrete aliases were found in ~/.ssh/config.".to_owned(),
                        Ok(count) => format!("Imported {count} SSH config aliases."),
                        Err(error) => error.to_string(),
                    });
                    cx.notify();
                });
            }
        });
        self._tasks.push(task);
    }

    fn answer_ssh_prompt(&mut self, accepted: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.ssh_auth_prompt.take() else {
            return;
        };
        let response = if accepted {
            if prompt.kind == AuthPromptKind::HostKeyConfirmation {
                Some("yes".to_owned())
            } else {
                Some(self.ssh_auth_response.read(cx).value().to_string())
            }
        } else {
            None
        };
        let _ = self.services.ssh.respond_to_prompt(
            prompt.id,
            response,
            self.ssh_remember_password && prompt.kind == AuthPromptKind::Password,
        );
        clear_input(&self.ssh_auth_response, window, cx);
        self.ssh_remember_password = false;
        cx.notify();
    }

    fn browse_remote_home(
        &mut self,
        host_id: SshHostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remote_history.clear();
        self.remote_history_index = None;
        self.browse_remote_path(host_id, RemotePath::home(), window, cx);
    }

    fn browse_remote_path(
        &mut self,
        host_id: SshHostId,
        path: RemotePath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remote_browser_host != Some(host_id) {
            self.remote_history.clear();
            self.remote_history_index = None;
        }
        if self
            .remote_history_index
            .and_then(|index| self.remote_history.get(index))
            != Some(&path)
        {
            let keep = self.remote_history_index.map_or(0, |index| index + 1);
            self.remote_history.truncate(keep);
            self.remote_history.push(path.clone());
            const MAX_REMOTE_HISTORY: usize = 128;
            if self.remote_history.len() > MAX_REMOTE_HISTORY {
                let remove = self.remote_history.len() - MAX_REMOTE_HISTORY;
                self.remote_history.drain(..remove);
            }
            self.remote_history_index = Some(self.remote_history.len() - 1);
        }
        self.load_remote_path(host_id, path, window, cx);
    }

    fn load_remote_path(
        &mut self,
        host_id: SshHostId,
        path: RemotePath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let requested_path = path.clone();
        self.remote_browser_generation = self.remote_browser_generation.wrapping_add(1);
        let request_generation = self.remote_browser_generation;
        self.remote_browser_host = Some(host_id);
        self.remote_browser_path = Some(path.clone());
        self.remote_browser_loading = true;
        self.remote_browser_error = None;
        self.remote_entries.clear();

        let receiver = match self.services.ssh.list_directory(host_id, path) {
            Ok(receiver) => receiver,
            Err(error) => {
                self.remote_browser_loading = false;
                self.remote_browser_error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.remote_browser_generation != request_generation
                    || this.remote_browser_host != Some(host_id)
                    || this.remote_browser_path.as_ref() != Some(&requested_path)
                {
                    return;
                }
                match result {
                    Ok(Ok(entries)) => {
                        // Apply the generation-bound direct response. The broadcast event
                        // channel is bounded and may drop non-critical duplicates, so it must not
                        // own the browser loading lifecycle.
                        this.remote_entries = entries;
                        this.remote_browser_loading = false;
                        this.remote_browser_error = None;
                    }
                    Ok(Err(error)) => {
                        this.remote_browser_loading = false;
                        this.remote_browser_error = Some(error.to_string());
                    }
                    Err(error) => {
                        this.remote_browser_loading = false;
                        this.remote_browser_error = Some(format!(
                            "SFTP directory request ended before a result was returned: {error}"
                        ));
                    }
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
        cx.notify();
    }

    fn browse_remote_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host_id) = self.remote_browser_host else {
            return;
        };
        let Some(index) = self.remote_history_index.filter(|index| *index > 0) else {
            return;
        };
        let next = index - 1;
        let Some(path) = self.remote_history.get(next).cloned() else {
            return;
        };
        self.remote_history_index = Some(next);
        self.load_remote_path(host_id, path, window, cx);
    }

    fn browse_remote_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host_id) = self.remote_browser_host else {
            return;
        };
        let Some(index) = self.remote_history_index else {
            return;
        };
        let next = index + 1;
        let Some(path) = self.remote_history.get(next).cloned() else {
            return;
        };
        self.remote_history_index = Some(next);
        self.load_remote_path(host_id, path, window, cx);
    }

    fn refresh_remote_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(host_id), Some(path)) =
            (self.remote_browser_host, self.remote_browser_path.clone())
        else {
            return;
        };
        self.load_remote_path(host_id, path, window, cx);
    }

    fn download_remote_file(
        &mut self,
        host_id: SshHostId,
        remote_path: RemotePath,
        file_name: String,
        cx: &mut Context<Self>,
    ) {
        let downloads = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Downloads");
        let local_path = downloads.join(file_name);
        match self.services.ssh.start_transfer(TransferRequest::download(
            host_id,
            remote_path,
            local_path.clone(),
        )) {
            Ok(_) => {
                self.settings_notice =
                    Some(format!("Download queued for {}.", local_path.display()));
            }
            Err(error) => self.settings_notice = Some(error.to_string()),
        }
        cx.notify();
    }

    fn upload_to_active_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host_id) = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.ssh_host_id)
        else {
            self.settings_notice = Some("Open an SSH tab before uploading a file.".to_owned());
            cx.notify();
            return;
        };
        let (sender, receiver) = flume::bounded(1);
        std::thread::Builder::new()
            .name("nexus-file-dialog".to_owned())
            .spawn(move || {
                let selected = choose_local_file();
                let _ = sender.send(selected);
            })
            .ok();
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(local_path)) = receiver.recv_async().await {
                let _ = this.update_in(cx, |this, _, cx| {
                    let file_name = local_path
                        .file_name()
                        .map(|value| value.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "upload".to_owned());
                    let destination_directory = if this.remote_browser_host == Some(host_id) {
                        this.remote_browser_path
                            .clone()
                            .unwrap_or_else(RemotePath::home)
                    } else {
                        RemotePath::home()
                    };
                    let remote_path = destination_directory.join(&file_name);
                    match remote_path.and_then(|remote_path| {
                        this.services
                            .ssh
                            .start_transfer(TransferRequest::upload(
                                host_id,
                                local_path,
                                remote_path,
                            ))
                            .map_err(|error| error.to_string())
                    }) {
                        Ok(_) => {
                            this.settings_notice =
                                Some(format!("Upload queued for {destination_directory}."));
                        }
                        Err(error) => this.settings_notice = Some(error),
                    }
                    cx.notify();
                });
            }
        });
        self._tasks.push(task);
    }

    fn handle_ssh_event(&mut self, event: SshEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SshEvent::HostsChanged(hosts) => self.ssh_hosts = hosts,
            SshEvent::ConnectionStatus {
                host_id,
                status,
                detail,
                ..
            } => {
                self.ssh_status.insert(host_id, status);
                if let Some(detail) = detail {
                    self.ssh_status_detail.insert(host_id, detail.clone());
                    self.settings_notice = Some(detail);
                } else if matches!(
                    status,
                    ConnectionStatus::Connected | ConnectionStatus::Offline
                ) {
                    self.ssh_status_detail.remove(&host_id);
                }
            }
            SshEvent::AuthenticationPrompt(prompt) => {
                self.ssh_auth_prompt = Some(prompt);
                self.ssh_auth_response
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            SshEvent::AuthenticationCancelled { host_id } => {
                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
                self.ssh_status_detail
                    .insert(host_id, "Authentication was cancelled".to_owned());
            }
            SshEvent::RemoteDirectory { .. } => {
                // Directory contents are applied through the generation-bound request/reply
                // channel in `load_remote_path`. The broadcast event remains available for
                // observers, but must not bypass stale-response protection in this view.
            }
            SshEvent::TransferUpdated(snapshot) => {
                self.transfers.insert(snapshot.id, snapshot);
            }
            SshEvent::ForwardStatus { detail, .. } => {
                if let Some(detail) = detail {
                    self.settings_notice = Some(detail);
                }
            }
            SshEvent::Warning(message) => self.settings_notice = Some(message),
        }
    }

    fn new_tab_action(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.tabs.len();
        self.create_tab(index, false, window, cx);
    }

    fn close_tab_action(&mut self, _: &CloseTab, _window: &mut Window, cx: &mut Context<Self>) {
        self.request_close_active(cx);
    }

    fn request_close_active(&mut self, cx: &mut Context<Self>) {
        self.request_close_at(self.active_tab, cx);
    }

    fn request_close_at(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if tab.pane.read(cx).requires_close_confirmation() {
            self.close_confirmation = Some(index);
            cx.notify();
            return;
        }
        self.close_tab_at(index, cx);
    }

    fn close_tab_at(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.tabs.is_empty() || index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        let title = tab.pane.read(cx).title();
        tab.pane.update(cx, |pane, _| pane.terminate_session());
        self.recently_closed.push_front(ClosedTab {
            title,
            pinned: tab.pinned,
        });
        self.recently_closed.truncate(20);
        self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
        self.close_confirmation = None;
        cx.notify();
    }

    fn reopen_closed_tab(
        &mut self,
        _: &ReopenClosedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(closed) = self.recently_closed.pop_front() else {
            self.settings_notice = Some("No recently closed tab is available.".to_owned());
            cx.notify();
            return;
        };
        self.create_tab(self.tabs.len(), closed.pinned, window, cx);
        self.settings_notice = Some(format!(
            "Reopened “{}” as a new shell session; the previous process was not restored.",
            closed.title
        ));
    }

    fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.active_tab = (self.active_tab + 1) % self.tabs.len();
            self.screen = WorkspaceScreen::Terminal;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    fn previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.active_tab = self
                .active_tab
                .checked_sub(1)
                .unwrap_or(self.tabs.len() - 1);
            self.screen = WorkspaceScreen::Terminal;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    fn duplicate_tab(&mut self, _: &DuplicateTab, window: &mut Window, cx: &mut Context<Self>) {
        let pinned = self.tabs.get(self.active_tab).is_some_and(|tab| tab.pinned);
        self.create_tab(self.active_tab.saturating_add(1), pinned, window, cx);
    }

    fn toggle_pin_tab(&mut self, _: &TogglePinTab, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.pinned = !tab.pinned;
            cx.notify();
        }
    }

    fn move_tab_left(&mut self, _: &MoveTabLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab > 0 {
            self.tabs.swap(self.active_tab, self.active_tab - 1);
            self.active_tab -= 1;
            cx.notify();
        }
    }

    fn move_tab_right(&mut self, _: &MoveTabRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab + 1 < self.tabs.len() {
            self.tabs.swap(self.active_tab, self.active_tab + 1);
            self.active_tab += 1;
            cx.notify();
        }
    }

    fn open_settings_action(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(cx);
    }

    fn clear_visual_history(
        &mut self,
        _: &ClearVisualHistory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.pane
                .update(cx, |pane, cx| pane.clear_visual_history(cx));
        }
    }

    fn previous_block(&mut self, _: &PreviousBlock, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.pane
                .update(cx, |pane, cx| pane.navigate_block(true, cx));
        }
    }

    fn next_block(&mut self, _: &NextBlock, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.pane
                .update(cx, |pane, cx| pane.navigate_block(false, cx));
        }
    }

    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.pane
                .update(cx, |pane, cx| pane.focus_prompt(window, cx));
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.screen = WorkspaceScreen::Settings;
        self.menu_open = false;
        cx.notify();
    }

    fn show_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = WorkspaceScreen::Terminal;
        self.menu_open = false;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn install_shell_integration(&mut self, cx: &mut Context<Self>) {
        let installer = IntegrationInstaller;
        if let Some(plan) = self.pending_integration_plan.take() {
            self.settings_notice = Some(match installer.install(&plan) {
                Ok(result) if result.changed => format!(
                    "Installed shell integration in {}. Open a new tab to activate it.",
                    result.rc_path.display()
                ),
                Ok(result) => format!(
                    "Shell integration is already current in {}.",
                    result.rc_path.display()
                ),
                Err(error) => format!("Shell integration was not installed: {error}"),
            });
            cx.notify();
            return;
        }

        self.settings_notice = Some(match installer.plan_for_current_shell() {
            Ok(plan) if plan.already_installed => format!(
                "Shell integration is current in {}. The local script and source block match the bundled version.",
                plan.rc_path.display()
            ),
            Ok(plan) => {
                let message = format!(
                    "Review the exact change below, then press Confirm installation. Nothing has been written yet.\nRC file: {}\nScript: {}\n{}",
                    plan.rc_path.display(),
                    plan.script_path.display(),
                    plan.preview_diff
                );
                self.pending_integration_plan = Some(plan);
                message
            }
            Err(error) => format!("Shell integration plan failed: {error}"),
        });
        cx.notify();
    }

    fn cancel_shell_integration(&mut self, cx: &mut Context<Self>) {
        self.pending_integration_plan = None;
        self.settings_notice =
            Some("Shell integration change cancelled; no files were modified.".to_owned());
        cx.notify();
    }

    fn uninstall_shell_integration(&mut self, cx: &mut Context<Self>) {
        let installer = IntegrationInstaller;
        self.pending_integration_plan = None;
        self.settings_notice = Some(match installer.plan_for_current_shell() {
            Ok(plan) => match installer.uninstall(plan.shell) {
                Ok(true) => format!(
                    "Removed the Nexus source block from {}. Existing shell sessions are unchanged.",
                    plan.rc_path.display()
                ),
                Ok(false) => format!(
                    "No Nexus source block was found in {}.",
                    plan.rc_path.display()
                ),
                Err(error) => format!("Shell integration was not removed: {error}"),
            },
            Err(error) => format!("Shell integration uninstall plan failed: {error}"),
        });
        cx.notify();
    }

    fn clear_history_all(&mut self, cx: &mut Context<Self>) {
        if !self.history_clear_pending {
            self.history_clear_pending = true;
            self.settings_notice = Some(
                "This deletes all command-history metadata from the local database and hot cache. Press Clear all history again to confirm.".to_owned(),
            );
            cx.notify();
            return;
        }
        self.history_clear_pending = false;
        self.settings_notice = Some(
            match self.services.history.clear_scope(HistoryClearScope::All) {
                Ok(()) => "All local command-history metadata was cleared.".to_owned(),
                Err(error) => format!("History could not be cleared: {error}"),
            },
        );
        cx.notify();
    }

    fn clear_history_current_directory(&mut self, cx: &mut Context<Self>) {
        self.history_clear_pending = false;
        let cwd = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.pane.read(cx).current_cwd());
        self.settings_notice = Some(match cwd {
            Some(cwd) => match self
                .services
                .history
                .clear_scope(HistoryClearScope::CurrentDirectory(cwd.clone()))
            {
                Ok(()) => format!("Cleared history recorded for {}.", cwd.display()),
                Err(error) => format!("Directory history could not be cleared: {error}"),
            },
            None => "The active tab has no known local working directory.".to_owned(),
        });
        cx.notify();
    }

    fn clear_history_repository(&mut self, cx: &mut Context<Self>) {
        self.history_clear_pending = false;
        let root = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.pane.read(cx).current_git_root());
        self.settings_notice = Some(match root {
            Some(root) => match self
                .services
                .history
                .clear_scope(HistoryClearScope::Repository(root.clone()))
            {
                Ok(()) => format!(
                    "Cleared history recorded for repository {}.",
                    root.display()
                ),
                Err(error) => format!("Repository history could not be cleared: {error}"),
            },
            None => "The active tab has no detected Git repository.".to_owned(),
        });
        cx.notify();
    }

    fn save_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_notice = Some(match self.config.clone().validated() {
            Ok(value) => match value.save() {
                Ok(path) => {
                    self.config = value.clone();
                    let panes = self
                        .tabs
                        .iter()
                        .map(|tab| tab.pane.clone())
                        .collect::<Vec<_>>();
                    for pane in panes {
                        pane.update(cx, |pane, cx| {
                            pane.apply_config(value.clone(), window, cx);
                        });
                    }
                    format!(
                        "Saved settings to {} and applied prompt/UI settings to open tabs.",
                        path.display()
                    )
                }
                Err(error) => format!("Failed to save settings: {error}"),
            },
            Err(error) => format!("Settings were rejected: {error}"),
        });
        cx.notify();
    }

    fn render_ssh_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.ssh_filter.read(cx).value().to_lowercase();
        let hosts = self
            .ssh_hosts
            .iter()
            .filter(|host| {
                query.is_empty()
                    || host.label.to_lowercase().contains(&query)
                    || host.display_address().to_lowercase().contains(&query)
                    || host
                        .tags
                        .iter()
                        .any(|tag| tag.to_lowercase().contains(&query))
            })
            .cloned()
            .collect::<Vec<_>>();
        let remote_entries = self.remote_entries.clone();
        let remote_path = self.remote_browser_path.clone();
        let remote_browser_host = self.remote_browser_host;
        let remote_browser_loading = self.remote_browser_loading;
        let remote_browser_error = self.remote_browser_error.clone();
        let remote_host_title = remote_browser_host.and_then(|host_id| {
            self.ssh_hosts
                .iter()
                .find(|host| host.id == host_id)
                .map(|host| format!("{} · {}", host.label, host.display_address()))
        });
        let remote_can_back = self.remote_history_index.is_some_and(|index| index > 0);
        let remote_can_forward = self
            .remote_history_index
            .is_some_and(|index| index + 1 < self.remote_history.len());
        let active_is_remote = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.ssh_host_id.is_some());
        let transfers = self.transfers.values().cloned().collect::<Vec<_>>();

        div()
            .flex()
            .flex_col()
            .w(px(320.0))
            .min_h_0()
            .border_l_1()
            .border_color(Palette::border())
            .bg(Palette::surface_muted())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_3()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(Palette::foreground())
                            .child("SSH Manager"),
                    )
                    .child(
                        div()
                            .id("close-ssh-panel")
                            .cursor_pointer()
                            .rounded_md()
                            .px_2()
                            .py_1()
                            .text_color(Palette::muted())
                            .hover(|this| this.bg(Palette::surface_raised()))
                            .child("×")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ssh_panel_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .mx_3()
                    .rounded_md()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::background())
                    .px_2()
                    .py_1()
                    .child(Input::new(&self.ssh_filter).appearance(false)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_3()
                    .child(sidebar_button(
                        "add-ssh-host",
                        if self.ssh_form_open { "Cancel" } else { "+ Host" },
                        cx.listener(|this, _, _, cx| {
                            this.ssh_form_open = !this.ssh_form_open;
                            cx.notify();
                        }),
                    ))
                    .child(sidebar_button(
                        "import-ssh-config",
                        "Import config",
                        cx.listener(|this, _, window, cx| {
                            this.import_ssh_config(window, cx);
                        }),
                    ))
                    .when(active_is_remote, |this| {
                        this.child(sidebar_button(
                            "upload-active-ssh",
                            "Upload…",
                            cx.listener(|this, _, window, cx| {
                                this.upload_to_active_host(window, cx);
                            }),
                        ))
                    }),
            )
            .when(self.ssh_form_open, |this| {
                this.child(
                    div()
                        .mx_3()
                        .mb_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::background())
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(form_input("Label", &self.ssh_label))
                        .child(form_input("Hostname", &self.ssh_hostname))
                        .child(form_input("Port", &self.ssh_port))
                        .child(form_input("Username", &self.ssh_username))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .child(sidebar_button(
                                    "save-ssh-host",
                                    "Save host",
                                    cx.listener(|this, _, window, cx| {
                                        this.save_ssh_host(window, cx);
                                    }),
                                )),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .when_some(remote_path, |this, path| {
                        let path_label = ellipsize_middle(&remote_path_display(&path), 42);
                        let parent = path.parent();
                        this.child(
                            div()
                                .mx_3()
                                .mb_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::background())
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px_3()
                                        .py_2()
                                        .border_b_1()
                                        .border_color(Palette::border())
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(Palette::foreground())
                                                        .child(
                                                            remote_host_title.unwrap_or_else(|| {
                                                                "Remote server".to_owned()
                                                            }),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .mt_1()
                                                        .text_size(px(9.0))
                                                        .text_color(Palette::faint())
                                                        .child("SFTP browser"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("close-remote-browser")
                                                .cursor_pointer()
                                                .rounded_md()
                                                .px_2()
                                                .py_1()
                                                .text_size(px(10.0))
                                                .text_color(Palette::accent())
                                                .hover(|this| this.bg(Palette::surface_raised()))
                                                .child("Hosts")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.remote_browser_host = None;
                                                    this.remote_browser_path = None;
                                                    this.remote_entries.clear();
                                                    this.remote_history.clear();
                                                    this.remote_history_index = None;
                                                    this.remote_browser_loading = false;
                                                    this.remote_browser_error = None;
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_2()
                                        .border_b_1()
                                        .border_color(Palette::border())
                                        .child(remote_nav_button(
                                            "remote-back",
                                            "‹",
                                            remote_can_back,
                                            cx.listener(|this, _, window, cx| {
                                                this.browse_remote_back(window, cx);
                                            }),
                                        ))
                                        .child(remote_nav_button(
                                            "remote-forward",
                                            "›",
                                            remote_can_forward,
                                            cx.listener(|this, _, window, cx| {
                                                this.browse_remote_forward(window, cx);
                                            }),
                                        ))
                                        .child(remote_nav_button(
                                            "remote-up",
                                            "↑",
                                            parent.is_some(),
                                            cx.listener(move |this, _, window, cx| {
                                                if let (Some(host_id), Some(parent)) =
                                                    (remote_browser_host, parent.clone())
                                                {
                                                    this.browse_remote_path(
                                                        host_id, parent, window, cx,
                                                    );
                                                }
                                            }),
                                        ))
                                        .child(remote_nav_button(
                                            "remote-refresh",
                                            "↻",
                                            !remote_browser_loading,
                                            cx.listener(|this, _, window, cx| {
                                                this.refresh_remote_browser(window, cx);
                                            }),
                                        ))
                                        .child(
                                            div()
                                                .ml_1()
                                                .flex_1()
                                                .min_w_0()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(Palette::border())
                                                .bg(Palette::surface_muted())
                                                .px_2()
                                                .py_1()
                                                .text_size(px(9.5))
                                                .text_color(Palette::muted())
                                                .child(path_label),
                                        ),
                                )
                                .when(remote_browser_loading, |this| {
                                    this.child(
                                        div()
                                            .px_3()
                                            .py_3()
                                            .text_size(px(10.0))
                                            .text_color(Palette::accent())
                                            .child("Loading directory…"),
                                    )
                                })
                                .when_some(remote_browser_error, |this, error| {
                                    this.child(
                                        div()
                                            .mx_2()
                                            .my_2()
                                            .rounded_md()
                                            .bg(Palette::surface_muted())
                                            .border_1()
                                            .border_color(Palette::danger())
                                            .px_2()
                                            .py_2()
                                            .text_size(px(9.5))
                                            .text_color(Palette::danger())
                                            .child(error),
                                    )
                                })
                                .when(!remote_browser_loading && remote_entries.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .px_3()
                                            .py_4()
                                            .text_size(px(10.0))
                                            .text_color(Palette::faint())
                                            .child("This directory is empty"),
                                    )
                                })
                                .children(
                                    remote_entries.into_iter().enumerate().map(
                                        |(index, entry)| {
                                            let kind = entry.kind;
                                            let operable = entry.operable;
                                            let browse_path = entry.path.clone();
                                            let download_path = entry.path.clone();
                                            let download_name = entry.name.clone();
                                            let display_name = entry.name.clone();
                                            let size = entry.metadata.size.map(format_bytes);
                                            let icon = match kind {
                                                nexus_ssh::RemoteFileKind::Directory => "▸",
                                                nexus_ssh::RemoteFileKind::Symlink => "↗",
                                                nexus_ssh::RemoteFileKind::File => "▤",
                                                nexus_ssh::RemoteFileKind::Other => "·",
                                            };

                                            div()
                                                .id(("remote-entry", index))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .px_2()
                                                .py_2()
                                                .border_b_1()
                                                .border_color(Palette::border())
                                                .hover(|this| this.bg(Palette::surface()))
                                                .child(
                                                    div()
                                                        .id(("remote-entry-name", index))
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .min_w_0()
                                                        .when(
                                                            operable
                                                                && kind
                                                                    == nexus_ssh::RemoteFileKind::Directory,
                                                            |this| this.cursor_pointer(),
                                                        )
                                                        .text_size(px(10.5))
                                                        .text_color(if operable {
                                                            Palette::foreground()
                                                        } else {
                                                            Palette::faint()
                                                        })
                                                        .child(icon)
                                                        .child(display_name)
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                if !operable {
                                                                    this.settings_notice = Some(
                                                                        "This remote filename is not a safe UTF-8 path component; it is read-only to avoid addressing the wrong remote object."
                                                                            .to_owned(),
                                                                    );
                                                                    cx.notify();
                                                                    return;
                                                                }
                                                                if kind
                                                                    == nexus_ssh::RemoteFileKind::Directory
                                                                {
                                                                    if let Some(host_id) =
                                                                        remote_browser_host
                                                                    {
                                                                        this.browse_remote_path(
                                                                            host_id,
                                                                            browse_path.clone(),
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    }
                                                                }
                                                            },
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .when_some(size, |this, size| {
                                                            this.child(
                                                                div()
                                                                    .text_size(px(8.5))
                                                                    .text_color(Palette::faint())
                                                                    .child(size),
                                                            )
                                                        })
                                                        .when(
                                                            operable
                                                                && kind
                                                                    == nexus_ssh::RemoteFileKind::File,
                                                            |this| {
                                                                this.child(
                                                                    div()
                                                                        .id((
                                                                            "download-remote-entry",
                                                                            index,
                                                                        ))
                                                                        .cursor_pointer()
                                                                        .rounded_md()
                                                                        .px_2()
                                                                        .py_1()
                                                                        .text_size(px(10.0))
                                                                        .text_color(Palette::accent())
                                                                        .hover(|this| {
                                                                            this.bg(
                                                                                Palette::surface_raised(),
                                                                            )
                                                                        })
                                                                        .child("↓")
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                if let Some(host_id) =
                                                                                    remote_browser_host
                                                                                {
                                                                                    this.download_remote_file(
                                                                                        host_id,
                                                                                        download_path
                                                                                            .clone(),
                                                                                        download_name
                                                                                            .clone(),
                                                                                        cx,
                                                                                    );
                                                                                }
                                                                            },
                                                                        )),
                                                                )
                                                            },
                                                        ),
                                                )
                                        },
                                    ),
                                )
                        )
                    })
                    .when(self.remote_browser_path.is_none(), |this| {
                        this.children(hosts.into_iter().enumerate().map(|(index, host)| {
                            let host_id = host.id;
                            let status = self
                                .ssh_status
                                .get(&host_id)
                                .copied()
                                .unwrap_or(ConnectionStatus::Offline);
                            let connecting = self.ssh_connecting == Some(host_id);
                            let detail = self.ssh_status_detail.get(&host_id).cloned();
                            div()
                                .id(("ssh-host", index))
                                .mx_2()
                                .mb_1()
                                .rounded_md()
                                .px_3()
                                .py_2()
                                .hover(|this| this.bg(Palette::surface()))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(Palette::foreground())
                                                        .child(host.label.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(9.5))
                                                        .text_color(Palette::faint())
                                                        .child(host.display_address()),
                                                )
                                                .when_some(detail, |this, detail| {
                                                    this.child(
                                                        div()
                                                            .mt_1()
                                                            .max_w(px(220.0))
                                                            .overflow_hidden()
                                                            .text_size(px(9.0))
                                                            .text_color(Palette::warning())
                                                            .child(brief_ssh_detail(&detail)),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(9.0))
                                                .text_color(status_color(status))
                                                .child(if connecting {
                                                    "connecting"
                                                } else {
                                                    connection_status_label(status)
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .mt_2()
                                        .flex()
                                        .gap_2()
                                        .child(sidebar_button(
                                            ("connect-ssh-host", index),
                                            "Open",
                                            cx.listener(move |this, _, window, cx| {
                                                this.connect_ssh_host(host_id, window, cx);
                                            }),
                                        ))
                                        .when(status == ConnectionStatus::Connected, |this| {
                                            this.child(sidebar_button(
                                                ("browse-ssh-host", index),
                                                "Files",
                                                cx.listener(move |this, _, window, cx| {
                                                    this.browse_remote_home(host_id, window, cx);
                                                }),
                                            ))
                                            .child(sidebar_button(
                                                ("disconnect-ssh-host", index),
                                                "Disconnect",
                                                cx.listener(move |this, _, window, cx| {
                                                    this.disconnect_ssh_host(host_id, window, cx);
                                                }),
                                            ))
                                        }),
                                )
                        }))
                    }),
            )
            .when(!transfers.is_empty(), |this| {
                this.child(
                    div()
                        .border_t_1()
                        .border_color(Palette::border())
                        .px_3()
                        .py_2()
                        .child(
                            div()
                                .mb_1()
                                .text_size(px(10.0))
                                .text_color(Palette::muted())
                                .child("Transfers"),
                        )
                        .children(transfers.into_iter().take(4).map(|transfer| {
                            let percent = transfer.bytes_total.map_or_else(
                                || format_bytes(transfer.bytes_done),
                                |total| {
                                    format!(
                                        "{} / {}",
                                        format_bytes(transfer.bytes_done),
                                        format_bytes(total)
                                    )
                                },
                            );
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .py_1()
                                .text_size(px(9.5))
                                .text_color(Palette::muted())
                                .child(
                                    transfer
                                        .local_path
                                        .file_name()
                                        .map(|value| value.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| "transfer".to_owned()),
                                )
                                .child(percent)
                        })),
                )
            })
    }

    fn render_ssh_auth_prompt(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let prompt = self
            .ssh_auth_prompt
            .clone()
            .expect("prompt checked by caller");
        let secret = prompt.kind.is_secret();
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x000000aa))
            .child(
                div()
                    .w(px(470.0))
                    .rounded_lg()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_raised())
                    .p_5()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(Palette::foreground())
                            .child(auth_prompt_title(prompt.kind)),
                    )
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(10.5))
                            .text_color(Palette::muted())
                            .child(prompt.message),
                    )
                    .when(prompt.kind != AuthPromptKind::HostKeyConfirmation, |this| {
                        this.child(
                            div()
                                .mt_4()
                                .rounded_md()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::background())
                                .px_3()
                                .py_2()
                                .child(Input::new(&self.ssh_auth_response).appearance(false)),
                        )
                    })
                    .when(secret && prompt.kind == AuthPromptKind::Password, |this| {
                        this.child(
                            div()
                                .id("remember-ssh-password")
                                .mt_3()
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(Palette::muted())
                                .child(if self.ssh_remember_password {
                                    "☑ Remember in system keychain"
                                } else {
                                    "☐ Remember in system keychain"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ssh_remember_password = !this.ssh_remember_password;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        div()
                            .mt_5()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(dialog_button(
                                "cancel-ssh-auth",
                                "Cancel",
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.answer_ssh_prompt(false, window, cx);
                                }),
                            ))
                            .child(dialog_button(
                                "confirm-ssh-auth",
                                if prompt.kind == AuthPromptKind::HostKeyConfirmation {
                                    "Trust and connect"
                                } else {
                                    "Continue"
                                },
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.answer_ssh_prompt(true, window, cx);
                                }),
                            )),
                    ),
            )
    }

    fn render_top_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let active_tab = self.active_tab;
        div()
            .id("workspace-tab-list")
            .relative()
            .flex()
            .items_center()
            .h(px(42.0))
            .bg(Palette::surface_muted())
            .border_b_1()
            .border_color(Palette::border())
            .child(
                div()
                    .id("window-drag-area")
                    .flex()
                    .items_center()
                    .w(px(168.0))
                    .pl_4()
                    .gap_2()
                    .window_control_area(WindowControlArea::Drag)
                    .child(window_control(
                        "window-close",
                        Palette::danger(),
                        WindowControlArea::Close,
                    ))
                    .child(window_control(
                        "window-min",
                        Palette::warning(),
                        WindowControlArea::Min,
                    ))
                    .child(window_control(
                        "window-max",
                        Palette::success(),
                        WindowControlArea::Max,
                    )),
            )
            .children(self.tabs.iter().enumerate().map(|(index, tab)| {
                let selected = self.screen == WorkspaceScreen::Terminal && index == active_tab;
                let pane = tab.pane.read(cx);
                let title = pane.title();
                let status = pane.status();
                let branch = pane.git_branch().map(ToOwned::to_owned);
                let draft = pane.has_draft(cx);
                let running = pane.has_running_job();
                let failed = pane.last_exit_failed();
                let unread = pane.unread_output();
                let remote = tab.ssh_host_id.is_some();
                let status_color = match status {
                    SessionStatus::Ready if failed => Palette::danger(),
                    SessionStatus::Ready => Palette::success(),
                    SessionStatus::Starting => Palette::warning(),
                    SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed => {
                        Palette::danger()
                    }
                };
                let tab_group: SharedString = format!("tab-hover-{index}").into();
                div()
                    .id(SharedString::from(tab.id.to_string()))
                    .group(tab_group.clone())
                    .flex()
                    .items_center()
                    .min_w(px(176.0))
                    .max_w(px(280.0))
                    .h_full()
                    .text_size(px(11.0))
                    .text_color(if selected {
                        Palette::foreground()
                    } else {
                        Palette::muted()
                    })
                    .bg(if selected {
                        Palette::background()
                    } else {
                        Palette::surface()
                    })
                    .border_r_1()
                    .border_color(Palette::border())
                    .hover(|this| this.bg(Palette::surface_raised()))
                    .child(
                        div()
                            .id(("select-tab", index))
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .px_2()
                            .cursor_pointer()
                            .when(tab.pinned, |this| this.child("⌖"))
                            .when(remote, |this| this.child("⌁"))
                            .child(div().size(px(6.0)).rounded_full().bg(status_color))
                            .child(div().flex().flex_col().min_w_0().child(title).when_some(
                                branch,
                                |this, branch| {
                                    this.child(
                                        div()
                                            .text_size(px(8.5))
                                            .text_color(Palette::faint())
                                            .child(branch),
                                    )
                                },
                            ))
                            .when(running, |this| this.child("◌"))
                            .when(draft, |this| this.child("✎"))
                            .when(unread, |this| {
                                this.child(div().size(px(5.0)).rounded_full().bg(Palette::accent()))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.active_tab = index;
                                this.screen = WorkspaceScreen::Terminal;
                                this.menu_open = false;
                                this.focus_active(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id(("close-tab-button", index))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(22.0))
                            .mr_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(px(15.0))
                            .text_color(Palette::faint())
                            .opacity(0.0)
                            .group_hover(tab_group, |this| {
                                this.opacity(1.0).text_color(Palette::foreground())
                            })
                            .hover(|this| this.bg(Palette::background()))
                            .child("×")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.request_close_at(index, cx);
                            })),
                    )
            }))
            .when(self.screen == WorkspaceScreen::Settings, |this| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(px(180.0))
                        .px_4()
                        .bg(Palette::surface_raised())
                        .text_size(px(11.5))
                        .text_color(Palette::foreground())
                        .child("Settings"),
                )
            })
            .child(
                div()
                    .id("new-tab")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(42.0))
                    .h_full()
                    .cursor_pointer()
                    .text_size(px(20.0))
                    .text_color(Palette::muted())
                    .hover(|this| {
                        this.bg(Palette::surface_raised())
                            .text_color(Palette::foreground())
                    })
                    .child("+")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.create_tab(this.tabs.len(), false, window, cx);
                    })),
            )
            .child(div().flex_1().window_control_area(WindowControlArea::Drag))
            .child(
                div()
                    .id("ssh-manager-toggle")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(42.0))
                    .h_full()
                    .cursor_pointer()
                    .text_size(px(15.0))
                    .text_color(if self.ssh_panel_open {
                        Palette::accent()
                    } else {
                        Palette::muted()
                    })
                    .hover(|this| this.bg(Palette::surface_raised()))
                    .child("⌁")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ssh_panel_open = !this.ssh_panel_open;
                        this.screen = WorkspaceScreen::Terminal;
                        this.menu_open = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("workspace-menu")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(54.0))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(Palette::background())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(24.0))
                            .rounded_full()
                            .bg(Palette::accent())
                            .child("N"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = !this.menu_open;
                        cx.notify();
                    })),
            )
    }

    fn render_menu(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .top(px(42.0))
            .right(px(10.0))
            .w(px(238.0))
            .rounded_lg()
            .bg(Palette::surface_raised())
            .border_1()
            .border_color(Palette::border())
            .shadow_lg()
            .p_2()
            .text_size(px(11.5))
            .text_color(Palette::foreground())
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(10.0))
                    .text_color(Palette::faint())
                    .child("Nexus Terminal · local-first"),
            )
            .child(menu_item("menu-settings", "Settings", cx.listener(|this, _, _, cx| {
                this.open_settings(cx);
            })))
            .child(menu_item(
                "menu-shortcuts",
                "Keyboard shortcuts",
                cx.listener(|this, _, _, cx| {
                    this.settings_notice = Some(
                        "⌘T new · ⌘W close · ⇧⌘T reopen · Ctrl+Tab switch · Ctrl+R history · Ctrl+T files"
                            .to_owned(),
                    );
                    this.open_settings(cx);
                }),
            ))
            .child(div().mx_2().my_1().h(px(1.0)).bg(Palette::border()))
            .child(menu_item(
                "menu-terminal",
                "Back to terminal",
                cx.listener(|this, _, window, cx| this.show_terminal(window, cx)),
            ))
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let integration_enabled = self.config.shell.integration_enabled;
        let integration_pending = self.pending_integration_plan.is_some();
        let sync_with_os = self.config.appearance.sync_with_os;
        let show_in_dock = self.config.appearance.show_in_dock;
        let ergonomics = self.config.ergonomics.enabled;
        let suggestions = self.config.ergonomics.autosuggestions.enabled;
        let history = self.config.ergonomics.history.enabled;
        let git = self.config.ergonomics.git.enabled;
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .bg(Palette::background())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(274.0))
                    .border_r_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_muted())
                    .p_4()
                    .child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_color(Palette::border())
                            .bg(Palette::background())
                            .px_3()
                            .py_2()
                            .child(Input::new(&self.settings_search).appearance(false)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .mt_4()
                            .gap_1()
                            .children([
                                "Terminal",
                                "Shell integration",
                                "Appearance",
                                "Ergonomics",
                                "History & privacy",
                                "Keyboard shortcuts",
                                "About",
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(index, label)| {
                                div()
                                    .id(("settings-nav", index))
                                    .rounded_md()
                                    .px_3()
                                    .py_2()
                                    .text_size(px(11.5))
                                    .text_color(if label == "Ergonomics" {
                                        Palette::background()
                                    } else {
                                        Palette::muted()
                                    })
                                    .bg(if label == "Ergonomics" {
                                        Palette::accent()
                                    } else {
                                        Palette::surface_muted()
                                    })
                                    .child(label)
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("open-settings-file")
                            .rounded_md()
                            .border_1()
                            .border_color(Palette::border())
                            .px_3()
                            .py_2()
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .text_color(Palette::muted())
                            .child("</> Save settings file")
                            .on_click(cx.listener(|this, _, window, cx| this.save_config(window, cx))),
                    ),
            )
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .px_10()
                    .py_8()
                    .child(
                        div()
                            .max_w(px(900.0))
                            .child(section_title("Themes"))
                            .child(
                                div()
                                    .mt_4()
                                    .rounded_lg()
                                    .bg(Palette::surface())
                                    .border_1()
                                    .border_color(Palette::border())
                                    .p_5()
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(Palette::faint())
                                            .child("Current theme"),
                                    )
                                    .child(
                                        div()
                                            .mt_2()
                                            .flex()
                                            .items_center()
                                            .gap_4()
                                            .child(theme_preview())
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(Palette::foreground())
                                                    .child("Nexus Eva Dim"),
                                            ),
                                    ),
                            )
                            .child(toggle_row(
                                "Sync with OS",
                                "Automatically switch when the system appearance changes.",
                                sync_with_os,
                                "sync-os",
                                cx.listener(|this, _, window, cx| {
                                    this.config.appearance.sync_with_os = !this.config.appearance.sync_with_os;
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(toggle_row(
                                "Show Nexus in Dock",
                                "Keep the application visible in the macOS Dock.",
                                show_in_dock,
                                "show-dock",
                                cx.listener(|this, _, window, cx| {
                                    this.config.appearance.show_in_dock = !this.config.appearance.show_in_dock;
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(section_divider())
                            .child(section_title("Native ergonomics"))
                            .child(toggle_row(
                                "Enable ergonomics layer",
                                "Native history, completion, file picker, syntax and Git context.",
                                ergonomics,
                                "ergonomics-toggle",
                                cx.listener(|this, _, window, cx| {
                                    this.config.ergonomics.enabled = !this.config.ergonomics.enabled;
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(toggle_row(
                                "Inline suggestions",
                                "Local history suggestions only; never executes or contacts a network.",
                                suggestions,
                                "suggestions-toggle",
                                cx.listener(|this, _, window, cx| {
                                    this.config.ergonomics.autosuggestions.enabled =
                                        !this.config.ergonomics.autosuggestions.enabled;
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(toggle_row(
                                "Git context",
                                "Use local Git CLI with credential prompts and network access disabled.",
                                git,
                                "git-toggle",
                                cx.listener(|this, _, window, cx| {
                                    this.config.ergonomics.git.enabled = !this.config.ergonomics.git.enabled;
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(section_divider())
                            .child(section_title("History and privacy"))
                            .child(toggle_row(
                                "Record local command history",
                                "SQLite/WAL/FTS5 metadata only. Full command output stays disabled.",
                                history,
                                "history-toggle",
                                cx.listener(|this, _, window, cx| {
                                    this.config.ergonomics.history.enabled = !this.config.ergonomics.history.enabled;
                                    let _ = this.services.history.set_paused(!this.config.ergonomics.history.enabled);
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(setting_value_row(
                                "History database cap",
                                format!("{} MiB", self.config.ergonomics.history.max_database_mib),
                            ))
                            .child(setting_value_row(
                                "History status",
                                format!("{:?}", self.services.history.status()),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .mt_3()
                                    .child(settings_action_button(
                                        "clear-cwd-history",
                                        "Clear current directory",
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.clear_history_current_directory(cx);
                                        }),
                                    ))
                                    .child(settings_action_button(
                                        "clear-repo-history",
                                        "Clear current repository",
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.clear_history_repository(cx);
                                        }),
                                    ))
                                    .child(settings_action_button(
                                        "clear-all-history",
                                        if self.history_clear_pending {
                                            "Confirm clear all history"
                                        } else {
                                            "Clear all history"
                                        },
                                        true,
                                        cx.listener(|this, _, _, cx| {
                                            this.clear_history_all(cx);
                                        }),
                                    )),
                            )
                            .child(section_divider())
                            .child(section_title("Shell integration"))
                            .child(toggle_row(
                                "Enable semantic blocks",
                                "Source the versioned OSC 133/7/633 integration from zsh or Bash.",
                                integration_enabled,
                                "integration-toggle",
                                cx.listener(|this, _, window, cx| {
                                    this.config.shell.integration_enabled = !this.config.shell.integration_enabled;
                                    this.save_config(window, cx);
                                }),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .mt_3()
                                    .child(
                                        div()
                                            .id("install-integration")
                                            .flex()
                                            .rounded_md()
                                            .bg(Palette::accent())
                                            .px_4()
                                            .py_2()
                                            .cursor_pointer()
                                            .text_size(px(11.0))
                                            .text_color(Palette::background())
                                            .child(if integration_pending {
                                                "Confirm installation"
                                            } else {
                                                "Preview installation"
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.install_shell_integration(cx);
                                            })),
                                    )
                                    .when(integration_pending, |this| {
                                        this.child(
                                            div()
                                                .id("cancel-integration")
                                                .flex()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(Palette::border())
                                                .px_4()
                                                .py_2()
                                                .cursor_pointer()
                                                .text_size(px(11.0))
                                                .text_color(Palette::muted())
                                                .child("Cancel")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cancel_shell_integration(cx);
                                                })),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("uninstall-integration")
                                            .flex()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(Palette::border())
                                            .px_4()
                                            .py_2()
                                            .cursor_pointer()
                                            .text_size(px(11.0))
                                            .text_color(Palette::muted())
                                            .child("Uninstall")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.uninstall_shell_integration(cx);
                                            })),
                                    ),
                            )
                            .when_some(self.settings_notice.clone(), |this, notice| {
                                this.child(
                                    div()
                                        .mt_4()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(Palette::border())
                                        .bg(Palette::surface_muted())
                                        .px_3()
                                        .py_2()
                                        .text_size(px(10.5))
                                        .text_color(Palette::muted())
                                        .child(notice),
                                )
                            }),
                    ),
            )
    }

    fn render_close_confirmation(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let index = self.close_confirmation.unwrap_or(self.active_tab);
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000099))
            .child(
                div()
                    .w(px(430.0))
                    .rounded_lg()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_raised())
                    .p_5()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .text_color(Palette::foreground())
                            .child("Close tab with a running foreground job?"),
                    )
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(11.0))
                            .text_color(Palette::muted())
                            .child("The PTY and its process group will be terminated. This cannot be restored."),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .mt_5()
                            .child(dialog_button(
                                "cancel-close",
                                "Cancel",
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.close_confirmation = None;
                                    cx.notify();
                                }),
                            ))
                            .child(dialog_button(
                                "confirm-close",
                                "Terminate and close",
                                true,
                                cx.listener(move |this, _, _, cx| {
                                    this.close_tab_at(index, cx);
                                }),
                            )),
                    ),
            )
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_pane = self.tabs.get(self.active_tab).map(|tab| tab.pane.clone());
        div()
            .relative()
            .key_context("NexusWorkspace")
            .on_action(cx.listener(Self::new_tab_action))
            .on_action(cx.listener(Self::close_tab_action))
            .on_action(cx.listener(Self::reopen_closed_tab))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::duplicate_tab))
            .on_action(cx.listener(Self::toggle_pin_tab))
            .on_action(cx.listener(Self::move_tab_left))
            .on_action(cx.listener(Self::move_tab_right))
            .on_action(cx.listener(Self::open_settings_action))
            .on_action(cx.listener(Self::clear_visual_history))
            .on_action(cx.listener(Self::previous_block))
            .on_action(cx.listener(Self::next_block))
            .on_action(cx.listener(Self::toggle_ssh_manager_action))
            .flex()
            .flex_col()
            .size_full()
            .bg(Palette::background())
            .text_color(Palette::foreground())
            .child(self.render_top_bar(cx))
            .when(self.screen == WorkspaceScreen::Terminal, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_1()
                        .w_full()
                        .h_full()
                        .min_h_0()
                        .when_some(active_pane, |this, pane| {
                            this.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .w_full()
                                    .h_full()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .child(pane),
                            )
                        })
                        .when(self.ssh_panel_open, |this| {
                            this.child(self.render_ssh_panel(cx))
                        }),
                )
            })
            .when(self.screen == WorkspaceScreen::Settings, |this| {
                this.child(self.render_settings(cx))
            })
            .when(self.menu_open, |this| this.child(self.render_menu(cx)))
            .when(self.close_confirmation.is_some(), |this| {
                this.child(self.render_close_confirmation(cx))
            })
            .when(self.ssh_auth_prompt.is_some(), |this| {
                this.child(self.render_ssh_auth_prompt(cx))
            })
    }
}

fn brief_ssh_detail(detail: &str) -> String {
    const MAX_CHARS: usize = 96;
    let normalized = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= MAX_CHARS {
        return normalized;
    }
    let mut value = normalized.chars().take(MAX_CHARS).collect::<String>();
    value.push('…');
    value
}

fn window_control(
    id: &'static str,
    color: gpui::Rgba,
    area: WindowControlArea,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(12.0))
        .rounded_full()
        .bg(color)
        .window_control_area(area)
}

fn menu_item(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .rounded_md()
        .px_3()
        .py_2()
        .cursor_pointer()
        .text_color(Palette::foreground())
        .hover(|this| this.bg(Palette::surface()))
        .child(label)
        .on_click(listener)
}

fn section_title(label: &'static str) -> impl IntoElement {
    div()
        .mt_2()
        .text_size(px(16.0))
        .text_color(Palette::foreground())
        .child(label)
}

fn section_divider() -> impl IntoElement {
    div().my_7().h(px(1.0)).bg(Palette::border())
}

fn theme_preview() -> impl IntoElement {
    div()
        .relative()
        .w(px(132.0))
        .h(px(62.0))
        .rounded_md()
        .bg(Palette::surface_muted())
        .border_1()
        .border_color(Palette::border())
        .child(
            div()
                .absolute()
                .left(px(12.0))
                .top(px(13.0))
                .font_family("Menlo")
                .text_size(px(8.5))
                .text_color(Palette::success())
                .child("❯ cargo run"),
        )
        .child(
            div()
                .absolute()
                .left(px(12.0))
                .bottom(px(10.0))
                .w(px(2.0))
                .h(px(12.0))
                .bg(Palette::accent()),
        )
}

fn toggle_row(
    title: &'static str,
    description: &'static str,
    enabled: bool,
    id: impl Into<gpui::ElementId>,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .mt_5()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(Palette::foreground())
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Palette::muted())
                        .child(description),
                ),
        )
        .child(
            div()
                .id(id)
                .relative()
                .w(px(42.0))
                .h(px(22.0))
                .rounded_full()
                .cursor_pointer()
                .bg(if enabled {
                    Palette::accent()
                } else {
                    Palette::faint()
                })
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(if enabled { px(22.0) } else { px(2.0) })
                        .size(px(18.0))
                        .rounded_full()
                        .bg(Palette::foreground()),
                )
                .on_click(listener),
        )
}

fn setting_value_row(title: &'static str, value: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .mt_5()
        .child(
            div()
                .text_size(px(11.5))
                .text_color(Palette::foreground())
                .child(title),
        )
        .child(
            div()
                .min_w(px(150.0))
                .rounded_md()
                .border_1()
                .border_color(Palette::border())
                .bg(Palette::surface())
                .px_3()
                .py_2()
                .text_size(px(10.5))
                .text_color(Palette::muted())
                .child(value),
        )
}

fn settings_action_button(
    id: &'static str,
    label: &'static str,
    destructive: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .rounded_md()
        .border_1()
        .border_color(if destructive {
            Palette::danger()
        } else {
            Palette::border()
        })
        .px_3()
        .py_2()
        .cursor_pointer()
        .text_size(px(10.5))
        .text_color(if destructive {
            Palette::danger()
        } else {
            Palette::muted()
        })
        .hover(|this| this.bg(Palette::surface_raised()))
        .child(label)
        .on_click(listener)
}

fn dialog_button(
    id: &'static str,
    label: &'static str,
    destructive: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .rounded_md()
        .px_3()
        .py_2()
        .cursor_pointer()
        .bg(if destructive {
            Palette::danger()
        } else {
            Palette::surface()
        })
        .text_size(px(10.5))
        .text_color(if destructive {
            Palette::foreground()
        } else {
            Palette::muted()
        })
        .child(label)
        .on_click(listener)
}

fn remote_path_display(path: &RemotePath) -> String {
    match path.as_str() {
        "." => "~".to_owned(),
        value if value.starts_with("./") => format!("~/{}", &value[2..]),
        value => value.to_owned(),
    }
}

fn ellipsize_middle(value: &str, max_chars: usize) -> String {
    let chars = value.chars().collect::<Vec<_>>();
    if chars.len() <= max_chars || max_chars < 5 {
        return value.to_owned();
    }
    let available = max_chars - 1;
    let left = available / 2;
    let right = available - left;
    format!(
        "{}…{}",
        chars[..left].iter().collect::<String>(),
        chars[chars.len() - right..].iter().collect::<String>()
    )
}

fn remote_nav_button(
    id: &'static str,
    _label: &'static str,
    enabled: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.0))
        .rounded_md()
        .text_size(px(15.0))
        .text_color(if enabled {
            Palette::foreground()
        } else {
            Palette::faint()
        })
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|this| this.bg(Palette::surface_raised()))
                .on_click(listener)
        })
}

fn sidebar_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .rounded_md()
        .border_1()
        .border_color(Palette::border())
        .bg(Palette::surface())
        .px_3()
        .py_1()
        .cursor_pointer()
        .text_size(px(9.5))
        .text_color(Palette::muted())
        .hover(|this| {
            this.bg(Palette::surface_raised())
                .text_color(Palette::foreground())
        })
        .child(label)
        .on_click(listener)
}

fn form_input(label: &'static str, input: &Entity<InputState>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(9.5))
                .text_color(Palette::faint())
                .child(label),
        )
        .child(
            div()
                .rounded_md()
                .border_1()
                .border_color(Palette::border())
                .bg(Palette::surface_muted())
                .px_2()
                .py_1()
                .child(Input::new(input).appearance(false)),
        )
}

fn clear_input(input: &Entity<InputState>, window: &mut Window, cx: &mut gpui::App) {
    input.update(cx, |input, cx| {
        input.set_value(String::new(), window, cx);
    });
}

fn connection_status_label(status: ConnectionStatus) -> &'static str {
    match status {
        ConnectionStatus::Offline => "offline",
        ConnectionStatus::Resolving => "resolving",
        ConnectionStatus::TrustRequired => "trust required",
        ConnectionStatus::Authenticating => "authenticating",
        ConnectionStatus::Connected => "connected",
        ConnectionStatus::Degraded => "degraded",
        ConnectionStatus::Reconnecting => "reconnecting",
        ConnectionStatus::Failed => "failed",
        ConnectionStatus::Closing => "closing",
    }
}

fn status_color(status: ConnectionStatus) -> gpui::Rgba {
    match status {
        ConnectionStatus::Connected => Palette::success(),
        ConnectionStatus::Resolving
        | ConnectionStatus::Authenticating
        | ConnectionStatus::Reconnecting => Palette::warning(),
        ConnectionStatus::TrustRequired => Palette::accent(),
        ConnectionStatus::Degraded | ConnectionStatus::Failed => Palette::danger(),
        ConnectionStatus::Offline | ConnectionStatus::Closing => Palette::faint(),
    }
}

fn auth_prompt_title(kind: AuthPromptKind) -> &'static str {
    match kind {
        AuthPromptKind::Password => "SSH password",
        AuthPromptKind::Passphrase => "Private-key passphrase",
        AuthPromptKind::OneTimeCode => "One-time authentication code",
        AuthPromptKind::HostKeyConfirmation => "Verify SSH host key",
        AuthPromptKind::SecurityKeyTouch => "Touch security key",
        AuthPromptKind::Other => "SSH authentication",
    }
}

fn choose_local_file() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("/usr/bin/osascript")
            .args([
                "-e",
                r#"POSIX path of (choose file with prompt "Choose a file to upload")"#,
            ])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!path.is_empty()).then(|| PathBuf::from(path))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= GIB {
        format!("{:.1} GiB", bytes / GIB)
    } else if bytes >= MIB {
        format!("{:.1} MiB", bytes / MIB)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes / KIB)
    } else {
        format!("{} B", bytes as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::{ellipsize_middle, format_bytes, remote_path_display};
    use nexus_ssh::RemotePath;

    #[test]
    fn middle_ellipsis_preserves_both_path_ends() {
        let value = ellipsize_middle("/srv/releases/2026/07/application/build/output", 20);
        assert_eq!(value.chars().count(), 20);
        assert!(value.starts_with("/srv/rele"));
        assert!(value.ends_with("ild/output"));
        assert!(value.contains('…'));
    }

    #[test]
    fn middle_ellipsis_keeps_short_values() {
        assert_eq!(ellipsize_middle("/var/log", 20), "/var/log");
    }

    #[test]
    fn remote_home_is_presented_as_tilde_path() {
        assert_eq!(remote_path_display(&RemotePath::home()), "~");
        assert_eq!(
            remote_path_display(&RemotePath::new("./.config/nexus").unwrap()),
            "~/.config/nexus"
        );
        assert_eq!(
            remote_path_display(&RemotePath::new("/srv/releases").unwrap()),
            "/srv/releases"
        );
    }

    #[test]
    fn byte_sizes_use_binary_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1_536), "1.5 KiB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.0 MiB");
    }
}
