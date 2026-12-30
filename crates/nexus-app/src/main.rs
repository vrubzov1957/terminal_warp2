// A release build must be a GUI-subsystem process: with the default console subsystem Windows
// allocates a black console window alongside the GPUI window (the second window users see when
// launching a packaged build). Debug builds keep the console so `cargo run` output and tracing
// stay visible in the developer's terminal; the packaged artifact is always release.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use gpui::{
    App, AppContext, Menu, MenuItem, SystemMenuType, Task, TaskExt as _, TitlebarOptions,
    WindowAppearance, WindowBounds, WindowHandle, WindowOptions, actions, px, size,
};
use gpui_component::{Root, Theme, ThemeMode, highlighter::HighlightTheme};
use nexus_domain::AppConfig;
#[cfg(windows)]
use nexus_process::install_console_termination_handler;
#[cfg(unix)]
use nexus_process::{exit_immediately, restore_default_dispositions};
use nexus_ui::{
    LaunchRequest, OpenSettings, WorkspaceView, normalized_font_family_names,
    resolve_runtime_terminal_font_family,
};
use std::{borrow::Cow, sync::Arc};

mod cli_path;

// `Result` is kept for process-exit semantics and future `?` propagation even though
// every current path returns `Ok`.
#[allow(clippy::unnecessary_wraps)]
fn main() -> anyhow::Result<()> {
    if nexus_ssh::maybe_run_askpass_helper() {
        return Ok(());
    }
    // The configuration is read before the subscriber is installed because it decides
    // whether diagnostics are persisted at all. A packaged `.app` has no terminal, so
    // "did the user enable file logging" cannot be answered after the fact.
    let config = AppConfig::load_or_default().unwrap_or_else(|error| {
        eprintln!("[nexus] using default configuration: {error}");
        AppConfig::default()
    });
    init_tracing(&config);
    nexus_i18n::set_language(config.language);
    nexus_ui::spawn_ui_stall_watchdog();
    cli_path::spawn_install();
    install_signal_watchdog();

    let launch = launch_request();
    // Opening a folder from the file manager must add a tab to the window the user already has.
    // Windows starts a *new process* for that, so the directory travels over the launch channel and
    // this process exits without ever creating a window. Only the process that ends up owning the
    // channel continues; if there is nothing to own, it becomes the owner.
    if forward_launch_to_running_instance(&launch) {
        return Ok(());
    }
    let launch_feed = start_launch_feed();
    // One background probe for the process footprint. It is started here, not in a library, so
    // tests and tooling never pay for it; the workspace reads the published level on its topology
    // clock and releases caches when the process approaches the memory budget.
    let _memory_pressure_monitor = nexus_platform_memory::MemoryPressureMonitor::start(
        nexus_platform_memory::DEFAULT_MONITOR_INTERVAL,
    );
    // Pick the PTY owner once per process. In daemon mode this connects to (or autostarts) the
    // background server before the first window exists, so `AppServices` can hand pane attaches to
    // it. A failed start is remembered and every pane falls back to in-process sessions.
    let daemon_client = nexus_client::initialize_global();
    tracing::info!(
        backend = ?nexus_client::backend_mode(),
        daemon = daemon_client.is_some(),
        endpoint = daemon_client.as_ref().map(nexus_client::DaemonClient::endpoint),
        "session backend selected"
    );
    // Remote hosts carry their own helper binary. Keep it in step with the installed app in the
    // background; a host with live panes is left alone until it becomes idle. This deliberately
    // never delays startup and never fails the app.
    nexus_client::spawn_remote_helper_updater();
    // Durable block output. Installed before any window/session exists so the terminal model can
    // stream rows into it from the first command. The store is fail-open: if the database cannot
    // be opened, sessions keep the previous in-memory behavior. In daemon mode the daemon is the
    // only continuous writer; this process only pages and migrates old archives (WAL serializes
    // the occasional migration write).
    let _output_store = nexus_output_store::install_default();
    // A reopened window restores the user's session set; the directory this process was started
    // with is a property of the launch, not of every later window it opens.
    let reopen_launch = LaunchRequest::default();
    // GPUI 0.3 has no `Application::new()`: a process picks its windowing and text backends
    // through `gpui_platform`, which is the only constructor the new line exposes.
    let application = gpui_platform::application();
    // macOS Finder Services ("New Nexus Tab Here") forward the selected folder on the same
    // launch-message channel the Windows launch feed uses, so the window opens an extra tab.
    #[cfg(target_os = "macos")]
    let launch_feed =
        launch_feed.or_else(|| Some(nexus_macos_services::install_services_provider()));
    application.on_reopen(move |cx| {
        if cx.windows().is_empty() {
            open_main_window(cx, &reopen_launch, None).detach_and_log_err(cx);
        }
        cx.activate(true);
    });
    application.run(move |cx: &mut App| {
        gpui_component::init(cx);
        register_bundled_hack(cx);
        register_terminal_fallback_pack(cx);
        nexus_ui::init(cx);
        // A notification click must land on the finished tab, not on whatever window happens to
        // be frontmost. GPUI delivers the response on the foreground executor; reopen a window
        // when the app is resident with none.
        cx.on_system_notification_response(|response, cx| {
            cx.activate(true);
            let tag = response.tag.to_string();
            if !nexus_ui::focus_notification_target(&tag, cx) && cx.windows().is_empty() {
                let window = open_main_window(cx, &LaunchRequest::default(), None);
                cx.spawn(async move |cx| match window.await {
                    Ok(_) => {
                        // The new workspace is built during the open; retry on the next tick so
                        // the click lands on the finished tab instead of the restored default.
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(200))
                            .await;
                        cx.update(|cx| {
                            nexus_ui::focus_notification_target(&tag, cx);
                        });
                    }
                    Err(error) => {
                        tracing::warn!(%error, "failed to open a window for a notification click");
                    }
                })
                .detach();
            }
        });
        configure_native_application(cx);
        // A packaged macOS app behaves like Rex: the red traffic light only closes the window,
        // the icon stays in the Dock and clicking it reopens the window attached to the same
        // daemon sessions. A dev binary still terminates so the shell that launched it (just dev /
        // run-dev.sh) regains its prompt instead of silently keeping a windowless app alive.
        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                if keeps_running_without_windows() {
                    tracing::info!(
                        "last window closed; staying resident with background sessions attached"
                    );
                } else {
                    tracing::info!("last window closed; detaching from background sessions");
                    // Close the client so the daemon detaches immediately. Panes keep running.
                    if let Some(client) = nexus_client::global() {
                        client.close();
                    }
                    cx.quit();
                }
            }
        })
        .detach();
        let window = open_main_window(cx, &launch, launch_feed);
        cx.spawn(async move |cx| match window.await {
            Ok(handle) => {
                #[cfg(feature = "visual-test-capture")]
                cx.update(|cx| {
                    spawn_visual_test_close_window(handle, cx);
                    install_visual_test_capture(handle, cx);
                    install_visual_test_resize(handle, cx);
                    install_visual_test_actions(handle, cx);
                    install_visual_test_input(handle, cx);
                });
                #[cfg(not(feature = "visual-test-capture"))]
                let _ = handle;
            }
            Err(error) => {
                tracing::error!(%error, "failed to open Nexus Terminal window");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });

    // `application.run` returns after the event loop quits. Flush the last <256-row capture
    // buffer so a command that finished just before the user closed the window is not lost.
    nexus_output_store::flush_global();
    Ok(())
}

