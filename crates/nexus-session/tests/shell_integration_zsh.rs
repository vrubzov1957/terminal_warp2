//! Contract test for the zsh OSC 7 working-directory escape.
//!
//! zsh's `${value//#/...}` treats `#` as the start-of-string anchor, so the old integration
//! prefixed every path with `%23` (`file://host%23/tmp/...`). The projection rejected that URI and
//! the pane header, git badge and block cwd stayed stale. This test runs the real integration
//! when zsh is available and pins the emitted sequence.
#![cfg(unix)]

use std::{path::PathBuf, process::Command};

#[test]
fn zsh_osc7_escape_keeps_a_leading_slash_and_escapes_a_literal_hash() {
    if Command::new("zsh").arg("--version").output().is_err() {
        eprintln!("zsh is not installed; skipping the shell-integration contract test");
        return;
    }
    let asset = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/shell-integration/nexus-zsh-integration.zsh");
    assert!(asset.is_file(), "missing {}", asset.display());
    let script = format!(
        "source {:?}; __nexus_uri_escape '/tmp/a b#c'; printf '\\n'; __nexus_emit_cwd",
        asset
    );
    let output = Command::new("zsh")
        .args(["-f", "-i", "-c", &script])
        .env("TERM_PROGRAM", "NexusTerminal")
        .env("NEXUS_SESSION_ID", "test")
        .output()
        .expect("run zsh");
    assert!(
        output.status.success(),
        "zsh failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("/tmp/a%20b%23c"),
        "space and hash must be percent-encoded, with the leading slash intact: {stdout:?}"
    );
    assert!(
        !stdout.contains("%23/tmp/"),
        "the start-of-string anchor bug must not prefix the OSC 7 path: {stdout:?}"
    );
    assert!(
        stdout.contains("\u{1b}]7;file://") && !stdout.contains("\u{1b}]7;file://%23"),
        "OSC 7 must start with file://HOST/path: {stdout:?}"
    );
}
