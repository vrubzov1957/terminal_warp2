use gpui::{App, AppContext, Application, Bounds, WindowBounds, WindowOptions, px, size};
use gpui_component::Root;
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

        let bounds = Bounds::centered(None, size(px(1500.0), px(860.0)), cx);
        cx.open_window(
            WindowOptions {
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(920.0), px(560.0))),
                app_id: Some("dev.nexus.NexusTerminal".to_owned()),
                ..Default::default()
            },
            |window, cx| {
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
