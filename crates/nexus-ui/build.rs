//! Compile-time build identity for the About screen.
//!
//! Packaging scripts stamp `NEXUS_BUILD_TIMESTAMP` (and optionally `NEXUS_BUILD_FORM` and
//! `NEXUS_GIT_COMMIT`) before invoking cargo, so a package carries the moment it was assembled
//! even when the artifact comes from a reused target directory. Without those variables the
//! values fall back to the moment this crate was compiled and to the checkout the build ran in,
//! which is what a developer build should show.
//!
//! The variables are re-exported as `env!` constants; the UI reads them through
//! `nexus_ui::build_info`. Nothing here touches the network or the build machine outside the
//! repository's own `.git`.

use std::{
    env,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use time::{OffsetDateTime, format_description::FormatItem, macros::format_description};

const STAMP_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day] [hour]:[minute] UTC");

fn main() {
    // A changed stamp must rebuild this crate, otherwise a package would keep the previous
    // compilation's timestamp. The remaining inputs only need a rerun when they change too.
    for key in [
        "NEXUS_BUILD_TIMESTAMP",
        "NEXUS_BUILD_FORM",
        "NEXUS_GIT_COMMIT",
        "NEXUS_GIT_DIRTY",
    ] {
        println!("cargo:rerun-if-env-changed={key}");
    }

    let workspace = workspace_root();
    let commit = env::var("NEXUS_GIT_COMMIT")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| git_output(&workspace, &["rev-parse", "--short=12", "HEAD"]))
        .unwrap_or_else(|| "unknown".to_owned());
    let dirty = env::var("NEXUS_GIT_DIRTY")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(
            || {
                git_output(
                    &workspace,
                    &["status", "--porcelain", "--untracked-files=no"],
                )
                .is_some_and(|status| !status.trim().is_empty())
            },
            |value| value.trim() != "0" && !value.trim().eq_ignore_ascii_case("false"),
        );
    let stamp = env::var("NEXUS_BUILD_TIMESTAMP")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(now_stamp);
    let form = env::var("NEXUS_BUILD_FORM")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_default();
    let features = enabled_features();

    println!("cargo:rustc-env=NEXUS_BUILD_COMMIT={commit}");
    println!(
        "cargo:rustc-env=NEXUS_BUILD_DIRTY={}",
        if dirty { "1" } else { "0" }
    );
    println!("cargo:rustc-env=NEXUS_BUILD_TIMESTAMP={stamp}");
    println!("cargo:rustc-env=NEXUS_BUILD_FORM={form}");
    println!(
        "cargo:rustc-env=NEXUS_BUILD_PROFILE={}",
        env::var("PROFILE").unwrap_or_default()
    );
    println!(
        "cargo:rustc-env=NEXUS_BUILD_TARGET={}",
        env::var("TARGET").unwrap_or_default()
    );
    println!(
        "cargo:rustc-env=NEXUS_BUILD_FEATURES={}",
        features.join(",")
    );
}

/// `CARGO_MANIFEST_DIR` is `crates/nexus-ui`; the git worktree is two levels up.
fn workspace_root() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("..")
        .join("..")
}

fn now_stamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let now = i64::try_from(seconds).unwrap_or(i64::MAX);
    OffsetDateTime::from_unix_timestamp(now).map_or_else(
        |_| "unknown".to_owned(),
        |value| {
            value
                .format(STAMP_FORMAT)
                .unwrap_or_else(|_| "unknown".to_owned())
        },
    )
}

fn git_output(directory: &PathBuf, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Enabled optional modules, in the kebab-case spelling of the cargo feature.
///
/// Cargo exposes every enabled feature of *this* package to its build script, and the app forwards
/// its own opt-in features to this crate with the same names, so the list describes the shipped
/// binary. Sorted for a stable About screen and package diff.
fn enabled_features() -> Vec<String> {
    let mut features = env::vars()
        .filter_map(|(key, _)| {
            key.strip_prefix("CARGO_FEATURE_")
                .map(|name| name.to_ascii_lowercase().replace('_', "-"))
        })
        .collect::<Vec<_>>();
    features.sort();
    features
}