/// Whether closing the last window should leave the process running in the Dock.
///
/// Packaged macOS apps stay resident: the window is only a view over long-lived daemon sessions,
/// so closing it must not end the application. The Dock icon then reopens the window through
/// `application.on_reopen`, which attaches to the same panes. Development binaries keep the old
/// "close = exit" behavior so a shell that ran `just dev` gets its prompt back.
fn keeps_running_without_windows() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::env::current_exe()
            .is_ok_and(|executable| keeps_running_for_executable(Some(&executable)))
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
fn keeps_running_for_executable(executable: Option<&std::path::Path>) -> bool {
    executable.is_some_and(|path| path.to_string_lossy().contains(".app/Contents/MacOS/"))
}

/// Ctrl+C / SIGTERM / SIGHUP sent to the launching terminal must always terminate the
/// app: a GUI process that survives its controlling terminal's interrupt strands the
/// developer shell that launched `just dev`. Funnel all termination signals into one
/// watchdog thread and exit deterministically. `signal-hook::iterator` registers the
/// handlers and blocks the signals before any platform thread exists (this runs at the
/// very start of `main`), so delivery cannot race GPUI's executor startup. Closing the
/// PTY master fds during exit delivers SIGHUP to the managed shell sessions — exactly
/// what happens when a physical terminal window closes.
#[cfg(unix)]
fn install_signal_watchdog() {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    let termination_signals = [SIGHUP, SIGINT, SIGTERM];
    let mut signals = match signal_hook::iterator::Signals::new(termination_signals) {
        Ok(signals) => signals,
        Err(error) => {
            tracing::warn!(
                %error,
                "termination-signal watchdog unavailable; restoring default dispositions"
            );
            // Default dispositions cannot be assumed: a launcher may have started this
            // process with SIG_IGN inherited (async job control does exactly that), which
            // survives exec. Restore the kernel defaults explicitly instead.
            restore_default_dispositions(&termination_signals);
            return;
        }
    };
    std::thread::Builder::new()
        .name("nexus-signal-watchdog".to_owned())
        .spawn(move || {
            // The first delivered termination signal ends the process; there is no
            // recovery path to resume iterating for further signals.
            if let Some(signo) = signals.forever().next() {
                tracing::warn!(signo, "termination signal received; exiting Nexus Terminal");
                arm_termination_deadline(128 + signo);
                std::process::exit(128 + signo);
            }
        })
        .expect("failed to spawn the Nexus signal watchdog thread");
}

/// Windows has no POSIX signals and `signal-hook` compiles out its signal iterator there,
/// so "the launching terminal went away" is handled natively instead: install a console
/// control handler (Ctrl+C / Ctrl+Break / console close) that defers to the OS default
/// termination. A GUI process launched without a console still behaves correctly — the
/// handler is simply never delivered.
#[cfg(windows)]
fn install_signal_watchdog() {
    if !install_console_termination_handler() {
        tracing::warn!(
            "console termination handler could not be installed; relying on the OS default handler"
        );
    }
}

/// Guarantee that termination never wedges: `std::process::exit` runs libc atexit/dyld
/// teardown (AppKit/Metal/native engine destructors) which has been observed to stall on
/// some machines. A fallback thread force-kills the process with `libc::_exit` — the kernel
/// closes every fd for us, which still delivers SIGHUP to the managed PTY sessions, but no
/// teardown code can block it.
///
/// The fallback body must stay allocation-free and lock-free: a wedged `exit()` typically
/// holds the allocator or dyld locks, so anything as innocent as a tracing record here
/// deadlocks behind the very teardown this thread exists to escape.
#[cfg(unix)]
fn arm_termination_deadline(exit_code: i32) {
    std::thread::Builder::new()
        .name("nexus-termination-deadline".to_owned())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            exit_immediately(exit_code);
        })
        .ok();
}

actions!(nexus_terminal, [QuitNexus, QuitAndKillBackground]);

