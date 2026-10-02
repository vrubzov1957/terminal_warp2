use gpui::{
    App, AppContext, Application, Menu, MenuItem, SystemMenuType, TitlebarOptions, WindowBounds,
    WindowHandle, WindowOptions, actions, px, size,
};
use gpui_component::{Root, Theme, highlighter::HighlightTheme};
use nexus_domain::AppConfig;
#[cfg(windows)]
use nexus_process::install_console_termination_handler;
#[cfg(unix)]
use nexus_process::{exit_immediately, restore_default_dispositions};
use nexus_ui::{WorkspaceView, normalized_font_family_names, resolve_runtime_terminal_font_family};
use std::{borrow::Cow, sync::Arc};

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
    install_signal_watchdog();

    let application = Application::new();
    application.on_reopen(|cx| {
        if cx.windows().is_empty()
            && let Err(error) = open_main_window(cx)
        {
            tracing::error!(%error, "failed to reopen Nexus Terminal window");
        }
        cx.activate(true);
    });
    application.run(|cx: &mut App| {
        gpui_component::init(cx);
        register_bundled_hack(cx);
        register_terminal_fallback_pack(cx);
        nexus_ui::init(cx);
        configure_native_application(cx);
        // Closing the last window must terminate the process so a developer shell that
        // launched the binary (just dev / run-dev.sh) regains its prompt instead of
        // silently keeping a windowless app alive.
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                tracing::info!("last window closed; quitting Nexus Terminal");
                cx.quit();
            }
        })
        .detach();
        let _window = open_main_window(cx).expect("failed to open Nexus Terminal window");
    });

    Ok(())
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

actions!(nexus_terminal, [QuitNexus]);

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
    cx.set_menus(vec![Menu {
        name: "Nexus Terminal".into(),
        items: vec![
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit Nexus Terminal", QuitNexus),
        ],
    }]);
}

fn quit_nexus(_: &QuitNexus, cx: &mut App) {
    cx.quit();
}

fn open_main_window(cx: &mut App) -> anyhow::Result<WindowHandle<Root>> {
    let config = AppConfig::load_or_default().unwrap_or_else(|error| {
        tracing::warn!(%error, "using default configuration");
        AppConfig::default()
    });
    configure_theme(&config, cx);

    let bounds = WindowBounds::centered(size(px(960.0), px(600.0)), cx);
    let handle = cx.open_window(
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
                    .update(cx, nexus_ui::WorkspaceView::should_close_window)
                    .unwrap_or(true)
            });
            cx.new(|cx| Root::new(workspace, window, cx))
        },
    )?;
    Ok(handle)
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
    let theme = Theme::global_mut(cx);
    theme.mono_font_family = runtime_family.into();
    theme.mono_font_size = px(config.effective_terminal_font_size());
    // Nexus always renders a dark terminal surface, independently of the macOS
    // appearance setting. Start from the built-in dark syntax theme, then apply
    // Nexus terminal colors so Bash/Zsh Tree-sitter spans stay visible without
    // changing command parsing or execution semantics.
    theme.highlight_theme = nexus_shell_highlight_theme();
    theme.muted_foreground = gpui::rgb(0x009a_a9b6).into();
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
