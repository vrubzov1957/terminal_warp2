//! SSH host store using SQLite.
//!
//! Persists host definitions, connection history, and keychain references.
//! Secrets are never stored in SQLite — only keychain references.

pub struct HostStore;

impl HostStore {
    pub fn new() -> Self {
        Self
    }
}
