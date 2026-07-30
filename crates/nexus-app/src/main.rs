use gpui::{App, AppContext, Application, TitlebarOptions, WindowBounds, WindowOptions, px, size};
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

        let bounds = WindowBounds::centered(size(px(1180.0), px(720.0)), cx);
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
                window_min_size: Some(size(px(760.0), px(480.0))),
                is_movable: true,
                is_resizable: true,
                is_minimizable: true,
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
