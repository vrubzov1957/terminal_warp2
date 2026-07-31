//! Local, bounded command-line intelligence services.
//!
//! This crate never owns terminal state and never evaluates user shell text.

pub mod filesystem;
pub mod git;
pub mod output_target;
pub mod path;
pub mod shell_catalog;
pub mod shell_history;
pub mod syntax;

pub use filesystem::*;
pub use git::*;
pub use output_target::*;
pub use path::*;
pub use shell_catalog::*;
pub use shell_history::*;
pub use syntax::*;
