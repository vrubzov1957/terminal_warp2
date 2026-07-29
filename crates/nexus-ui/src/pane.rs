use crate::theme::{Palette, domain_color, terminal_palette};
use gpui::{
    ClipboardItem, Context, Edges, Entity, IntoElement, Render, Task, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_terminal::{TerminalConfig as GpuiTerminalConfig, TerminalView};
use nexus_domain::{
    AppConfig, BlockId, BlockRecord, BlockStatus, InteractionMode, ProjectionSnapshot,
    SessionStatus, StyledLine, TerminalDimensions,
};
use nexus_session::{SessionEvent, SessionHandle, SessionManager};
use std::collections::HashSet;

pub struct PaneView {
    config: AppConfig,
    snapshot: ProjectionSnapshot,
    session: Option<SessionHandle>,
    terminal: Option<Entity<TerminalView>>,
    composer: Entity<InputState>,
    collapsed: HashSet<BlockId>,
    force_classic: bool,
    status_message: Option<String>,
    _tasks: Vec<Task<()>>,
}

impl PaneView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, config: AppConfig) -> Self {
        let composer = cx.new(|cx| {
            InputState::new(window, cx)
                .auto_grow(1, 5)
                .soft_wrap(true)
                .placeholder("Type a command…  Shift+Enter for a new line")
        });
        let mut view = Self {
            snapshot: ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
            config: config.clone(),
            session: None,
            terminal: None,
            composer: composer.clone(),
            collapsed: HashSet::new(),
            force_classic: false,
            status_message: None,
            _tasks: Vec::new(),
        };

