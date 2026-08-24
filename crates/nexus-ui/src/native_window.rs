//! Narrow platform hooks for titlebar gesture ownership.
//!
//! The GPUI 0.2.2 macOS backend lets `AppKit` own transparent-titlebar movement.
//! During a tab gesture we temporarily revoke that one native capability so the
//! same mouse drag cannot move both a tab and the containing window.

#[cfg(target_os = "macos")]
pub(crate) fn set_titlebar_window_movable(movable: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    let Some(main_thread) = MainThreadMarker::new() else {
        tracing::warn!(
            target: "nexus::tab_drag",
            movable,
            "could not update native window movability outside the AppKit main thread"
        );
        return;
    };

    let application = NSApplication::sharedApplication(main_thread);
    let event_window = application
        .currentEvent()
        .and_then(|event| event.window(main_thread));
    let native_window = event_window.or_else(|| application.keyWindow());

    let Some(native_window) = native_window else {
        tracing::warn!(
            target: "nexus::tab_drag",
            movable,
            "could not resolve the native window for tab gesture ownership"
        );
        return;
    };

    native_window.setMovable(movable);
    tracing::debug!(
        target: "nexus::tab_drag",
        movable,
        "updated native window movability for tab gesture ownership"
    );
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn set_titlebar_window_movable(_movable: bool) {}
