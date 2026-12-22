//! Versioned framing and message types for the local `nexus-daemon`.
//!
//! The daemon owns PTYs, the VT model and the terminal archive; clients (the GUI and, in
//! iteration 156A, the CLI) ask it for frames and snapshots. Frames are length-prefixed CBOR
//! payloads: self-describing enough for `PathBuf`/`time` values, compact enough for frames, and
//! readable by a future CLI in any language.
//!
//! The same contract is intended to travel over an SSH stdio bridge in iteration 157. Keep
//! transport-independent code here; socket and named-pipe details live in [`platform`].

pub mod paths;
pub mod platform;

use nexus_domain::config::VtEngineKind;
use nexus_domain::{
    AgentStatus, BlockId, CommandSource, LayoutCommand, LayoutResult, PaneId, PaneKind,
    ProjectionSnapshot, SessionId, ShellConfig, ShellFamily, ShellRuntime, TerminalDimensions,
};
use nexus_session::{SessionChannelGauge, TerminalGridStats, TerminalSurfaceFrame};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::PathBuf,
};

/// Bumped whenever a message's shape changes in a way an older peer cannot understand.
///
/// 4 carries `TerminalColor` (tagged indexed/RGB) in every style; a 3 peer cannot decode it.
/// 3 added the daemon-owned layout reads and mutations.
///
/// Lifecycle control is deliberately **outside** this version gate: [`ClientMessage::Control`]
/// and [`ServerMessage::Control`] are the stable update path. A future bump must keep those two
/// variants and [`ControlAction`] wire-compatible so a new app can always stop and replace an
/// old daemon without a manual kill.
pub const PROTOCOL_VERSION: u32 = 4;
/// Hard ceiling for one frame. Frames carry bounded pane rows, never the raw PTY stream.
pub const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;
const LENGTH_PREFIX_BYTES: usize = 4;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub name: String,
    pub version: String,
    pub platform: String,
    pub pid: u32,
}

/// Revision of the version-independent lifecycle API carried by [`ClientMessage::Control`].
///
/// This is deliberately separate from [`PROTOCOL_VERSION`]. Terminal frames may need a hard
/// break when a style or a layout message changes; a new app must still be able to ask an older
/// daemon to step aside. Rules for future revisions:
///
/// * keep `Status` and `Shutdown` semantics forever;
/// * only add fields to [`ControlReply`] with `#[serde(default)]`, so an older client can decode
///   a newer reply;
/// * never reuse an action name with a different meaning.
pub const CONTROL_API_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ControlAction {
    /// Report identity and occupancy without attaching to a pane.
    Status,
    /// Stop immediately, ending every pane. Used by an explicit restart.
    Shutdown,
    /// Stop only when the daemon has no live pane and no other connected client. This is the
    /// atomic form of `nexus server stop --if-idle` and of automatic update replacement.
    ShutdownIfIdle,
}

/// Stable reply to [`ClientMessage::Control`]. New fields must be optional so a client from an
/// older build can read a newer daemon's answer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ControlReply {
    pub ok: bool,
    #[serde(default)]
    pub control_api: u32,
    pub protocol: u32,
    pub product_version: String,
    pub pid: u32,
    #[serde(default)]
    pub panes: usize,
    #[serde(default)]
    pub alive_panes: usize,
    /// Connected data clients, excluding the control connection that asked.
    #[serde(default)]
    pub clients: usize,
    #[serde(default)]
    pub idle_timeout_secs: u64,
    #[serde(default)]
    pub message: String,
}

/// Terminal settings that must match between the daemon's VT model and the client's viewport.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalLaunchSettings {
    pub scrollback_lines: usize,
    pub max_live_lines: usize,
    pub vt_engine: VtEngineKind,
}

/// How the daemon should build the process for one pane.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PaneSpawnSpec {
    /// A local shell resolved by the daemon from the user's shell configuration.
    LocalShell {
        shell: ShellConfig,
        cwd: PathBuf,
        environment: Vec<(String, String)>,
        environment_remove: Vec<String>,
    },
    /// An already-resolved external command (today: the system OpenSSH client).
    External {
        executable: PathBuf,
        args: Vec<String>,
        cwd: PathBuf,
        environment: Vec<(String, String)>,
        environment_remove: Vec<String>,
        pane_kind: PaneKind,
        integration_timeout_ms: u64,
        shell_family: ShellFamily,
        shell_runtime: ShellRuntime,
        startup_output: Vec<u8>,
    },
}