fn register_bundled_hack(cx: &mut App) {
    const FACES: [&[u8]; 4] = [
        include_bytes!("../../../assets/fonts/hack/Hack-Regular.ttf"),
        include_bytes!("../../../assets/fonts/hack/Hack-Bold.ttf"),
        include_bytes!("../../../assets/fonts/hack/Hack-Italic.ttf"),
        include_bytes!("../../../assets/fonts/hack/Hack-BoldItalic.ttf"),
    ];
    if FACES.iter().any(|face| !font_payload_looks_valid(face)) {
        tracing::info!(
            "bundled Hack font slots are placeholders; using an installed Hack family or runtime fallback"
        );
        return;
    }
    let fonts = FACES
        .into_iter()
        .map(Cow::Borrowed)
        .collect::<Vec<Cow<'static, [u8]>>>();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        tracing::warn!(%error, "bundled Hack fonts could not be registered");
    } else {
        tracing::info!("registered bundled Hack terminal font family");
    }
}

fn font_payload_looks_valid(payload: &[u8]) -> bool {
    payload.len() >= 12
        && (payload.starts_with(b"\x00\x01\x00\x00")
            || payload.starts_with(b"OTTO")
            || payload.starts_with(b"ttcf")
            || payload.starts_with(b"true")
            || payload.starts_with(b"typ1"))
}

fn register_terminal_fallback_pack(cx: &mut App) {
    const HACK_NERD_FACES: [&[u8]; 4] = [
        include_bytes!("../../../assets/fonts/fallback/HackNerdFont-Regular.ttf"),
        include_bytes!("../../../assets/fonts/fallback/HackNerdFont-Bold.ttf"),
        include_bytes!("../../../assets/fonts/fallback/HackNerdFont-Italic.ttf"),
        include_bytes!("../../../assets/fonts/fallback/HackNerdFont-BoldItalic.ttf"),
    ];
    const SINGLE_FACES: [(&str, &[u8]); 2] = [
        (
            "Noto Color Emoji",
            include_bytes!("../../../assets/fonts/fallback/NotoColorEmoji-Regular.ttf"),
        ),
        (
            "Noto Sans Symbols 2",
            include_bytes!("../../../assets/fonts/fallback/NotoSansSymbols2-Regular.ttf"),
        ),
    ];

    let mut fonts = Vec::<Cow<'static, [u8]>>::new();
    let mut missing = Vec::<&'static str>::new();
    if HACK_NERD_FACES
        .iter()
        .all(|payload| font_payload_looks_valid(payload))
    {
        fonts.extend(HACK_NERD_FACES.into_iter().map(Cow::Borrowed));
    } else {
        missing.push("Hack Nerd Font");
    }
    for (family, payload) in SINGLE_FACES {
        if font_payload_looks_valid(payload) {
            fonts.push(Cow::Borrowed(payload));
        } else {
            missing.push(family);
        }
    }

    let registered_faces = fonts.len();
    if !fonts.is_empty() {
        if let Err(error) = cx.text_system().add_fonts(fonts) {
            tracing::warn!(%error, "terminal fallback font pack could not be registered");
        } else {
            tracing::info!(
                registered_faces,
                "registered deterministic Warp-compatible terminal fallback font payloads"
            );
        }
    }
    if !missing.is_empty() {
        tracing::warn!(
            missing_families = ?missing,
            "terminal fallback pack is incomplete/placeholders; visual parity is degraded until the real payloads are installed"
        );
    }
}

fn configure_native_application(cx: &mut App) {
    // GPUI 0.2.2's own native-menu example activates the application and installs menus before
    // opening the first window. On macOS this makes Nexus the NSApplication menu-bar owner rather
    // than leaving the previously active application's name/menu visible above our window.
    cx.activate(true);
    cx.on_action(quit_nexus);
    cx.on_action(quit_and_kill_background);
    cx.set_menus(vec![Menu {
        name: nexus_i18n::tr("Nexus Terminal").into(),
        disabled: false,
        items: vec![
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(nexus_i18n::tr("Settings…"), OpenSettings),
            MenuItem::separator(),
            MenuItem::action(nexus_i18n::tr("Quit Nexus Terminal"), QuitNexus),
            MenuItem::action(
                nexus_i18n::tr("Quit & Kill Background Sessions"),
                QuitAndKillBackground,
            ),
        ],
    }]);
}

fn quit_nexus(_: &QuitNexus, cx: &mut App) {
    if let Some(client) = nexus_client::global() {
        client.close();
    }
    cx.quit();
}

fn quit_and_kill_background(_: &QuitAndKillBackground, cx: &mut App) {
    // `stop_global` also handles the fallback case where this app runs in-process but an older
    // daemon record is still reachable.
    if let Err(error) = nexus_client::stop_global(true) {
        tracing::warn!(%error, "could not stop the background daemon");
    }
    cx.quit();
}

/// What the operating system asked this process to open.
///
/// Windows makes a terminal reachable from the file manager in two ways, and both arrive here: a
/// directory on the command line, and the working directory Explorer starts the executable in when
/// the user types its path into the address bar. `LaunchRequest` owns the decision (including the
/// rule that only the file manager's inherited cwd counts), so it is testable without a window.
fn launch_request() -> LaunchRequest {
    let arguments: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let process_cwd = std::env::current_dir().ok();
    let launcher = launcher_name();
    // A launch that inherits the executable's own directory (a shortcut without a "Start in"
    // folder) asks for nothing; the parser needs to know where the binary lives to tell that apart
    // from a folder the user actually opened.
    let executable_directory = std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(std::path::Path::to_path_buf));
    let request = LaunchRequest::from_arguments(
        &arguments,
        process_cwd.as_deref(),
        launcher.as_deref(),
        executable_directory.as_deref(),
    );
    tracing::info!(
        directory = ?request.directory,
        ephemeral = request.ephemeral,
        launcher = ?launcher,
        "resolved the launch request"
    );
    request
}

