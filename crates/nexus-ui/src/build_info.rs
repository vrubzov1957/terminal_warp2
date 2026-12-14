//! Build identity for the About screen.
//!
//! The values are emitted by `nexus-ui/build.rs` at compile time, so both a hand-run packaging
//! script and a CI job produce the same fields. Packaging scripts stamp `NEXUS_BUILD_TIMESTAMP`
//! and `NEXUS_BUILD_FORM`; everything else is derived from cargo's own environment and the
//! checkout the build ran in.

use std::sync::OnceLock;

/// One compiled build, as the About screen presents it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildInfo {
    /// Workspace package version (`Cargo.toml`), not a date.
    pub version: &'static str,
    /// Short git commit, or `unknown` when the build ran outside a checkout.
    pub commit: &'static str,
    /// Whether the checkout had uncommitted tracked changes.
    pub modified: bool,
    /// Compile (or packaging) timestamp, already formatted as `YYYY-MM-DD HH:MM UTC`.
    pub built_at: &'static str,
    /// Cargo profile: `release` for packages, `debug` for a development build.
    pub profile: &'static str,
    /// Target triple the binary was built for.
    pub target: &'static str,
    /// How the binary was packaged, or `development binary`.
    pub form: String,
    /// Enabled optional modules in a readable form, `core` when none are compiled in.
    pub modules: Vec<&'static str>,
}

static INFO: OnceLock<BuildInfo> = OnceLock::new();

/// The build identity of the running binary.
pub fn build_info() -> &'static BuildInfo {
    INFO.get_or_init(|| BuildInfo {
        version: env!("CARGO_PKG_VERSION"),
        commit: env!("NEXUS_BUILD_COMMIT"),
        modified: env!("NEXUS_BUILD_DIRTY") == "1",
        built_at: env!("NEXUS_BUILD_TIMESTAMP"),
        profile: env!("NEXUS_BUILD_PROFILE"),
        target: env!("NEXUS_BUILD_TARGET"),
        form: package_form(env!("NEXUS_BUILD_FORM")),
        modules: module_labels(env!("NEXUS_BUILD_FEATURES")),
    })
}

/// `commit` plus a marker for a modified checkout, as one About value.
#[must_use]
pub fn commit_label(info: &BuildInfo) -> String {
    if info.modified {
        format!("{} · modified", info.commit)
    } else {
        info.commit.to_owned()
    }
}

/// `profile · target`, the pair that explains why two builds of one version differ.
#[must_use]
pub fn profile_label(info: &BuildInfo) -> String {
    if info.target.is_empty() {
        info.profile.to_owned()
    } else {
        format!("{} · {}", info.profile, info.target)
    }
}

/// Comma-separated module list; `core` means the default product build.
#[must_use]
pub fn modules_label(info: &BuildInfo) -> String {
    info.modules.join(", ")
}

/// Resolve how this binary was packaged.
///
/// Packaging scripts set `NEXUS_BUILD_FORM`. Without it the executable path still tells a macOS
/// app bundle apart from a `cargo run` binary; every other case is a development build, because a
/// portable folder without the stamp would be indistinguishable from an unpacked build.
fn package_form(stamped: &str) -> String {
    if !stamped.trim().is_empty() {
        return stamped.trim().to_owned();
    }
    #[cfg(target_os = "macos")]
    {
        let in_bundle = std::env::current_exe().is_ok_and(|path| {
            path.components().any(|part| {
                part.as_os_str()
                    .to_str()
                    .is_some_and(|part| part == "Contents")
            })
        });
        if in_bundle {
            return "macOS app bundle".to_owned();
        }
    }
    "development binary".to_owned()
}

/// Map cargo feature names to the labels the About screen uses.
///
/// Unknown features keep their cargo name: a new opt-in module must be visible in the About
/// screen without a second list to update, and a typo must not silently disappear.
fn module_labels(features: &'static str) -> Vec<&'static str> {
    let mut labels = features
        .split(',')
        .filter(|name| !name.trim().is_empty())
        .filter(|name| !name.trim().eq_ignore_ascii_case("default"))
        .map(|name| match name.trim() {
            "vt-ghostty" => "libghostty-vt",
            "side-panel" => "side panel",
            "skills" => "Luau skills",
            "mascot" => "mascot",
            "cactus" => "Cactus tips",
            "lua-config" => "init.lua",
            "visual-test-capture" => "visual test capture",
            other => other,
        })
        .collect::<Vec<_>>();
    labels.sort_unstable();
    if labels.is_empty() {
        labels.push("core");
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_are_readable_sorted_and_never_empty() {
        assert_eq!(
            module_labels("vt-ghostty,side-panel,mascot"),
            vec!["libghostty-vt", "mascot", "side panel"]
        );
        assert_eq!(module_labels(""), vec!["core"]);
        assert_eq!(module_labels("unknown-module"), vec!["unknown-module"]);
    }

    #[test]
    fn commit_label_marks_a_modified_checkout() {
        let mut info = sample();
        info.modified = false;
        assert_eq!(commit_label(&info), "0123456789ab");
        info.modified = true;
        assert_eq!(commit_label(&info), "0123456789ab · modified");
    }

    #[test]
    fn profile_label_joins_the_target_when_known() {
        let mut info = sample();
        assert_eq!(profile_label(&info), "release · aarch64-apple-darwin");
        info.target = "";
        assert_eq!(profile_label(&info), "release");
    }

    #[test]
    fn stamped_package_form_wins_and_blank_falls_back() {
        assert_eq!(
            package_form("Windows portable folder"),
            "Windows portable folder"
        );
        assert!(!package_form("  ").is_empty());
    }

    fn sample() -> BuildInfo {
        BuildInfo {
            version: "0.0.0",
            commit: "0123456789ab",
            modified: false,
            built_at: "2026-01-02 03:04 UTC",
            profile: "release",
            target: "aarch64-apple-darwin",
            form: "development binary".to_owned(),
            modules: vec!["core"],
        }
    }
}
