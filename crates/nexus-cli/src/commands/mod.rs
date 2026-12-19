//! One module per command group. Adding a command is parse + dispatch + one `run` function; the
//! connection, target resolver, JSON writer and exit-code mapping are shared.

pub mod agent;
pub mod capture;
pub mod events;
pub mod hosts;
pub mod inspect;
pub mod layout;
pub mod list;
pub mod misc;
pub mod send;
pub mod server;
pub mod skill;
pub mod status;
pub mod wait;
pub mod whoami;
