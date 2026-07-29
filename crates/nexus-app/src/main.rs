use gpui::{App, AppContext, Application, Bounds, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, Theme};
use nexus_domain::AppConfig;
use nexus_ui::WorkspaceView;
use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    if nexus_ssh::maybe_run_askpass_helper() {
        return Ok(());
    }
    init_tracing();

    Application::new().run(move |cx: &mut App| {
        gpui_component::init(cx);
        nexus_ui::init(cx);

        let config = AppConfig::load_or_default().unwrap_or_else(|error| {
            tracing::warn!(%error, "using default configuration");
            AppConfig::default()
        });
        let theme = Theme::global_mut(cx);
        theme.mono_font_family = config.terminal.resolved_font_family().to_owned().into();
        theme.mono_font_size = px(config.terminal.font_size);

        let bounds = Bounds::centered(None, size(px(1500.0), px(860.0)), cx);
        cx.open_window(
            WindowOptions {
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(920.0), px(560.0))),
                app_id: Some("dev.nexus.NexusTerminal".to_owned()),
                ..Default::default()
            },
            move |window, cx| {
                let workspace = cx.new(|cx| WorkspaceView::new(window, cx));
                cx.new(|cx| Root::new(workspace, window, cx))
            },
        )
        .expect("failed to open Nexus Terminal window");
    });

    Ok(())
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