/// Hand the launch to the Nexus that is already running.
///
/// `true` means the running window received it and this process must exit; `false` means no
/// instance took the request and the caller carries on as the (new) primary. A launch that named a
/// directory asks for one extra tab; a launch that named nothing only asks the existing window to
/// come forward — starting a second Nexus for it would restore the same tab set twice and then race
/// the first window over the persisted topology.
///
/// The elevated instance never forwards: it must open its own window, and the channel belongs to a
/// non-elevated process it could not reach anyway.
fn forward_launch_to_running_instance(launch: &LaunchRequest) -> bool {
    #[cfg(windows)]
    {
        use nexus_process::launch_channel;

        if launch.ephemeral {
            return false;
        }
        let forwarded = match launch.directory.as_deref() {
            Some(directory) => launch_channel::forward_launch(directory).map(|()| {
                tracing::info!(
                    cwd = %directory.display(),
                    "handed the launch to the running Nexus window; exiting without a window"
                );
            }),
            None => launch_channel::forward_activate().map(|()| {
                tracing::info!(
                    "asked the running Nexus window to come forward; this launch opened no window"
                );
            }),
        };
        match forwarded {
            Ok(()) => true,
            Err(error) => {
                tracing::debug!(
                    %error,
                    "no running Nexus accepted the launch; opening a window"
                );
                false
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = launch;
        false
    }
}

/// Start serving later launches, returning the receiver the first window listens on.
///
/// `None` means this process does not serve the channel: it is the elevated instance (which must
/// not adopt a window's tab set), or the pipe name is already owned. In both cases a later launch
/// falls back to opening its own window, which is the behaviour from before this feature existed.
fn start_launch_feed() -> Option<flume::Receiver<nexus_process::launch_channel::LaunchMessage>> {
    #[cfg(not(windows))]
    {
        None
    }
    #[cfg(windows)]
    {
        if nexus_process::is_elevated().unwrap_or(false) {
            tracing::info!("elevated instance: not serving the launch channel");
            return None;
        }
        let channel = match nexus_process::launch_channel::listen_for_launches() {
            Ok(channel) => channel,
            Err(error) => {
                tracing::warn!(
                    %error,
                    "the launch channel is unavailable; extra launches open their own window"
                );
                return None;
            }
        };
        let (sender, receiver) = flume::unbounded();
        let spawn = std::thread::Builder::new()
            .name("nexus-launch-feed".to_owned())
            .spawn(move || {
                while let Some(message) = channel.receive()
                    && sender.send(message).is_ok()
                {}
            });
        if let Err(error) = spawn {
            tracing::warn!(%error, "the launch feed thread could not be started");
            return None;
        }
        Some(receiver)
    }
}

/// Name of the process that started Nexus, when the platform exposes it.
fn launcher_name() -> Option<String> {
    #[cfg(windows)]
    {
        match nexus_process::parent_process_name() {
            Ok(name) => Some(name),
            Err(error) => {
                tracing::debug!(%error, "the launching process could not be identified");
                None
            }
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn open_main_window(
    cx: &mut App,
    launch: &LaunchRequest,
    mut launch_feed: Option<flume::Receiver<nexus_process::launch_channel::LaunchMessage>>,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let config = AppConfig::load_or_default().unwrap_or_else(|error| {
        tracing::warn!(%error, "using default configuration");
        AppConfig::default()
    });
    // Install a first theme before the window exists so `configure_theme` and the very first
    // frame read a Rex palette. A System-mode window is corrected to the real OS appearance
    // inside the window closure as soon as `Window::appearance()` is available.
    let _ = nexus_domain::theme::set_active_theme_key(config.appearance.resolved_theme_key(true));
    configure_theme(&config, cx);

    let bounds = WindowBounds::centered(None, size(px(960.0), px(600.0)), cx);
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
            app_owns_titlebar_drag: true,
            app_id: Some("dev.nexus.NexusTerminal".to_owned()),
            ..Default::default()
        },
        {
            let config = config.clone();
            let launch = launch.clone();
            move |window, cx| {
                let os_dark = matches!(
                    window.appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                );
                let _ = nexus_domain::theme::set_active_theme_key(
                    config.appearance.resolved_theme_key(os_dark),
                );
                nexus_ui::apply_component_theme(cx);
                let workspace = cx.new(|cx| {
                    let mut workspace =
                        WorkspaceView::new_for_launch(window, cx, config.clone(), &launch);
                    // Only the first window takes the feed; a window opened later (reopen) must not
                    // compete with it for the directories the file manager asks for.
                    if let Some(feed) = launch_feed.take() {
                        workspace.install_launch_feed(window, cx, feed);
                    }
                    workspace
                });
                #[cfg(feature = "visual-test-capture")]
                spawn_visual_test_commands(workspace.downgrade(), cx);
                #[cfg(feature = "visual-test-capture")]
                spawn_visual_test_quit(cx);
                let weak_workspace = workspace.downgrade();
                window.on_window_should_close(cx, move |_window, cx| {
                    weak_workspace
                        .update(cx, nexus_ui::WorkspaceView::should_close_window)
                        .unwrap_or(true)
                });
                cx.new(|cx| Root::new(workspace, window, cx))
            }
        },
    )
}

/// Permission-free self-capture for `scripts/visual-test.sh`.
///
/// The harness must not ask the developer to grant Screen Recording to their terminal (that would
/// expose every window they have). GPUI can render the last frame of *this* window to an RGBA
/// image offscreen; this task writes those frames as PNGs at a fixed cadence. It is compiled only
/// with the `visual-test-capture` feature and does nothing when the environment variable is unset.
#[cfg(feature = "visual-test-capture")]
fn install_visual_test_capture(handle: WindowHandle<Root>, cx: &mut App) {
    use std::{path::PathBuf, time::Duration};

    let Some(directory) = std::env::var_os("NEXUS_VISUAL_TEST_CAPTURE_DIR").map(PathBuf::from)
    else {
        return;
    };
    let interval_ms = std::env::var("NEXUS_VISUAL_TEST_CAPTURE_INTERVAL_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(500)
        .max(50);
    let limit = std::env::var("NEXUS_VISUAL_TEST_CAPTURE_LIMIT")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(240)
        .max(1);
    if let Err(error) = std::fs::create_dir_all(&directory) {
        tracing::warn!(%error, path = %directory.display(), "visual-test capture directory unavailable");
        return;
    }
    let settings_directory = directory.clone();
    cx.spawn(async move |cx| {
        for index in 0..limit {
            cx.background_executor()
                .timer(Duration::from_millis(interval_ms))
                .await;
            let path = directory.join(format!("app-{index:04}.png"));
            let saved = handle.update(cx, |_, window, _| {
                let image = window.render_to_image()?;
                image.save(&path).map_err(anyhow::Error::from)
            });
            match saved {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::warn!(%error, path = %path.display(), "visual-test capture failed");
                }
                Err(error) => {
                    tracing::debug!(%error, "visual-test window closed; stopping capture");
                    break;
                }
            }
        }
    })
    .detach();

    // A second host: capture the dedicated Settings window with its own prefix so the harness can
    // select it without depending on Screen Recording permission or CGWindowName.
    let main_window_id = gpui::AnyWindowHandle::from(handle).window_id();
    cx.spawn(async move |cx| {
        for index in 0..limit {
            cx.background_executor()
                .timer(Duration::from_millis(interval_ms))
                .await;
            let windows = cx.update(|cx| cx.windows());
            for window in windows {
                // The only non-main window is the Settings host. Match by id: GPUI's
                // `window_title()` is macOS-only and returns an empty string on Windows.
                if window.window_id() == main_window_id {
                    continue;
                }
                let path = settings_directory.join(format!("settings-{index:04}.png"));
                match window.update(cx, |_, window, _| {
                    let image = window.render_to_image()?;
                    image.save(&path).map_err(anyhow::Error::from)
                }) {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        tracing::warn!(%error, path = %path.display(), "settings capture failed");
                    }
                    Err(_) => break,
                }
            }
        }
    })
    .detach();
}

/// Resize the window on a schedule for the visual regression run.
///
/// Format: `WxH@MILLISECONDS[,WxH@MILLISECONDS…]`, measured from window creation. This exercises
/// the real resize path (PTY geometry, completed-output reflow, timeline re-anchoring) without
/// Accessibility automation or a window manager.
#[cfg(feature = "visual-test-capture")]
fn install_visual_test_resize(handle: WindowHandle<Root>, cx: &mut App) {
    use std::time::Duration;

    let Ok(spec) = std::env::var("NEXUS_VISUAL_TEST_RESIZE") else {
        return;
    };
    let mut schedule = Vec::new();
    for entry in spec
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        let Some((geometry, delay)) = entry.split_once('@') else {
            tracing::warn!(entry, "visual-test resize entry is missing '@'");
            continue;
        };
        let Some((width, height)) = geometry.split_once('x') else {
            tracing::warn!(entry, "visual-test resize entry is missing 'x'");
            continue;
        };
        let (Ok(width), Ok(height), Ok(delay)) = (
            width.parse::<f32>(),
            height.parse::<f32>(),
            delay.parse::<u64>(),
        ) else {
            tracing::warn!(entry, "visual-test resize entry is malformed");
            continue;
        };
        schedule.push((size(px(width), px(height)), delay));
    }
    if schedule.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        let mut elapsed = 0u64;
        for (target, at) in schedule {
            let wait = at.saturating_sub(elapsed);
            if wait > 0 {
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
            }
            elapsed = elapsed.saturating_add(wait);
            let _ = handle.update(cx, |_, window, _| window.resize(target));
        }
    })
    .detach();
}

