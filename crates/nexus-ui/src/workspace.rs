use crate::{PaneView, theme::Palette};
use gpui::{
    Context, Entity, IntoElement, Render, Window, WindowControlArea, div, prelude::*, px,
};
use gpui_component::input::{Input, InputState};
use nexus_domain::{AppConfig, SessionStatus, TabId};
use nexus_session::IntegrationInstaller;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkspaceScreen {
    Terminal,
    Settings,
}

struct Tab {
    id: TabId,
    pane: Entity<PaneView>,
}

pub struct WorkspaceView {
    config: AppConfig,
    tabs: Vec<Tab>,
    active_tab: usize,
    screen: WorkspaceScreen,
    menu_open: bool,
    settings_search: Entity<InputState>,
    settings_notice: Option<String>,
}

impl WorkspaceView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = AppConfig::load_or_default().unwrap_or_else(|error| {
            tracing::warn!(%error, "using default configuration");
            AppConfig::default()
        });
        let pane = cx.new(|cx| PaneView::new(window, cx, config.clone()));
        let settings_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search settings")
                .clean_on_escape()
        });
        Self {
            config,
            tabs: vec![Tab {
                id: TabId::new(),
                pane,
            }],
            active_tab: 0,
            screen: WorkspaceScreen::Terminal,
            menu_open: false,
            settings_search,
            settings_notice: None,
        }
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = cx.new(|cx| PaneView::new(window, cx, self.config.clone()));
        self.tabs.push(Tab {
            id: TabId::new(),
            pane,
        });
        self.active_tab = self.tabs.len().saturating_sub(1);
        self.screen = WorkspaceScreen::Terminal;
        self.menu_open = false;
        cx.notify();
    }

    fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            return;
        }
        self.tabs.remove(self.active_tab);
        self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
        cx.notify();
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.screen = WorkspaceScreen::Settings;
        self.menu_open = false;
        cx.notify();
    }

    fn show_terminal(&mut self, cx: &mut Context<Self>) {
        self.screen = WorkspaceScreen::Terminal;
        self.menu_open = false;
        cx.notify();
    }

    fn install_shell_integration(&mut self, cx: &mut Context<Self>) {
        let installer = IntegrationInstaller;
        self.settings_notice = Some(match installer
            .plan_for_current_shell()
            .and_then(|plan| installer.install(&plan))
        {
            Ok(result) if result.changed => format!(
                "Installed shell integration in {}. Open a new tab to activate it.",
                result.rc_path.display()
            ),
            Ok(result) => format!(
                "Shell integration is already configured in {}.",
                result.rc_path.display()
            ),
            Err(error) => format!("Shell integration was not installed: {error}"),
        });
        cx.notify();
    }

    fn save_config(&mut self, cx: &mut Context<Self>) {
        self.settings_notice = Some(match self.config.save() {
            Ok(path) => format!("Saved settings to {}", path.display()),
            Err(error) => format!("Failed to save settings: {error}"),
        });
        cx.notify();
    }

    fn render_top_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let active_tab = self.active_tab;
        div()
            .relative()
            .flex()
            .items_stretch()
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
                    .child(window_control("window-close", Palette::danger(), WindowControlArea::Close))
                    .child(window_control("window-min", Palette::warning(), WindowControlArea::Min))
                    .child(window_control("window-max", Palette::success(), WindowControlArea::Max)),
            )
            .children(self.tabs.iter().enumerate().map(|(index, tab)| {
                let selected = self.screen == WorkspaceScreen::Terminal && index == active_tab;
                let title = tab.pane.read(cx).title();
                let status = tab.pane.read(cx).status();
                let status_color = match status {
                    SessionStatus::Ready => Palette::success(),
                    SessionStatus::Starting => Palette::warning(),
                    SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed => {
                        Palette::danger()
                    }
                };
                div()
                    .id(("tab", index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .min_w(px(176.0))
                    .max_w(px(260.0))
                    .px_4()
                    .cursor_pointer()
                    .text_size(px(11.5))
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
                            .size(px(6.0))
                            .rounded_full()
                            .bg(status_color),
                    )
                    .child(title)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active_tab = index;
                        this.screen = WorkspaceScreen::Terminal;
                        this.menu_open = false;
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
                    .hover(|this| this.bg(Palette::surface_raised()).text_color(Palette::foreground()))
                    .child("+")
                    .on_click(cx.listener(|this, _, window, cx| this.new_tab(window, cx))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("close-tab")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(42.0))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(Palette::muted())
                    .hover(|this| this.text_color(Palette::foreground()))
                    .child("—")
                    .on_click(cx.listener(|this, _, _, cx| this.close_active_tab(cx))),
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
            .w(px(220.0))
            .rounded_lg()
            .bg(Palette::surface_raised())
            .border_1()
            .border_color(Palette::border())
            .shadow_lg()
            .p_2()
            .text_size(px(12.0))
            .text_color(Palette::foreground())
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(10.5))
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
                        "⌘T new tab · ⌘W close tab · ⌘, settings · Shift+Enter newline"
                            .to_owned(),
                    );
                    this.open_settings(cx);
                }),
            ))
            .child(
                div()
                    .mx_2()
                    .my_1()
                    .h(px(1.0))
                    .bg(Palette::border()),
            )
            .child(menu_item("menu-terminal", "Back to terminal", cx.listener(
                |this, _, _, cx| this.show_terminal(cx),
            )))
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let integration_enabled = self.config.shell.integration_enabled;
        let sync_with_os = self.config.appearance.sync_with_os;
        let show_in_dock = self.config.appearance.show_in_dock;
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
                                "Account",
                                "Agents",
                                "Code",
                                "Terminal",
                                "Shell integration",
                                "Appearance",
                                "Features",
                                "Keyboard shortcuts",
                                "Privacy",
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
                                    .text_size(px(12.0))
                                    .text_color(if label == "Appearance" {
                                        Palette::background()
                                    } else {
                                        Palette::muted()
                                    })
                                    .bg(if label == "Appearance" {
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
                            .text_size(px(11.0))
                            .text_color(Palette::muted())
                            .child("</> Open settings file")
                            .on_click(cx.listener(|this, _, _, cx| this.save_config(cx))),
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
                                            .text_size(px(11.0))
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
                                                    .text_size(px(13.0))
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
                                cx.listener(|this, _, _, cx| {
                                    this.config.appearance.sync_with_os =
                                        !this.config.appearance.sync_with_os;
                                    this.save_config(cx);
                                }),
                            ))
                            .child(section_divider())
                            .child(section_title("Application"))
                            .child(toggle_row(
                                "Show Nexus in Dock",
                                "Keep the application visible in the macOS Dock.",
                                show_in_dock,
                                "show-dock",
                                cx.listener(|this, _, _, cx| {
                                    this.config.appearance.show_in_dock =
                                        !this.config.appearance.show_in_dock;
                                    this.save_config(cx);
                                }),
                            ))
                            .child(setting_value_row(
                                "Window opacity",
                                format!("{}%", (self.config.appearance.window_opacity * 100.0) as u32),
                            ))
                            .child(setting_value_row(
                                "Zoom",
                                format!("{}%", (self.config.appearance.zoom * 100.0) as u32),
                            ))
                            .child(section_divider())
                            .child(section_title("Shell integration"))
                            .child(toggle_row(
                                "Enable semantic blocks",
                                "Source the versioned OSC 133/7 integration from zsh or Bash.",
                                integration_enabled,
                                "integration-toggle",
                                cx.listener(|this, _, _, cx| {
                                    this.config.shell.integration_enabled =
                                        !this.config.shell.integration_enabled;
                                    this.save_config(cx);
                                }),
                            ))
                            .child(
                                div()
                                    .id("install-integration")
                                    .inline_flex()
                                    .mt_3()
                                    .rounded_md()
                                    .bg(Palette::accent())
                                    .px_4()
                                    .py_2()
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(Palette::background())
                                    .child("Install shell integration")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.install_shell_integration(cx);
                                    })),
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
                                        .text_size(px(11.0))
                                        .text_color(Palette::muted())
                                        .child(notice),
                                )
                            }),
                    ),
            )
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_pane = self.tabs.get(self.active_tab).map(|tab| tab.pane.clone());
        div()
            .relative()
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
                        .text_size(px(12.0))
                        .text_color(Palette::foreground())
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.0))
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
                .text_size(px(12.0))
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
                .text_size(px(11.0))
                .text_color(Palette::muted())
                .child(value),
        )
}
