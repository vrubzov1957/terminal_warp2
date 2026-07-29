//! Native askpass IPC for SSH authentication prompts.
//!
//! This module handles password, OTP, passphrase, and host-key confirmation
//! prompts through native OS dialogs rather than terminal-based TTY prompts.

pub fn maybe_run_askpass_helper() -> Option<String> {
    // Stub: returns None, indicating no askpass helper is active in this build.
    None
}
