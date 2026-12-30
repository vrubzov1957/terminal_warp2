//! macOS Finder Services integration: "New Nexus Tab Here".
//!
//! Finder sends the selected folder to the running app through the Objective-C method
//! `openTab:userData:error:` declared in `packaging/macos/Info.plist`. The provider reads the
//! folder from the service pasteboard and forwards it on a flume channel, which the main window
//! consumes through `WorkspaceView::install_launch_feed` (the same path as the Windows launch
//! channel), so the folder opens as one additional local tab.

#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
mod imp;

#[cfg(target_os = "macos")]
pub use imp::install_services_provider;