        match SessionManager::spawn(&config) {
            Ok(io) => {
                view.snapshot = ProjectionSnapshot::empty(io.pane_id);
                view.session = Some(io.handle.clone());
                let resize = io.resize.clone();
                let terminal_config = GpuiTerminalConfig {
                    font_family: config.terminal.font_family.clone().into(),
                    font_size: px(config.terminal.font_size),
                    cols: 120,
                    rows: 36,
                    scrollback: config.terminal.scrollback_lines,
                    line_height_multiplier: config.terminal.line_height,
                    padding: Edges::all(px(12.0)),
                    colors: terminal_palette(),
                };
                let terminal = cx.new(|cx| {
                    TerminalView::new(io.writer, io.reader, terminal_config, cx)
                        .with_resize_callback(move |cols, rows| {
                            resize.resize(TerminalDimensions {
                                cols: cols.min(u16::MAX as usize) as u16,
                                rows: rows.min(u16::MAX as usize) as u16,
                                pixel_width: 0,
                                pixel_height: 0,
                            });
                        })
                        .with_exit_callback(|_, _| {})
                });
                view.terminal = Some(terminal);

                let snapshots = io.snapshots;
                let snapshot_task = cx.spawn_in(window, async move |this, cx| {
                    while let Ok(snapshot) = snapshots.recv_async().await {
                        if this
                            .update_in(cx, |this, window, cx| {
                                let old_mode = this.effective_mode();
                                this.snapshot = snapshot;
                                let new_mode = this.effective_mode();
                                if old_mode != new_mode {
                                    this.route_focus(new_mode, window, cx);
                                }
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                });
                view._tasks.push(snapshot_task);

                let events = io.events;
                let event_task = cx.spawn_in(window, async move |this, cx| {
                    while let Ok(event) = events.recv_async().await {
                        if this
                            .update_in(cx, |this, _window, cx| {
                                this.handle_session_event(event);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                });
                view._tasks.push(event_task);
            }
            Err(error) => {
                view.status_message = Some(error.to_string());
                view.snapshot.status = SessionStatus::Failed;
            }
        }

        cx.subscribe_in(&composer, window, |this, state, event, window, cx| {
            if let InputEvent::PressEnter { secondary: false } = event {
                let command = state.read(cx).value().to_string();
                if command.trim().is_empty() {
                    return;
                }
                if let Some(session) = &this.session {
                    match session.queue_submit(command) {
                        Ok(()) => {
                            state.update(cx, |input, cx| input.replace("", window, cx));
                            this.status_message = None;
                        }
                        Err(error) => this.status_message = Some(error.to_string()),
                    }
                }
                cx.notify();
            }
        })
        .detach();

        view
    }

    #[must_use]
    pub fn title(&self) -> String {
        self.snapshot
            .title
            .clone()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                self.snapshot
                    .cwd
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| "shell".to_owned())
    }

    #[must_use]
    pub fn status(&self) -> SessionStatus {
        self.snapshot.status
    }

    fn effective_mode(&self) -> InteractionMode {
        if self.force_classic {
            InteractionMode::ClassicTerminalFallback
        } else {
            self.snapshot.interaction_mode
        }
    }

    fn route_focus(
        &self,
        mode: InteractionMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(mode, InteractionMode::NativePrompt) {
            self.composer.update(cx, |input, cx| input.focus(window, cx));
        } else if let Some(terminal) = &self.terminal {
            terminal.read(cx).focus_handle().focus(window);
        }
    }

    fn handle_session_event(&mut self, event: SessionEvent) {
        match event {
            SessionEvent::ChildExited(code) => {
                self.status_message = Some(match code {
                    Some(code) => format!("Shell exited with code {code}"),
                    None => "Shell exited".to_owned(),
                });
            }
            SessionEvent::ReaderClosed => {
                self.status_message = Some("PTY output stream closed".to_owned());
            }
            SessionEvent::Warning(message) | SessionEvent::Fatal(message) => {
                self.status_message = Some(message);
            }
        }
    }

    fn copy_block(&self, block: &BlockRecord, cx: &mut Context<Self>) {
        let mut text = String::new();
        text.push_str("$ ");
        text.push_str(&block.command);
        text.push('\n');
        text.push_str(&block.plain_output());
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn rerun(&mut self, command: String, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            if let Err(error) = session.queue_submit(command) {
                self.status_message = Some(error.to_string());
            }
        }
        cx.notify();
    }

    fn render_capture(&self) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .bg(Palette::background())
            .when_some(self.terminal.clone(), |this, terminal| this.child(terminal))
    }

    fn render_timeline(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blocks = self.snapshot.blocks.clone();
        let startup_lines = self.snapshot.startup_lines.clone();
        let cwd = self
            .snapshot
            .cwd
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "~".to_owned());
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(Palette::background())
            .child(
                div()
                    .id("block-timeline")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(startup_lines.iter().enumerate().map(|(index, line)| {
                        render_output_line(("startup-line", index), line, Palette::muted())
                    }))
                    .children(blocks.iter().enumerate().map(|(index, block)| {
                        self.render_block(index, block, window, cx)
                    })),
            )
            .child(self.render_composer(cwd, window, cx))
    }

    fn render_block(
        &mut self,
        index: usize,
        block: &BlockRecord,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = block.id;
        let collapsed = self.collapsed.contains(&id);
        let command = block.command.clone();
        let command_for_rerun = command.clone();
        let block_for_copy = block.clone();
        let status_color = match block.status {
            BlockStatus::Completed if block.exit_code.unwrap_or_default() == 0 => Palette::success(),
            BlockStatus::Completed => Palette::danger(),
            BlockStatus::Running | BlockStatus::RunningUnconfirmed | BlockStatus::Submitted => {
                Palette::accent()
            }
            BlockStatus::Cancelled | BlockStatus::FailedToSubmit => Palette::warning(),
        };
        let duration = block
            .duration_ms
            .map(format_duration)
            .unwrap_or_else(|| "running".to_owned());
        let cwd = block
            .cwd
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "~".to_owned());
        let output_len = block.output.len();
        let visible_start = output_len.saturating_sub(300);

        div()
            .id(("block", index))
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(Palette::border())
            .when(block.flags.used_alternate_screen, |this| this.bg(Palette::block_tint()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Palette::muted())
                                    .child(format!("{cwd}  ·  {duration}")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(px(13.5))
                                    .font_family("SF Mono")
                                    .text_color(Palette::foreground())
                                    .child(
                                        div()
                                            .text_color(Palette::success())
                                            .child(command),
                                    )
                                    .child(
                                        div()
                                            .size(px(6.0))
                                            .rounded_full()
                                            .bg(status_color),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                action_button(
                                    ("collapse", index),
                                    if collapsed { "Expand" } else { "Collapse" },
                                    cx.listener(move |this, _, _, cx| {
                                        if !this.collapsed.insert(id) {
                                            this.collapsed.remove(&id);
                                        }
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                action_button(
                                    ("copy", index),
                                    "Copy",
                                    cx.listener(move |this, _, _, cx| {
                                        this.copy_block(&block_for_copy, cx);
                                    }),
                                ),
                            )
                            .child(
                                action_button(
                                    ("rerun", index),
                                    "Run again",
                                    cx.listener(move |this, _, _, cx| {
                                        this.rerun(command_for_rerun.clone(), cx);
                                    }),
                                ),
                            ),
                    ),
            )
            .when(!collapsed, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .px_4()
                        .pb_4()
                        .when(visible_start > 0, |this| {
                            this.child(
                                div()
                                    .py_1()
                                    .text_size(px(11.0))
                                    .text_color(Palette::faint())
                                    .child(format!(
                                        "{} older lines virtualized in this view",
                                        visible_start
                                    )),
                            )
                        })
                        .children(
                            block.output[visible_start..]
                                .iter()
                                .enumerate()
                                .map(|(line_index, line)| {
                                    render_output_line(
                                        ("output-line", index * 100_000 + line_index),
                                        line,
                                        Palette::muted(),
                                    )
                                }),
                        )
                        .when(block.flags.used_alternate_screen, |this| {
                            this.child(
                                div()
                                    .mt_2()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(Palette::surface_muted())
                                    .text_size(px(11.0))
                                    .text_color(Palette::muted())
                                    .child("Interactive alternate-screen session completed"),
                            )
                        }),
                )
            })
    }

    fn render_composer(
        &self,
        cwd: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let force_classic = self.force_classic;
        div()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(Palette::border())
            .bg(Palette::background())
            .px_4()
            .pt_2()
            .pb_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(chip("▣", cwd))
                            .child(chip("⑂", "main"))
                            .child(chip("±", "0")),
                    )
                    .child(
                        action_button(
                            "classic-mode",
                            if force_classic { "Return to blocks" } else { "Classic mode" },
                            cx.listener(|this, _, window, cx| {
                                this.force_classic = !this.force_classic;
                                this.route_focus(this.effective_mode(), window, cx);
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .rounded_lg()
                    .bg(Palette::surface_muted())
                    .border_1()
                    .border_color(Palette::border())
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .pt_1()
                            .pr_2()
                            .text_color(Palette::accent())
                            .font_family("SF Mono")
                            .child("❯"),
                    )
                    .child(Input::new(&self.composer).appearance(false)),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(10.5))
                    .text_color(Palette::faint())
                    .child("⌘↵ new agent conversation")
                    .child(
                        self.status_message
                            .clone()
                            .unwrap_or_else(|| mode_label(self.effective_mode()).to_owned()),
                    ),
            )
    }
}

impl Render for PaneView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.effective_mode();
        div()
            .size_full()
            .bg(Palette::background())
            .text_color(Palette::foreground())
            .when(
                matches!(
                    mode,
                    InteractionMode::ClassicTerminalFallback
                        | InteractionMode::InlinePassthrough
                        | InteractionMode::AlternateScreenCapture
                ),
                |this| this.child(self.render_capture()),
            )
            .when(matches!(mode, InteractionMode::NativePrompt), |this| {
                this.child(self.render_timeline(window, cx))
            })
    }
}

