use crate::{PaneView, actions::*, services::AppServices, theme::Palette};
use gpui::{
    Context, Entity, IntoElement, Render, SharedString, Window, WindowControlArea, div, prelude::*,
    px,
};
use gpui_component::input::{Input, InputState};
use nexus_domain::{AppConfig, SessionStatus, TabId};
use nexus_history::HistoryClearScope;
use nexus_session::{IntegrationInstaller, IntegrationPlan};
use std::{collections::VecDeque, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkspaceScreen {
    Terminal,
    Settings,
}

struct Tab {
    id: TabId,
    pane: Entity<PaneView>,
    pinned: bool,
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
        let services = Arc::new(AppServices::new(&config));
        let pane = cx.new(|cx| PaneView::new(window, cx, config.clone(), Arc::clone(&services)));
        let settings_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search settings")
                .clean_on_escape()
        });
        Self {
            config,
            services,
            tabs: vec![Tab {
                id: TabId::new(),
                pane,
                pinned: false,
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
        }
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
            },
        );
        self.active_tab = index;
        self.screen = WorkspaceScreen::Terminal;
        self.menu_open = false;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn new_tab_action(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.tabs.len();
        self.create_tab(index, false, window, cx);
    }

    fn close_tab_action(&mut self, _: &CloseTab, _window: &mut Window, cx: &mut Context<Self>) {
        self.request_close_active(cx);
    }

    fn request_close_active(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        if tab.pane.read(cx).has_running_job() {
            self.close_confirmation = Some(self.active_tab);
            cx.notify();
            return;
        }
        self.close_tab_at(self.active_tab, cx);
    }

    fn close_tab_at(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.tabs.is_empty() || index >= self.tabs.len() {
            return;
        }
        if self.tabs.len() == 1 {
            self.settings_notice = Some(
                "The last tab stays open. Close the application window to terminate it.".to_owned(),
            );
            self.close_confirmation = None;
            cx.notify();
            return;
        }
        let tab = self.tabs.remove(index);
        let title = tab.pane.read(cx).title();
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
                let status_color = match status {
                    SessionStatus::Ready if failed => Palette::danger(),
                    SessionStatus::Ready => Palette::success(),
                    SessionStatus::Starting => Palette::warning(),
                    SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed => {
                        Palette::danger()
                    }
                };
                div()
                    .id(SharedString::from(tab.id.to_string()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .min_w(px(176.0))
                    .max_w(px(280.0))
                    .px_3()
                    .cursor_pointer()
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
                    .when(tab.pinned, |this| this.child("⌖"))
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
                    }))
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
            .flex()
            .flex_col()
            .size_full()
            .bg(Palette::background())
            .text_color(Palette::foreground())
            .child(self.render_top_bar(cx))
            .when(self.screen == WorkspaceScreen::Terminal, |this| {
                this.when_some(active_pane, |this, pane| this.child(pane))
            })
            .when(self.screen == WorkspaceScreen::Settings, |this| {
                this.child(self.render_settings(cx))
            })
            .when(self.menu_open, |this| this.child(self.render_menu(cx)))
            .when(self.close_confirmation.is_some(), |this| {
                this.child(self.render_close_confirmation(cx))
            })
    }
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
                .font_family("SF Mono")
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