/// Dispatch workspace actions on a schedule for the visual regression run.
///
/// Format: newline-separated stable names handled by `nexus_ui::dispatch_named_action`
/// (`new-tab`, `close-tab`, `open-settings`, filters, …). This drives the real action handlers
/// without synthetic pointer coordinates. Compiled only with the `visual-test-capture` feature.
#[cfg(feature = "visual-test-capture")]
fn install_visual_test_actions(handle: WindowHandle<Root>, cx: &mut App) {
    use std::time::Duration;

    let Ok(script) = std::env::var("NEXUS_VISUAL_TEST_ACTIONS") else {
        return;
    };
    let startup_ms = std::env::var("NEXUS_VISUAL_TEST_ACTION_STARTUP_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(2_500);
    let delay_ms = std::env::var("NEXUS_VISUAL_TEST_ACTION_DELAY_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(1_500)
        .max(100);
    let actions = script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    if actions.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(startup_ms))
            .await;
        for action in actions {
            match handle.update(cx, |_, window, cx| {
                nexus_ui::dispatch_named_action(&action, window, cx)
            }) {
                Ok(true) => {}
                Ok(false) => tracing::warn!(%action, "visual-test action is unknown"),
                Err(error) => {
                    tracing::debug!(%error, "visual-test window closed; stopping actions");
                    break;
                }
            }
            cx.background_executor()
                .timer(Duration::from_millis(delay_ms))
                .await;
        }
    })
    .detach();
}

