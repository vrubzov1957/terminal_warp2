//! SSH config import from ~/.ssh/config.
//!
//! Parses the user's SSH config file to discover hosts and aliases.

pub struct ImportedHost {
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub identity_file: Option<std::path::PathBuf>,
}

/// Imports hosts from the user's SSH config file.
pub fn import_from_ssh_config() -> Vec<ImportedHost> {
    // Stub: returns an empty list.
    Vec::new()
}
