// The POSIX shell bootstrap (zsh/bash rc wrappers) is only used by the non-Windows resolver.
#[cfg(not(windows))]
mod bootstrap;
#[cfg(feature = "vt-ghostty")]
mod ghostty_surface;
mod integration;
mod io;
mod pane_surface;
mod profile;
mod remote;
mod session;
mod terminal_surface;
mod vt_engine;
#[cfg(windows)]
mod windows;

pub use integration::{
    IntegrationInstallResult, IntegrationInstaller, IntegrationPlan, SupportedShell,
};
pub use io::{ChannelReader, ChannelWriter};
pub use pane_surface::{PaneSurface, RemoteSurfaceHandle};
pub use profile::{SessionCommand, ShellProfile};
pub use remote::{RemoteResizeOps, RemoteSessionOps, SessionBackendKind};
pub use session::{
    ResizeHandle, SessionChannelGauge, SessionEvent, SessionHandle, SessionIo, SessionManager,
    SessionSpawnError,
};

pub use vt_engine::SurfaceVtEngine;

pub use terminal_surface::{
    GridBudget, TerminalCursorPosition, TerminalDamageRow, TerminalDamageSnapshot,
    TerminalGridStats, TerminalSurfaceFrame, TerminalSurfaceHandle, TerminalWakeup,
    TerminalWakeupReason,
};
