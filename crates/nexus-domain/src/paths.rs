//! Platform application directories with explicit overrides.
//!
//! `directories` resolves Windows known folders through the shell, not through `HOME`, so a
//! visual test or a portable run cannot isolate its data by changing the environment alone.
//! These variables give every process (GUI, daemon, CLI and background stores) the same explicit
//! root without changing the production defaults:
//!
//! - `NEXUS_DATA_DIR` — archives, history, output, layout, hosts and project registry.
//! - `NEXUS_CONFIG_DIR` — `config.toml`.
//! - `NEXUS_CACHE_DIR` — optional cache root.
//!
//! An empty value is treated as unset, matching the usual environment convention.

use std::path::PathBuf;

fn override_dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Data root shared by the GUI, daemon, CLI and background stores.
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    override_dir("NEXUS_DATA_DIR").or_else(|| {
        directories::ProjectDirs::from("dev", "nexus", "NexusTerminal")
            .map(|dirs| dirs.data_local_dir().to_path_buf())
    })
}

/// Directory that owns `config.toml`.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    override_dir("NEXUS_CONFIG_DIR").or_else(|| {
        directories::ProjectDirs::from("dev", "nexus", "NexusTerminal")
            .map(|dirs| dirs.config_dir().to_path_buf())
    })
}

/// Optional cache root for large generated assets.
#[must_use]
pub fn cache_dir() -> Option<PathBuf> {
    override_dir("NEXUS_CACHE_DIR").or_else(|| {
        directories::ProjectDirs::from("dev", "nexus", "NexusTerminal")
            .map(|dirs| dirs.cache_dir().to_path_buf())
    })
}