/// Synthesise pointer and keyboard input for the visual harness.
///
/// `NEXUS_VISUAL_TEST_INPUT` is newline-separated and supports:
/// `key:ctrl-t`, `type:src/workspace` (`\s` types a space so a trailing separator survives
/// line trimming), `click:720,350`, `rclick:720,350`, `move:720,350`,
/// `drag:720,350,860,470` (press/glide/release),
/// `scroll:480,300,0,120` (pixel delta) and `scroll:480,300,0,1,lines` (notched wheel lines).
/// Coordinates are GPUI window points (the self-capture image is 2x on Retina). This exercises
/// the real hit-testing/focus/keybinding paths instead of calling action handlers directly.
///
/// Input is dispatched from `Window::defer` rather than inside `WindowHandle::update`: the latter
/// keeps the root view borrowed, and key/mouse handlers that notify the root panic with
/// "cannot update Root while it is already being updated".
#[cfg(feature = "visual-test-capture")]
fn install_visual_test_input(handle: WindowHandle<Root>, cx: &mut App) {
    use std::time::Duration;

    let Ok(script) = std::env::var("NEXUS_VISUAL_TEST_INPUT") else {
        return;
    };
    let startup_ms = std::env::var("NEXUS_VISUAL_TEST_INPUT_STARTUP_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(2_500);
    let delay_ms = std::env::var("NEXUS_VISUAL_TEST_INPUT_DELAY_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(700)
        .max(50);
    let target_settings = std::env::var("NEXUS_VISUAL_TEST_INPUT_WINDOW")
        .is_ok_and(|value| value.trim().eq_ignore_ascii_case("settings"));
    let items = script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    if items.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(startup_ms))
            .await;
        for item in items {
            let Some((kind, payload)) = item.split_once(':') else {
                tracing::warn!(%item, "visual-test input has no kind prefix");
                continue;
            };
            let kind = kind.to_owned();
            let payload = payload.to_owned();
            // Settings-window input goes to that OS window; the main handle only owns the
            // terminal window and would silently miss every click on the settings surface.
            // Match by id: `window_title()` is empty on Windows.
            let settings_target = if target_settings {
                let main_window_id = gpui::AnyWindowHandle::from(handle).window_id();
                cx.update(|cx| {
                    cx.windows()
                        .into_iter()
                        .find(|window| window.window_id() != main_window_id)
                })
            } else {
                None
            };
            let result = if let Some(settings) = settings_target {
                settings.update(cx, move |_, window, cx| {
                    window.defer(cx, move |window, cx| {
                        dispatch_visual_input(&kind, &payload, window, cx);
                    });
                })
            } else {
                handle.update(cx, move |_, window, cx| {
                    window.defer(cx, move |window, cx| {
                        dispatch_visual_input(&kind, &payload, window, cx);
                    });
                })
            };
            if let Err(error) = result {
                tracing::debug!(%error, "visual-test window closed; stopping input");
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(delay_ms))
                .await;
        }
    })
    .detach();
}

#[cfg(feature = "visual-test-capture")]
fn dispatch_visual_input(kind: &str, payload: &str, window: &mut gpui::Window, cx: &mut gpui::App) {
    use gpui::{
        Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
        ScrollDelta, ScrollEvent, ScrollSource, TouchPhase,
    };

    match kind {
        "key" => match Keystroke::parse_with_os(payload, nexus_ui::host_os()) {
            Ok(keystroke) => {
                window.dispatch_keystroke(keystroke, cx);
            }
            Err(error) => tracing::warn!(%payload, %error, "invalid keystroke"),
        },
        "type" => {
            // The script trims each line, so a literal trailing space cannot reach the payload.
            // `\s` keeps a space usable in `type:cd\s` without changing the line format.
            for character in payload.replace("\\s", " ").chars() {
                window.dispatch_keystroke(
                    Keystroke {
                        modifiers: Modifiers::none(),
                        key: character.to_string(),
                        key_char: Some(character.to_string()),
                    },
                    cx,
                );
            }
        }
        "move" | "click" | "rclick" | "drag" | "draghold" => {
            let mut parts = payload.split(',');
            let x = parts
                .next()
                .and_then(|value| value.trim().parse::<f32>().ok());
            let y = parts
                .next()
                .and_then(|value| value.trim().parse::<f32>().ok());
            let (Some(x), Some(y)) = (x, y) else {
                tracing::warn!(%payload, "invalid pointer coordinates");
                return;
            };
            let position = gpui::point(gpui::px(x), gpui::px(y));
            if kind == "drag" || kind == "draghold" {
                let x2 = parts
                    .next()
                    .and_then(|value| value.trim().parse::<f32>().ok());
                let y2 = parts
                    .next()
                    .and_then(|value| value.trim().parse::<f32>().ok());
                let (Some(x2), Some(y2)) = (x2, y2) else {
                    tracing::warn!(%payload, "drag needs x1,y1,x2,y2");
                    return;
                };
                let end = gpui::point(gpui::px(x2), gpui::px(y2));
                if kind == "drag" {
                    drag_visual_pointer(position, end, window, cx);
                } else {
                    // Hold the button down after the glide so a screenshot can catch the lifted
                    // tab and its insertion marker; a later `release` input ends the gesture.
                    drag_visual_pointer_hold(position, end, window, cx);
                }
                return;
            }
            window.simulate_mouse_move(position, cx);
            if kind == "click" || kind == "rclick" {
                let modifiers = Modifiers::none();
                let button = if kind == "rclick" {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position,
                        modifiers,
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position,
                        modifiers,
                        click_count: 1,
                    }),
                    cx,
                );
            }
        }
        "release" => {
            let mut parts = payload.split(',');
            let x = parts
                .next()
                .and_then(|value| value.trim().parse::<f32>().ok());
            let y = parts
                .next()
                .and_then(|value| value.trim().parse::<f32>().ok());
            let (Some(x), Some(y)) = (x, y) else {
                tracing::warn!(%payload, "release needs x,y");
                return;
            };
            let position = gpui::point(gpui::px(x), gpui::px(y));
            // Do not synthesize a move first: with the button still held it would start a second
            // drag on whatever row is under the release point.
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::none(),
                    click_count: 1,
                }),
                cx,
            );
        }
        "scroll" => {
            let mut parts = payload.split(',').map(str::trim);
            let parse = |value: Option<&str>| value.and_then(|value| value.parse::<f32>().ok());
            let x = parse(parts.next());
            let y = parse(parts.next());
            let dx = parse(parts.next());
            let dy = parse(parts.next());
            let units = parts.next().unwrap_or("pixels");
            let (Some(x), Some(y), Some(dx), Some(dy)) = (x, y, dx, dy) else {
                tracing::warn!(%payload, "invalid scroll payload");
                return;
            };
            let position = gpui::point(gpui::px(x), gpui::px(y));
            let delta = if units == "lines" {
                ScrollDelta::Lines(gpui::point(dx, dy))
            } else {
                ScrollDelta::Pixels(gpui::point(gpui::px(dx), gpui::px(dy)))
            };
            window.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta,
                    modifiers: Modifiers::none(),
                    touch_phase: TouchPhase::Moved,
                    source: ScrollSource::Pointer,
                }),
                cx,
            );
        }
        other => tracing::warn!(%other, "unknown visual-test input kind"),
    }
}