fn action_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .rounded_md()
        .px_2()
        .py_1()
        .text_size(px(10.5))
        .text_color(Palette::muted())
        .hover(|this| this.bg(Palette::surface_raised()).text_color(Palette::foreground()))
        .child(label.into())
        .on_click(listener)
}

fn chip(icon: &'static str, value: impl Into<String>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(Palette::border())
        .bg(Palette::surface_muted())
        .px_2()
        .py_1()
        .text_size(px(10.5))
        .text_color(Palette::muted())
        .child(icon)
        .child(value.into())
}

fn render_output_line(
    id: impl Into<gpui::ElementId>,
    line: &StyledLine,
    fallback: gpui::Rgba,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .min_h(px(19.0))
        .font_family("SF Mono")
        .text_size(px(12.5))
        .children(line.runs.iter().map(|run| {
            let color = run.style.foreground.map(domain_color).unwrap_or(fallback);
            div().text_color(color).child(run.text.clone())
        }))
}

fn format_duration(milliseconds: u64) -> String {
    if milliseconds < 1_000 {
        format!("{milliseconds} ms")
    } else if milliseconds < 60_000 {
        format!("{:.2} s", milliseconds as f64 / 1_000.0)
    } else {
        format!("{:.1} min", milliseconds as f64 / 60_000.0)
    }
}

fn mode_label(mode: InteractionMode) -> &'static str {
    match mode {
        InteractionMode::NativePrompt => "native prompt",
        InteractionMode::InlinePassthrough => "interactive capture",
        InteractionMode::AlternateScreenCapture => "alternate screen",
        InteractionMode::ClassicTerminalFallback => "classic terminal fallback",
    }
}
