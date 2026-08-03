use gpui::{App, AppContext, Application, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, Theme, highlighter::HighlightTheme};
use nexus_domain::AppConfig;
use nexus_ui::WorkspaceView;
use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    if nexus_ssh::maybe_run_askpass_helper() {
        return Ok(());
    }
    init_tracing();

    let application = Application::new();
    application.on_reopen(|cx| {
        if cx.windows().is_empty() {
            if let Err(error) = open_main_window(cx) {
                tracing::error!(%error, "failed to reopen Nexus Terminal window");
            }
        }
        cx.activate(true);
    });
    application.run(|cx: &mut App| {
        gpui_component::init(cx);
        nexus_ui::init(cx);
        open_main_window(cx).expect("failed to open Nexus Terminal window");
    });

    Ok(())
}

fn open_main_window(cx: &mut App) -> anyhow::Result<()> {
    let config = AppConfig::load_or_default().unwrap_or_else(|error| {
        tracing::warn!(%error, "using default configuration");
        AppConfig::default()
    });
    configure_theme(&config, cx);

    let bounds = WindowBounds::centered(size(px(960.0), px(600.0)), cx);
    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: None,
                appears_transparent: true,
                // Let AppKit own traffic-light placement. A custom frame works in a normal
                // borderless-looking window, but GPUI 0.2.x does not reliably restore it
                // during the native fullscreen titlebar reveal transition.
                traffic_light_position: None,
            }),
            window_bounds: Some(bounds),
            window_min_size: Some(size(px(640.0), px(420.0))),
            is_movable: true,
            is_resizable: true,
            is_minimizable: true,
            app_id: Some("dev.nexus.NexusTerminal".to_owned()),
            ..Default::default()
        },
        move |window, cx| {
            let workspace = cx.new(|cx| WorkspaceView::new(window, cx));
            let weak_workspace = workspace.downgrade();
            window.on_window_should_close(cx, move |_window, cx| {
                weak_workspace
                    .update(cx, |workspace, cx| workspace.should_close_window(cx))
                    .unwrap_or(true)
            });
            cx.new(|cx| Root::new(workspace, window, cx))
        },
    )?;
    Ok(())
}

fn configure_theme(config: &AppConfig, cx: &mut App) {
    let theme = Theme::global_mut(cx);
    theme.mono_font_family = config.terminal.resolved_font_family().to_owned().into();
    theme.mono_font_size = px(config.terminal.font_size);
    // Nexus always renders a dark terminal surface, independently of the macOS
    // appearance setting. Pin the editor syntax palette to the matching built-in
    // dark theme so Bash/Zsh Tree-sitter spans do not inherit low-contrast light
    // editor colors. This does not change command parsing or execution semantics.
    theme.highlight_theme = HighlightTheme::default_dark();
    theme.muted_foreground = gpui::rgb(0x9aa9b6).into();
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(
            "nexus_app=info,nexus_session=info,nexus_terminal=info,nexus_ssh=info,nexus_ui=info",
        )
    });
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .compact()
        .try_init();
}