/// Press, glide and release the pointer, for drag-only affordances such as the floating pane.
///
/// The press/move/up sequence is split across an effect so GPUI can paint the drag payload before
/// the interpolated moves arrive; a mouse-up in the same tick would cancel it before `on_drag_move`.
#[cfg(feature = "visual-test-capture")]
fn drag_visual_pointer(
    start: gpui::Point<gpui::Pixels>,
    end: gpui::Point<gpui::Pixels>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, PlatformInput};

    window.simulate_mouse_move(start, cx);
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.defer(cx, move |window, cx| {
        const STEPS: u8 = 8;
        for step in 1..=STEPS {
            let t = f32::from(step) / f32::from(STEPS);
            let position = gpui::point(
                start.x + (end.x - start.x) * t,
                start.y + (end.y - start.y) * t,
            );
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::none(),
                }),
                cx,
            );
        }
        window.dispatch_event(
            PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: MouseButton::Left,
                position: end,
                modifiers: Modifiers::none(),
                click_count: 1,
            }),
            cx,
        );
    });
}

/// Press and glide the pointer without releasing it.
///
/// Used by `draghold:` inputs so the visual harness can capture the lifted tab and insertion
/// marker mid-gesture. A later `release:` input ends the drag.
#[cfg(feature = "visual-test-capture")]
fn drag_visual_pointer_hold(
    start: gpui::Point<gpui::Pixels>,
    end: gpui::Point<gpui::Pixels>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, PlatformInput};

    window.simulate_mouse_move(start, cx);
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.defer(cx, move |window, cx| {
        const STEPS: u8 = 8;
        for step in 1..=STEPS {
            let t = f32::from(step) / f32::from(STEPS);
            let position = gpui::point(
                start.x + (end.x - start.x) * t,
                start.y + (end.y - start.y) * t,
            );
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::none(),
                }),
                cx,
            );
        }
    });
}

/// Drive the shell from the visual test harness.
///
/// The application is a GUI process: writing to its stdin does not reach the PTY it spawned. The
/// harness therefore passes a newline-separated script in `NEXUS_VISUAL_TEST_COMMANDS`, and this
/// task submits each line through the same session path the composer uses. Compiled only with the
/// `visual-test-capture` feature.
#[cfg(feature = "visual-test-capture")]
fn spawn_visual_test_commands(workspace: gpui::WeakEntity<WorkspaceView>, cx: &mut App) {
    use std::time::Duration;

    let Ok(script) = std::env::var("NEXUS_VISUAL_TEST_COMMANDS") else {
        return;
    };
    let startup_ms = std::env::var("NEXUS_VISUAL_TEST_COMMAND_STARTUP_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(2_500);
    let delay_ms = std::env::var("NEXUS_VISUAL_TEST_COMMAND_DELAY_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(1_500)
        .max(100);
    let commands = script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    if commands.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(startup_ms))
            .await;
        for command in commands {
            let accepted = workspace.update(cx, |workspace, cx| {
                workspace.run_programmatic_command(&command, cx)
            });
            if !matches!(accepted, Ok(true)) {
                tracing::warn!(command, ?accepted, "visual-test command was not accepted");
            }
            cx.background_executor()
                .timer(Duration::from_millis(delay_ms))
                .await;
        }
    })
    .detach();
}

/// Ask the GUI to perform a normal application quit after a delay. This is the visual-test twin
/// of the Dock/menu Quit path, which closes windows and asks `AppKit` to terminate the process; it
/// is deliberately not `SIGTERM`, so the daemon's detached lifetime is exercised for real.
#[cfg(feature = "visual-test-capture")]
fn spawn_visual_test_quit(cx: &mut App) {
    use std::time::Duration;

    let Some(milliseconds) = std::env::var("NEXUS_VISUAL_TEST_QUIT_AFTER_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
    else {
        return;
    };
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(milliseconds))
            .await;
        cx.update(|cx| {
            if let Some(client) = nexus_client::global() {
                client.close();
            }
            cx.quit();
        });
    })
    .detach();
}

/// Ask the GUI to close its window through the same path as the red traffic light. Used only by
/// the visual harness to prove that a packaged app stays in the Dock after the last window closes.
#[cfg(feature = "visual-test-capture")]
fn spawn_visual_test_close_window(handle: WindowHandle<Root>, cx: &mut App) {
    use std::time::Duration;

    let Some(milliseconds) = std::env::var("NEXUS_VISUAL_TEST_CLOSE_WINDOW_AFTER_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
    else {
        return;
    };
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(milliseconds))
            .await;
        if let Err(error) = handle.update(cx, |_, window, _| window.remove_window()) {
            tracing::debug!(%error, "visual-test close-window hook: window already gone");
        }
    })
    .detach();
}

