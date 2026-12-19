//! Transport-neutral remote handles.
//!
//! `nexus-client` implements these traits over `nexus-ipc`; `nexus-ui` only sees the same
//! `SessionHandle`/`ResizeHandle` methods it already called. Keeping the traits here avoids a
//! dependency cycle (`nexus-client` depends on `nexus-session`, never the reverse).

use crate::SessionChannelGauge;
use nexus_domain::{BlockId, CommandSource, TerminalDimensions};
use std::io;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SessionBackendKind {
    #[default]
    InProc,
    Daemon,
}

pub trait RemoteSessionOps: Send + Sync {
    fn submit(
        &self,
        command: &str,
        source: CommandSource,
        suppress_history: bool,
    ) -> io::Result<BlockId>;

    fn queue_submit(
        &self,
        command: &str,
        source: CommandSource,
        suppress_history: bool,
    ) -> io::Result<()>;

    fn queue_empty_prompt(&self, source: CommandSource) -> io::Result<()>;

    fn write_raw(&self, bytes: Vec<u8>) -> io::Result<()>;

    fn request_snapshot(&self);

    fn interrupt(&self) -> io::Result<()>;

    fn clear_visual_history(&self) -> io::Result<()>;

    fn remove_block(&self, block_id: BlockId) -> io::Result<()>;

    fn acknowledge_clipboard_request(&self, request_id: u64);

    fn report_agent_status(&self, status: Option<nexus_domain::AgentStatus>) -> io::Result<()>;

    fn terminate(&self) -> io::Result<()>;

    /// Detach this client without terminating the pane on the server.
    fn detach(&self) -> io::Result<()>;

    fn channel_gauges(&self) -> Vec<SessionChannelGauge>;
}

pub trait RemoteResizeOps: Send + Sync {
    fn resize(&self, dimensions: TerminalDimensions);
}
