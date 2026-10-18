use crate::{
    model::{
        ConflictStrategy, RemoteEntry, RemoteFileKind, RemoteMetadata, RemotePath, SshHost,
        TransferDirection, TransferId, TransferSnapshot, TransferState,
    },
    openssh::{MasterConnection, control_client_args},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const SSH_FXP_INIT: u8 = 1;
const SSH_FXP_VERSION: u8 = 2;
const SSH_FXP_OPEN: u8 = 3;
const SSH_FXP_CLOSE: u8 = 4;
const SSH_FXP_READ: u8 = 5;
const SSH_FXP_WRITE: u8 = 6;
const SSH_FXP_LSTAT: u8 = 7;
const SSH_FXP_OPENDIR: u8 = 11;
const SSH_FXP_READDIR: u8 = 12;
const SSH_FXP_REMOVE: u8 = 13;
const SSH_FXP_RENAME: u8 = 18;
const SSH_FXP_STATUS: u8 = 101;
const SSH_FXP_HANDLE: u8 = 102;
const SSH_FXP_DATA: u8 = 103;
const SSH_FXP_NAME: u8 = 104;
const SSH_FXP_ATTRS: u8 = 105;

const SSH_FX_OK: u32 = 0;
const SSH_FX_EOF: u32 = 1;
const SSH_FX_NO_SUCH_FILE: u32 = 2;

const SSH_FXF_READ: u32 = 0x0000_0001;
const SSH_FXF_WRITE: u32 = 0x0000_0002;
const SSH_FXF_CREAT: u32 = 0x0000_0008;
const SSH_FXF_EXCL: u32 = 0x0000_0020;

const SSH_FILEXFER_ATTR_SIZE: u32 = 0x0000_0001;
const SSH_FILEXFER_ATTR_UIDGID: u32 = 0x0000_0002;
const SSH_FILEXFER_ATTR_PERMISSIONS: u32 = 0x0000_0004;
const SSH_FILEXFER_ATTR_ACMODTIME: u32 = 0x0000_0008;
const SSH_FILEXFER_ATTR_EXTENDED: u32 = 0x8000_0000;

const S_IFMT: u32 = 0o170_000;
const S_IFDIR: u32 = 0o040_000;
const S_IFREG: u32 = 0o100_000;
const S_IFLNK: u32 = 0o120_000;

#[derive(Debug)]
pub(crate) struct SftpClient {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    next_id: u32,
}

impl SftpClient {
    pub fn connect(connection: &MasterConnection) -> anyhow::Result<Self> {
        let mut command = nexus_process::silent_command(&connection.terminal_spec().executable);
        command
            .args(control_client_args(
                &connection.socket_path,
                &connection.host,
            ))
            .args(["-o", "BatchMode=yes", "-o", "NumberOfPasswordPrompts=0"])
            .arg("-s")
            .arg(connection.host.target())
            .arg("sftp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("SFTP stdin was not created"))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("SFTP stdout was not created"))?;
        if let Some(mut stderr) = child.stderr.take() {
            let _ = thread::Builder::new()
                .name(format!("nexus-sftp-stderr-{}", connection.host.id))
                .spawn(move || {
                    let mut sink = [0_u8; 4 * 1024];
                    loop {
                        match stderr.read(&mut sink) {
                            Ok(0) => break,
                            Ok(_) => {}
                            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(_) => break,
                        }
                    }
                });
        }
        let mut client = Self {
            child,
            input,
            output,
            next_id: 1,
        };
        client.initialize()?;
        Ok(client)
    }

    pub fn read_small_file(
        &mut self,
        path: &RemotePath,
        max_bytes: usize,
    ) -> anyhow::Result<Vec<u8>> {
        let max_bytes = max_bytes.clamp(1, 4 * 1024 * 1024);
        let handle = self.open_file(path, SSH_FXF_READ)?;
        let result: anyhow::Result<Vec<u8>> = (|| {
            let mut output = Vec::new();
            let mut offset = 0_u64;
            loop {
                let remaining = max_bytes.saturating_sub(output.len());
                if remaining == 0 {
                    anyhow::bail!("remote file exceeds the bounded read limit")
                }
                match self.read_at(&handle, offset, remaining.min(64 * 1024))? {
                    Some(bytes) if !bytes.is_empty() => {
                        offset = offset.saturating_add(bytes.len() as u64);
                        output.extend_from_slice(&bytes);
                    }
                    _ => break,
                }
            }
            Ok(output)
        })();
        let close_result = self.close_handle(&handle);
        match (result, close_result) {
            (Ok(output), Ok(())) => Ok(output),
            (Err(error), _) | (Ok(_), Err(error)) => Err(error),
        }
    }

    pub fn list_directory(&mut self, path: &RemotePath) -> anyhow::Result<Vec<RemoteEntry>> {
        let request_id = self.request_id();
        let mut payload = vec![SSH_FXP_OPENDIR];
        put_u32(&mut payload, request_id);
        put_string(&mut payload, path.as_str().as_bytes())?;
        self.send_packet(&payload)?;
        let handle = self.expect_handle(request_id)?;
        let mut entries = Vec::new();
        loop {
            let request_id = self.request_id();
            let mut payload = vec![SSH_FXP_READDIR];
            put_u32(&mut payload, request_id);
            put_string(&mut payload, &handle)?;
            self.send_packet(&payload)?;
            let packet = self.read_packet()?;
            let mut cursor = Cursor::new(&packet);
            match cursor.byte()? {
                SSH_FXP_NAME => {
                    ensure_request_id(&mut cursor, request_id)?;
                    let count = cursor.u32()?.min(100_000);
                    for _ in 0..count {
                        let raw_name = cursor.string()?;
                        let _long_name = cursor.string()?;
                        let metadata = read_attrs(&mut cursor)?;
                        let (name, utf8_operable) = display_remote_name(&raw_name);
                        if utf8_operable && (name == "." || name == "..") {
                            continue;
                        }
                        let (remote_path, operable) = remote_entry_path(path, &name, utf8_operable);
                        entries.push(RemoteEntry {
                            name,
                            path: remote_path,
                            kind: kind_from_permissions(metadata.permissions),
                            metadata,
                            operable,
                        });
                    }
                }
                SSH_FXP_STATUS => {
                    ensure_request_id(&mut cursor, request_id)?;
                    let code = cursor.u32()?;
                    if code == SSH_FX_EOF {
                        break;
                    }
                    return Err(status_error(code, &mut cursor));
                }
                packet_type => anyhow::bail!("unexpected SFTP packet {packet_type} during readdir"),
            }
        }
        self.close_handle(&handle)?;
        entries.sort_by(|left, right| {
            let left_directory = left.kind == RemoteFileKind::Directory;
            let right_directory = right.kind == RemoteFileKind::Directory;
            right_directory
                .cmp(&left_directory)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });
        Ok(entries)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload(
        &mut self,
        transfer_id: TransferId,
        host: &SshHost,
        local_path: &Path,
        remote_path: &RemotePath,
        conflict: ConflictStrategy,
        chunk_size: usize,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(TransferSnapshot),
    ) -> anyhow::Result<()> {
        let destination_exists = self.lstat(remote_path)?.is_some();
        let destination = match conflict {
            ConflictStrategy::Ask if destination_exists => {
                anyhow::bail!(
                    "remote destination already exists; explicit conflict choice required"
                )
            }
            ConflictStrategy::Skip if destination_exists => return Ok(()),
            ConflictStrategy::Rename if destination_exists => {
                self.unique_remote_path(remote_path)?
            }
            ConflictStrategy::Resume => {
                anyhow::bail!(
                    "resume requires size and content validation and is not enabled for this transfer"
                )
            }
            ConflictStrategy::Ask
            | ConflictStrategy::Overwrite
            | ConflictStrategy::Skip
            | ConflictStrategy::Rename => remote_path.clone(),
        };

        let total = fs::metadata(local_path)?.len();
        let part_path =
            RemotePath::new(format!("{}.nexus-part-{transfer_id}", destination.as_str()))
                .map_err(anyhow::Error::msg)?;
        // A transfer-specific part file may remain after a crash. It is safe to
        // remove only this exact Nexus-owned path before restarting the transfer.
        let _ = self.remove(&part_path);
        let handle = self.open_file(&part_path, SSH_FXF_WRITE | SSH_FXF_CREAT | SSH_FXF_EXCL)?;
        let mut file = File::open(local_path)?;
        let mut offset = 0_u64;
        let mut buffer = vec![0_u8; chunk_size.clamp(32 * 1024, 1024 * 1024)];
        let started = Instant::now();
        loop {
            if cancelled.load(Ordering::Relaxed) {
                let _ = self.close_handle(&handle);
                let _ = self.remove(&part_path);
                anyhow::bail!("transfer cancelled")
            }
            let amount = file.read(&mut buffer)?;
            if amount == 0 {
                break;
            }
            self.write_at(&handle, offset, &buffer[..amount])?;
            offset = offset.saturating_add(amount as u64);
            progress(snapshot(
                transfer_id,
                host,
                TransferDirection::Upload,
                local_path,
                &destination,
                TransferState::Running,
                offset,
                Some(total),
                started,
            ));
        }
        progress(snapshot(
            transfer_id,
            host,
            TransferDirection::Upload,
            local_path,
            &destination,
            TransferState::Finalizing,
            offset,
            Some(total),
            started,
        ));
        self.close_handle(&handle)?;
        if conflict == ConflictStrategy::Overwrite && destination_exists {
            self.remove(&destination)?;
        }
        self.rename(&part_path, &destination)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn download(
        &mut self,
        transfer_id: TransferId,
        host: &SshHost,
        remote_path: &RemotePath,
        local_path: &Path,
        conflict: ConflictStrategy,
        chunk_size: usize,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(TransferSnapshot),
    ) -> anyhow::Result<()> {
        let destination_exists = local_path.exists();
        let destination = match conflict {
            ConflictStrategy::Ask if destination_exists => {
                anyhow::bail!("local destination already exists; explicit conflict choice required")
            }
            ConflictStrategy::Skip if destination_exists => return Ok(()),
            ConflictStrategy::Rename if destination_exists => unique_local_path(local_path),
            ConflictStrategy::Resume => {
                anyhow::bail!(
                    "resume requires size and content validation and is not enabled for this transfer"
                )
            }
            ConflictStrategy::Ask
            | ConflictStrategy::Overwrite
            | ConflictStrategy::Skip
            | ConflictStrategy::Rename => local_path.to_path_buf(),
        };

        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let part_path = local_part_path(&destination, transfer_id);
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&part_path)?;
        let handle = self.open_file(remote_path, SSH_FXF_READ)?;
        let mut offset = 0_u64;
        let started = Instant::now();
        loop {
            if cancelled.load(Ordering::Relaxed) {
                let _ = self.close_handle(&handle);
                let _ = fs::remove_file(&part_path);
                anyhow::bail!("transfer cancelled")
            }
            match self.read_at(&handle, offset, chunk_size.clamp(32 * 1024, 1024 * 1024))? {
                Some(bytes) => {
                    if bytes.is_empty() {
                        break;
                    }
                    file.write_all(&bytes)?;
                    offset = offset.saturating_add(bytes.len() as u64);
                    progress(snapshot(
                        transfer_id,
                        host,
                        TransferDirection::Download,
                        &destination,
                        remote_path,
                        TransferState::Running,
                        offset,
                        None,
                        started,
                    ));
                }
                None => break,
            }
        }
        progress(snapshot(
            transfer_id,
            host,
            TransferDirection::Download,
            &destination,
            remote_path,
            TransferState::Finalizing,
            offset,
            None,
            started,
        ));
        self.close_handle(&handle)?;
        file.flush()?;
        if destination.exists() {
            fs::remove_file(&destination)?;
        }
        fs::rename(part_path, destination)?;
        Ok(())
    }

    pub fn metadata(&mut self, path: &RemotePath) -> anyhow::Result<Option<RemoteMetadata>> {
        self.lstat(path)
    }

    fn lstat(&mut self, path: &RemotePath) -> anyhow::Result<Option<RemoteMetadata>> {
        let request_id = self.request_id();
        let mut payload = vec![SSH_FXP_LSTAT];
        put_u32(&mut payload, request_id);
        put_string(&mut payload, path.as_str().as_bytes())?;
        self.send_packet(&payload)?;
        let packet = self.read_packet()?;
        let mut cursor = Cursor::new(&packet);
        match cursor.byte()? {
            SSH_FXP_ATTRS => {
                ensure_request_id(&mut cursor, request_id)?;
                Ok(Some(read_attrs(&mut cursor)?))
            }
            SSH_FXP_STATUS => {
                ensure_request_id(&mut cursor, request_id)?;
                let code = cursor.u32()?;
                if code == SSH_FX_NO_SUCH_FILE {
                    Ok(None)
                } else {
                    Err(status_error(code, &mut cursor))
                }
            }
            packet_type => {
                anyhow::bail!("unexpected SFTP packet {packet_type}; expected ATTRS or STATUS")
            }
        }
    }

    fn unique_remote_path(&mut self, original: &RemotePath) -> anyhow::Result<RemotePath> {
        for index in 1..=10_000_u32 {
            let candidate = RemotePath::new(format!("{}.copy-{index}", original.as_str()))
                .map_err(anyhow::Error::msg)?;
            if self.lstat(&candidate)?.is_none() {
                return Ok(candidate);
            }
        }
        anyhow::bail!("unable to allocate a non-conflicting remote destination")
    }

    fn initialize(&mut self) -> anyhow::Result<()> {
        let mut payload = vec![SSH_FXP_INIT];
        put_u32(&mut payload, 3);
        self.send_packet(&payload)?;
        let packet = self.read_packet()?;
        let mut cursor = Cursor::new(&packet);
        let packet_type = cursor.byte()?;
        if packet_type != SSH_FXP_VERSION {
            anyhow::bail!("SFTP server returned packet {packet_type} instead of VERSION")
        }
        let version = cursor.u32()?;
        if version < 3 {
            anyhow::bail!("SFTP server version {version} is below required version 3")
        }
        Ok(())
    }

    fn request_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn open_file(&mut self, path: &RemotePath, flags: u32) -> anyhow::Result<Vec<u8>> {
        let request_id = self.request_id();
        let mut payload = vec![SSH_FXP_OPEN];
        put_u32(&mut payload, request_id);
        put_string(&mut payload, path.as_str().as_bytes())?;
        put_u32(&mut payload, flags);
        put_u32(&mut payload, 0);
        self.send_packet(&payload)?;
        self.expect_handle(request_id)
    }

    fn expect_handle(&mut self, request_id: u32) -> anyhow::Result<Vec<u8>> {
        let packet = self.read_packet()?;
        let mut cursor = Cursor::new(&packet);
        match cursor.byte()? {
            SSH_FXP_HANDLE => {
                ensure_request_id(&mut cursor, request_id)?;
                cursor.string()
            }
            SSH_FXP_STATUS => {
                ensure_request_id(&mut cursor, request_id)?;
                let code = cursor.u32()?;
                Err(status_error(code, &mut cursor))
            }
            packet_type => anyhow::bail!("unexpected SFTP packet {packet_type}; expected HANDLE"),
        }
    }

    fn close_handle(&mut self, handle: &[u8]) -> anyhow::Result<()> {
        let request_id = self.request_id();
        let mut payload = vec![SSH_FXP_CLOSE];
        put_u32(&mut payload, request_id);
        put_string(&mut payload, handle)?;
        self.send_packet(&payload)?;
        self.expect_ok(request_id)
    }

    fn write_at(&mut self, handle: &[u8], offset: u64, bytes: &[u8]) -> anyhow::Result<()> {
        let request_id = self.request_id();
        let mut payload = vec![SSH_FXP_WRITE];
        put_u32(&mut payload, request_id);
        put_string(&mut payload, handle)?;
        put_u64(&mut payload, offset);
        put_string(&mut payload, bytes)?;
        self.send_packet(&payload)?;
        self.expect_ok(request_id)
    }

    fn read_at(
        &mut self,
        handle: &[u8],
        offset: u64,
        length: usize,
    ) -> anyhow::Result<Option<Vec<u8>>> {
        let request_id = self.request_id();
        let mut payload = vec![SSH_FXP_READ];
        put_u32(&mut payload, request_id);
        put_string(&mut payload, handle)?;
        put_u64(&mut payload, offset);
        put_u32(&mut payload, u32::try_from(length).unwrap_or(u32::MAX));
        self.send_packet(&payload)?;
        let packet = self.read_packet()?;
        let mut cursor = Cursor::new(&packet);
        match cursor.byte()? {
            SSH_FXP_DATA => {
                ensure_request_id(&mut cursor, request_id)?;
                Ok(Some(cursor.string()?))
            }
            SSH_FXP_STATUS => {
                ensure_request_id(&mut cursor, request_id)?;
                let code = cursor.u32()?;
                if code == SSH_FX_EOF {
                    Ok(None)
                } else {
                    Err(status_error(code, &mut cursor))
                }
            }
            packet_type => anyhow::bail!("unexpected SFTP packet {packet_type} during read"),
        }
    }

    fn rename(&mut self, old: &RemotePath, new: &RemotePath) -> anyhow::Result<()> {
        let request_id = self.request_id();
        let mut payload = vec![SSH_FXP_RENAME];
        put_u32(&mut payload, request_id);
        put_string(&mut payload, old.as_str().as_bytes())?;
        put_string(&mut payload, new.as_str().as_bytes())?;
        self.send_packet(&payload)?;
        self.expect_ok(request_id)
    }

    fn remove(&mut self, path: &RemotePath) -> anyhow::Result<()> {
        let request_id = self.request_id();
        let mut payload = vec![SSH_FXP_REMOVE];
        put_u32(&mut payload, request_id);
        put_string(&mut payload, path.as_str().as_bytes())?;
        self.send_packet(&payload)?;
        let packet = self.read_packet()?;
        let mut cursor = Cursor::new(&packet);
        let packet_type = cursor.byte()?;
        if packet_type != SSH_FXP_STATUS {
            anyhow::bail!("unexpected SFTP packet {packet_type}; expected STATUS")
        }
        ensure_request_id(&mut cursor, request_id)?;
        let code = cursor.u32()?;
        if matches!(code, SSH_FX_OK | SSH_FX_NO_SUCH_FILE) {
            Ok(())
        } else {
            Err(status_error(code, &mut cursor))
        }
    }

    fn expect_ok(&mut self, request_id: u32) -> anyhow::Result<()> {
        let packet = self.read_packet()?;
        let mut cursor = Cursor::new(&packet);
        let packet_type = cursor.byte()?;
        if packet_type != SSH_FXP_STATUS {
            anyhow::bail!("unexpected SFTP packet {packet_type}; expected STATUS")
        }
        ensure_request_id(&mut cursor, request_id)?;
        let code = cursor.u32()?;
        if code == SSH_FX_OK {
            Ok(())
        } else {
            Err(status_error(code, &mut cursor))
        }
    }

    fn send_packet(&mut self, payload: &[u8]) -> anyhow::Result<()> {
        if payload.len() > 16 * 1024 * 1024 {
            anyhow::bail!("SFTP packet exceeds the safety limit")
        }
        let payload_len = u32::try_from(payload.len())
            .map_err(|_| anyhow::anyhow!("SFTP packet length exceeds the protocol limit"))?;
        self.input.write_all(&payload_len.to_be_bytes())?;
        self.input.write_all(payload)?;
        self.input.flush()?;
        Ok(())
    }

    fn read_packet(&mut self) -> anyhow::Result<Vec<u8>> {
        let mut length = [0_u8; 4];
        self.output.read_exact(&mut length)?;
        let length = u32::from_be_bytes(length) as usize;
        if length == 0 || length > 16 * 1024 * 1024 {
            anyhow::bail!("invalid SFTP packet length {length}")
        }
        let mut payload = vec![0_u8; length];
        self.output.read_exact(&mut payload)?;
        Ok(payload)
    }
}

impl Drop for SftpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// Transfer-rate telemetry is approximate by design; this leaf constructor mirrors the
// snapshot fields.
#[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]
fn snapshot(
    id: TransferId,
    host: &SshHost,
    direction: TransferDirection,
    local_path: &Path,
    remote_path: &RemotePath,
    state: TransferState,
    bytes_done: u64,
    bytes_total: Option<u64>,
    started: Instant,
) -> TransferSnapshot {
    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    let speed = bytes_done as f64 / elapsed;
    let eta = bytes_total.and_then(|total| {
        (speed > 0.0 && total > bytes_done)
            .then(|| Duration::from_secs_f64((total - bytes_done) as f64 / speed))
    });
    TransferSnapshot {
        id,
        host_id: host.id,
        direction,
        local_path: local_path.to_path_buf(),
        remote_path: remote_path.clone(),
        state,
        bytes_done,
        bytes_total,
        bytes_per_second: speed,
        eta,
        attempts: 1,
        error: None,
    }
}

fn unique_local_path(original: &Path) -> PathBuf {
    let parent = original.parent().unwrap_or_else(|| Path::new("."));
    let file_name = original.file_name().map_or_else(
        || "download".to_owned(),
        |value| value.to_string_lossy().into_owned(),
    );
    for index in 1..=10_000_u32 {
        let candidate = parent.join(format!("{file_name}.copy-{index}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{file_name}.copy"))
}

fn local_part_path(path: &Path, id: TransferId) -> PathBuf {
    let file_name = path.file_name().map_or_else(
        || "download".to_owned(),
        |value| value.to_string_lossy().into_owned(),
    );
    path.with_file_name(format!(".{file_name}.nexus-part-{id}"))
}

fn read_attrs(cursor: &mut Cursor<'_>) -> anyhow::Result<RemoteMetadata> {
    let flags = cursor.u32()?;
    let size = (flags & SSH_FILEXFER_ATTR_SIZE != 0)
        .then(|| cursor.u64())
        .transpose()?;
    let (uid, gid) = if flags & SSH_FILEXFER_ATTR_UIDGID != 0 {
        (Some(cursor.u32()?), Some(cursor.u32()?))
    } else {
        (None, None)
    };
    let permissions = (flags & SSH_FILEXFER_ATTR_PERMISSIONS != 0)
        .then(|| cursor.u32())
        .transpose()?;
    let (accessed_at, modified_at) = if flags & SSH_FILEXFER_ATTR_ACMODTIME != 0 {
        (Some(cursor.u32()?), Some(cursor.u32()?))
    } else {
        (None, None)
    };
    if flags & SSH_FILEXFER_ATTR_EXTENDED != 0 {
        let count = cursor.u32()?.min(1024);
        for _ in 0..count {
            let _ = cursor.string()?;
            let _ = cursor.string()?;
        }
    }
    Ok(RemoteMetadata {
        size,
        permissions,
        uid,
        gid,
        accessed_at,
        modified_at,
    })
}

fn kind_from_permissions(permissions: Option<u32>) -> RemoteFileKind {
    match permissions.map(|value| value & S_IFMT) {
        Some(S_IFDIR) => RemoteFileKind::Directory,
        Some(S_IFREG) => RemoteFileKind::File,
        Some(S_IFLNK) => RemoteFileKind::Symlink,
        _ => RemoteFileKind::Other,
    }
}

fn remote_entry_path(parent: &RemotePath, name: &str, utf8_operable: bool) -> (RemotePath, bool) {
    if !utf8_operable {
        return (parent.clone(), false);
    }
    match parent.join(name) {
        Ok(path) => (path, true),
        Err(_) => (parent.clone(), false),
    }
}

fn display_remote_name(bytes: &[u8]) -> (String, bool) {
    match String::from_utf8(bytes.to_vec()) {
        Ok(value) => (value, true),
        Err(error) => (
            error
                .into_bytes()
                .iter()
                .map(|byte| {
                    if byte.is_ascii_graphic() || *byte == b' ' {
                        char::from(*byte).to_string()
                    } else {
                        format!("\\x{byte:02x}")
                    }
                })
                .collect(),
            false,
        ),
    }
}

fn status_error(code: u32, cursor: &mut Cursor<'_>) -> anyhow::Error {
    let message = cursor.string().ok().map_or_else(
        || "unknown SFTP error".to_owned(),
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    );
    let _language = cursor.string();
    anyhow::anyhow!("SFTP status {code}: {message}")
}

fn ensure_request_id(cursor: &mut Cursor<'_>, expected: u32) -> anyhow::Result<()> {
    let actual = cursor.u32()?;
    if actual != expected {
        anyhow::bail!("SFTP response id {actual} does not match request {expected}")
    }
    Ok(())
}

fn put_u32(target: &mut Vec<u8>, value: u32) {
    target.extend_from_slice(&value.to_be_bytes());
}

fn put_u64(target: &mut Vec<u8>, value: u64) {
    target.extend_from_slice(&value.to_be_bytes());
}

fn put_string(target: &mut Vec<u8>, value: &[u8]) -> anyhow::Result<()> {
    let length = u32::try_from(value.len())
        .map_err(|_| anyhow::anyhow!("SFTP string exceeds u32 length"))?;
    put_u32(target, length);
    target.extend_from_slice(value);
    Ok(())
}

#[derive(Debug)]
struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn byte(&mut self) -> anyhow::Result<u8> {
        let value = *self
            .bytes
            .get(self.offset)
            .ok_or_else(|| anyhow::anyhow!("truncated SFTP packet"))?;
        self.offset += 1;
        Ok(value)
    }

    fn u32(&mut self) -> anyhow::Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes(bytes.try_into().expect("four bytes")))
    }

    fn u64(&mut self) -> anyhow::Result<u64> {
        let bytes = self.take(8)?;
        Ok(u64::from_be_bytes(bytes.try_into().expect("eight bytes")))
    }

    fn string(&mut self) -> anyhow::Result<Vec<u8>> {
        let length = self.u32()? as usize;
        Ok(self.take(length)?.to_vec())
    }

    fn take(&mut self, length: usize) -> anyhow::Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(length)
            .ok_or_else(|| anyhow::anyhow!("SFTP packet offset overflow"))?;
        let bytes = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| anyhow::anyhow!("truncated SFTP packet"))?;
        self.offset = end;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_attributes_and_file_kind() {
        let mut bytes = Vec::new();
        put_u32(
            &mut bytes,
            SSH_FILEXFER_ATTR_SIZE | SSH_FILEXFER_ATTR_PERMISSIONS,
        );
        put_u64(&mut bytes, 42);
        put_u32(&mut bytes, S_IFDIR | 0o755);
        let metadata = read_attrs(&mut Cursor::new(&bytes)).unwrap();
        assert_eq!(metadata.size, Some(42));
        assert_eq!(
            kind_from_permissions(metadata.permissions),
            RemoteFileKind::Directory
        );
    }

    #[test]
    fn unsafe_directory_names_are_visible_but_not_operable() {
        let parent = RemotePath::new("/srv").unwrap();
        let (path, operable) = remote_entry_path(&parent, "../etc", true);
        assert_eq!(path, parent);
        assert!(!operable);
    }

    #[test]
    fn non_utf8_names_are_escaped() {
        assert_eq!(
            display_remote_name(&[b'a', 0xff]),
            ("a\\xff".to_owned(), false)
        );
    }
}