fn configure_theme(config: &AppConfig, cx: &mut App) {
    let installed_families = normalized_font_family_names(cx.text_system().all_font_names());
    let requested_family = config.terminal.resolved_font_family();
    let runtime_family =
        resolve_runtime_terminal_font_family(requested_family, &installed_families);
    if !runtime_family.eq_ignore_ascii_case(requested_family) {
        tracing::info!(
            requested_family,
            runtime_family,
            "configured terminal font is unavailable; using runtime fallback without changing user settings"
        );
    }
    // gpui-component boots with `ThemeMode::Light` (its `#[default]`), which leaves
    // `cx.theme().foreground` near-black — the composer's typed text then renders black on
    // Nexus' always-dark palette (the placeholder stayed readable only because
    // `muted_foreground` is overridden below). Nexus has no light mode: the whole product
    // renders from the dark `Palette`, so the component theme must be dark too. This runs
    // BEFORE the per-field overrides below because `Theme::change` re-applies the whole mode
    // config and would wipe them.
    Theme::change(ThemeMode::Dark, None, cx);
    let theme = Theme::global_mut(cx);
    theme.mono_font_family = runtime_family.into();
    theme.mono_font_size = px(config.effective_terminal_font_size());
    // Nexus always renders a dark terminal surface, independently of the macOS
    // appearance setting. Start from the built-in dark syntax theme, then apply
    // Nexus terminal colors so Bash/Zsh Tree-sitter spans stay visible without
    // changing command parsing or execution semantics.
    theme.highlight_theme = nexus_shell_highlight_theme();
    theme.muted_foreground = gpui::rgb(0x009a_a9b6).into();
    // Widgets that read `cx.theme()` (the command palette in particular) must follow the same
    // product palette as the chrome.
    nexus_ui::apply_component_theme(cx);
}

fn nexus_shell_highlight_theme() -> Arc<HighlightTheme> {
    let fallback = HighlightTheme::default_dark();
    let mut value = match serde_json::to_value(fallback.as_ref()) {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(%error, "could not serialize default shell highlight theme");
            return fallback;
        }
    };
    value["name"] = serde_json::Value::String("Nexus Shell".to_owned());
    let Some(style) = value
        .get_mut("style")
        .and_then(serde_json::Value::as_object_mut)
    else {
        tracing::warn!("default shell highlight theme has no style object");
        return fallback;
    };
    style.insert(
        "editor.foreground".to_owned(),
        serde_json::Value::String("#d7dde4".to_owned()),
    );
    let syntax = style
        .entry("syntax".to_owned())
        .or_insert_with(|| serde_json::json!({}));
    let Some(syntax) = syntax.as_object_mut() else {
        tracing::warn!("default shell highlight theme has no syntax object");
        return fallback;
    };
    tracing::debug!(
        target: "nexus::composer_semantics",
        editor_foreground = "#d7dde4",
        command_exact_and_prefix = "#5ee561",
        command_missing = "#f05f68",
        subcommand = "#17e1dc",
        existing_path = "#7bad9b",
        "installed Nexus composer semantic foreground palette"
    );
    for (name, color) in [
        ("comment", "#708393"),
        ("comment.doc", "#708393"),
        ("keyword", "#cba6f7"),
        ("operator", "#8fb8c9"),
        ("preproc", "#cba6f7"),
        ("function", "#17e1dc"),
        ("string", "#e7d36f"),
        ("string.escape", "#5ee561"),
        ("string.special", "#7bad9b"),
        ("number", "#e7d36f"),
        ("boolean", "#e7d36f"),
        ("constant", "#e7d36f"),
        ("constant.special", "#f05f68"),
        ("variable", "#d7dde4"),
        ("variable.special", "#5ee561"),
        ("property", "#7bad9b"),
        ("punctuation.special", "#8fb8c9"),
    ] {
        syntax.insert(name.to_owned(), serde_json::json!({ "color": color }));
    }
    match serde_json::from_value(value) {
        Ok(theme) => Arc::new(theme),
        Err(error) => {
            tracing::warn!(%error, "could not build Nexus shell highlight theme");
            fallback
        }
    }
}

fn init_tracing(config: &AppConfig) {
    match nexus_logging::init(&config.logging) {
        nexus_logging::LogInit::Installed => {
            let status = nexus_logging::status();
            tracing::info!(
                target: "nexus_app",
                directory = %status.directory.display(),
                level = status.level.label(),
                debug = status.debug_enabled,
                file_enabled = status.file_enabled,
                max_file_bytes = status.max_file_bytes,
                max_files = status.max_files,
                "diagnostic logging installed"
            );
        }
        nexus_logging::LogInit::AlreadyInstalled => {
            tracing::debug!(target: "nexus_app", "diagnostic subscriber was already installed");
        }
        nexus_logging::LogInit::FileUnavailable(error) => {
            // stderr still works, which is what `just dev` uses, so this is a warning
            // rather than a failure: the application must start regardless.
            tracing::warn!(
                target: "nexus_app",
                %error,
                "file logging is unavailable; diagnostics stay on stderr only"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn packaged_app_stays_resident_after_the_last_window_closes() {
        assert!(keeps_running_for_executable(Some(std::path::Path::new(
            "/Applications/Nexus Terminal.app/Contents/MacOS/nexus-terminal"
        ))));
        assert!(!keeps_running_for_executable(Some(std::path::Path::new(
            "/Users/example/Dev/terminal_warp2/target/debug/nexus-terminal"
        ))));
        assert!(!keeps_running_for_executable(None));
    }

    #[test]
    fn shell_highlight_theme_distinguishes_tokens_from_editor_foreground() {
        let theme = nexus_shell_highlight_theme();
        let value = serde_json::to_value(theme.as_ref()).expect("serialize shell theme");
        assert_eq!(value["name"], "Nexus Shell");
        assert_ne!(
            value["style"]["editor.foreground"],
            value["style"]["syntax"]["string"]["color"]
        );
        assert_ne!(
            value["style"]["syntax"]["function"]["color"],
            value["style"]["syntax"]["variable.special"]["color"]
        );
    }
}