/// Presentation metadata the daemon keeps for CLI listing. It never affects terminal behaviour.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PaneMeta {
    pub workspace_session_id: String,
    pub workspace_session_label: String,
    pub tab_id: String,
    pub tab_label: String,
    pub pane_label: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ShutdownMode {
    /// Stop every pane and exit. The GUI uses this only for an explicit "Quit & Kill".
    KillAll,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol: u32,
    pub product_version: String,
    pub pid: u32,
    pub socket: String,
    pub started_at_unix_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerStatus {
    pub pid: u32,
    pub socket: String,
    pub protocol: u32,
    pub product_version: String,
    pub started_at_unix_ms: i64,
    pub panes: usize,
    pub alive_panes: usize,
    pub clients: usize,
    pub idle_timeout_secs: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionInfo {
    pub workspace_session_id: String,
    pub label: String,
    pub panes: usize,
    pub alive_panes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PaneInfo {
    pub pane_key: String,
    pub process_session_id: SessionId,
    pub process_pane_id: PaneId,
    pub meta: PaneMeta,
    pub pane_kind: PaneKind,
    pub cwd: Option<PathBuf>,
    pub title: Option<String>,
    #[serde(default)]
    pub agent_status: Option<AgentStatus>,
    /// Full command line of the pane's newest running block. Lets a restarted GUI show the
    /// running program name and tab activity for dormant tabs without attaching to the pane.
    #[serde(default)]
    pub running_command: Option<String>,
    pub shell_family: ShellFamily,
    pub shell_runtime: ShellRuntime,
    pub dimensions: TerminalDimensions,
    pub alive: bool,
    pub attached_clients: usize,
}

/// Read-only pane snapshot for the CLI. Unlike `PaneAttached` it never claims resize ownership or
/// creates an attached-client record, so `nexus capture`/`nexus inspect` cannot disturb the GUI.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PaneCapture {
    pub pane_key: String,
    pub dimensions: TerminalDimensions,
    pub viewport: Option<TerminalSurfaceFrame>,
    pub active_block: Option<TerminalSurfaceFrame>,
    pub snapshot: ProjectionSnapshot,
    pub stats: TerminalGridStats,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PaneAttached {
    pub pane_key: String,
    pub process_session_id: SessionId,
    pub process_pane_id: PaneId,
    pub shell_family: ShellFamily,
    pub shell_runtime: ShellRuntime,
    pub bootstrap_elapsed_ms: u64,
    pub dimensions: TerminalDimensions,
    pub viewport: Option<TerminalSurfaceFrame>,
    pub active_block: Option<TerminalSurfaceFrame>,
    pub stats: TerminalGridStats,
    pub snapshot: ProjectionSnapshot,
    /// True when a live pane with this key was already running (a reattach, not a fresh spawn).
    pub reused: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WireGauge {
    pub name: String,
    pub len: usize,
    pub capacity: usize,
}

impl From<SessionChannelGauge> for WireGauge {
    fn from(value: SessionChannelGauge) -> Self {
        Self {
            name: value.name.to_owned(),
            len: value.len,
            capacity: value.capacity,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PaneCommand {
    Submit {
        command: String,
        source: CommandSource,
        suppress_history: bool,
    },
    QueueSubmit {
        command: String,
        source: CommandSource,
        suppress_history: bool,
    },
    QueueEmptyPrompt {
        source: CommandSource,
    },
    WriteRaw {
        bytes: Vec<u8>,
    },
    Interrupt,
    ClearVisualHistory,
    RemoveBlock {
        block_id: BlockId,
    },
    ReportAgent {
        status: Option<AgentStatus>,
    },
    RequestSnapshot,
    AcknowledgeClipboard {
        request_id: u64,
    },
    Terminate,
    Gauges,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PaneCommandResult {
    Ok,
    Block { block_id: BlockId },
    Gauges { gauges: Vec<WireGauge> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // Wire enum: boxing would add an allocation per frame/message.
pub enum Request {
    Hello {
        protocol: u32,
        client: ClientInfo,
    },
    ServerStatus,
    ListSessions,
    ListPanes,
    /// Read the daemon-owned workspace layout. Never attaches, resizes or focuses a pane.
    GetLayout,
    /// Apply one layout mutation. `expected_revision` makes a stale GUI/CLI conflict instead of
    /// overwriting a newer change; `idempotency_key` makes a retried request safe.
    MutateLayout {
        expected_revision: Option<u64>,
        idempotency_key: Option<String>,
        command: LayoutCommand,
    },
    /// Apply several explicit commands atomically. The GUI mirror and `nexus new` use this so a
    /// session/tab/pane creation is one revision and one `LayoutChanged` event.
    MutateLayoutBatch {
        expected_revision: Option<u64>,
        idempotency_key: Option<String>,
        commands: Vec<LayoutCommand>,
    },
    CreateOrAttachPane {
        pane_key: String,
        spec: PaneSpawnSpec,
        launch: TerminalLaunchSettings,
        dimensions: TerminalDimensions,
        theme_key: String,
        meta: PaneMeta,
    },
    AttachPane {
        pane_key: String,
        dimensions: TerminalDimensions,
    },
    SetPaneMeta {
        pane_key: String,
        meta: PaneMeta,
    },
    /// Read-only stream subscription. `all` watches every current and future pane; `frames` also
    /// asks for `PaneFrame`/`PaneSnapshot` traffic. A watch never attaches or resizes a pane.
    Subscribe {
        pane_keys: Vec<String>,
        all: bool,
        frames: bool,
    },
    /// Read the current viewport and projection without attaching.
    CapturePane {
        pane_key: String,
    },
    /// Wait until the pane's child exits. `timeout_ms` of `None` waits indefinitely.
    WaitPane {
        pane_key: String,
        timeout_ms: Option<u64>,
    },
    ClosePane {
        pane_key: String,
    },
    Command {
        pane_key: String,
        command: PaneCommand,
    },
    Shutdown {
        mode: ShutdownMode,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Response {
    Welcome(Welcome),
    ServerStatus(ServerStatus),
    Sessions(Vec<SessionInfo>),
    Panes(Vec<PaneInfo>),
    Layout(Box<LayoutResult>),
    PaneAttached(Box<PaneAttached>),
    Capture(Box<PaneCapture>),
    Wait {
        exit_code: Option<i32>,
        timed_out: bool,
        alive: bool,
    },
    Command(PaneCommandResult),
    Ok,
    Error {
        code: ErrorCode,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ErrorCode {
    BadRequest,
    NotFound,
    Conflict,
    Protocol,
    Unsupported,
    Io,
    Internal,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // Wire enum: boxing would add an allocation per frame/message.
pub enum ClientMessage {
    Request {
        id: u64,
        request: Request,
    },
    /// Ordered keyboard/paste bytes. One-way so typing never waits for a reply.
    Input {
        pane_key: String,
        bytes: Vec<u8>,
    },
    /// Latest-wins viewport size request.
    Resize {
        pane_key: String,
        dimensions: TerminalDimensions,
    },
    /// One-way pane command. `Request::Command` is used only when a reply is needed.
    Command {
        pane_key: String,
        command: PaneCommand,
    },
    DetachPane {
        pane_key: String,
    },
    /// Version-independent lifecycle request. The daemon handles this before `Hello`, so a
    /// client can stop a daemon whose terminal protocol it cannot speak. See
    /// [`CONTROL_API_VERSION`].
    Control {
        action: ControlAction,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PaneEvent {
    ChildExited(Option<i32>),
    ReaderClosed,
    Warning(String),
    Fatal(String),
    PaneCrashed(String),
}

impl From<nexus_session::SessionEvent> for PaneEvent {
    fn from(value: nexus_session::SessionEvent) -> Self {
        match value {
            nexus_session::SessionEvent::ChildExited(code) => Self::ChildExited(code),
            nexus_session::SessionEvent::ReaderClosed => Self::ReaderClosed,
            nexus_session::SessionEvent::Warning(message) => Self::Warning(message),
            nexus_session::SessionEvent::Fatal(message) => Self::Fatal(message),
            nexus_session::SessionEvent::PaneCrashed(message) => Self::PaneCrashed(message),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // Wire enum: boxing would add an allocation per frame/message.
pub enum ServerEvent {
    PaneFrame {
        pane_key: String,
        revision: u64,
        viewport: Option<TerminalSurfaceFrame>,
        active_block: Option<TerminalSurfaceFrame>,
        stats: TerminalGridStats,
    },
    PaneSnapshot {
        pane_key: String,
        snapshot: Box<ProjectionSnapshot>,
    },
    PaneEvent {
        pane_key: String,
        event: PaneEvent,
    },
    PaneClosed {
        pane_key: String,
        exit_code: Option<i32>,
    },
    PaneAttached {
        pane_key: String,
        client_id: u64,
    },
    PaneDetached {
        pane_key: String,
        client_id: u64,
    },
    /// The daemon-owned workspace layout advanced to `revision`. Clients fetch the whole (small)
    /// layout once; the event carries no topology so a burst of changes cannot duplicate state.
    LayoutChanged {
        revision: u64,
    },
    ServerShuttingDown {
        reason: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // Wire enum: boxing would add an allocation per frame/message.
pub enum ServerMessage {
    Response {
        id: u64,
        response: Response,
    },
    Event(ServerEvent),
    /// Reply to [`ClientMessage::Control`], outside the versioned `Response` enum.
    Control(ControlReply),
}

/// Anything that can carry one framed message. Both halves of a socket implement it.
pub trait ReadWrite: Read + Write + Send {}
impl<T: Read + Write + Send> ReadWrite for T {}

pub fn write_frame<T: Serialize>(writer: &mut impl Write, value: &T) -> io::Result<()> {
    let mut payload = Vec::new();
    ciborium::into_writer(value, &mut payload)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "IPC frame is {} bytes, above the {MAX_FRAME_BYTES} cap",
                payload.len()
            ),
        ));
    }
    let length = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "IPC frame length overflow"))?;
    writer.write_all(&length.to_le_bytes())?;
    writer.write_all(&payload)?;
    writer.flush()
}

/// Read one frame. `Ok(None)` is a clean EOF before any length prefix was read.
pub fn read_frame<T: for<'de> Deserialize<'de>>(reader: &mut impl Read) -> io::Result<Option<T>> {
    let mut prefix = [0_u8; LENGTH_PREFIX_BYTES];
    match reader.read_exact(&mut prefix) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = usize::try_from(u32::from_le_bytes(prefix))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "IPC frame length overflow"))?;
    if length > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("IPC frame length {length} exceeds the {MAX_FRAME_BYTES} cap"),
        ));
    }
    let mut payload = vec![0_u8; length];
    reader.read_exact(&mut payload)?;
    ciborium::from_reader(payload.as_slice())
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))
}

pub fn write_client_message(writer: &mut impl Write, message: &ClientMessage) -> io::Result<()> {
    write_frame(writer, message)
}

pub fn read_client_message(reader: &mut impl Read) -> io::Result<Option<ClientMessage>> {
    read_frame(reader)
}

pub fn write_server_message(writer: &mut impl Write, message: &ServerMessage) -> io::Result<()> {
    write_frame(writer, message)
}

pub fn read_server_message(reader: &mut impl Read) -> io::Result<Option<ServerMessage>> {
    read_frame(reader)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::theme;

    #[test]
    fn client_messages_round_trip_through_the_frame() {
        let message = ClientMessage::Request {
            id: 7,
            request: Request::AttachPane {
                pane_key: "pane-7".to_owned(),
                dimensions: TerminalDimensions::default(),
            },
        };
        let mut bytes = Vec::new();
        write_client_message(&mut bytes, &message).unwrap();
        let decoded: ClientMessage = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        assert!(matches!(
            decoded,
            ClientMessage::Request {
                id: 7,
                request: Request::AttachPane { .. }
            }
        ));
    }

    #[test]
    fn batch_layout_mutation_and_layout_event_round_trip() {
        use nexus_domain::{LayoutAxis, LayoutCommand, LayoutSplit};

        let message = ClientMessage::Request {
            id: 9,
            request: Request::MutateLayoutBatch {
                expected_revision: Some(4),
                idempotency_key: Some("gui-layout-1".to_owned()),
                commands: vec![
                    LayoutCommand::CreateSession {
                        id: None,
                        label: "main".to_owned(),
                        endpoint: nexus_domain::SessionEndpoint::Local,
                        root_cwd: None,
                        project_workspace_id: None,
                        focus: false,
                    },
                    LayoutCommand::SetTabSplit {
                        session_id: nexus_domain::SessionId::new(),
                        tab_id: nexus_domain::TabId::new(),
                        split: Some(LayoutSplit::Axis {
                            axis: LayoutAxis::Vertical,
                            flexes: vec![0.5, 0.5],
                            children: vec![
                                LayoutSplit::Leaf {
                                    pane_key: "left".to_owned(),
                                },
                                LayoutSplit::Leaf {
                                    pane_key: "right".to_owned(),
                                },
                            ],
                        }),
                    },
                ],
            },
        };
        let mut bytes = Vec::new();
        write_client_message(&mut bytes, &message).unwrap();
        let decoded: ClientMessage = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        let ClientMessage::Request {
            request: Request::MutateLayoutBatch { commands, .. },
            ..
        } = decoded
        else {
            panic!("wrong round-trip shape");
        };
        assert_eq!(commands.len(), 2);
        assert!(matches!(
            &commands[1],
            LayoutCommand::SetTabSplit { split: Some(LayoutSplit::Axis { flexes, .. }), .. }
                if flexes == &[0.5, 0.5]
        ));
        let event = ServerMessage::Event(ServerEvent::LayoutChanged { revision: 12 });
        let mut bytes = Vec::new();
        write_server_message(&mut bytes, &event).unwrap();
        let decoded: ServerMessage = read_server_message(&mut bytes.as_slice()).unwrap().unwrap();
        assert!(matches!(
            decoded,
            ServerMessage::Event(ServerEvent::LayoutChanged { revision: 12 })
        ));
    }

    #[test]
    fn a_truncated_frame_is_an_error_not_a_panic() {
        let message = ClientMessage::Input {
            pane_key: "p".to_owned(),
            bytes: vec![1, 2, 3],
        };
        let mut bytes = Vec::new();
        write_client_message(&mut bytes, &message).unwrap();
        bytes.truncate(bytes.len() - 1);
        assert!(read_frame::<ClientMessage>(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn lifecycle_control_round_trips_outside_the_versioned_response() {
        let message = ClientMessage::Control {
            action: ControlAction::ShutdownIfIdle,
        };
        let mut bytes = Vec::new();
        write_client_message(&mut bytes, &message).unwrap();
        let decoded: ClientMessage = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        assert!(matches!(
            decoded,
            ClientMessage::Control {
                action: ControlAction::ShutdownIfIdle
            }
        ));

        let reply = ServerMessage::Control(ControlReply {
            ok: false,
            control_api: CONTROL_API_VERSION,
            protocol: PROTOCOL_VERSION,
            product_version: env!("CARGO_PKG_VERSION").to_owned(),
            pid: 7,
            panes: 1,
            alive_panes: 1,
            clients: 0,
            idle_timeout_secs: 15,
            message: "not idle".to_owned(),
        });
        let mut bytes = Vec::new();
        write_server_message(&mut bytes, &reply).unwrap();
        let decoded: ServerMessage = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        match decoded {
            ServerMessage::Control(reply) => {
                assert_eq!(reply.control_api, CONTROL_API_VERSION);
                assert!(!reply.ok);
                assert_eq!(reply.alive_panes, 1);
            }
            _ => panic!("expected a control reply"),
        }
    }

    #[test]
    fn an_unknown_protocol_version_is_representable() {
        let welcome = Response::Error {
            code: ErrorCode::Protocol,
            message: format!("protocol {PROTOCOL_VERSION} required"),
        };
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &welcome).unwrap();
        let decoded: Response = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        assert!(matches!(
            decoded,
            Response::Error {
                code: ErrorCode::Protocol,
                ..
            }
        ));
    }

    #[test]
    fn pane_attached_keeps_the_theme_independent_frame() {
        let _ = theme::set_active_theme_key("merino-dark");
        let frame = TerminalSurfaceFrame::empty(80);
        let attached = PaneAttached {
            pane_key: "k".to_owned(),
            process_session_id: SessionId::new(),
            process_pane_id: PaneId::new(),
            shell_family: ShellFamily::Zsh,
            shell_runtime: ShellRuntime::Other,
            bootstrap_elapsed_ms: 1,
            dimensions: TerminalDimensions::default(),
            viewport: Some(frame),
            active_block: None,
            stats: TerminalGridStats::default(),
            snapshot: ProjectionSnapshot::empty(PaneId::new()),
            reused: false,
        };
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &attached).unwrap();
        let decoded: PaneAttached = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!(decoded.pane_key, "k");
        assert_eq!(decoded.viewport.unwrap().columns, 80);
    }
}
