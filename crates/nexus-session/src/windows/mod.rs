//! Windows-specific shell resolution and launch policy.
//!
//! This module is compiled only on Windows (`#[cfg(windows)]` in `lib.rs`). It owns the
//! deterministic Windows shell discovery order, the cwd precedence, the default arguments and the
//! integration policy for a local shell session. It performs **no** Win32 FFI itself: it only uses
//! the standard library (`std::env`, `std::path`, `std::fs`) and the domain shell-identity types.
//! Native process/lifecycle APIs live behind the `nexus-process` boundary.

mod powershell_integration;
mod resolver;

pub(crate) use powershell_integration::prepare as prepare_powershell_integration;
pub(crate) use resolver::{IntegrationPolicy, resolve};
