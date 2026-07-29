//! OpenSSH connection broker.
//!
//! Manages SSH connections via system OpenSSH with ControlMaster support.

pub struct OpenSshBroker;

impl OpenSshBroker {
    pub fn new() -> Self {
        Self
    }
}
