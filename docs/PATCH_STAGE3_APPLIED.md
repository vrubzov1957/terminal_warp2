# Nexus Terminal — diff-инструкция этапа Block UX + Ergonomics completion + SSH Manager / Smart Transfer

## 0. Что делаем, зачем и как

### 0.1. Основание и границы работы

Патч построен по текущему кодовому срезу `tw2_a3.txt` и четырём нормативным документам:

1. `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md` — терминальное ядро, native composer, semantic blocks, lifecycle, безопасность OSC и вкладки.
2. `TZ_ADR_Nexus_Terminal_Ergonomics_Addendum_v1.md` — сохранение уже реализованного native-editor/overlay/history/completion слоя и исправление его интеграции с реальным prompt lifecycle.
3. `TZ_ADR_Nexus_Terminal_SSH_Manager_Smart_Transfer_v1.md` — основной нормативный документ SSH-этапа.
4. `TZ_Addendum_SSH_Manager_SmartSCP.md` — черновой UX-ориентир. При противоречии с итоговым SSH-ТЗ приоритет имеет итоговый документ: structured SFTP вместо парсинга `ls` и запуска `scp` как внутренней модели передачи.

`Nexus_Terminal_Product_Roadmap_5_TZ_Implementation_Guide_v1.md` используется только для разграничения этапов. Infra-as-Files, multi-host runbooks и Project Workspace Tabs из этапов 4–5 этим патчем не добавляются.

### 0.2. Корневая причина текущего интерфейса

Текущий экран не становился Warp-подобным не из-за одной CSS/GPUI-ошибки. Native composer и block timeline уже существовали, но показывались только после подтверждённого `NativePrompt`. Bundled shell integration была доступна лишь через отдельный установщик в пользовательский rc-файл. При обычном старте shell не выдавал доверенные OSC 633/133 markers, pane оставалась в `ClassicTerminalFallback`, а UI закономерно показывал непрерывную terminal surface. Поэтому команда `ls` не формировала нормальный semantic block, composer не закреплялся снизу, а lifecycle выглядел несвязанным с PTY.

Исправление выполняется на архитектурной границе, а не маскируется постоянным показом editor:

- для каждой локальной zsh/Bash-сессии создаётся временный session wrapper;
- пользовательские rc-файлы не изменяются;
- private OSC marker содержит реальный `session_id`;
- только private marker с совпавшим `session_id` авторизует следующий OSC 133 marker;
- сторонний/удалённый OSC 133 остаётся advisory и не получает право переключать Nexus в native editor;
- по timeout сессия безопасно деградирует в полноценный classic terminal.

### 0.3. Backend: что меняется

**PTY и semantic projection**

- Добавляется обобщённый `SessionCommand`, поэтому один runtime запускает local shell и interactive OpenSSH channel.
- Команда нормализуется (`CRLF`/bare `CR` → `LF`), NUL запрещён, размер ограничен 1 МиБ, Enter кодируется `CR`, multiline использует bracketed paste.
- Shell bootstrap удерживается столько же, сколько живёт session.
- Добавляются integration timeout, trusted/private marker pairing, remote pane metadata и remote CWD confidence.
- OSC 8 получает allowlist схем; `file://` зависит от policy.
- OSC 52 декодируется ограниченно, не читает clipboard и отдаётся UI как explicit request с policy `deny/ask/allow`.

**SSH Manager**

- Новый crate `nexus-ssh` изолирует host store, askpass, OpenSSH broker, SFTP и queues от GPUI.
- Секреты не пишутся в SQLite: там хранится только keychain reference. Password/OTP/passphrase идут через native askpass IPC; password может быть сохранён только в OS Keychain по явному согласию.
- System OpenSSH остаётся protocol/security implementation и source of truth для импортированных aliases.
- Connection broker создаёт dedicated `ControlMaster`, использует короткий socket path и переиспользует аутентификацию для terminal, SFTP и forwarding.
- Unknown host проходит явное подтверждение; changed key остаётся hard stop OpenSSH/`known_hosts`. `StrictHostKeyChecking=no` не используется.
- Background channels работают с `BatchMode=yes` и не могут скрытно ожидать password/OTP.
- Remote listing и transfer реализованы через SFTP v3 packets, а не парсинг `ls`.
- Upload/download используют transfer-specific `.part`, bounded packet/chunk sizes, cancellation, progress и atomic finalize. Небезопасный `Resume` отклоняется до реализации size/content validation.
- Non-UTF-8 remote names показываются escaped, но destructive/download actions для них отключены.

### 0.4. Frontend: что меняется

- Composer остаётся закреплён снизу только в `NativePrompt`; TUI/inline interaction по-прежнему владеют клавиатурой.
- Timeline отображает startup output и реальные command blocks, выделенный block получает отдельный tint.
- Действия блока перенесены в компактное меню `⋮`: copy command/output, visible output, search, rerun, interrupt и remove from timeline.
- Tabs становятся edge-to-edge, получают отдельную кнопку `×`; close завершает child session. Для running/TUI/SSH pane появляется подтверждение termination.
- Последнюю вкладку разрешено закрыть; `+` создаёт новую независимую session.
- Добавляется SSH sidebar: сохранённые hosts, фильтр, import `~/.ssh/config`, connect, remote browser, upload через native file-picker fallback, download и transfer status.
- Добавляются native authentication/host-key dialog и OSC 52 confirmation dialog.

### 0.5. Что сознательно не подменяется заглушкой

- Enhanced Remote включается только после подтверждённой remote Nexus integration. Сам факт запуска `ssh` не даёт remote stream права управлять native editor.
- Прозрачное восстановление живого remote process после network loss не обещается.
- Safe resume не эмулируется простым append.
- Полноценный GPUI native drag-and-drop adapter не добавлен вслепую: в данном кодовом срезе нет подтверждённого file-drop API/adapter. Рабочий upload file-dialog fallback включён; drag-and-drop остаётся отдельным macOS release gate.
- Этапы Infra-as-Files и Project Workspaces не смешиваются с SSH Manager.

### 0.6. Порядок применения

1. Workspace dependencies и config/domain types.
2. Terminal projection и PTY/session bootstrap.
3. Новый backend `nexus-ssh`.
4. UI/services/app composition.
5. Tests/fuzz/docs.
6. Обновить lock-файл штатным Cargo после применения патча.

### 0.7. Проверка после применения

В среде подготовки diff отсутствовали `cargo`, `rustc`, `rustfmt` и `zsh`, поэтому утверждать, что проект собран, нельзя. Выполнены только доступные статические проверки: парсинг всех TOML, `bash -n`, проверка Rust delimiters/strings и поиск merge markers/TODO-заглушек.

На рабочем macOS необходимо выполнить:

```bash
cargo generate-lockfile
cargo fmt --all
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash -n assets/shell-integration/nexus-bash-integration.bash
zsh -n assets/shell-integration/nexus-zsh-integration.zsh
```

Затем обязательна ручная матрица:

- local zsh и Bash: prompt → composer снизу → `ls` → completed block с output/exit code;
- `sudo`, REPL, Vim, tmux, htop, resize, mouse reporting и возврат из alternate screen;
- close running/SSH tab, close last tab, создание новой вкладки;
- unknown host key, changed host key, password, OTP, key passphrase, hardware-key prompt;
- две SSH tabs и SFTP через один master; закрытие одной tab не должно завершать остальные channels;
- directory listing с пробелами и non-UTF-8 names;
- upload/download, conflict, cancel, network interruption, disk-full и stale master socket;
- проверка SQLite/logs на отсутствие password/OTP/private-key bytes.

`Cargo.lock` намеренно не редактируется вручную: новый `keyring` backend и его транзитивные зависимости должны быть разрешены Cargo на целевой toolchain, после чего обновлённый lock-файл необходимо закоммитить.

---

# 1. Backend и общие контракты

**Изменения в файле: `Cargo.toml`**

````diff
--- Cargo.toml
+++ Cargo.toml
@@ -3,6 +3,7 @@
   "crates/nexus-app",
   "crates/nexus-domain",
   "crates/nexus-session",
+  "crates/nexus-ssh",
   "crates/nexus-terminal",
   "crates/nexus-ui",
   "crates/nexus-ergonomics",
@@ -56,6 +57,10 @@
 url = "2.5.7"
 wait-timeout = "0.2.1"
 once_cell = "1.21.3"
+base64 = "0.22.1"
+sha2 = "0.10.9"
+zeroize = { version = "1.9.0", features = ["derive"] }
+keyring = { version = "3.6.3", features = ["apple-native"] }
 
 [workspace.lints.rust]
 unsafe_code = "forbid"
````

**Изменения в файле: `config/nexus.example.toml`**

````diff
--- config/nexus.example.toml
+++ config/nexus.example.toml
@@ -4,6 +4,8 @@
 login = true
 # initial_cwd = "/Users/me/Developer"
 integration_enabled = true
+integration_mode = "session_wrapper"
+integration_timeout_ms = 1500
 
 [terminal]
 font_family = "SF Mono"
@@ -102,3 +104,18 @@
 show_ahead_behind = false
 timeout_ms = 300
 
+
+[ssh]
+enabled = true
+# openssh_path = "/usr/bin/ssh"
+connect_timeout_ms = 20000
+keepalive_interval_seconds = 30
+keepalive_count_max = 3
+control_persist_seconds = 600
+idle_disconnect_seconds = 600
+max_connections = 32
+max_transfers = 4
+max_transfers_per_host = 2
+transfer_chunk_bytes = 65536
+default_remote_mode = "classic"
+accept_new_hosts = false
````

**Изменения в файле: `crates/nexus-domain/src/config.rs`**

````diff
--- crates/nexus-domain/src/config.rs
+++ crates/nexus-domain/src/config.rs
@@ -29,6 +29,7 @@
     pub security: SecurityConfig,
     pub blocks: BlockUiConfig,
     pub ergonomics: ErgonomicsConfig,
+    pub ssh: SshConfig,
 }
 
 impl Default for AppConfig {
@@ -40,6 +41,7 @@
             security: SecurityConfig::default(),
             blocks: BlockUiConfig::default(),
             ergonomics: ErgonomicsConfig::default(),
+            ssh: SshConfig::default(),
         }
     }
 }
@@ -52,6 +54,8 @@
     pub login: bool,
     pub initial_cwd: Option<PathBuf>,
     pub integration_enabled: bool,
+    pub integration_mode: ShellIntegrationMode,
+    pub integration_timeout_ms: u64,
 }
 
 impl Default for ShellConfig {
@@ -62,8 +66,22 @@
             login: true,
             initial_cwd: None,
             integration_enabled: true,
-        }
-    }
+            integration_mode: ShellIntegrationMode::SessionWrapper,
+            integration_timeout_ms: 1_500,
+        }
+    }
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case")]
+pub enum ShellIntegrationMode {
+    /// Inject the bundled integration only into the spawned shell process.
+    /// User rc files are not modified.
+    #[default]
+    SessionWrapper,
+    /// Use the explicit installer-managed source block in the user's rc file.
+    Persistent,
+    Disabled,
 }
 
 #[derive(Clone, Debug, Serialize, Deserialize)]
@@ -146,7 +164,7 @@
     }
 }
 
-#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
+#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
 #[serde(rename_all = "snake_case")]
 pub enum Osc52Policy {
     Deny,
@@ -376,6 +394,44 @@
             show_dirty_counts: true,
             show_ahead_behind: false,
             timeout_ms: 300,
+        }
+    }
+}
+
+#[derive(Clone, Debug, Serialize, Deserialize)]
+#[serde(default)]
+pub struct SshConfig {
+    pub enabled: bool,
+    pub openssh_path: Option<PathBuf>,
+    pub connect_timeout_ms: u64,
+    pub keepalive_interval_seconds: u64,
+    pub keepalive_count_max: u32,
+    pub control_persist_seconds: u64,
+    pub idle_disconnect_seconds: u64,
+    pub max_connections: usize,
+    pub max_transfers: usize,
+    pub max_transfers_per_host: usize,
+    pub transfer_chunk_bytes: usize,
+    pub default_remote_mode: String,
+    pub accept_new_hosts: bool,
+}
+
+impl Default for SshConfig {
+    fn default() -> Self {
+        Self {
+            enabled: true,
+            openssh_path: None,
+            connect_timeout_ms: 20_000,
+            keepalive_interval_seconds: 30,
+            keepalive_count_max: 3,
+            control_persist_seconds: 600,
+            idle_disconnect_seconds: 600,
+            max_connections: 32,
+            max_transfers: 4,
+            max_transfers_per_host: 2,
+            transfer_chunk_bytes: 64 * 1024,
+            default_remote_mode: "classic".to_owned(),
+            accept_new_hosts: false,
         }
     }
 }
@@ -470,6 +526,16 @@
             .clamp(1_000, 1_000_000);
         self.ergonomics.file_picker.max_depth = self.ergonomics.file_picker.max_depth.clamp(1, 100);
         self.ergonomics.git.timeout_ms = self.ergonomics.git.timeout_ms.clamp(50, 5_000);
+        self.shell.integration_timeout_ms = self.shell.integration_timeout_ms.clamp(250, 15_000);
+        self.ssh.connect_timeout_ms = self.ssh.connect_timeout_ms.clamp(1_000, 120_000);
+        self.ssh.keepalive_interval_seconds = self.ssh.keepalive_interval_seconds.clamp(5, 600);
+        self.ssh.keepalive_count_max = self.ssh.keepalive_count_max.clamp(1, 20);
+        self.ssh.control_persist_seconds = self.ssh.control_persist_seconds.clamp(30, 86_400);
+        self.ssh.idle_disconnect_seconds = self.ssh.idle_disconnect_seconds.clamp(30, 86_400);
+        self.ssh.max_connections = self.ssh.max_connections.clamp(1, 256);
+        self.ssh.max_transfers = self.ssh.max_transfers.clamp(1, 32);
+        self.ssh.max_transfers_per_host = self.ssh.max_transfers_per_host.clamp(1, 16);
+        self.ssh.transfer_chunk_bytes = self.ssh.transfer_chunk_bytes.clamp(8 * 1024, 1024 * 1024);
         Ok(self)
     }
 
````

**Изменения в файле: `crates/nexus-domain/src/session.rs`**

````diff
--- crates/nexus-domain/src/session.rs
+++ crates/nexus-domain/src/session.rs
@@ -10,6 +10,41 @@
     NativePrompt,
     InlinePassthrough,
     AlternateScreenCapture,
+}
+
+#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case", tag = "kind")]
+pub enum PaneKind {
+    LocalShell,
+    Ssh {
+        host_id: String,
+        connection_id: String,
+        remote_mode: RemoteInteractionMode,
+    },
+}
+
+impl Default for PaneKind {
+    fn default() -> Self {
+        Self::LocalShell
+    }
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case")]
+pub enum RemoteInteractionMode {
+    #[default]
+    Classic,
+    Enhanced,
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case")]
+pub enum RemoteCwdConfidence {
+    VerifiedByNexusIntegration,
+    Osc7Advisory,
+    SftpBrowserDirectory,
+    #[default]
+    Unknown,
 }
 
 #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
@@ -88,13 +123,22 @@
 }
 
 #[derive(Clone, Debug, Serialize, Deserialize)]
+pub struct ClipboardRequest {
+    pub id: u64,
+    pub selection: String,
+    pub text: String,
+}
+
+#[derive(Clone, Debug, Serialize, Deserialize)]
 pub struct ProjectionSnapshot {
     pub generation: u64,
     pub pane_id: PaneId,
+    pub pane_kind: PaneKind,
     pub status: SessionStatus,
     pub interaction_mode: InteractionMode,
     pub cwd: Option<PathBuf>,
     pub cwd_is_remote: bool,
+    pub remote_cwd_confidence: RemoteCwdConfidence,
     pub title: Option<String>,
     pub active_block: Option<BlockId>,
     pub blocks: Vec<crate::BlockRecord>,
@@ -103,6 +147,7 @@
     pub shell_integration: ShellIntegrationInfo,
     pub shell_catalog: crate::ShellCatalog,
     pub diagnostics: Vec<String>,
+    pub clipboard_request: Option<ClipboardRequest>,
     pub visual_epoch: u64,
 }
 
@@ -112,10 +157,12 @@
         Self {
             generation: 0,
             pane_id,
+            pane_kind: PaneKind::LocalShell,
             status: SessionStatus::Starting,
             interaction_mode: InteractionMode::ClassicTerminalFallback,
             cwd: None,
             cwd_is_remote: false,
+            remote_cwd_confidence: RemoteCwdConfidence::Unknown,
             title: None,
             active_block: None,
             blocks: Vec::new(),
@@ -124,6 +171,7 @@
             shell_integration: ShellIntegrationInfo::default(),
             shell_catalog: crate::ShellCatalog::default(),
             diagnostics: Vec::new(),
+            clipboard_request: None,
             visual_epoch: 0,
         }
     }
````

**Изменения в файле: `crates/nexus-domain/src/style.rs`**

````diff
--- crates/nexus-domain/src/style.rs
+++ crates/nexus-domain/src/style.rs
@@ -39,6 +39,7 @@
 pub struct StyledRun {
     pub text: String,
     pub style: TextStyle,
+    pub hyperlink: Option<String>,
 }
 
 #[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
````

**Изменения в файле: `crates/nexus-terminal/Cargo.toml`**

````diff
--- crates/nexus-terminal/Cargo.toml
+++ crates/nexus-terminal/Cargo.toml
@@ -13,6 +13,7 @@
 tracing.workspace = true
 time.workspace = true
 url.workspace = true
+base64.workspace = true
 
 [dev-dependencies]
 pretty_assertions.workspace = true
````

**Изменения в файле: `crates/nexus-terminal/src/transcript.rs`**

````diff
--- crates/nexus-terminal/src/transcript.rs
+++ crates/nexus-terminal/src/transcript.rs
@@ -29,6 +29,7 @@
     cursor_col: usize,
     saved_cursor: Option<(usize, usize)>,
     style: TextStyle,
+    hyperlink: Option<String>,
     limits: TranscriptLimits,
     truncated_before: bool,
     suppress_output: bool,
@@ -38,6 +39,7 @@
 struct Cell {
     ch: char,
     style: TextStyle,
+    hyperlink: Option<String>,
 }
 
 impl TranscriptBuffer {
@@ -49,6 +51,7 @@
             cursor_col: 0,
             saved_cursor: None,
             style: TextStyle::default(),
+            hyperlink: None,
             limits,
             truncated_before: false,
             suppress_output: false,
@@ -84,11 +87,13 @@
             line.push(Cell {
                 ch: ' ',
                 style: TextStyle::default(),
+                hyperlink: None,
             });
         }
         let cell = Cell {
             ch,
             style: self.style,
+            hyperlink: self.hyperlink.clone(),
         };
         if self.cursor_col < line.len() {
             line[self.cursor_col] = cell;
@@ -170,6 +175,7 @@
                     *cell = Cell {
                         ch: ' ',
                         style: TextStyle::default(),
+                        hyperlink: None,
                     };
                 }
             }
@@ -212,6 +218,10 @@
 
     pub fn reset_style(&mut self) {
         self.style = TextStyle::default();
+    }
+
+    pub fn set_hyperlink(&mut self, hyperlink: Option<String>) {
+        self.hyperlink = hyperlink;
     }
 
     pub fn apply_sgr(&mut self, params: &[u16]) {
@@ -279,7 +289,7 @@
             let mut runs: Vec<StyledRun> = Vec::new();
             for cell in cells {
                 if let Some(last) = runs.last_mut() {
-                    if last.style == cell.style {
+                    if last.style == cell.style && last.hyperlink == cell.hyperlink {
                         last.text.push(cell.ch);
                         continue;
                     }
@@ -287,6 +297,7 @@
                 runs.push(StyledRun {
                     text: cell.ch.to_string(),
                     style: cell.style,
+                    hyperlink: cell.hyperlink.clone(),
                 });
             }
             while runs
````

**Изменения в файле: `crates/nexus-terminal/src/projection.rs`**

````diff
--- crates/nexus-terminal/src/projection.rs
+++ crates/nexus-terminal/src/projection.rs
@@ -1,7 +1,8 @@
 use crate::{TranscriptBuffer, TranscriptLimits};
+use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
 use nexus_domain::{
     BlockId, BlockRecord, BlockStatus, CommandSource, IntegrationTrust, InteractionMode, PaneId,
-    ProjectionSnapshot, SessionId, SessionStatus,
+    PaneKind, ProjectionSnapshot, RemoteCwdConfidence, SessionId, SessionStatus,
 };
 use std::{collections::BTreeSet, path::PathBuf};
 use url::Url;
@@ -44,6 +45,7 @@
         pane_id: PaneId,
         max_live_lines: usize,
         max_osc_payload_bytes: usize,
+        allow_file_links: bool,
     ) -> Self {
         Self {
             parser: Parser::new(),
@@ -55,17 +57,52 @@
                     ..TranscriptLimits::default()
                 },
                 max_osc_payload_bytes.clamp(1_024, 1_048_576),
+                allow_file_links,
             ),
         }
     }
 
     #[must_use]
     pub fn with_defaults(session_id: SessionId, pane_id: PaneId, max_live_lines: usize) -> Self {
-        Self::new(session_id, pane_id, max_live_lines, DEFAULT_OSC_LIMIT)
+        Self::new(session_id, pane_id, max_live_lines, DEFAULT_OSC_LIMIT, true)
     }
 
     pub fn advance(&mut self, bytes: &[u8]) {
         self.parser.advance(&mut self.performer, bytes);
+    }
+
+    pub fn set_pane_kind(&mut self, pane_kind: PaneKind) {
+        self.performer.snapshot.pane_kind = pane_kind;
+        self.performer.bump_generation(true);
+    }
+
+    pub fn acknowledge_clipboard_request(&mut self, request_id: u64) {
+        if self
+            .performer
+            .snapshot
+            .clipboard_request
+            .as_ref()
+            .is_some_and(|request| request.id == request_id)
+        {
+            self.performer.snapshot.clipboard_request = None;
+            self.performer.bump_generation(true);
+        }
+    }
+
+    /// Completes startup when the shell did not emit a trusted integration
+    /// marker. The terminal remains fully usable in classic mode.
+    pub fn integration_timeout(&mut self) -> bool {
+        if !matches!(self.performer.protocol_state, ProtocolState::WaitingForIntegration) {
+            return false;
+        }
+        self.performer.snapshot.status = SessionStatus::Ready;
+        self.performer.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
+        self.performer.protocol_state = ProtocolState::AwaitingPrompt;
+        self.performer.push_diagnostic(
+            "Shell integration handshake timed out; continuing in classic terminal mode".to_owned(),
+        );
+        self.performer.bump_generation(true);
+        true
     }
 
     pub fn submit_command(&mut self, command: String, source: CommandSource) -> BlockId {
@@ -227,6 +264,7 @@
     in_command_echo: bool,
     replies: Vec<Vec<u8>>,
     max_osc_payload_bytes: usize,
+    allow_file_links: bool,
     authorized_standard_marker: Option<String>,
     critical_dirty: bool,
 }
@@ -237,6 +275,7 @@
         pane_id: PaneId,
         limits: TranscriptLimits,
         max_osc_payload_bytes: usize,
+        allow_file_links: bool,
     ) -> Self {
         Self {
             session_id,
@@ -251,6 +290,7 @@
             in_command_echo: false,
             replies: Vec::new(),
             max_osc_payload_bytes,
+            allow_file_links,
             authorized_standard_marker: None,
             critical_dirty: true,
         }
@@ -312,6 +352,7 @@
             "133" => self.handle_osc_133(params),
             "633" => self.handle_osc_633(params),
             "7" => self.handle_osc_7(params),
+            "8" => self.handle_osc_8(params),
             "0" | "1" | "2" => {
                 if let Some(value) = params
                     .get(1)
@@ -321,12 +362,7 @@
                     self.bump_generation(true);
                 }
             }
-            "52" => {
-                self.push_diagnostic(
-                    "OSC 52 clipboard request requires UI policy approval".to_owned(),
-                );
-                self.bump_generation(false);
-            }
+            "52" => self.handle_osc_52(params),
             _ => {}
         }
     }
@@ -441,8 +477,18 @@
             }
             self.authorized_standard_marker = None;
         } else {
+            // Third-party OSC 133 may provide visual marks, but it cannot grant
+            // native-editor authority. This is especially important for SSH,
+            // tmux and nested shells where the byte stream is untrusted.
             self.snapshot.shell_integration.detected = true;
             self.snapshot.shell_integration.trust = IntegrationTrust::ThirdPartyOsc133;
+            self.snapshot.status = SessionStatus::Ready;
+            self.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
+            self.push_diagnostic(format!(
+                "Observed advisory OSC 133 {marker}; native prompt remains disabled until a matching Nexus session marker is received"
+            ));
+            self.bump_generation(false);
+            return;
         }
         self.snapshot.status = SessionStatus::Ready;
 
@@ -543,6 +589,69 @@
         self.push_diagnostic(message.to_owned());
     }
 
+
+    fn handle_osc_52(&mut self, params: &[&[u8]]) {
+        let selection = params
+            .get(1)
+            .and_then(|value| std::str::from_utf8(value).ok())
+            .unwrap_or("c")
+            .chars()
+            .take(16)
+            .collect::<String>();
+        let Some(encoded) = params
+            .get(2)
+            .and_then(|value| std::str::from_utf8(value).ok())
+        else {
+            self.push_diagnostic("Rejected malformed OSC 52 request".to_owned());
+            return;
+        };
+        if encoded == "?" {
+            self.push_diagnostic("OSC 52 clipboard reads are not supported".to_owned());
+            return;
+        }
+        let Ok(decoded) = BASE64.decode(encoded.as_bytes()) else {
+            self.push_diagnostic("Rejected invalid OSC 52 base64 payload".to_owned());
+            return;
+        };
+        if decoded.len() > self.max_osc_payload_bytes {
+            self.push_diagnostic("Rejected oversized OSC 52 clipboard payload".to_owned());
+            return;
+        }
+        let Ok(text) = String::from_utf8(decoded) else {
+            self.push_diagnostic("Rejected non-UTF-8 OSC 52 clipboard payload".to_owned());
+            return;
+        };
+        let id = self.snapshot.generation.wrapping_add(1);
+        self.snapshot.clipboard_request = Some(nexus_domain::ClipboardRequest {
+            id,
+            selection,
+            text,
+        });
+        self.bump_generation(true);
+    }
+
+    fn handle_osc_8(&mut self, params: &[&[u8]]) {
+        let uri = params
+            .get(2)
+            .and_then(|value| std::str::from_utf8(value).ok())
+            .unwrap_or_default();
+        if uri.is_empty() {
+            self.output_buffer().set_hyperlink(None);
+            return;
+        }
+        let accepted = Url::parse(uri).ok().is_some_and(|url| {
+            matches!(url.scheme(), "http" | "https" | "mailto")
+                || (url.scheme() == "file" && self.allow_file_links)
+        });
+        if accepted {
+            self.output_buffer()
+                .set_hyperlink(Some(uri.chars().take(2_048).collect()));
+        } else {
+            self.push_diagnostic("Rejected unsupported OSC 8 hyperlink".to_owned());
+        }
+        self.bump_generation(false);
+    }
+
     fn handle_osc_7(&mut self, params: &[&[u8]]) {
         let Some(raw) = params
             .get(1)
@@ -557,6 +666,18 @@
         };
         self.snapshot.cwd = Some(path.clone());
         self.snapshot.cwd_is_remote = remote;
+        self.snapshot.remote_cwd_confidence = if remote {
+            if matches!(
+                self.snapshot.shell_integration.trust,
+                IntegrationTrust::NexusVerified
+            ) {
+                RemoteCwdConfidence::VerifiedByNexusIntegration
+            } else {
+                RemoteCwdConfidence::Osc7Advisory
+            }
+        } else {
+            RemoteCwdConfidence::Unknown
+        };
         if let Some(block) = self.current_block_mut() {
             block.cwd_after = Some(path);
             block.flags.remote_context = remote;
@@ -758,14 +879,29 @@
         ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 100)
     }
 
+    fn trusted_marker(engine: &ProjectionEngine, marker: &str) -> Vec<u8> {
+        osc(&format!(
+            "633;Nexus;session={};version=2;shell=zsh;event={marker};caps=osc133,osc7,catalog",
+            engine.performer.session_id
+        ))
+    }
+
+    fn advance_trusted_marker(engine: &mut ProjectionEngine, marker: &str) {
+        let private = trusted_marker(engine, marker);
+        engine.advance(&private);
+        engine.advance(&osc(&format!("133;{marker}")));
+    }
+
     #[test]
     fn semantic_markers_create_and_finish_block() {
         let mut engine = engine();
-        engine.advance(&osc("133;A"));
-        engine.advance(&osc("133;B"));
+        advance_trusted_marker(&mut engine, "A");
+        advance_trusted_marker(&mut engine, "B");
         engine.submit_command("printf hello".to_owned(), CommandSource::Typed);
-        engine.advance(&osc("133;C"));
+        advance_trusted_marker(&mut engine, "C");
         engine.advance(b"hello\r\n");
+        let private_done = trusted_marker(&engine, "D");
+        engine.advance(&private_done);
         engine.advance(&osc("133;D;0"));
         let snapshot = engine.snapshot();
         assert!(snapshot.shell_integration_detected());
@@ -812,6 +948,22 @@
     }
 
     #[test]
+    fn third_party_osc133_is_advisory_and_does_not_enable_native_input() {
+        let mut engine = engine();
+        engine.advance(&osc("133;A"));
+        engine.advance(&osc("133;B"));
+        let snapshot = engine.snapshot();
+        assert_eq!(
+            snapshot.interaction_mode,
+            InteractionMode::ClassicTerminalFallback
+        );
+        assert_eq!(
+            snapshot.shell_integration.trust,
+            IntegrationTrust::ThirdPartyOsc133
+        );
+    }
+
+    #[test]
     fn private_marker_for_another_session_is_ignored() {
         let mut engine = engine();
         engine.advance(&osc(
````

**Изменения в файле: `crates/nexus-session/src/bootstrap.rs`**

````diff
--- /dev/null
+++ crates/nexus-session/src/bootstrap.rs
@@ -0,0 +1,170 @@
+use nexus_domain::{ShellConfig, ShellIntegrationMode};
+use std::{
+    env,
+    ffi::OsString,
+    fs,
+    io,
+    path::{Path, PathBuf},
+    sync::Arc,
+};
+use tempfile::TempDir;
+
+const ZSH_INTEGRATION: &str =
+    include_str!("../../../assets/shell-integration/nexus-zsh-integration.zsh");
+const BASH_INTEGRATION: &str =
+    include_str!("../../../assets/shell-integration/nexus-bash-integration.bash");
+
+#[derive(Clone, Debug)]
+pub(crate) struct BootstrapResult {
+    pub args: Vec<OsString>,
+    pub environment: Vec<(OsString, OsString)>,
+    pub guard: Option<Arc<TempDir>>,
+}
+
+pub(crate) fn prepare(
+    executable: &Path,
+    config: &ShellConfig,
+    mut args: Vec<OsString>,
+) -> io::Result<BootstrapResult> {
+    let mode = if config.integration_enabled {
+        config.integration_mode
+    } else {
+        ShellIntegrationMode::Disabled
+    };
+    if !matches!(mode, ShellIntegrationMode::SessionWrapper) || !args.is_empty() {
+        return Ok(BootstrapResult {
+            args,
+            environment: Vec::new(),
+            guard: None,
+        });
+    }
+
+    let shell_name = executable
+        .file_name()
+        .and_then(|name| name.to_str())
+        .unwrap_or_default();
+    match shell_name {
+        "zsh" => prepare_zsh(config, args),
+        "bash" => prepare_bash(config, args),
+        _ => Ok(BootstrapResult {
+            args,
+            environment: Vec::new(),
+            guard: None,
+        }),
+    }
+}
+
+fn prepare_zsh(config: &ShellConfig, mut args: Vec<OsString>) -> io::Result<BootstrapResult> {
+    let guard = Arc::new(tempfile::Builder::new().prefix("nexus-zdotdir-").tempdir()?);
+    let original_zdotdir = env::var_os("ZDOTDIR")
+        .map(PathBuf::from)
+        .or_else(|| env::var_os("HOME").map(PathBuf::from))
+        .unwrap_or_else(|| PathBuf::from("/"));
+    let integration_path = guard.path().join("nexus-integration.zsh");
+    fs::write(&integration_path, ZSH_INTEGRATION)?;
+
+    let original_env = original_zdotdir.join(".zshenv");
+    let wrapper = format!(
+        r#"# Generated per-session by Nexus Terminal. The user's files are not modified.
+typeset -g __NEXUS_ORIGINAL_ZDOTDIR={original}
+if [[ -r "$__NEXUS_ORIGINAL_ZDOTDIR/.zshenv" ]]; then
+  source "$__NEXUS_ORIGINAL_ZDOTDIR/.zshenv"
+fi
+typeset -g __NEXUS_USER_ZDOTDIR="${{ZDOTDIR:-$__NEXUS_ORIGINAL_ZDOTDIR}}"
+source {integration}
+export ZDOTDIR="$__NEXUS_USER_ZDOTDIR"
+unset __NEXUS_ORIGINAL_ZDOTDIR __NEXUS_USER_ZDOTDIR
+"#,
+        original = zsh_quote(&original_zdotdir),
+        integration = zsh_quote(&integration_path),
+    );
+    fs::write(guard.path().join(".zshenv"), wrapper)?;
+
+    if config.login {
+        args.push(OsString::from("-l"));
+    }
+    Ok(BootstrapResult {
+        args,
+        environment: vec![
+            (OsString::from("ZDOTDIR"), guard.path().as_os_str().to_owned()),
+            (
+                OsString::from("NEXUS_ORIGINAL_ZSHENV"),
+                original_env.as_os_str().to_owned(),
+            ),
+        ],
+        guard: Some(guard),
+    })
+}
+
+fn prepare_bash(config: &ShellConfig, mut args: Vec<OsString>) -> io::Result<BootstrapResult> {
+    let guard = Arc::new(tempfile::Builder::new().prefix("nexus-bashrc-").tempdir()?);
+    let integration_path = guard.path().join("nexus-integration.bash");
+    fs::write(&integration_path, BASH_INTEGRATION)?;
+    let home = env::var_os("HOME")
+        .map(PathBuf::from)
+        .unwrap_or_else(|| PathBuf::from("/"));
+    let user_startup = if config.login {
+        format!(
+            r#"if [[ -r {bash_profile} ]]; then
+  source {bash_profile}
+elif [[ -r {bash_login} ]]; then
+  source {bash_login}
+elif [[ -r {profile} ]]; then
+  source {profile}
+fi
+"#,
+            bash_profile = bash_quote(&home.join(".bash_profile")),
+            bash_login = bash_quote(&home.join(".bash_login")),
+            profile = bash_quote(&home.join(".profile")),
+        )
+    } else {
+        format!(
+            r#"if [[ -r {bashrc} ]]; then
+  source {bashrc}
+fi
+"#,
+            bashrc = bash_quote(&home.join(".bashrc")),
+        )
+    };
+    let wrapper = format!(
+        r#"# Generated per-session by Nexus Terminal. The user's files are not modified.
+{user_startup}source {integration}
+"#,
+        integration = bash_quote(&integration_path),
+    );
+    let wrapper_path = guard.path().join("bashrc");
+    fs::write(&wrapper_path, wrapper)?;
+    args.extend([
+        OsString::from("--noprofile"),
+        OsString::from("--rcfile"),
+        wrapper_path.as_os_str().to_owned(),
+        OsString::from("-i"),
+    ]);
+    Ok(BootstrapResult {
+        args,
+        environment: Vec::new(),
+        guard: Some(guard),
+    })
+}
+
+fn zsh_quote(path: &Path) -> String {
+    shell_single_quote(&path.to_string_lossy())
+}
+
+fn bash_quote(path: &Path) -> String {
+    shell_single_quote(&path.to_string_lossy())
+}
+
+fn shell_single_quote(value: &str) -> String {
+    format!("'{}'", value.replace('\'', "'\\''"))
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    #[test]
+    fn shell_quote_preserves_single_quotes() {
+        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
+    }
+}
````

**Изменения в файле: `crates/nexus-session/src/lib.rs`**

````diff
--- crates/nexus-session/src/lib.rs
+++ crates/nexus-session/src/lib.rs
@@ -1,3 +1,4 @@
+mod bootstrap;
 mod integration;
 mod io;
 mod profile;
@@ -7,7 +8,7 @@
     IntegrationInstallResult, IntegrationInstaller, IntegrationPlan, SupportedShell,
 };
 pub use io::{ChannelReader, ChannelWriter};
-pub use profile::ShellProfile;
+pub use profile::{SessionCommand, ShellProfile};
 pub use session::{
     ResizeHandle, SessionEvent, SessionHandle, SessionIo, SessionManager, SessionSpawnError,
 };
````

**Изменения в файле: `crates/nexus-session/src/profile.rs`**

````diff
--- crates/nexus-session/src/profile.rs
+++ crates/nexus-session/src/profile.rs
@@ -1,18 +1,109 @@
-use nexus_domain::{SessionId, ShellConfig};
+use crate::bootstrap;
+use nexus_domain::{PaneKind, SessionId, ShellConfig};
 use portable_pty::CommandBuilder;
-use std::{env, ffi::OsString, path::PathBuf};
+use std::{
+    env,
+    ffi::OsString,
+    path::PathBuf,
+    sync::Arc,
+    time::Duration,
+};
+use tempfile::TempDir;
 
 #[derive(Clone, Debug)]
-pub struct ShellProfile {
+pub struct SessionCommand {
     pub executable: PathBuf,
     pub args: Vec<OsString>,
     pub cwd: PathBuf,
     pub environment: Vec<(OsString, OsString)>,
+    pub pane_kind: PaneKind,
+    pub integration_timeout: Duration,
+    bootstrap_guard: Option<Arc<TempDir>>,
+}
+
+impl SessionCommand {
+    pub const SESSION_ID_PLACEHOLDER: &'static str = "__NEXUS_SESSION_ID__";
+
+    #[must_use]
+    pub fn external(
+        executable: impl Into<PathBuf>,
+        args: impl IntoIterator<Item = OsString>,
+        cwd: impl Into<PathBuf>,
+        pane_kind: PaneKind,
+    ) -> Self {
+        Self {
+            executable: executable.into(),
+            args: args.into_iter().collect(),
+            cwd: cwd.into(),
+            environment: Vec::new(),
+            pane_kind,
+            integration_timeout: Duration::from_millis(1_500),
+            bootstrap_guard: None,
+        }
+    }
+
+    #[must_use]
+    pub fn with_environment(
+        mut self,
+        environment: impl IntoIterator<Item = (OsString, OsString)>,
+    ) -> Self {
+        self.environment.extend(environment);
+        self
+    }
+
+    #[must_use]
+    pub fn with_integration_timeout(mut self, timeout: Duration) -> Self {
+        self.integration_timeout = timeout;
+        self
+    }
+
+    pub(crate) fn bind_runtime(&mut self, session_id: SessionId, term: &str) {
+        let session_id = session_id.to_string();
+        for argument in &mut self.args {
+            let Some(value) = argument.to_str() else {
+                continue;
+            };
+            if value.contains(Self::SESSION_ID_PLACEHOLDER) {
+                *argument = OsString::from(value.replace(Self::SESSION_ID_PLACEHOLDER, &session_id));
+            }
+        }
+        self.environment.extend([
+            (
+                OsString::from("NEXUS_SESSION_ID"),
+                OsString::from(session_id),
+            ),
+            (OsString::from("TERM"), OsString::from(term)),
+            (OsString::from("COLORTERM"), OsString::from("truecolor")),
+            (
+                OsString::from("TERM_PROGRAM"),
+                OsString::from("NexusTerminal"),
+            ),
+        ]);
+    }
+
+    #[must_use]
+    pub fn command(&self) -> CommandBuilder {
+        let mut command = CommandBuilder::new(&self.executable);
+        command.args(&self.args);
+        command.cwd(&self.cwd);
+        for (key, value) in &self.environment {
+            command.env(key, value);
+        }
+        command
+    }
+
+    pub(crate) fn bootstrap_guard(&self) -> Option<Arc<TempDir>> {
+        self.bootstrap_guard.clone()
+    }
+}
+
+#[derive(Clone, Debug)]
+pub struct ShellProfile {
+    command: SessionCommand,
 }
 
 impl ShellProfile {
-    #[must_use]
-    pub fn resolve(config: &ShellConfig, session_id: SessionId, term: &str) -> Self {
+    pub fn resolve(config: &ShellConfig, session_id: SessionId, term: &str) -> anyhow::Result<Self> {
         let executable = config
             .executable
             .clone()
@@ -22,8 +113,14 @@
             .file_name()
             .and_then(|name| name.to_str())
             .unwrap_or_default();
-        let mut args: Vec<OsString> = config.args.iter().map(OsString::from).collect();
-        if config.login && args.is_empty() && matches!(shell_name, "zsh" | "bash") {
+        let configured_args: Vec<OsString> = config.args.iter().map(OsString::from).collect();
+        let bootstrap = bootstrap::prepare(&executable, config, configured_args)?;
+        let mut args = bootstrap.args;
+        if bootstrap.guard.is_none()
+            && config.login
+            && args.is_empty()
+            && matches!(shell_name, "zsh" | "bash")
+        {
             args.push(OsString::from("-l"));
         }
         let cwd = config
@@ -58,23 +155,22 @@
                 OsString::from("1"),
             ));
         }
-        Self {
-            executable,
-            args,
-            cwd,
-            environment,
-        }
+        environment.extend(bootstrap.environment);
+        Ok(Self {
+            command: SessionCommand {
+                executable,
+                args,
+                cwd,
+                environment,
+                pane_kind: PaneKind::LocalShell,
+                integration_timeout: Duration::from_millis(config.integration_timeout_ms),
+                bootstrap_guard: bootstrap.guard,
+            },
+        })
     }
 
     #[must_use]
-    pub fn command(&self) -> CommandBuilder {
-        let mut command = CommandBuilder::new(&self.executable);
-        command.args(&self.args);
-        command.cwd(&self.cwd);
-        for (key, value) in &self.environment {
-            command.env(key, value);
-        }
-        command
+    pub fn into_command(self) -> SessionCommand {
+        self.command
     }
 }
-
````

**Изменения в файле: `crates/nexus-session/src/session.rs`**

````diff
--- crates/nexus-session/src/session.rs
+++ crates/nexus-session/src/session.rs
@@ -1,10 +1,11 @@
-use crate::{ChannelReader, ChannelWriter, ShellProfile};
+use crate::{ChannelReader, ChannelWriter, SessionCommand, ShellProfile};
 use nexus_domain::{
     AppConfig, BlockId, CommandSource, PaneId, ProjectionSnapshot, SessionId, TerminalDimensions,
 };
 use nexus_terminal::ProjectionEngine;
 use parking_lot::Mutex;
 use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};
+use tempfile::TempDir;
 use std::{
     io::{self, Read, Write},
     sync::Arc,
@@ -32,6 +33,8 @@
 
 #[derive(Debug, Error)]
 pub enum SessionSpawnError {
+    #[error("failed to resolve session profile: {0}")]
+    ResolveProfile(#[source] anyhow::Error),
     #[error("failed to create PTY: {0}")]
     OpenPty(#[source] anyhow::Error),
     #[error("failed to spawn shell: {0}")]
@@ -80,6 +83,7 @@
     core_tx: flume::Sender<CoreCommand>,
     writer_tx: flume::Sender<Vec<u8>>,
     killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
+    _bootstrap_guard: Option<Arc<TempDir>>,
 }
 
 impl Drop for SessionControl {
@@ -91,7 +95,7 @@
 
 impl SessionHandle {
     pub fn submit(&self, command: String) -> io::Result<BlockId> {
-        validate_command(&command)?;
+        let command = prepare_command(command)?;
         let (ack_tx, ack_rx) = flume::bounded(1);
         self.inner
             .core_tx
@@ -123,7 +127,7 @@
         command: String,
         source: CommandSource,
     ) -> io::Result<()> {
-        validate_command(&command)?;
+        let command = prepare_command(command)?;
         self.inner
             .core_tx
             .try_send(CoreCommand::QueueSubmit { command, source })
@@ -187,6 +191,13 @@
                     io::Error::new(io::ErrorKind::BrokenPipe, "projection worker closed")
                 }
             })
+    }
+
+    pub fn acknowledge_clipboard_request(&self, request_id: u64) {
+        let _ = self
+            .inner
+            .core_tx
+            .try_send(CoreCommand::AcknowledgeClipboard(request_id));
     }
 
     pub fn terminate(&self) -> io::Result<()> {
@@ -231,9 +242,28 @@
 impl SessionManager {
     pub fn spawn(config: &AppConfig) -> Result<SessionIo, SessionSpawnError> {
         let session_id = SessionId::new();
+        let profile = ShellProfile::resolve(&config.shell, session_id, &config.terminal.term)
+            .map_err(SessionSpawnError::ResolveProfile)?
+            .into_command();
+        Self::spawn_resolved(config, session_id, profile)
+    }
+
+    pub fn spawn_command(
+        config: &AppConfig,
+        mut command: SessionCommand,
+    ) -> Result<SessionIo, SessionSpawnError> {
+        let session_id = SessionId::new();
+        command.bind_runtime(session_id, &config.terminal.term);
+        Self::spawn_resolved(config, session_id, command)
+    }
+
+    fn spawn_resolved(
+        config: &AppConfig,
+        session_id: SessionId,
+        profile: SessionCommand,
+    ) -> Result<SessionIo, SessionSpawnError> {
         let pane_id = PaneId::new();
         let dimensions = TerminalDimensions::default();
-        let profile = ShellProfile::resolve(&config.shell, session_id, &config.terminal.term);
         let system = native_pty_system();
         let pair = system
             .openpty(PtySize {
@@ -250,7 +280,7 @@
         drop(pair.slave);
         let killer = child.clone_killer();
         let process_id = child.process_id();
-        tracing::info!(?process_id, %session_id, "spawned shell session");
+        tracing::info!(?process_id, %session_id, pane_kind = ?profile.pane_kind, "spawned terminal session");
 
         let mut pty_reader = pair
             .master
@@ -283,8 +313,11 @@
         spawn_projection_worker(
             session_id,
             pane_id,
+            profile.pane_kind.clone(),
+            profile.integration_timeout,
             config.blocks.max_live_lines,
             config.security.max_osc_payload_bytes,
+            config.security.allow_file_links,
             projection_rx,
             core_rx,
             snapshot_tx,
@@ -300,6 +333,7 @@
             core_tx,
             writer_tx: writer_tx.clone(),
             killer: Mutex::new(killer),
+            _bootstrap_guard: profile.bootstrap_guard(),
         });
         Ok(SessionIo {
             session_id,
@@ -337,6 +371,7 @@
     InterruptActive,
     ClearVisualHistory,
     RemoveBlock(BlockId),
+    AcknowledgeClipboard(u64),
     ChildExited(Option<i32>),
     PublishSnapshot,
     Shutdown,
@@ -430,8 +465,11 @@
 fn spawn_projection_worker(
     session_id: SessionId,
     pane_id: PaneId,
+    pane_kind: nexus_domain::PaneKind,
+    integration_timeout: Duration,
     max_live_lines: usize,
     max_osc_payload_bytes: usize,
+    allow_file_links: bool,
     bytes_rx: flume::Receiver<Vec<u8>>,
     core_rx: flume::Receiver<CoreCommand>,
     snapshot_tx: flume::Sender<ProjectionSnapshot>,
@@ -447,8 +485,12 @@
                 pane_id,
                 max_live_lines,
                 max_osc_payload_bytes,
+                allow_file_links,
             );
+            engine.set_pane_kind(pane_kind);
             let tick_rx = spawn_snapshot_tick();
+            let started_at = Instant::now();
+            let mut integration_timed_out = false;
             let mut snapshot_dirty = false;
             let mut pending_unconfirmed: Option<(BlockId, Instant)> = None;
             publish_latest(&snapshot_tx, &snapshot_drain, engine.snapshot());
@@ -472,6 +514,10 @@
                     }
                     WorkerMessage::Bytes(Err(_)) => break,
                     WorkerMessage::SnapshotTick(Ok(())) => {
+                        if !integration_timed_out && started_at.elapsed() >= integration_timeout {
+                            integration_timed_out = true;
+                            snapshot_dirty |= engine.integration_timeout();
+                        }
                         if let Some((block_id, submitted_at)) = pending_unconfirmed
                             && submitted_at.elapsed() >= SUBMIT_CONFIRMATION_TIMEOUT
                         {
@@ -544,6 +590,11 @@
                         publish_latest(&snapshot_tx, &snapshot_drain, engine.snapshot());
                         snapshot_dirty = false;
                     }
+                    WorkerMessage::Command(Ok(CoreCommand::AcknowledgeClipboard(request_id))) => {
+                        engine.acknowledge_clipboard_request(request_id);
+                        publish_latest(&snapshot_tx, &snapshot_drain, engine.snapshot());
+                        snapshot_dirty = false;
+                    }
                     WorkerMessage::Command(Ok(CoreCommand::ChildExited(code))) => {
                         pending_unconfirmed = None;
                         engine.child_exited(code);
@@ -623,7 +674,7 @@
     }
 }
 
-fn validate_command(command: &str) -> io::Result<()> {
+fn prepare_command(command: String) -> io::Result<String> {
     if command.as_bytes().contains(&0) {
         return Err(io::Error::new(
             io::ErrorKind::InvalidInput,
@@ -636,7 +687,26 @@
             format!("command exceeds the {MAX_COMMAND_BYTES} byte limit"),
         ));
     }
-    Ok(())
+
+    // The native editor may receive CRLF from clipboard/file sources. The PTY
+    // submit contract is UTF-8 with LF inside the command and one final CR.
+    let bytes = command.as_bytes();
+    if !bytes.contains(&b'\r') {
+        return Ok(command);
+    }
+    let mut normalized = String::with_capacity(command.len());
+    let mut chars = command.chars().peekable();
+    while let Some(ch) = chars.next() {
+        if ch == '\r' {
+            if chars.peek() == Some(&'\n') {
+                chars.next();
+            }
+            normalized.push('\n');
+        } else {
+            normalized.push(ch);
+        }
+    }
+    Ok(normalized)
 }
 
 fn encode_command(command: &str, bracketed_paste: bool) -> Vec<u8> {
@@ -662,6 +732,11 @@
     }
 
     #[test]
+    fn normalizes_crlf_before_submission() {
+        assert_eq!(prepare_command("echo one\r\necho two\r".to_owned()).unwrap(), "echo one\necho two\n");
+    }
+
+    #[test]
     fn multiline_uses_bracketed_paste_when_enabled() {
         assert_eq!(
             encode_command("echo one\necho two", true),
````

**Изменения в файле: `crates/nexus-ssh/Cargo.toml`**

````diff
--- /dev/null
+++ crates/nexus-ssh/Cargo.toml
@@ -0,0 +1,31 @@
+[package]
+name = "nexus-ssh"
+version.workspace = true
+edition.workspace = true
+rust-version.workspace = true
+license.workspace = true
+
+[dependencies]
+nexus-domain = { path = "../nexus-domain" }
+nexus-session = { path = "../nexus-session" }
+anyhow.workspace = true
+thiserror.workspace = true
+serde.workspace = true
+serde_json.workspace = true
+uuid.workspace = true
+time.workspace = true
+directories.workspace = true
+rusqlite.workspace = true
+flume.workspace = true
+parking_lot.workspace = true
+tempfile.workspace = true
+tracing.workspace = true
+sha2.workspace = true
+zeroize.workspace = true
+keyring.workspace = true
+
+[dev-dependencies]
+pretty_assertions.workspace = true
+
+[lints]
+workspace = true
````

**Изменения в файле: `crates/nexus-ssh/src/lib.rs`**

````diff
--- /dev/null
+++ crates/nexus-ssh/src/lib.rs
@@ -0,0 +1,17 @@
+mod askpass;
+mod config_import;
+mod model;
+mod openssh;
+mod service;
+mod sftp;
+mod store;
+
+pub use askpass::maybe_run_askpass_helper;
+pub use model::{
+    AuthMode, AuthPrompt, AuthPromptKind, ConflictStrategy, ConnectionId, ConnectionStatus,
+    ForwardId, ForwardKind, ForwardSpec, HostKeyPolicy, OpenSshCapabilities, PromptId, RemoteEntry,
+    RemoteFileKind, RemoteMetadata, RemoteMode, RemotePath, SshEvent, SshHost, SshHostDraft,
+    SshHostId, SshTerminalSpec, TransferDirection, TransferId, TransferSnapshot, TransferState,
+    local_file_name,
+};
+pub use service::{SshService, TransferRequest, session_command};
````

**Изменения в файле: `crates/nexus-ssh/src/model.rs`**

````diff
--- /dev/null
+++ crates/nexus-ssh/src/model.rs
@@ -0,0 +1,464 @@
+use serde::{Deserialize, Serialize};
+use std::{
+    fmt,
+    path::{Path, PathBuf},
+    time::Duration,
+};
+use time::OffsetDateTime;
+use uuid::Uuid;
+
+macro_rules! id_type {
+    ($name:ident) => {
+        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
+        #[serde(transparent)]
+        pub struct $name(pub Uuid);
+
+        impl $name {
+            #[must_use]
+            pub fn new() -> Self {
+                Self(Uuid::new_v4())
+            }
+        }
+
+        impl Default for $name {
+            fn default() -> Self {
+                Self::new()
+            }
+        }
+
+        impl fmt::Display for $name {
+            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
+                write!(f, "{}", self.0)
+            }
+        }
+    };
+}
+
+id_type!(SshHostId);
+id_type!(ConnectionId);
+id_type!(PromptId);
+id_type!(TransferId);
+id_type!(ForwardId);
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case")]
+pub enum AuthMode {
+    #[default]
+    Auto,
+    Agent,
+    IdentityFile,
+    HardwareKey,
+    Password,
+    KeyboardInteractive,
+    SshConfig,
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case")]
+pub enum HostKeyPolicy {
+    #[default]
+    Ask,
+    AcceptNew,
+    Strict,
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case")]
+pub enum RemoteMode {
+    #[default]
+    Classic,
+    Enhanced,
+}
+
+#[derive(Clone, Debug, Serialize, Deserialize)]
+pub struct SshHost {
+    pub id: SshHostId,
+    pub label: String,
+    pub hostname: String,
+    pub port: u16,
+    pub username: String,
+    pub ssh_config_alias: Option<String>,
+    pub folder: Option<String>,
+    pub tags: Vec<String>,
+    pub favorite: bool,
+    pub auth_mode: AuthMode,
+    pub identity_file: Option<PathBuf>,
+    pub keychain_ref: Option<String>,
+    pub proxy_jump: Option<String>,
+    pub initial_remote_path: Option<RemotePath>,
+    pub remote_shell: Option<String>,
+    pub remote_mode: RemoteMode,
+    pub host_key_policy: HostKeyPolicy,
+    pub color: Option<String>,
+    pub last_connected_at: Option<OffsetDateTime>,
+    pub created_at: OffsetDateTime,
+    pub updated_at: OffsetDateTime,
+}
+
+impl SshHost {
+    #[must_use]
+    pub fn target(&self) -> String {
+        if let Some(alias) = &self.ssh_config_alias {
+            return alias.clone();
+        }
+        if self.username.is_empty() {
+            self.hostname.clone()
+        } else {
+            format!("{}@{}", self.username, self.hostname)
+        }
+    }
+
+    #[must_use]
+    pub fn display_address(&self) -> String {
+        if let Some(alias) = &self.ssh_config_alias {
+            return alias.clone();
+        }
+        format!("{}@{}:{}", self.username, self.hostname, self.port)
+    }
+}
+
+#[derive(Clone, Debug)]
+pub struct SshHostDraft {
+    pub id: Option<SshHostId>,
+    pub label: String,
+    pub hostname: String,
+    pub port: u16,
+    pub username: String,
+    pub ssh_config_alias: Option<String>,
+    pub folder: Option<String>,
+    pub tags: Vec<String>,
+    pub favorite: bool,
+    pub auth_mode: AuthMode,
+    pub identity_file: Option<PathBuf>,
+    pub keychain_ref: Option<String>,
+    pub proxy_jump: Option<String>,
+    pub initial_remote_path: Option<RemotePath>,
+    pub remote_shell: Option<String>,
+    pub remote_mode: RemoteMode,
+    pub host_key_policy: HostKeyPolicy,
+    pub color: Option<String>,
+}
+
+impl Default for SshHostDraft {
+    fn default() -> Self {
+        Self {
+            id: None,
+            label: String::new(),
+            hostname: String::new(),
+            port: 22,
+            username: std::env::var("USER").unwrap_or_default(),
+            ssh_config_alias: None,
+            folder: None,
+            tags: Vec::new(),
+            favorite: false,
+            auth_mode: AuthMode::Auto,
+            identity_file: None,
+            keychain_ref: None,
+            proxy_jump: None,
+            initial_remote_path: None,
+            remote_shell: None,
+            remote_mode: RemoteMode::Classic,
+            host_key_policy: HostKeyPolicy::Ask,
+            color: None,
+        }
+    }
+}
+
+impl SshHostDraft {
+    pub fn validate(&self) -> Result<(), String> {
+        if self.ssh_config_alias.as_deref().is_none_or(str::is_empty)
+            && self.hostname.trim().is_empty()
+        {
+            return Err("hostname or ssh-config alias is required".to_owned());
+        }
+        if self.port == 0 {
+            return Err("SSH port must be between 1 and 65535".to_owned());
+        }
+        if self.label.trim().is_empty() {
+            return Err("display label is required".to_owned());
+        }
+        if self
+            .proxy_jump
+            .as_deref()
+            .is_some_and(|value| value.bytes().any(|byte| byte.is_ascii_control()))
+        {
+            return Err("ProxyJump contains control characters".to_owned());
+        }
+        Ok(())
+    }
+}
+
+#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
+#[serde(transparent)]
+pub struct RemotePath(String);
+
+impl RemotePath {
+    pub fn new(value: impl Into<String>) -> Result<Self, String> {
+        let value = value.into();
+        if value.is_empty() {
+            return Err("remote path cannot be empty".to_owned());
+        }
+        if value.as_bytes().contains(&0) || value.contains('\n') || value.contains('\r') {
+            return Err("remote path contains unsupported control characters".to_owned());
+        }
+        Ok(Self(value))
+    }
+
+    #[must_use]
+    pub fn home() -> Self {
+        Self(".".to_owned())
+    }
+
+    #[must_use]
+    pub fn as_str(&self) -> &str {
+        &self.0
+    }
+
+    #[must_use]
+    pub fn join(&self, child: &str) -> Result<Self, String> {
+        if child.is_empty() || child == "." || child == ".." || child.contains('/') {
+            return Err("remote child name is not a single safe path component".to_owned());
+        }
+        let base = self.0.trim_end_matches('/');
+        Self::new(format!("{base}/{child}"))
+    }
+
+    #[must_use]
+    pub fn parent(&self) -> Option<Self> {
+        let trimmed = self.0.trim_end_matches('/');
+        let index = trimmed.rfind('/')?;
+        let parent = if index == 0 { "/" } else { &trimmed[..index] };
+        Self::new(parent.to_owned()).ok()
+    }
+}
+
+impl fmt::Display for RemotePath {
+    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
+        f.write_str(&self.0)
+    }
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case")]
+pub enum ConnectionStatus {
+    #[default]
+    Offline,
+    Resolving,
+    TrustRequired,
+    Authenticating,
+    Connected,
+    Degraded,
+    Reconnecting,
+    Failed,
+    Closing,
+}
+
+#[derive(Clone, Debug, Eq, PartialEq, Hash)]
+pub struct ConnectionKey {
+    pub host_id: SshHostId,
+    pub target: String,
+    pub port: u16,
+    pub identity_file: Option<PathBuf>,
+    pub proxy_jump: Option<String>,
+    pub host_key_policy: HostKeyPolicy,
+}
+
+#[derive(Clone, Debug)]
+pub struct OpenSshCapabilities {
+    pub executable: PathBuf,
+    pub version: String,
+    pub control_master: bool,
+    pub control_persist: bool,
+    pub sftp_subsystem: bool,
+}
+
+#[derive(Clone, Copy, Debug, Eq, PartialEq)]
+pub enum AuthPromptKind {
+    Password,
+    Passphrase,
+    OneTimeCode,
+    HostKeyConfirmation,
+    SecurityKeyTouch,
+    Other,
+}
+
+impl AuthPromptKind {
+    #[must_use]
+    pub const fn is_secret(self) -> bool {
+        matches!(
+            self,
+            Self::Password | Self::Passphrase | Self::OneTimeCode
+        )
+    }
+}
+
+#[derive(Clone, Debug)]
+pub struct AuthPrompt {
+    pub id: PromptId,
+    pub host_id: SshHostId,
+    pub kind: AuthPromptKind,
+    pub message: String,
+    pub deadline: std::time::Instant,
+}
+
+#[derive(Clone, Debug)]
+pub struct SshTerminalSpec {
+    pub host: SshHost,
+    pub connection_id: ConnectionId,
+    pub executable: PathBuf,
+    pub args: Vec<std::ffi::OsString>,
+    pub environment: Vec<(std::ffi::OsString, std::ffi::OsString)>,
+    pub cwd: PathBuf,
+    pub enhanced_requested: bool,
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
+pub enum RemoteFileKind {
+    File,
+    Directory,
+    Symlink,
+    #[default]
+    Other,
+}
+
+#[derive(Clone, Debug, Default)]
+pub struct RemoteMetadata {
+    pub size: Option<u64>,
+    pub permissions: Option<u32>,
+    pub uid: Option<u32>,
+    pub gid: Option<u32>,
+    pub accessed_at: Option<u32>,
+    pub modified_at: Option<u32>,
+}
+
+#[derive(Clone, Debug)]
+pub struct RemoteEntry {
+    pub name: String,
+    pub path: RemotePath,
+    pub kind: RemoteFileKind,
+    pub metadata: RemoteMetadata,
+    /// False when the server returned a filename that cannot be represented
+    /// losslessly by the UTF-8-only MVP path model. Such rows remain visible
+    /// but destructive/download actions are disabled.
+    pub operable: bool,
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
+pub enum TransferDirection {
+    #[default]
+    Upload,
+    Download,
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
+pub enum TransferState {
+    #[default]
+    Queued,
+    Connecting,
+    Running,
+    Finalizing,
+    Completed,
+    Failed,
+    Cancelled,
+}
+
+#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
+pub enum ConflictStrategy {
+    #[default]
+    Ask,
+    Overwrite,
+    Skip,
+    Rename,
+    Resume,
+}
+
+#[derive(Clone, Debug)]
+pub struct TransferSnapshot {
+    pub id: TransferId,
+    pub host_id: SshHostId,
+    pub direction: TransferDirection,
+    pub local_path: PathBuf,
+    pub remote_path: RemotePath,
+    pub state: TransferState,
+    pub bytes_done: u64,
+    pub bytes_total: Option<u64>,
+    pub bytes_per_second: f64,
+    pub eta: Option<Duration>,
+    pub attempts: u32,
+    pub error: Option<String>,
+}
+
+#[derive(Clone, Copy, Debug, Eq, PartialEq)]
+pub enum ForwardKind {
+    Local,
+    Remote,
+    Dynamic,
+}
+
+#[derive(Clone, Debug)]
+pub struct ForwardSpec {
+    pub id: ForwardId,
+    pub host_id: SshHostId,
+    pub kind: ForwardKind,
+    pub bind_address: String,
+    pub bind_port: u16,
+    pub target_host: Option<String>,
+    pub target_port: Option<u16>,
+}
+
+impl ForwardSpec {
+    #[must_use]
+    pub fn exposes_publicly(&self) -> bool {
+        !matches!(self.bind_address.as_str(), "127.0.0.1" | "::1" | "localhost")
+    }
+}
+
+#[derive(Clone, Debug)]
+pub enum SshEvent {
+    HostsChanged(Vec<SshHost>),
+    ConnectionStatus {
+        host_id: SshHostId,
+        connection_id: Option<ConnectionId>,
+        status: ConnectionStatus,
+        detail: Option<String>,
+    },
+    AuthenticationPrompt(AuthPrompt),
+    AuthenticationCancelled {
+        host_id: SshHostId,
+    },
+    RemoteDirectory {
+        host_id: SshHostId,
+        path: RemotePath,
+        entries: Vec<RemoteEntry>,
+    },
+    TransferUpdated(TransferSnapshot),
+    ForwardStatus {
+        id: ForwardId,
+        running: bool,
+        detail: Option<String>,
+    },
+    Warning(String),
+}
+
+#[derive(Clone, Debug)]
+pub struct PasswordReference {
+    pub service: String,
+    pub account: String,
+}
+
+impl PasswordReference {
+    #[must_use]
+    pub fn for_host(host: &SshHost) -> Self {
+        Self {
+            service: "dev.nexus.NexusTerminal.ssh".to_owned(),
+            account: host.id.to_string(),
+        }
+    }
+}
+
+#[must_use]
+pub fn local_file_name(path: &Path) -> String {
+    path.file_name()
+        .map(|value| value.to_string_lossy().into_owned())
+        .unwrap_or_else(|| "transfer".to_owned())
+}
````

**Изменения в файле: `crates/nexus-ssh/src/config_import.rs`**

````diff
--- /dev/null
+++ crates/nexus-ssh/src/config_import.rs
@@ -0,0 +1,73 @@
+use std::{collections::BTreeSet, fs, path::Path};
+
+/// Discovers concrete aliases from `Host` declarations. OpenSSH remains the
+/// source of truth for resolving every imported alias at connection time.
+pub(crate) fn discover_aliases(path: &Path) -> anyhow::Result<Vec<String>> {
+    let content = match fs::read_to_string(path) {
+        Ok(content) => content,
+        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
+        Err(error) => return Err(error.into()),
+    };
+    let mut aliases = BTreeSet::new();
+    let mut logical_line = String::new();
+    for raw_line in content.lines() {
+        let trimmed = raw_line.trim();
+        if trimmed.is_empty() || trimmed.starts_with('#') {
+            continue;
+        }
+        let continued = trimmed.ends_with('\\');
+        logical_line.push_str(trimmed.trim_end_matches('\\'));
+        if continued {
+            logical_line.push(' ');
+            continue;
+        }
+        let line = strip_comment(&logical_line).to_owned();
+        logical_line.clear();
+        let mut fields = line.split_whitespace();
+        let Some(keyword) = fields.next() else {
+            continue;
+        };
+        if !keyword.eq_ignore_ascii_case("host") {
+            continue;
+        }
+        for alias in fields {
+            if is_concrete_alias(alias) {
+                aliases.insert(alias.to_owned());
+            }
+        }
+    }
+    Ok(aliases.into_iter().collect())
+}
+
+fn strip_comment(value: &str) -> &str {
+    value.split_once('#').map_or(value, |(before, _)| before)
+}
+
+fn is_concrete_alias(value: &str) -> bool {
+    !value.is_empty()
+        && !value.starts_with('!')
+        && !value
+            .chars()
+            .any(|character| matches!(character, '*' | '?' | '[' | ']'))
+        && !value.chars().any(char::is_control)
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    #[test]
+    fn discovers_only_concrete_host_aliases() {
+        let directory = tempfile::tempdir().unwrap();
+        let path = directory.path().join("config");
+        fs::write(
+            &path,
+            "Host prod staging *.internal !blocked\n  User deploy\nHost jump\\\n backup # comment\n",
+        )
+        .unwrap();
+        assert_eq!(
+            discover_aliases(&path).unwrap(),
+            vec!["backup", "jump", "prod", "staging"]
+        );
+    }
+}
````

**Изменения в файле: `crates/nexus-ssh/src/store.rs`**

````diff
--- /dev/null
+++ crates/nexus-ssh/src/store.rs
@@ -0,0 +1,321 @@
+use crate::model::{
+    AuthMode, HostKeyPolicy, RemoteMode, RemotePath, SshHost, SshHostDraft, SshHostId,
+};
+use directories::ProjectDirs;
+use rusqlite::{Connection, OptionalExtension, params};
+use std::{fs, path::PathBuf};
+use time::OffsetDateTime;
+
+#[derive(Debug)]
+pub(crate) struct HostStore {
+    connection: Connection,
+}
+
+impl HostStore {
+    pub fn open_default() -> anyhow::Result<Self> {
+        let dirs = ProjectDirs::from("dev", "nexus", "NexusTerminal")
+            .ok_or_else(|| anyhow::anyhow!("unable to determine Nexus data directory"))?;
+        let directory = dirs.data_local_dir();
+        fs::create_dir_all(directory)?;
+        Self::open(directory.join("ssh.sqlite3"))
+    }
+
+    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
+        let connection = Connection::open(path)?;
+        connection.busy_timeout(std::time::Duration::from_secs(2))?;
+        connection.execute_batch(
+            "PRAGMA journal_mode=WAL;
+             PRAGMA synchronous=NORMAL;
+             PRAGMA foreign_keys=ON;
+             PRAGMA secure_delete=FAST;
+             CREATE TABLE IF NOT EXISTS ssh_hosts (
+                 id TEXT PRIMARY KEY NOT NULL,
+                 label TEXT NOT NULL,
+                 hostname TEXT NOT NULL,
+                 port INTEGER NOT NULL,
+                 username TEXT NOT NULL,
+                 ssh_config_alias TEXT,
+                 folder TEXT,
+                 tags_json TEXT NOT NULL,
+                 favorite INTEGER NOT NULL DEFAULT 0,
+                 auth_mode TEXT NOT NULL,
+                 identity_file TEXT,
+                 keychain_ref TEXT,
+                 proxy_jump TEXT,
+                 initial_remote_path TEXT,
+                 remote_shell TEXT,
+                 remote_mode TEXT NOT NULL,
+                 host_key_policy TEXT NOT NULL,
+                 color TEXT,
+                 last_connected_at INTEGER,
+                 created_at INTEGER NOT NULL,
+                 updated_at INTEGER NOT NULL
+             );
+             CREATE INDEX IF NOT EXISTS idx_ssh_hosts_label ON ssh_hosts(label COLLATE NOCASE);
+             CREATE INDEX IF NOT EXISTS idx_ssh_hosts_last_connected ON ssh_hosts(last_connected_at DESC);",
+        )?;
+        Ok(Self { connection })
+    }
+
+    pub fn list_hosts(&self) -> anyhow::Result<Vec<SshHost>> {
+        let mut statement = self.connection.prepare(
+            "SELECT id, label, hostname, port, username, ssh_config_alias, folder,
+                    tags_json, favorite, auth_mode, identity_file, keychain_ref,
+                    proxy_jump, initial_remote_path, remote_shell, remote_mode,
+                    host_key_policy, color, last_connected_at, created_at, updated_at
+             FROM ssh_hosts
+             ORDER BY favorite DESC, COALESCE(last_connected_at, 0) DESC, label COLLATE NOCASE",
+        )?;
+        let rows = statement.query_map([], read_host)?;
+        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
+    }
+
+    pub fn get_host(&self, id: SshHostId) -> anyhow::Result<Option<SshHost>> {
+        self.connection
+            .query_row(
+                "SELECT id, label, hostname, port, username, ssh_config_alias, folder,
+                        tags_json, favorite, auth_mode, identity_file, keychain_ref,
+                        proxy_jump, initial_remote_path, remote_shell, remote_mode,
+                        host_key_policy, color, last_connected_at, created_at, updated_at
+                 FROM ssh_hosts WHERE id = ?1",
+                [id.to_string()],
+                read_host,
+            )
+            .optional()
+            .map_err(Into::into)
+    }
+
+    pub fn upsert(&mut self, draft: SshHostDraft) -> anyhow::Result<SshHost> {
+        draft.validate().map_err(anyhow::Error::msg)?;
+        let now = OffsetDateTime::now_utc();
+        let id = draft.id.unwrap_or_default();
+        let created_at = self
+            .connection
+            .query_row(
+                "SELECT created_at FROM ssh_hosts WHERE id = ?1",
+                [id.to_string()],
+                |row| row.get::<_, i64>(0),
+            )
+            .optional()?
+            .and_then(timestamp)
+            .unwrap_or(now);
+        let tags_json = serde_json::to_string(&draft.tags)?;
+        self.connection.execute(
+            "INSERT INTO ssh_hosts (
+                 id, label, hostname, port, username, ssh_config_alias, folder,
+                 tags_json, favorite, auth_mode, identity_file, keychain_ref,
+                 proxy_jump, initial_remote_path, remote_shell, remote_mode,
+                 host_key_policy, color, created_at, updated_at
+             ) VALUES (
+                 ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
+                 ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20
+             )
+             ON CONFLICT(id) DO UPDATE SET
+                 label=excluded.label,
+                 hostname=excluded.hostname,
+                 port=excluded.port,
+                 username=excluded.username,
+                 ssh_config_alias=excluded.ssh_config_alias,
+                 folder=excluded.folder,
+                 tags_json=excluded.tags_json,
+                 favorite=excluded.favorite,
+                 auth_mode=excluded.auth_mode,
+                 identity_file=excluded.identity_file,
+                 keychain_ref=excluded.keychain_ref,
+                 proxy_jump=excluded.proxy_jump,
+                 initial_remote_path=excluded.initial_remote_path,
+                 remote_shell=excluded.remote_shell,
+                 remote_mode=excluded.remote_mode,
+                 host_key_policy=excluded.host_key_policy,
+                 color=excluded.color,
+                 updated_at=excluded.updated_at",
+            params![
+                id.to_string(),
+                draft.label.trim(),
+                draft.hostname.trim(),
+                i64::from(draft.port),
+                draft.username.trim(),
+                draft.ssh_config_alias.as_deref(),
+                draft.folder.as_deref(),
+                tags_json,
+                if draft.favorite { 1_i64 } else { 0_i64 },
+                auth_mode_text(draft.auth_mode),
+                draft
+                    .identity_file
+                    .as_ref()
+                    .map(|path| path.to_string_lossy().into_owned()),
+                draft.keychain_ref.as_deref(),
+                draft.proxy_jump.as_deref(),
+                draft.initial_remote_path.as_ref().map(RemotePath::as_str),
+                draft.remote_shell.as_deref(),
+                remote_mode_text(draft.remote_mode),
+                host_key_policy_text(draft.host_key_policy),
+                draft.color.as_deref(),
+                created_at.unix_timestamp(),
+                now.unix_timestamp(),
+            ],
+        )?;
+        self.get_host(id)?
+            .ok_or_else(|| anyhow::anyhow!("SSH host disappeared after upsert"))
+    }
+
+
+    pub fn import_aliases(&mut self, aliases: &[String]) -> anyhow::Result<usize> {
+        let mut imported = 0usize;
+        for alias in aliases {
+            let existing = self
+                .connection
+                .query_row(
+                    "SELECT 1 FROM ssh_hosts WHERE ssh_config_alias = ?1 LIMIT 1",
+                    [alias],
+                    |_| Ok(()),
+                )
+                .optional()?
+                .is_some();
+            if existing {
+                continue;
+            }
+            self.upsert(SshHostDraft {
+                label: alias.clone(),
+                hostname: alias.clone(),
+                username: String::new(),
+                ssh_config_alias: Some(alias.clone()),
+                auth_mode: AuthMode::SshConfig,
+                ..SshHostDraft::default()
+            })?;
+            imported = imported.saturating_add(1);
+        }
+        Ok(imported)
+    }
+
+    pub fn delete(&mut self, id: SshHostId) -> anyhow::Result<bool> {
+        Ok(self.connection.execute(
+            "DELETE FROM ssh_hosts WHERE id = ?1",
+            [id.to_string()],
+        )? > 0)
+    }
+
+    pub fn mark_connected(&mut self, id: SshHostId) -> anyhow::Result<()> {
+        self.connection.execute(
+            "UPDATE ssh_hosts SET last_connected_at = ?2, updated_at = ?2 WHERE id = ?1",
+            params![id.to_string(), OffsetDateTime::now_utc().unix_timestamp()],
+        )?;
+        Ok(())
+    }
+}
+
+fn read_host(row: &rusqlite::Row<'_>) -> rusqlite::Result<SshHost> {
+    let id: String = row.get(0)?;
+    let initial_remote_path: Option<String> = row.get(13)?;
+    let tags_json: String = row.get(7)?;
+    Ok(SshHost {
+        id: SshHostId(uuid::Uuid::parse_str(&id).map_err(|error| {
+            rusqlite::Error::FromSqlConversionFailure(
+                0,
+                rusqlite::types::Type::Text,
+                Box::new(error),
+            )
+        })?),
+        label: row.get(1)?,
+        hostname: row.get(2)?,
+        port: row.get::<_, i64>(3)?.clamp(1, 65_535) as u16,
+        username: row.get(4)?,
+        ssh_config_alias: row.get(5)?,
+        folder: row.get(6)?,
+        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
+        favorite: row.get::<_, i64>(8)? != 0,
+        auth_mode: parse_auth_mode(&row.get::<_, String>(9)?),
+        identity_file: row.get::<_, Option<String>>(10)?.map(PathBuf::from),
+        keychain_ref: row.get(11)?,
+        proxy_jump: row.get(12)?,
+        initial_remote_path: initial_remote_path.and_then(|value| RemotePath::new(value).ok()),
+        remote_shell: row.get(14)?,
+        remote_mode: parse_remote_mode(&row.get::<_, String>(15)?),
+        host_key_policy: parse_host_key_policy(&row.get::<_, String>(16)?),
+        color: row.get(17)?,
+        last_connected_at: row.get::<_, Option<i64>>(18)?.and_then(timestamp),
+        created_at: timestamp(row.get(19)?).unwrap_or(OffsetDateTime::UNIX_EPOCH),
+        updated_at: timestamp(row.get(20)?).unwrap_or(OffsetDateTime::UNIX_EPOCH),
+    })
+}
+
+fn timestamp(value: i64) -> Option<OffsetDateTime> {
+    OffsetDateTime::from_unix_timestamp(value).ok()
+}
+
+fn auth_mode_text(value: AuthMode) -> &'static str {
+    match value {
+        AuthMode::Auto => "auto",
+        AuthMode::Agent => "agent",
+        AuthMode::IdentityFile => "identity_file",
+        AuthMode::HardwareKey => "hardware_key",
+        AuthMode::Password => "password",
+        AuthMode::KeyboardInteractive => "keyboard_interactive",
+        AuthMode::SshConfig => "ssh_config",
+    }
+}
+
+fn parse_auth_mode(value: &str) -> AuthMode {
+    match value {
+        "agent" => AuthMode::Agent,
+        "identity_file" => AuthMode::IdentityFile,
+        "hardware_key" => AuthMode::HardwareKey,
+        "password" => AuthMode::Password,
+        "keyboard_interactive" => AuthMode::KeyboardInteractive,
+        "ssh_config" => AuthMode::SshConfig,
+        _ => AuthMode::Auto,
+    }
+}
+
+fn remote_mode_text(value: RemoteMode) -> &'static str {
+    match value {
+        RemoteMode::Classic => "classic",
+        RemoteMode::Enhanced => "enhanced",
+    }
+}
+
+fn parse_remote_mode(value: &str) -> RemoteMode {
+    if value == "enhanced" {
+        RemoteMode::Enhanced
+    } else {
+        RemoteMode::Classic
+    }
+}
+
+fn host_key_policy_text(value: HostKeyPolicy) -> &'static str {
+    match value {
+        HostKeyPolicy::Ask => "ask",
+        HostKeyPolicy::AcceptNew => "accept_new",
+        HostKeyPolicy::Strict => "strict",
+    }
+}
+
+fn parse_host_key_policy(value: &str) -> HostKeyPolicy {
+    match value {
+        "accept_new" => HostKeyPolicy::AcceptNew,
+        "strict" => HostKeyPolicy::Strict,
+        _ => HostKeyPolicy::Ask,
+    }
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    #[test]
+    fn round_trip_host_without_secrets() {
+        let temp = tempfile::tempdir().unwrap();
+        let mut store = HostStore::open(temp.path().join("ssh.sqlite3")).unwrap();
+        let host = store
+            .upsert(SshHostDraft {
+                label: "Production".to_owned(),
+                hostname: "example.com".to_owned(),
+                port: 22,
+                username: "deploy".to_owned(),
+                ..SshHostDraft::default()
+            })
+            .unwrap();
+        assert_eq!(host.display_address(), "deploy@example.com:22");
+        assert_eq!(store.list_hosts().unwrap().len(), 1);
+    }
+}
````

**Изменения в файле: `crates/nexus-ssh/src/askpass.rs`**

````diff
--- /dev/null
+++ crates/nexus-ssh/src/askpass.rs
@@ -0,0 +1,228 @@
+use crate::model::{AuthPrompt, AuthPromptKind, PasswordReference, PromptId, SshEvent, SshHostId};
+use flume::Sender;
+use keyring::Entry;
+use parking_lot::Mutex;
+use std::{
+    collections::HashMap,
+    env,
+    io::{Read, Write},
+    path::{Path, PathBuf},
+    sync::Arc,
+    thread,
+    time::{Duration, Instant},
+};
+use tempfile::TempDir;
+use zeroize::Zeroizing;
+
+const ASKPASS_TIMEOUT: Duration = Duration::from_secs(120);
+
+#[derive(Debug)]
+struct PromptResponse {
+    value: Option<Zeroizing<String>>,
+    remember: bool,
+}
+
+#[derive(Debug)]
+pub(crate) struct AskpassBroker {
+    socket_path: PathBuf,
+    _directory: Arc<TempDir>,
+}
+
+#[derive(Debug, Default)]
+pub(crate) struct PromptRouter {
+    pending: Mutex<HashMap<PromptId, Sender<PromptResponse>>>,
+}
+
+impl PromptRouter {
+    pub fn respond(
+        &self,
+        prompt_id: PromptId,
+        value: Option<String>,
+        remember: bool,
+    ) -> bool {
+        self.pending.lock().remove(&prompt_id).is_some_and(|sender| {
+            sender
+                .send(PromptResponse {
+                    value: value.map(Zeroizing::new),
+                    remember,
+                })
+                .is_ok()
+        })
+    }
+}
+
+impl AskpassBroker {
+    pub fn start(
+        host_id: SshHostId,
+        password_reference: PasswordReference,
+        event_tx: Sender<SshEvent>,
+        prompt_router: Arc<PromptRouter>,
+    ) -> anyhow::Result<Self> {
+        #[cfg(unix)]
+        {
+            use std::os::unix::net::UnixListener;
+
+            let directory = Arc::new(tempfile::Builder::new().prefix("nexus-askpass-").tempdir()?);
+            let socket_path = directory.path().join("askpass.sock");
+            let listener = UnixListener::bind(&socket_path)?;
+            listener.set_nonblocking(false)?;
+            let pending_for_thread = Arc::clone(&prompt_router);
+            let reference_for_thread = password_reference.clone();
+            thread::Builder::new()
+                .name(format!("nexus-askpass-{host_id}"))
+                .spawn(move || {
+                    for connection in listener.incoming() {
+                        let Ok(mut stream) = connection else {
+                            break;
+                        };
+                        let mut prompt_bytes = Vec::with_capacity(256);
+                        if stream.read_to_end(&mut prompt_bytes).is_err() {
+                            continue;
+                        }
+                        let prompt_text = String::from_utf8_lossy(&prompt_bytes).trim().to_owned();
+                        let kind = classify_prompt(&prompt_text);
+
+                        if kind == AuthPromptKind::Password
+                            && let Ok(entry) = Entry::new(
+                                &reference_for_thread.service,
+                                &reference_for_thread.account,
+                            )
+                            && let Ok(password) = entry.get_password()
+                        {
+                            let _ = stream.write_all(password.as_bytes());
+                            continue;
+                        }
+
+                        if kind == AuthPromptKind::SecurityKeyTouch {
+                            let _ = event_tx.try_send(SshEvent::AuthenticationPrompt(AuthPrompt {
+                                id: PromptId::new(),
+                                host_id,
+                                kind,
+                                message: prompt_text,
+                                deadline: Instant::now() + ASKPASS_TIMEOUT,
+                            }));
+                            let _ = stream.write_all(b"");
+                            continue;
+                        }
+
+                        let prompt_id = PromptId::new();
+                        let (response_tx, response_rx) = flume::bounded(1);
+                        pending_for_thread.pending.lock().insert(prompt_id, response_tx);
+                        let event = SshEvent::AuthenticationPrompt(AuthPrompt {
+                            id: prompt_id,
+                            host_id,
+                            kind,
+                            message: prompt_text,
+                            deadline: Instant::now() + ASKPASS_TIMEOUT,
+                        });
+                        if event_tx.send(event).is_err() {
+                            pending_for_thread.pending.lock().remove(&prompt_id);
+                            continue;
+                        }
+                        let response = response_rx.recv_timeout(ASKPASS_TIMEOUT).ok();
+                        pending_for_thread.pending.lock().remove(&prompt_id);
+                        let Some(response) = response else {
+                            continue;
+                        };
+                        if response.remember
+                            && kind == AuthPromptKind::Password
+                            && let Some(value) = response.value.as_ref()
+                            && let Ok(entry) = Entry::new(
+                                &reference_for_thread.service,
+                                &reference_for_thread.account,
+                            )
+                        {
+                            let _ = entry.set_password(value.as_str());
+                        }
+                        if let Some(value) = response.value {
+                            let _ = stream.write_all(value.as_bytes());
+                        }
+                    }
+                })?;
+            Ok(Self {
+                socket_path,
+                _directory: directory,
+            })
+        }
+        #[cfg(not(unix))]
+        {
+            let _ = (host_id, password_reference, event_tx, prompt_router);
+            anyhow::bail!("native askpass broker is not implemented on this platform")
+        }
+    }
+
+    #[must_use]
+    pub fn socket_path(&self) -> &Path {
+        &self.socket_path
+    }
+}
+
+#[must_use]
+pub fn maybe_run_askpass_helper() -> bool {
+    let Some(socket_path) = env::var_os("NEXUS_ASKPASS_SOCKET") else {
+        return false;
+    };
+    let prompt = env::args().nth(1).unwrap_or_else(|| "SSH authentication".to_owned());
+    #[cfg(unix)]
+    {
+        use std::os::unix::net::UnixStream;
+        let Ok(mut stream) = UnixStream::connect(PathBuf::from(socket_path)) else {
+            std::process::exit(1);
+        };
+        let _ = stream.write_all(prompt.as_bytes());
+        let _ = stream.shutdown(std::net::Shutdown::Write);
+        let mut response = Vec::new();
+        if stream.read_to_end(&mut response).is_ok() && !response.is_empty() {
+            let _ = std::io::stdout().write_all(&response);
+            true
+        } else {
+            std::process::exit(1);
+        }
+    }
+    #[cfg(not(unix))]
+    {
+        let _ = (socket_path, prompt);
+        std::process::exit(1);
+    }
+}
+
+fn classify_prompt(prompt: &str) -> AuthPromptKind {
+    let lower = prompt.to_ascii_lowercase();
+    if lower.contains("are you sure you want to continue connecting")
+        || lower.contains("authenticity of host")
+    {
+        AuthPromptKind::HostKeyConfirmation
+    } else if lower.contains("verification code")
+        || lower.contains("one-time")
+        || lower.contains("otp")
+        || lower.contains("token")
+    {
+        AuthPromptKind::OneTimeCode
+    } else if lower.contains("passphrase") {
+        AuthPromptKind::Passphrase
+    } else if lower.contains("password") {
+        AuthPromptKind::Password
+    } else if lower.contains("touch") && lower.contains("security key") {
+        AuthPromptKind::SecurityKeyTouch
+    } else {
+        AuthPromptKind::Other
+    }
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    #[test]
+    fn classifies_common_prompts() {
+        assert_eq!(classify_prompt("Password:"), AuthPromptKind::Password);
+        assert_eq!(
+            classify_prompt("Enter verification code:"),
+            AuthPromptKind::OneTimeCode
+        );
+        assert_eq!(
+            classify_prompt("Are you sure you want to continue connecting (yes/no)?"),
+            AuthPromptKind::HostKeyConfirmation
+        );
+    }
+}
````

**Изменения в файле: `crates/nexus-ssh/src/openssh.rs`**

````diff
--- /dev/null
+++ crates/nexus-ssh/src/openssh.rs
@@ -0,0 +1,595 @@
+use crate::{
+    askpass::{AskpassBroker, PromptRouter},
+    model::{
+        ConnectionId, ConnectionKey, ConnectionStatus, ForwardKind, ForwardSpec,
+        HostKeyPolicy, OpenSshCapabilities, PasswordReference, RemoteMode, SshEvent, SshHost,
+        SshTerminalSpec,
+    },
+};
+use nexus_domain::{PaneKind, RemoteInteractionMode, SshConfig};
+use parking_lot::Mutex;
+use sha2::{Digest, Sha256};
+use std::{
+    collections::HashMap,
+    ffi::OsString,
+    fs,
+    io::Read,
+    path::{Path, PathBuf},
+    process::{Child, Command, Stdio},
+    sync::Arc,
+    thread,
+    time::{Duration, Instant},
+};
+
+const ERROR_CAPTURE_LIMIT: usize = 64 * 1024;
+
+#[derive(Debug)]
+pub(crate) struct MasterConnection {
+    pub id: ConnectionId,
+    pub host: SshHost,
+    pub socket_path: PathBuf,
+    child: Mutex<Child>,
+    _askpass: AskpassBroker,
+    ssh: PathBuf,
+}
+
+impl MasterConnection {
+    pub fn terminal_spec(&self) -> SshTerminalSpec {
+        let mut args = vec![OsString::from("-tt")];
+        args.extend(control_client_args(&self.socket_path));
+        args.push(OsString::from(self.host.target()));
+        if self.host.remote_mode == RemoteMode::Enhanced {
+            let bootstrap = self.host.remote_shell.as_deref().unwrap_or("$SHELL -l");
+            args.push(OsString::from(format!(
+                "NEXUS_REMOTE=1 NEXUS_SESSION_ID={} TERM_PROGRAM=NexusTerminal {bootstrap}",
+                nexus_session::SessionCommand::SESSION_ID_PLACEHOLDER
+            )));
+        }
+        SshTerminalSpec {
+            host: self.host.clone(),
+            connection_id: self.id,
+            executable: self.ssh.clone(),
+            args,
+            environment: Vec::new(),
+            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
+            enhanced_requested: self.host.remote_mode == RemoteMode::Enhanced,
+        }
+    }
+
+    pub fn stop(&self) {
+        let _ = Command::new(&self.ssh)
+            .args(control_client_args(&self.socket_path))
+            .args([OsString::from("-O"), OsString::from("exit")])
+            .arg(self.host.target())
+            .stdin(Stdio::null())
+            .stdout(Stdio::null())
+            .stderr(Stdio::null())
+            .status();
+        let _ = self.child.lock().kill();
+    }
+}
+
+impl Drop for MasterConnection {
+    fn drop(&mut self) {
+        self.stop();
+    }
+}
+
+#[derive(Debug)]
+pub(crate) struct ForwardProcess {
+    child: Child,
+}
+
+impl ForwardProcess {
+    pub fn stop(&mut self) {
+        let _ = self.child.kill();
+        let _ = self.child.wait();
+    }
+}
+
+#[derive(Debug)]
+pub(crate) struct ConnectionBroker {
+    config: SshConfig,
+    capabilities: OpenSshCapabilities,
+    socket_directory: tempfile::TempDir,
+    connections: HashMap<ConnectionKey, Arc<MasterConnection>>,
+    forwards: HashMap<crate::model::ForwardId, ForwardProcess>,
+    event_tx: flume::Sender<SshEvent>,
+    prompt_router: Arc<PromptRouter>,
+}
+
+impl ConnectionBroker {
+    pub fn new(
+        config: SshConfig,
+        event_tx: flume::Sender<SshEvent>,
+        prompt_router: Arc<PromptRouter>,
+    ) -> anyhow::Result<Self> {
+        let capabilities = discover_openssh(config.openssh_path.as_deref())?;
+        if !capabilities.control_master {
+            anyhow::bail!("the installed OpenSSH client does not support ControlMaster")
+        }
+        let socket_directory = tempfile::Builder::new()
+            .prefix("nexus-ssh-control-")
+            .tempdir()?;
+        #[cfg(unix)]
+        {
+            use std::os::unix::fs::PermissionsExt;
+            fs::set_permissions(socket_directory.path(), fs::Permissions::from_mode(0o700))?;
+        }
+        Ok(Self {
+            config,
+            capabilities,
+            socket_directory,
+            connections: HashMap::new(),
+            forwards: HashMap::new(),
+            event_tx,
+            prompt_router,
+        })
+    }
+
+    #[must_use]
+    pub fn capabilities(&self) -> OpenSshCapabilities {
+        self.capabilities.clone()
+    }
+
+    pub fn connect(&mut self, host: SshHost) -> anyhow::Result<Arc<MasterConnection>> {
+        let key = connection_key(&host);
+        if let Some(connection) = self.connections.get(&key)
+            && self.check(connection)
+        {
+            return Ok(Arc::clone(connection));
+        }
+        self.connections.remove(&key);
+        if self.connections.len() >= self.config.max_connections {
+            anyhow::bail!("SSH connection limit reached")
+        }
+
+        let connection_id = ConnectionId::new();
+        let socket_path = self.socket_directory.path().join(control_socket_name(&key));
+        let _ = fs::remove_file(&socket_path);
+        let askpass = AskpassBroker::start(
+            host.id,
+            PasswordReference::for_host(&host),
+            self.event_tx.clone(),
+            Arc::clone(&self.prompt_router),
+        )?;
+        let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
+            host_id: host.id,
+            connection_id: Some(connection_id),
+            status: ConnectionStatus::Authenticating,
+            detail: None,
+        });
+        let mut command = Command::new(&self.capabilities.executable);
+        command
+            .args(["-M", "-N"])
+            .args(master_args(&host, &socket_path, &self.config))
+            .arg(host.target())
+            .env("SSH_ASKPASS", std::env::current_exe()?)
+            .env("SSH_ASKPASS_REQUIRE", "force")
+            .env("NEXUS_ASKPASS_SOCKET", askpass.socket_path())
+            .env("DISPLAY", "nexus:0")
+            .env("LC_ALL", "C")
+            .stdin(Stdio::null())
+            .stdout(Stdio::null())
+            .stderr(Stdio::piped());
+        let mut child = command.spawn()?;
+        let deadline = Instant::now() + Duration::from_millis(self.config.connect_timeout_ms);
+        let mut last_error = String::new();
+        loop {
+            if self.check_socket(&socket_path, &host) {
+                break;
+            }
+            if let Some(status) = child.try_wait()? {
+                if let Some(mut stderr) = child.stderr.take() {
+                    let mut bytes = Vec::new();
+                    let _ = stderr
+                        .take(ERROR_CAPTURE_LIMIT as u64)
+                        .read_to_end(&mut bytes);
+                    last_error = String::from_utf8_lossy(&bytes).trim().to_owned();
+                }
+                anyhow::bail!(
+                    "OpenSSH master exited with {status}: {}",
+                    if last_error.is_empty() {
+                        "no diagnostic output"
+                    } else {
+                        &last_error
+                    }
+                );
+            }
+            if Instant::now() >= deadline {
+                let _ = child.kill();
+                anyhow::bail!("timed out waiting for OpenSSH master connection")
+            }
+            thread::sleep(Duration::from_millis(80));
+        }
+        if let Some(mut stderr) = child.stderr.take() {
+            let host_id = host.id;
+            let event_tx = self.event_tx.clone();
+            let _ = thread::Builder::new()
+                .name(format!("nexus-ssh-master-stderr-{host_id}"))
+                .spawn(move || {
+                    let mut buffer = [0_u8; 4 * 1024];
+                    loop {
+                        match stderr.read(&mut buffer) {
+                            Ok(0) => break,
+                            Ok(amount) => {
+                                let message = String::from_utf8_lossy(&buffer[..amount])
+                                    .trim()
+                                    .to_owned();
+                                if !message.is_empty() {
+                                    let _ = event_tx.try_send(SshEvent::Warning(format!(
+                                        "SSH master {host_id}: {message}"
+                                    )));
+                                }
+                            }
+                            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
+                            Err(_) => break,
+                        }
+                    }
+                });
+        }
+        let connection = Arc::new(MasterConnection {
+            id: connection_id,
+            host: host.clone(),
+            socket_path,
+            child: Mutex::new(child),
+            _askpass: askpass,
+            ssh: self.capabilities.executable.clone(),
+        });
+        self.connections.insert(key, Arc::clone(&connection));
+        let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
+            host_id: host.id,
+            connection_id: Some(connection_id),
+            status: ConnectionStatus::Connected,
+            detail: None,
+        });
+        Ok(connection)
+    }
+
+    pub fn connection_for_host(&self, host_id: crate::model::SshHostId) -> Option<Arc<MasterConnection>> {
+        self.connections
+            .values()
+            .find(|connection| connection.host.id == host_id)
+            .cloned()
+    }
+
+    pub fn disconnect_host(&mut self, host_id: crate::model::SshHostId) -> bool {
+        let key = self
+            .connections
+            .iter()
+            .find_map(|(key, connection)| (connection.host.id == host_id).then(|| key.clone()));
+        let Some(key) = key else {
+            return false;
+        };
+        if let Some(connection) = self.connections.remove(&key) {
+            connection.stop();
+            let _ = self.event_tx.try_send(SshEvent::ConnectionStatus {
+                host_id,
+                connection_id: Some(connection.id),
+                status: ConnectionStatus::Offline,
+                detail: None,
+            });
+        }
+        true
+    }
+
+    pub fn start_forward(&mut self, spec: ForwardSpec) -> anyhow::Result<()> {
+        let connection = self
+            .connection_for_host(spec.host_id)
+            .ok_or_else(|| anyhow::anyhow!("host is not connected"))?;
+        if spec.exposes_publicly() {
+            let _ = self.event_tx.try_send(SshEvent::Warning(format!(
+                "Forward {} binds to {}; verify firewall exposure",
+                spec.id, spec.bind_address
+            )));
+        }
+        let forwarding = forwarding_argument(&spec)?;
+        let mut command = Command::new(&self.capabilities.executable);
+        command
+            .arg("-N")
+            .args(control_client_args(&connection.socket_path))
+            .arg(forwarding.0)
+            .arg(forwarding.1)
+            .arg(connection.host.target())
+            .stdin(Stdio::null())
+            .stdout(Stdio::null())
+            .stderr(Stdio::piped());
+        let mut child = command.spawn()?;
+        if let Some(mut stderr) = child.stderr.take() {
+            let event_tx = self.event_tx.clone();
+            let forward_id = spec.id;
+            let _ = thread::Builder::new()
+                .name(format!("nexus-ssh-forward-stderr-{forward_id}"))
+                .spawn(move || {
+                    let mut bytes = Vec::new();
+                    let _ = stderr
+                        .take(ERROR_CAPTURE_LIMIT as u64)
+                        .read_to_end(&mut bytes);
+                    let message = String::from_utf8_lossy(&bytes).trim().to_owned();
+                    if !message.is_empty() {
+                        let _ = event_tx.try_send(SshEvent::ForwardStatus {
+                            id: forward_id,
+                            running: false,
+                            detail: Some(message),
+                        });
+                    }
+                });
+        }
+        self.forwards.insert(spec.id, ForwardProcess { child });
+        let _ = self.event_tx.try_send(SshEvent::ForwardStatus {
+            id: spec.id,
+            running: true,
+            detail: None,
+        });
+        Ok(())
+    }
+
+    pub fn stop_forward(&mut self, id: crate::model::ForwardId) -> bool {
+        let Some(mut process) = self.forwards.remove(&id) else {
+            return false;
+        };
+        process.stop();
+        let _ = self.event_tx.try_send(SshEvent::ForwardStatus {
+            id,
+            running: false,
+            detail: None,
+        });
+        true
+    }
+
+    fn check(&self, connection: &MasterConnection) -> bool {
+        self.check_socket(&connection.socket_path, &connection.host)
+    }
+
+    fn check_socket(&self, socket_path: &Path, host: &SshHost) -> bool {
+        Command::new(&self.capabilities.executable)
+            .args(control_client_args(socket_path))
+            .args([OsString::from("-O"), OsString::from("check")])
+            .arg(host.target())
+            .env("LC_ALL", "C")
+            .stdin(Stdio::null())
+            .stdout(Stdio::null())
+            .stderr(Stdio::null())
+            .status()
+            .is_ok_and(|status| status.success())
+    }
+}
+
+impl Drop for ConnectionBroker {
+    fn drop(&mut self) {
+        for (_, mut forward) in self.forwards.drain() {
+            forward.stop();
+        }
+        for (_, connection) in self.connections.drain() {
+            connection.stop();
+        }
+    }
+}
+
+pub(crate) fn terminal_command(spec: &SshTerminalSpec) -> nexus_session::SessionCommand {
+    let remote_mode = if spec.enhanced_requested {
+        RemoteInteractionMode::Enhanced
+    } else {
+        RemoteInteractionMode::Classic
+    };
+    nexus_session::SessionCommand::external(
+        spec.executable.clone(),
+        spec.args.clone(),
+        spec.cwd.clone(),
+        PaneKind::Ssh {
+            host_id: spec.host.id.to_string(),
+            connection_id: spec.connection_id.to_string(),
+            remote_mode,
+        },
+    )
+    .with_environment(spec.environment.clone())
+}
+
+fn discover_openssh(configured: Option<&Path>) -> anyhow::Result<OpenSshCapabilities> {
+    let executable = configured
+        .map(Path::to_path_buf)
+        .unwrap_or_else(|| PathBuf::from("/usr/bin/ssh"));
+    let output = Command::new(&executable)
+        .arg("-V")
+        .output()
+        .map_err(|error| anyhow::anyhow!("unable to execute {}: {error}", executable.display()))?;
+    let version = String::from_utf8_lossy(if output.stderr.is_empty() {
+        &output.stdout
+    } else {
+        &output.stderr
+    })
+    .trim()
+    .to_owned();
+    if !output.status.success() && version.is_empty() {
+        anyhow::bail!("{} is not a working OpenSSH client", executable.display())
+    }
+    let multiplex_probe = Command::new(&executable)
+        .args([
+            "-G",
+            "-F",
+            "/dev/null",
+            "-o",
+            "ControlMaster=yes",
+            "-o",
+            "ControlPersist=1s",
+            "localhost",
+        ])
+        .stdin(Stdio::null())
+        .stdout(Stdio::null())
+        .stderr(Stdio::null())
+        .status()
+        .is_ok_and(|status| status.success());
+    Ok(OpenSshCapabilities {
+        executable,
+        version,
+        control_master: cfg!(unix) && multiplex_probe,
+        control_persist: cfg!(unix) && multiplex_probe,
+        sftp_subsystem: true,
+    })
+}
+
+fn connection_key(host: &SshHost) -> ConnectionKey {
+    ConnectionKey {
+        host_id: host.id,
+        target: host.target(),
+        port: host.port,
+        identity_file: host.identity_file.clone(),
+        proxy_jump: host.proxy_jump.clone(),
+        host_key_policy: host.host_key_policy,
+    }
+}
+
+fn control_socket_name(key: &ConnectionKey) -> String {
+    let mut hasher = Sha256::new();
+    hasher.update(key.host_id.0.as_bytes());
+    hasher.update(key.target.as_bytes());
+    hasher.update(key.port.to_be_bytes());
+    if let Some(identity) = &key.identity_file {
+        hasher.update(identity.as_os_str().as_encoded_bytes());
+    }
+    if let Some(jump) = &key.proxy_jump {
+        hasher.update(jump.as_bytes());
+    }
+    hasher.update([key.host_key_policy as u8]);
+    let digest = hasher.finalize();
+    let short = digest[..12]
+        .iter()
+        .map(|byte| format!("{byte:02x}"))
+        .collect::<String>();
+    format!("{short}.sock")
+}
+
+fn master_args(host: &SshHost, socket: &Path, config: &SshConfig) -> Vec<OsString> {
+    let mut args = vec![
+        OsString::from("-S"),
+        socket.as_os_str().to_owned(),
+        OsString::from("-o"),
+        OsString::from("ControlMaster=yes"),
+        OsString::from("-o"),
+        OsString::from(format!("ControlPersist={}s", config.control_persist_seconds)),
+        OsString::from("-o"),
+        OsString::from(format!("ConnectTimeout={}", config.connect_timeout_ms.div_ceil(1000))),
+        OsString::from("-o"),
+        OsString::from(format!("ServerAliveInterval={}", config.keepalive_interval_seconds)),
+        OsString::from("-o"),
+        OsString::from(format!("ServerAliveCountMax={}", config.keepalive_count_max)),
+        OsString::from("-o"),
+        OsString::from("ForwardAgent=no"),
+        OsString::from("-o"),
+        OsString::from("ForwardX11=no"),
+        OsString::from("-o"),
+        OsString::from("UpdateHostKeys=yes"),
+        OsString::from("-o"),
+        OsString::from(format!(
+            "StrictHostKeyChecking={}",
+            match host.host_key_policy {
+                HostKeyPolicy::Ask => "ask",
+                HostKeyPolicy::AcceptNew => "accept-new",
+                HostKeyPolicy::Strict => "yes",
+            }
+        )),
+    ];
+    if host.ssh_config_alias.is_none() {
+        args.extend([OsString::from("-p"), OsString::from(host.port.to_string())]);
+        if let Some(identity) = &host.identity_file {
+            args.extend([OsString::from("-i"), identity.as_os_str().to_owned()]);
+        }
+        if let Some(jump) = &host.proxy_jump {
+            args.extend([OsString::from("-J"), OsString::from(jump)]);
+        }
+    }
+    args
+}
+
+pub(crate) fn control_client_args(socket: &Path) -> Vec<OsString> {
+    vec![OsString::from("-S"), socket.as_os_str().to_owned()]
+}
+
+fn forwarding_argument(spec: &ForwardSpec) -> anyhow::Result<(OsString, OsString)> {
+    let flag = match spec.kind {
+        ForwardKind::Local => "-L",
+        ForwardKind::Remote => "-R",
+        ForwardKind::Dynamic => "-D",
+    };
+    let value = match spec.kind {
+        ForwardKind::Dynamic => format!("{}:{}", spec.bind_address, spec.bind_port),
+        ForwardKind::Local | ForwardKind::Remote => {
+            let target_host = spec
+                .target_host
+                .as_deref()
+                .ok_or_else(|| anyhow::anyhow!("forward target host is required"))?;
+            let target_port = spec
+                .target_port
+                .ok_or_else(|| anyhow::anyhow!("forward target port is required"))?;
+            format!(
+                "{}:{}:{target_host}:{target_port}",
+                spec.bind_address, spec.bind_port
+            )
+        }
+    };
+    Ok((OsString::from(flag), OsString::from(value)))
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+    use crate::model::{AuthMode, SshHostDraft};
+    use time::OffsetDateTime;
+
+    fn host() -> SshHost {
+        let now = OffsetDateTime::UNIX_EPOCH;
+        let draft = SshHostDraft {
+            label: "Test".to_owned(),
+            hostname: "example.com".to_owned(),
+            port: 22,
+            username: "dev".to_owned(),
+            auth_mode: AuthMode::Agent,
+            ..SshHostDraft::default()
+        };
+        SshHost {
+            id: draft.id.unwrap_or_default(),
+            label: draft.label,
+            hostname: draft.hostname,
+            port: draft.port,
+            username: draft.username,
+            ssh_config_alias: None,
+            folder: None,
+            tags: Vec::new(),
+            favorite: false,
+            auth_mode: draft.auth_mode,
+            identity_file: None,
+            keychain_ref: None,
+            proxy_jump: None,
+            initial_remote_path: None,
+            remote_shell: None,
+            remote_mode: RemoteMode::Classic,
+            host_key_policy: HostKeyPolicy::Ask,
+            color: None,
+            last_connected_at: None,
+            created_at: now,
+            updated_at: now,
+        }
+    }
+
+    #[test]
+    fn socket_name_is_short_and_stable() {
+        let key = connection_key(&host());
+        let name = control_socket_name(&key);
+        assert!(name.len() < 40);
+        assert_eq!(name, control_socket_name(&key));
+    }
+
+    #[test]
+    fn public_bind_is_detected() {
+        let spec = ForwardSpec {
+            id: crate::model::ForwardId::new(),
+            host_id: crate::model::SshHostId::new(),
+            kind: ForwardKind::Local,
+            bind_address: "0.0.0.0".to_owned(),
+            bind_port: 8080,
+            target_host: Some("127.0.0.1".to_owned()),
+            target_port: Some(80),
+        };
+        assert!(spec.exposes_publicly());
+    }
+}
````

**Изменения в файле: `crates/nexus-ssh/src/sftp.rs`**

````diff
--- /dev/null
+++ crates/nexus-ssh/src/sftp.rs
@@ -0,0 +1,774 @@
+use crate::{
+    model::{
+        ConflictStrategy, RemoteEntry, RemoteFileKind, RemoteMetadata, RemotePath, SshHost,
+        TransferDirection, TransferId, TransferSnapshot, TransferState,
+    },
+    openssh::{MasterConnection, control_client_args},
+};
+use std::{
+    fs::{self, File, OpenOptions},
+    io::{Read, Write},
+    path::{Path, PathBuf},
+    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
+    sync::atomic::{AtomicBool, Ordering},
+    thread,
+    time::{Duration, Instant},
+};
+
+const SSH_FXP_INIT: u8 = 1;
+const SSH_FXP_VERSION: u8 = 2;
+const SSH_FXP_OPEN: u8 = 3;
+const SSH_FXP_CLOSE: u8 = 4;
+const SSH_FXP_READ: u8 = 5;
+const SSH_FXP_WRITE: u8 = 6;
+const SSH_FXP_LSTAT: u8 = 7;
+const SSH_FXP_OPENDIR: u8 = 11;
+const SSH_FXP_READDIR: u8 = 12;
+const SSH_FXP_REMOVE: u8 = 13;
+const SSH_FXP_RENAME: u8 = 18;
+const SSH_FXP_STATUS: u8 = 101;
+const SSH_FXP_HANDLE: u8 = 102;
+const SSH_FXP_DATA: u8 = 103;
+const SSH_FXP_NAME: u8 = 104;
+const SSH_FXP_ATTRS: u8 = 105;
+
+const SSH_FX_OK: u32 = 0;
+const SSH_FX_EOF: u32 = 1;
+const SSH_FX_NO_SUCH_FILE: u32 = 2;
+
+const SSH_FXF_READ: u32 = 0x0000_0001;
+const SSH_FXF_WRITE: u32 = 0x0000_0002;
+const SSH_FXF_CREAT: u32 = 0x0000_0008;
+const SSH_FXF_EXCL: u32 = 0x0000_0020;
+
+const SSH_FILEXFER_ATTR_SIZE: u32 = 0x0000_0001;
+const SSH_FILEXFER_ATTR_UIDGID: u32 = 0x0000_0002;
+const SSH_FILEXFER_ATTR_PERMISSIONS: u32 = 0x0000_0004;
+const SSH_FILEXFER_ATTR_ACMODTIME: u32 = 0x0000_0008;
+const SSH_FILEXFER_ATTR_EXTENDED: u32 = 0x8000_0000;
+
+const S_IFMT: u32 = 0o170000;
+const S_IFDIR: u32 = 0o040000;
+const S_IFREG: u32 = 0o100000;
+const S_IFLNK: u32 = 0o120000;
+
+#[derive(Debug)]
+pub(crate) struct SftpClient {
+    child: Child,
+    input: ChildStdin,
+    output: ChildStdout,
+    next_id: u32,
+}
+
+impl SftpClient {
+    pub fn connect(connection: &MasterConnection) -> anyhow::Result<Self> {
+        let mut command = Command::new(&connection.terminal_spec().executable);
+        command
+            .args(control_client_args(&connection.socket_path))
+            .args(["-o", "BatchMode=yes", "-o", "NumberOfPasswordPrompts=0"])
+            .arg("-s")
+            .arg(connection.host.target())
+            .arg("sftp")
+            .stdin(Stdio::piped())
+            .stdout(Stdio::piped())
+            .stderr(Stdio::piped());
+        let mut child = command.spawn()?;
+        let input = child
+            .stdin
+            .take()
+            .ok_or_else(|| anyhow::anyhow!("SFTP stdin was not created"))?;
+        let output = child
+            .stdout
+            .take()
+            .ok_or_else(|| anyhow::anyhow!("SFTP stdout was not created"))?;
+        if let Some(mut stderr) = child.stderr.take() {
+            let _ = thread::Builder::new()
+                .name(format!("nexus-sftp-stderr-{}", connection.host.id))
+                .spawn(move || {
+                    let mut sink = [0_u8; 4 * 1024];
+                    loop {
+                        match stderr.read(&mut sink) {
+                            Ok(0) => break,
+                            Ok(_) => {}
+                            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
+                            Err(_) => break,
+                        }
+                    }
+                });
+        }
+        let mut client = Self {
+            child,
+            input,
+            output,
+            next_id: 1,
+        };
+        client.initialize()?;
+        Ok(client)
+    }
+
+    pub fn list_directory(&mut self, path: &RemotePath) -> anyhow::Result<Vec<RemoteEntry>> {
+        let request_id = self.request_id();
+        let mut payload = vec![SSH_FXP_OPENDIR];
+        put_u32(&mut payload, request_id);
+        put_string(&mut payload, path.as_str().as_bytes())?;
+        self.send_packet(&payload)?;
+        let handle = self.expect_handle(request_id)?;
+        let mut entries = Vec::new();
+        loop {
+            let request_id = self.request_id();
+            let mut payload = vec![SSH_FXP_READDIR];
+            put_u32(&mut payload, request_id);
+            put_string(&mut payload, &handle)?;
+            self.send_packet(&payload)?;
+            let packet = self.read_packet()?;
+            let mut cursor = Cursor::new(&packet);
+            match cursor.byte()? {
+                SSH_FXP_NAME => {
+                    ensure_request_id(&mut cursor, request_id)?;
+                    let count = cursor.u32()?.min(100_000);
+                    for _ in 0..count {
+                        let raw_name = cursor.string()?;
+                        let _long_name = cursor.string()?;
+                        let metadata = read_attrs(&mut cursor)?;
+                        let (name, operable) = display_remote_name(&raw_name);
+                        if operable && (name == "." || name == "..") {
+                            continue;
+                        }
+                        let remote_path = if operable {
+                            path.join(&name).unwrap_or_else(|_| path.clone())
+                        } else {
+                            path.clone()
+                        };
+                        entries.push(RemoteEntry {
+                            name,
+                            path: remote_path,
+                            kind: kind_from_permissions(metadata.permissions),
+                            metadata,
+                            operable,
+                        });
+                    }
+                }
+                SSH_FXP_STATUS => {
+                    ensure_request_id(&mut cursor, request_id)?;
+                    let code = cursor.u32()?;
+                    if code == SSH_FX_EOF {
+                        break;
+                    }
+                    return Err(status_error(code, &mut cursor));
+                }
+                packet_type => anyhow::bail!("unexpected SFTP packet {packet_type} during readdir"),
+            }
+        }
+        self.close_handle(&handle)?;
+        entries.sort_by(|left, right| {
+            let left_directory = left.kind == RemoteFileKind::Directory;
+            let right_directory = right.kind == RemoteFileKind::Directory;
+            right_directory
+                .cmp(&left_directory)
+                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
+        });
+        Ok(entries)
+    }
+
+    #[allow(clippy::too_many_arguments)]
+    pub fn upload(
+        &mut self,
+        transfer_id: TransferId,
+        host: &SshHost,
+        local_path: &Path,
+        remote_path: &RemotePath,
+        conflict: ConflictStrategy,
+        chunk_size: usize,
+        cancelled: &AtomicBool,
+        mut progress: impl FnMut(TransferSnapshot),
+    ) -> anyhow::Result<()> {
+        let destination_exists = self.lstat(remote_path)?.is_some();
+        let destination = match conflict {
+            ConflictStrategy::Ask if destination_exists => {
+                anyhow::bail!("remote destination already exists; explicit conflict choice required")
+            }
+            ConflictStrategy::Skip if destination_exists => return Ok(()),
+            ConflictStrategy::Rename if destination_exists => self.unique_remote_path(remote_path)?,
+            ConflictStrategy::Resume => {
+                anyhow::bail!("resume requires size and content validation and is not enabled for this transfer")
+            }
+            ConflictStrategy::Ask
+            | ConflictStrategy::Overwrite
+            | ConflictStrategy::Skip
+            | ConflictStrategy::Rename => remote_path.clone(),
+        };
+
+        let total = fs::metadata(local_path)?.len();
+        let part_path = RemotePath::new(format!(
+            "{}.nexus-part-{transfer_id}",
+            destination.as_str()
+        ))
+        .map_err(anyhow::Error::msg)?;
+        // A transfer-specific part file may remain after a crash. It is safe to
+        // remove only this exact Nexus-owned path before restarting the transfer.
+        let _ = self.remove(&part_path);
+        let handle = self.open_file(
+            &part_path,
+            SSH_FXF_WRITE | SSH_FXF_CREAT | SSH_FXF_EXCL,
+        )?;
+        let mut file = File::open(local_path)?;
+        let mut offset = 0_u64;
+        let mut buffer = vec![0_u8; chunk_size.clamp(32 * 1024, 1024 * 1024)];
+        let started = Instant::now();
+        loop {
+            if cancelled.load(Ordering::Relaxed) {
+                let _ = self.close_handle(&handle);
+                let _ = self.remove(&part_path);
+                anyhow::bail!("transfer cancelled")
+            }
+            let amount = file.read(&mut buffer)?;
+            if amount == 0 {
+                break;
+            }
+            self.write_at(&handle, offset, &buffer[..amount])?;
+            offset = offset.saturating_add(amount as u64);
+            progress(snapshot(
+                transfer_id,
+                host,
+                TransferDirection::Upload,
+                local_path,
+                &destination,
+                TransferState::Running,
+                offset,
+                Some(total),
+                started,
+            ));
+        }
+        self.close_handle(&handle)?;
+        if conflict == ConflictStrategy::Overwrite && destination_exists {
+            self.remove(&destination)?;
+        }
+        self.rename(&part_path, &destination)?;
+        Ok(())
+    }
+
+    #[allow(clippy::too_many_arguments)]
+    pub fn download(
+        &mut self,
+        transfer_id: TransferId,
+        host: &SshHost,
+        remote_path: &RemotePath,
+        local_path: &Path,
+        conflict: ConflictStrategy,
+        chunk_size: usize,
+        cancelled: &AtomicBool,
+        mut progress: impl FnMut(TransferSnapshot),
+    ) -> anyhow::Result<()> {
+        let destination_exists = local_path.exists();
+        let destination = match conflict {
+            ConflictStrategy::Ask if destination_exists => {
+                anyhow::bail!("local destination already exists; explicit conflict choice required")
+            }
+            ConflictStrategy::Skip if destination_exists => return Ok(()),
+            ConflictStrategy::Rename if destination_exists => unique_local_path(local_path),
+            ConflictStrategy::Resume => {
+                anyhow::bail!("resume requires size and content validation and is not enabled for this transfer")
+            }
+            ConflictStrategy::Ask
+            | ConflictStrategy::Overwrite
+            | ConflictStrategy::Skip
+            | ConflictStrategy::Rename => local_path.to_path_buf(),
+        };
+
+        if let Some(parent) = destination.parent() {
+            fs::create_dir_all(parent)?;
+        }
+        let part_path = local_part_path(&destination, transfer_id);
+        let mut file = OpenOptions::new()
+            .create(true)
+            .truncate(true)
+            .write(true)
+            .open(&part_path)?;
+        let handle = self.open_file(remote_path, SSH_FXF_READ)?;
+        let mut offset = 0_u64;
+        let started = Instant::now();
+        loop {
+            if cancelled.load(Ordering::Relaxed) {
+                let _ = self.close_handle(&handle);
+                let _ = fs::remove_file(&part_path);
+                anyhow::bail!("transfer cancelled")
+            }
+            match self.read_at(
+                &handle,
+                offset,
+                chunk_size.clamp(32 * 1024, 1024 * 1024),
+            )? {
+                Some(bytes) => {
+                    if bytes.is_empty() {
+                        break;
+                    }
+                    file.write_all(&bytes)?;
+                    offset = offset.saturating_add(bytes.len() as u64);
+                    progress(snapshot(
+                        transfer_id,
+                        host,
+                        TransferDirection::Download,
+                        &destination,
+                        remote_path,
+                        TransferState::Running,
+                        offset,
+                        None,
+                        started,
+                    ));
+                }
+                None => break,
+            }
+        }
+        self.close_handle(&handle)?;
+        file.flush()?;
+        if destination.exists() {
+            fs::remove_file(&destination)?;
+        }
+        fs::rename(part_path, destination)?;
+        Ok(())
+    }
+
+    fn lstat(&mut self, path: &RemotePath) -> anyhow::Result<Option<RemoteMetadata>> {
+        let request_id = self.request_id();
+        let mut payload = vec![SSH_FXP_LSTAT];
+        put_u32(&mut payload, request_id);
+        put_string(&mut payload, path.as_str().as_bytes())?;
+        self.send_packet(&payload)?;
+        let packet = self.read_packet()?;
+        let mut cursor = Cursor::new(&packet);
+        match cursor.byte()? {
+            SSH_FXP_ATTRS => {
+                ensure_request_id(&mut cursor, request_id)?;
+                Ok(Some(read_attrs(&mut cursor)?))
+            }
+            SSH_FXP_STATUS => {
+                ensure_request_id(&mut cursor, request_id)?;
+                let code = cursor.u32()?;
+                if code == SSH_FX_NO_SUCH_FILE {
+                    Ok(None)
+                } else {
+                    Err(status_error(code, &mut cursor))
+                }
+            }
+            packet_type => anyhow::bail!(
+                "unexpected SFTP packet {packet_type}; expected ATTRS or STATUS"
+            ),
+        }
+    }
+
+    fn unique_remote_path(&mut self, original: &RemotePath) -> anyhow::Result<RemotePath> {
+        for index in 1..=10_000_u32 {
+            let candidate = RemotePath::new(format!("{}.copy-{index}", original.as_str()))
+                .map_err(anyhow::Error::msg)?;
+            if self.lstat(&candidate)?.is_none() {
+                return Ok(candidate);
+            }
+        }
+        anyhow::bail!("unable to allocate a non-conflicting remote destination")
+    }
+
+    fn initialize(&mut self) -> anyhow::Result<()> {
+        let mut payload = vec![SSH_FXP_INIT];
+        put_u32(&mut payload, 3);
+        self.send_packet(&payload)?;
+        let packet = self.read_packet()?;
+        let mut cursor = Cursor::new(&packet);
+        let packet_type = cursor.byte()?;
+        if packet_type != SSH_FXP_VERSION {
+            anyhow::bail!("SFTP server returned packet {packet_type} instead of VERSION")
+        }
+        let version = cursor.u32()?;
+        if version < 3 {
+            anyhow::bail!("SFTP server version {version} is below required version 3")
+        }
+        Ok(())
+    }
+
+    fn request_id(&mut self) -> u32 {
+        let id = self.next_id;
+        self.next_id = self.next_id.wrapping_add(1).max(1);
+        id
+    }
+
+    fn open_file(&mut self, path: &RemotePath, flags: u32) -> anyhow::Result<Vec<u8>> {
+        let request_id = self.request_id();
+        let mut payload = vec![SSH_FXP_OPEN];
+        put_u32(&mut payload, request_id);
+        put_string(&mut payload, path.as_str().as_bytes())?;
+        put_u32(&mut payload, flags);
+        put_u32(&mut payload, 0);
+        self.send_packet(&payload)?;
+        self.expect_handle(request_id)
+    }
+
+    fn expect_handle(&mut self, request_id: u32) -> anyhow::Result<Vec<u8>> {
+        let packet = self.read_packet()?;
+        let mut cursor = Cursor::new(&packet);
+        match cursor.byte()? {
+            SSH_FXP_HANDLE => {
+                ensure_request_id(&mut cursor, request_id)?;
+                cursor.string()
+            }
+            SSH_FXP_STATUS => {
+                ensure_request_id(&mut cursor, request_id)?;
+                let code = cursor.u32()?;
+                Err(status_error(code, &mut cursor))
+            }
+            packet_type => anyhow::bail!("unexpected SFTP packet {packet_type}; expected HANDLE"),
+        }
+    }
+
+    fn close_handle(&mut self, handle: &[u8]) -> anyhow::Result<()> {
+        let request_id = self.request_id();
+        let mut payload = vec![SSH_FXP_CLOSE];
+        put_u32(&mut payload, request_id);
+        put_string(&mut payload, handle)?;
+        self.send_packet(&payload)?;
+        self.expect_ok(request_id)
+    }
+
+    fn write_at(&mut self, handle: &[u8], offset: u64, bytes: &[u8]) -> anyhow::Result<()> {
+        let request_id = self.request_id();
+        let mut payload = vec![SSH_FXP_WRITE];
+        put_u32(&mut payload, request_id);
+        put_string(&mut payload, handle)?;
+        put_u64(&mut payload, offset);
+        put_string(&mut payload, bytes)?;
+        self.send_packet(&payload)?;
+        self.expect_ok(request_id)
+    }
+
+    fn read_at(
+        &mut self,
+        handle: &[u8],
+        offset: u64,
+        length: usize,
+    ) -> anyhow::Result<Option<Vec<u8>>> {
+        let request_id = self.request_id();
+        let mut payload = vec![SSH_FXP_READ];
+        put_u32(&mut payload, request_id);
+        put_string(&mut payload, handle)?;
+        put_u64(&mut payload, offset);
+        put_u32(&mut payload, length.min(u32::MAX as usize) as u32);
+        self.send_packet(&payload)?;
+        let packet = self.read_packet()?;
+        let mut cursor = Cursor::new(&packet);
+        match cursor.byte()? {
+            SSH_FXP_DATA => {
+                ensure_request_id(&mut cursor, request_id)?;
+                Ok(Some(cursor.string()?))
+            }
+            SSH_FXP_STATUS => {
+                ensure_request_id(&mut cursor, request_id)?;
+                let code = cursor.u32()?;
+                if code == SSH_FX_EOF {
+                    Ok(None)
+                } else {
+                    Err(status_error(code, &mut cursor))
+                }
+            }
+            packet_type => anyhow::bail!("unexpected SFTP packet {packet_type} during read"),
+        }
+    }
+
+    fn rename(&mut self, old: &RemotePath, new: &RemotePath) -> anyhow::Result<()> {
+        let request_id = self.request_id();
+        let mut payload = vec![SSH_FXP_RENAME];
+        put_u32(&mut payload, request_id);
+        put_string(&mut payload, old.as_str().as_bytes())?;
+        put_string(&mut payload, new.as_str().as_bytes())?;
+        self.send_packet(&payload)?;
+        self.expect_ok(request_id)
+    }
+
+    fn remove(&mut self, path: &RemotePath) -> anyhow::Result<()> {
+        let request_id = self.request_id();
+        let mut payload = vec![SSH_FXP_REMOVE];
+        put_u32(&mut payload, request_id);
+        put_string(&mut payload, path.as_str().as_bytes())?;
+        self.send_packet(&payload)?;
+        let packet = self.read_packet()?;
+        let mut cursor = Cursor::new(&packet);
+        let packet_type = cursor.byte()?;
+        if packet_type != SSH_FXP_STATUS {
+            anyhow::bail!("unexpected SFTP packet {packet_type}; expected STATUS")
+        }
+        ensure_request_id(&mut cursor, request_id)?;
+        let code = cursor.u32()?;
+        if matches!(code, SSH_FX_OK | SSH_FX_NO_SUCH_FILE) {
+            Ok(())
+        } else {
+            Err(status_error(code, &mut cursor))
+        }
+    }
+
+    fn expect_ok(&mut self, request_id: u32) -> anyhow::Result<()> {
+        let packet = self.read_packet()?;
+        let mut cursor = Cursor::new(&packet);
+        let packet_type = cursor.byte()?;
+        if packet_type != SSH_FXP_STATUS {
+            anyhow::bail!("unexpected SFTP packet {packet_type}; expected STATUS")
+        }
+        ensure_request_id(&mut cursor, request_id)?;
+        let code = cursor.u32()?;
+        if code == SSH_FX_OK {
+            Ok(())
+        } else {
+            Err(status_error(code, &mut cursor))
+        }
+    }
+
+    fn send_packet(&mut self, payload: &[u8]) -> anyhow::Result<()> {
+        if payload.len() > 16 * 1024 * 1024 {
+            anyhow::bail!("SFTP packet exceeds the safety limit")
+        }
+        self.input.write_all(&(payload.len() as u32).to_be_bytes())?;
+        self.input.write_all(payload)?;
+        self.input.flush()?;
+        Ok(())
+    }
+
+    fn read_packet(&mut self) -> anyhow::Result<Vec<u8>> {
+        let mut length = [0_u8; 4];
+        self.output.read_exact(&mut length)?;
+        let length = u32::from_be_bytes(length) as usize;
+        if length == 0 || length > 16 * 1024 * 1024 {
+            anyhow::bail!("invalid SFTP packet length {length}")
+        }
+        let mut payload = vec![0_u8; length];
+        self.output.read_exact(&mut payload)?;
+        Ok(payload)
+    }
+}
+
+impl Drop for SftpClient {
+    fn drop(&mut self) {
+        let _ = self.child.kill();
+        let _ = self.child.wait();
+    }
+}
+
+fn snapshot(
+    id: TransferId,
+    host: &SshHost,
+    direction: TransferDirection,
+    local_path: &Path,
+    remote_path: &RemotePath,
+    state: TransferState,
+    bytes_done: u64,
+    bytes_total: Option<u64>,
+    started: Instant,
+) -> TransferSnapshot {
+    let elapsed = started.elapsed().as_secs_f64().max(0.001);
+    let speed = bytes_done as f64 / elapsed;
+    let eta = bytes_total.and_then(|total| {
+        (speed > 0.0 && total > bytes_done)
+            .then(|| Duration::from_secs_f64((total - bytes_done) as f64 / speed))
+    });
+    TransferSnapshot {
+        id,
+        host_id: host.id,
+        direction,
+        local_path: local_path.to_path_buf(),
+        remote_path: remote_path.clone(),
+        state,
+        bytes_done,
+        bytes_total,
+        bytes_per_second: speed,
+        eta,
+        attempts: 1,
+        error: None,
+    }
+}
+
+fn unique_local_path(original: &Path) -> PathBuf {
+    let parent = original.parent().unwrap_or_else(|| Path::new("."));
+    let file_name = original
+        .file_name()
+        .map(|value| value.to_string_lossy().into_owned())
+        .unwrap_or_else(|| "download".to_owned());
+    for index in 1..=10_000_u32 {
+        let candidate = parent.join(format!("{file_name}.copy-{index}"));
+        if !candidate.exists() {
+            return candidate;
+        }
+    }
+    parent.join(format!("{file_name}.copy"))
+}
+
+fn local_part_path(path: &Path, id: TransferId) -> PathBuf {
+    let file_name = path
+        .file_name()
+        .map(|value| value.to_string_lossy().into_owned())
+        .unwrap_or_else(|| "download".to_owned());
+    path.with_file_name(format!(".{file_name}.nexus-part-{id}"))
+}
+
+fn read_attrs(cursor: &mut Cursor<'_>) -> anyhow::Result<RemoteMetadata> {
+    let flags = cursor.u32()?;
+    let size = (flags & SSH_FILEXFER_ATTR_SIZE != 0).then(|| cursor.u64()).transpose()?;
+    let (uid, gid) = if flags & SSH_FILEXFER_ATTR_UIDGID != 0 {
+        (Some(cursor.u32()?), Some(cursor.u32()?))
+    } else {
+        (None, None)
+    };
+    let permissions = (flags & SSH_FILEXFER_ATTR_PERMISSIONS != 0)
+        .then(|| cursor.u32())
+        .transpose()?;
+    let (accessed_at, modified_at) = if flags & SSH_FILEXFER_ATTR_ACMODTIME != 0 {
+        (Some(cursor.u32()?), Some(cursor.u32()?))
+    } else {
+        (None, None)
+    };
+    if flags & SSH_FILEXFER_ATTR_EXTENDED != 0 {
+        let count = cursor.u32()?.min(1024);
+        for _ in 0..count {
+            let _ = cursor.string()?;
+            let _ = cursor.string()?;
+        }
+    }
+    Ok(RemoteMetadata {
+        size,
+        permissions,
+        uid,
+        gid,
+        accessed_at,
+        modified_at,
+    })
+}
+
+fn kind_from_permissions(permissions: Option<u32>) -> RemoteFileKind {
+    match permissions.map(|value| value & S_IFMT) {
+        Some(S_IFDIR) => RemoteFileKind::Directory,
+        Some(S_IFREG) => RemoteFileKind::File,
+        Some(S_IFLNK) => RemoteFileKind::Symlink,
+        _ => RemoteFileKind::Other,
+    }
+}
+
+fn display_remote_name(bytes: &[u8]) -> (String, bool) {
+    match String::from_utf8(bytes.to_vec()) {
+        Ok(value) => (value, true),
+        Err(error) => (
+            error
+                .into_bytes()
+                .iter()
+                .map(|byte| {
+                    if byte.is_ascii_graphic() || *byte == b' ' {
+                        char::from(*byte).to_string()
+                    } else {
+                        format!("\\x{byte:02x}")
+                    }
+                })
+                .collect(),
+            false,
+        ),
+    }
+}
+
+fn status_error(code: u32, cursor: &mut Cursor<'_>) -> anyhow::Error {
+    let message = cursor
+        .string()
+        .ok()
+        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
+        .unwrap_or_else(|| "unknown SFTP error".to_owned());
+    let _language = cursor.string();
+    anyhow::anyhow!("SFTP status {code}: {message}")
+}
+
+fn ensure_request_id(cursor: &mut Cursor<'_>, expected: u32) -> anyhow::Result<()> {
+    let actual = cursor.u32()?;
+    if actual != expected {
+        anyhow::bail!("SFTP response id {actual} does not match request {expected}")
+    }
+    Ok(())
+}
+
+fn put_u32(target: &mut Vec<u8>, value: u32) {
+    target.extend_from_slice(&value.to_be_bytes());
+}
+
+fn put_u64(target: &mut Vec<u8>, value: u64) {
+    target.extend_from_slice(&value.to_be_bytes());
+}
+
+fn put_string(target: &mut Vec<u8>, value: &[u8]) -> anyhow::Result<()> {
+    let length = u32::try_from(value.len())
+        .map_err(|_| anyhow::anyhow!("SFTP string exceeds u32 length"))?;
+    put_u32(target, length);
+    target.extend_from_slice(value);
+    Ok(())
+}
+
+#[derive(Debug)]
+struct Cursor<'a> {
+    bytes: &'a [u8],
+    offset: usize,
+}
+
+impl<'a> Cursor<'a> {
+    fn new(bytes: &'a [u8]) -> Self {
+        Self { bytes, offset: 0 }
+    }
+
+    fn byte(&mut self) -> anyhow::Result<u8> {
+        let value = *self
+            .bytes
+            .get(self.offset)
+            .ok_or_else(|| anyhow::anyhow!("truncated SFTP packet"))?;
+        self.offset += 1;
+        Ok(value)
+    }
+
+    fn u32(&mut self) -> anyhow::Result<u32> {
+        let bytes = self.take(4)?;
+        Ok(u32::from_be_bytes(bytes.try_into().expect("four bytes")))
+    }
+
+    fn u64(&mut self) -> anyhow::Result<u64> {
+        let bytes = self.take(8)?;
+        Ok(u64::from_be_bytes(bytes.try_into().expect("eight bytes")))
+    }
+
+    fn string(&mut self) -> anyhow::Result<Vec<u8>> {
+        let length = self.u32()? as usize;
+        Ok(self.take(length)?.to_vec())
+    }
+
+    fn take(&mut self, length: usize) -> anyhow::Result<&'a [u8]> {
+        let end = self
+            .offset
+            .checked_add(length)
+            .ok_or_else(|| anyhow::anyhow!("SFTP packet offset overflow"))?;
+        let bytes = self
+            .bytes
+            .get(self.offset..end)
+            .ok_or_else(|| anyhow::anyhow!("truncated SFTP packet"))?;
+        self.offset = end;
+        Ok(bytes)
+    }
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    #[test]
+    fn parses_attributes_and_file_kind() {
+        let mut bytes = Vec::new();
+        put_u32(
+            &mut bytes,
+            SSH_FILEXFER_ATTR_SIZE | SSH_FILEXFER_ATTR_PERMISSIONS,
+        );
+        put_u64(&mut bytes, 42);
+        put_u32(&mut bytes, S_IFDIR | 0o755);
+        let metadata = read_attrs(&mut Cursor::new(&bytes)).unwrap();
+        assert_eq!(metadata.size, Some(42));
+        assert_eq!(kind_from_permissions(metadata.permissions), RemoteFileKind::Directory);
+    }
+
+    #[test]
+    fn non_utf8_names_are_escaped() {
+        assert_eq!(display_remote_name(&[b'a', 0xff]), ("a\\xff".to_owned(), false));
+    }
+}
````

**Изменения в файле: `crates/nexus-ssh/src/service.rs`**

````diff
--- /dev/null
+++ crates/nexus-ssh/src/service.rs
@@ -0,0 +1,545 @@
+use crate::{
+    askpass::PromptRouter,
+    model::{
+        ConflictStrategy, ForwardId, ForwardSpec, OpenSshCapabilities, PromptId, RemoteEntry,
+        RemotePath, SshEvent, SshHost, SshHostDraft, SshHostId, SshTerminalSpec,
+        TransferDirection, TransferId, TransferSnapshot, TransferState,
+    },
+    openssh::{ConnectionBroker, terminal_command},
+    sftp::SftpClient,
+    store::HostStore,
+};
+use nexus_domain::SshConfig;
+use parking_lot::Mutex;
+use std::{
+    collections::HashMap,
+    path::PathBuf,
+    sync::{
+        Arc,
+        atomic::{AtomicBool, Ordering},
+    },
+    thread,
+};
+
+const COMMAND_QUEUE_CAPACITY: usize = 64;
+const EVENT_QUEUE_CAPACITY: usize = 256;
+
+type TransferCancellationMap = HashMap<TransferId, (SshHostId, Arc<AtomicBool>)>;
+
+#[derive(Debug)]
+enum ServiceCommand {
+    ListHosts(flume::Sender<anyhow::Result<Vec<SshHost>>>),
+    SaveHost(
+        SshHostDraft,
+        flume::Sender<anyhow::Result<SshHost>>,
+    ),
+    DeleteHost(SshHostId, flume::Sender<anyhow::Result<bool>>),
+    ImportSshConfig(PathBuf, flume::Sender<anyhow::Result<usize>>),
+    OpenTerminal(
+        SshHostId,
+        flume::Sender<anyhow::Result<SshTerminalSpec>>,
+    ),
+    Disconnect(SshHostId, flume::Sender<anyhow::Result<bool>>),
+    ListDirectory {
+        host_id: SshHostId,
+        path: RemotePath,
+        reply: flume::Sender<anyhow::Result<Vec<RemoteEntry>>>,
+    },
+    StartTransfer(TransferRequest),
+    StartForward(ForwardSpec, flume::Sender<anyhow::Result<()>>),
+    StopForward(ForwardId, flume::Sender<anyhow::Result<bool>>),
+    Capabilities(flume::Sender<anyhow::Result<OpenSshCapabilities>>),
+}
+
+#[derive(Clone, Debug)]
+pub struct TransferRequest {
+    pub id: TransferId,
+    pub host_id: SshHostId,
+    pub direction: TransferDirection,
+    pub local_path: PathBuf,
+    pub remote_path: RemotePath,
+    pub conflict: ConflictStrategy,
+}
+
+impl TransferRequest {
+    #[must_use]
+    pub fn upload(host_id: SshHostId, local_path: PathBuf, remote_path: RemotePath) -> Self {
+        Self {
+            id: TransferId::new(),
+            host_id,
+            direction: TransferDirection::Upload,
+            local_path,
+            remote_path,
+            conflict: ConflictStrategy::Ask,
+        }
+    }
+
+    #[must_use]
+    pub fn download(host_id: SshHostId, remote_path: RemotePath, local_path: PathBuf) -> Self {
+        Self {
+            id: TransferId::new(),
+            host_id,
+            direction: TransferDirection::Download,
+            local_path,
+            remote_path,
+            conflict: ConflictStrategy::Ask,
+        }
+    }
+}
+
+#[derive(Clone)]
+pub struct SshService {
+    command_tx: flume::Sender<ServiceCommand>,
+    event_rx: flume::Receiver<SshEvent>,
+    prompt_router: Arc<PromptRouter>,
+    cancellations: Arc<Mutex<TransferCancellationMap>>,
+}
+
+impl std::fmt::Debug for SshService {
+    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
+        f.debug_struct("SshService").finish_non_exhaustive()
+    }
+}
+
+impl SshService {
+    #[must_use]
+    pub fn open(config: SshConfig) -> Self {
+        let (command_tx, command_rx) = flume::bounded(COMMAND_QUEUE_CAPACITY);
+        let (event_tx, event_rx) = flume::bounded(EVENT_QUEUE_CAPACITY);
+        let prompt_router = Arc::new(PromptRouter::default());
+        let cancellations = Arc::new(Mutex::new(HashMap::new()));
+        let worker_router = Arc::clone(&prompt_router);
+        let worker_cancellations = Arc::clone(&cancellations);
+        thread::Builder::new()
+            .name("nexus-ssh-service".to_owned())
+            .spawn(move || {
+                run_worker(
+                    config,
+                    command_rx,
+                    event_tx,
+                    worker_router,
+                    worker_cancellations,
+                );
+            })
+            .expect("spawn SSH service worker");
+        Self {
+            command_tx,
+            event_rx,
+            prompt_router,
+            cancellations,
+        }
+    }
+
+    #[must_use]
+    pub fn events(&self) -> flume::Receiver<SshEvent> {
+        self.event_rx.clone()
+    }
+
+    pub fn list_hosts(&self) -> anyhow::Result<flume::Receiver<anyhow::Result<Vec<SshHost>>>> {
+        self.request(ServiceCommand::ListHosts)
+    }
+
+    pub fn save_host(
+        &self,
+        draft: SshHostDraft,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<SshHost>>> {
+        self.request(|reply| ServiceCommand::SaveHost(draft, reply))
+    }
+
+    pub fn delete_host(
+        &self,
+        id: SshHostId,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<bool>>> {
+        self.request(|reply| ServiceCommand::DeleteHost(id, reply))
+    }
+
+    pub fn import_ssh_config(
+        &self,
+        path: PathBuf,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<usize>>> {
+        self.request(|reply| ServiceCommand::ImportSshConfig(path, reply))
+    }
+
+    pub fn open_terminal(
+        &self,
+        id: SshHostId,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<SshTerminalSpec>>> {
+        self.request(|reply| ServiceCommand::OpenTerminal(id, reply))
+    }
+
+    pub fn disconnect(
+        &self,
+        id: SshHostId,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<bool>>> {
+        self.request(|reply| ServiceCommand::Disconnect(id, reply))
+    }
+
+    pub fn list_directory(
+        &self,
+        host_id: SshHostId,
+        path: RemotePath,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<Vec<RemoteEntry>>>> {
+        self.request(|reply| ServiceCommand::ListDirectory {
+            host_id,
+            path,
+            reply,
+        })
+    }
+
+    pub fn start_transfer(&self, request: TransferRequest) -> anyhow::Result<TransferId> {
+        let id = request.id;
+        self.command_tx
+            .try_send(ServiceCommand::StartTransfer(request))
+            .map_err(map_try_send)?;
+        Ok(id)
+    }
+
+    pub fn cancel_transfer(&self, id: TransferId) -> bool {
+        self.cancellations
+            .lock()
+            .get(&id)
+            .is_some_and(|(_, token)| {
+                token.store(true, Ordering::Relaxed);
+                true
+            })
+    }
+
+    pub fn start_forward(
+        &self,
+        spec: ForwardSpec,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<()>>> {
+        self.request(|reply| ServiceCommand::StartForward(spec, reply))
+    }
+
+    pub fn stop_forward(
+        &self,
+        id: ForwardId,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<bool>>> {
+        self.request(|reply| ServiceCommand::StopForward(id, reply))
+    }
+
+    pub fn capabilities(
+        &self,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<OpenSshCapabilities>>> {
+        self.request(ServiceCommand::Capabilities)
+    }
+
+    pub fn respond_to_prompt(
+        &self,
+        prompt_id: PromptId,
+        response: Option<String>,
+        remember: bool,
+    ) -> bool {
+        self.prompt_router
+            .respond(prompt_id, response, remember)
+    }
+
+    fn request<T: Send + 'static>(
+        &self,
+        build: impl FnOnce(flume::Sender<anyhow::Result<T>>) -> ServiceCommand,
+    ) -> anyhow::Result<flume::Receiver<anyhow::Result<T>>> {
+        let (reply_tx, reply_rx) = flume::bounded(1);
+        self.command_tx.try_send(build(reply_tx)).map_err(map_try_send)?;
+        Ok(reply_rx)
+    }
+}
+
+fn run_worker(
+    config: SshConfig,
+    command_rx: flume::Receiver<ServiceCommand>,
+    event_tx: flume::Sender<SshEvent>,
+    prompt_router: Arc<PromptRouter>,
+    cancellations: Arc<Mutex<TransferCancellationMap>>,
+) {
+    let mut store = match HostStore::open_default() {
+        Ok(store) => Some(store),
+        Err(error) => {
+            let _ = event_tx.try_send(SshEvent::Warning(format!(
+                "SSH host database is unavailable: {error}"
+            )));
+            None
+        }
+    };
+    let mut broker = if config.enabled {
+        match ConnectionBroker::new(config.clone(), event_tx.clone(), prompt_router) {
+            Ok(broker) => Some(broker),
+            Err(error) => {
+                let _ = event_tx.try_send(SshEvent::Warning(format!(
+                    "SSH runtime is unavailable: {error}"
+                )));
+                None
+            }
+        }
+    } else {
+        None
+    };
+
+    while let Ok(command) = command_rx.recv() {
+        match command {
+            ServiceCommand::ListHosts(reply) => {
+                let result = store
+                    .as_ref()
+                    .ok_or_else(|| anyhow::anyhow!("SSH host database is unavailable"))
+                    .and_then(HostStore::list_hosts);
+                let _ = reply.send(result);
+            }
+            ServiceCommand::SaveHost(draft, reply) => {
+                let result = store
+                    .as_mut()
+                    .ok_or_else(|| anyhow::anyhow!("SSH host database is unavailable"))
+                    .and_then(|store| store.upsert(draft));
+                if result.is_ok()
+                    && let Some(store) = store.as_ref()
+                    && let Ok(hosts) = store.list_hosts()
+                {
+                    let _ = event_tx.try_send(SshEvent::HostsChanged(hosts));
+                }
+                let _ = reply.send(result);
+            }
+            ServiceCommand::DeleteHost(id, reply) => {
+                if let Some(broker) = broker.as_mut() {
+                    broker.disconnect_host(id);
+                }
+                let result = store
+                    .as_mut()
+                    .ok_or_else(|| anyhow::anyhow!("SSH host database is unavailable"))
+                    .and_then(|store| store.delete(id));
+                let _ = reply.send(result);
+            }
+            ServiceCommand::ImportSshConfig(path, reply) => {
+                let result = (|| {
+                    let aliases = crate::config_import::discover_aliases(&path)?;
+                    let store = store
+                        .as_mut()
+                        .ok_or_else(|| anyhow::anyhow!("SSH host database is unavailable"))?;
+                    let imported = store.import_aliases(&aliases)?;
+                    let hosts = store.list_hosts()?;
+                    let _ = event_tx.try_send(SshEvent::HostsChanged(hosts));
+                    Ok(imported)
+                })();
+                let _ = reply.send(result);
+            }
+            ServiceCommand::OpenTerminal(id, reply) => {
+                let result = (|| {
+                    let host = store
+                        .as_ref()
+                        .ok_or_else(|| anyhow::anyhow!("SSH host database is unavailable"))?
+                        .get_host(id)?
+                        .ok_or_else(|| anyhow::anyhow!("SSH host was not found"))?;
+                    let connection = broker
+                        .as_mut()
+                        .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))?
+                        .connect(host)?;
+                    if let Some(store) = store.as_mut() {
+                        let _ = store.mark_connected(id);
+                    }
+                    Ok(connection.terminal_spec())
+                })();
+                let _ = reply.send(result);
+            }
+            ServiceCommand::Disconnect(id, reply) => {
+                let result = broker
+                    .as_mut()
+                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
+                    .map(|broker| broker.disconnect_host(id));
+                let _ = reply.send(result);
+            }
+            ServiceCommand::ListDirectory {
+                host_id,
+                path,
+                reply,
+            } => {
+                let connection = broker
+                    .as_ref()
+                    .and_then(|broker| broker.connection_for_host(host_id));
+                let event_tx = event_tx.clone();
+                let reply_for_worker = reply.clone();
+                let spawn_result = thread::Builder::new()
+                    .name(format!("nexus-sftp-list-{host_id}"))
+                    .spawn(move || {
+                        let result = (|| {
+                            let connection = connection
+                                .ok_or_else(|| anyhow::anyhow!("host is not connected"))?;
+                            let mut client = SftpClient::connect(&connection)?;
+                            let entries = client.list_directory(&path)?;
+                            let _ = event_tx.try_send(SshEvent::RemoteDirectory {
+                                host_id,
+                                path: path.clone(),
+                                entries: entries.clone(),
+                            });
+                            Ok(entries)
+                        })();
+                        let _ = reply_for_worker.send(result);
+                    });
+                if let Err(error) = spawn_result {
+                    let _ = reply.send(Err(anyhow::anyhow!(
+                        "failed to start SFTP directory worker: {error}"
+                    )));
+                }
+            }
+            ServiceCommand::StartTransfer(request) => {
+                let active = cancellations.lock();
+                if active.len() >= config.max_transfers {
+                    drop(active);
+                    let _ = event_tx.try_send(SshEvent::TransferUpdated(failed_transfer(
+                        &request,
+                        "global transfer concurrency limit reached",
+                    )));
+                    continue;
+                }
+                let active_for_host = active
+                    .values()
+                    .filter(|(host_id, _)| *host_id == request.host_id)
+                    .count();
+                drop(active);
+                if active_for_host >= config.max_transfers_per_host {
+                    let _ = event_tx.try_send(SshEvent::TransferUpdated(failed_transfer(
+                        &request,
+                        "per-host transfer concurrency limit reached",
+                    )));
+                    continue;
+                }
+                let connection = broker
+                    .as_ref()
+                    .and_then(|broker| broker.connection_for_host(request.host_id));
+                let Some(connection) = connection else {
+                    let _ = event_tx.try_send(SshEvent::TransferUpdated(failed_transfer(
+                        &request,
+                        "host is not connected",
+                    )));
+                    continue;
+                };
+                let cancelled = Arc::new(AtomicBool::new(false));
+                cancellations.lock().insert(
+                    request.id,
+                    (request.host_id, Arc::clone(&cancelled)),
+                );
+                let event_for_transfer = event_tx.clone();
+                let cancellations_for_transfer = Arc::clone(&cancellations);
+                let chunk_size = config.transfer_chunk_bytes;
+                let transfer_id = request.id;
+                let request_for_thread = request.clone();
+                let spawn_result = thread::Builder::new()
+                    .name(format!("nexus-transfer-{transfer_id}"))
+                    .spawn(move || {
+                        let initial = transfer_snapshot(
+                            &request_for_thread,
+                            TransferState::Connecting,
+                        );
+                        let latest = Arc::new(Mutex::new(initial.clone()));
+                        let _ = event_for_transfer
+                            .try_send(SshEvent::TransferUpdated(initial));
+                        let result = (|| {
+                            let mut client = SftpClient::connect(&connection)?;
+                            let latest_for_progress = Arc::clone(&latest);
+                            let publish = |snapshot: TransferSnapshot| {
+                                *latest_for_progress.lock() = snapshot.clone();
+                                let _ = event_for_transfer
+                                    .try_send(SshEvent::TransferUpdated(snapshot));
+                            };
+                            match request_for_thread.direction {
+                                TransferDirection::Upload => client.upload(
+                                    request_for_thread.id,
+                                    &connection.host,
+                                    &request_for_thread.local_path,
+                                    &request_for_thread.remote_path,
+                                    request_for_thread.conflict,
+                                    chunk_size,
+                                    &cancelled,
+                                    publish,
+                                ),
+                                TransferDirection::Download => client.download(
+                                    request_for_thread.id,
+                                    &connection.host,
+                                    &request_for_thread.remote_path,
+                                    &request_for_thread.local_path,
+                                    request_for_thread.conflict,
+                                    chunk_size,
+                                    &cancelled,
+                                    publish,
+                                ),
+                            }
+                        })();
+                        let mut final_snapshot = latest.lock().clone();
+                        final_snapshot.state = match result {
+                            Ok(()) => TransferState::Completed,
+                            Err(ref error) if cancelled.load(Ordering::Relaxed) => {
+                                final_snapshot.error = Some(error.to_string());
+                                TransferState::Cancelled
+                            }
+                            Err(ref error) => {
+                                final_snapshot.error = Some(error.to_string());
+                                TransferState::Failed
+                            }
+                        };
+                        let _ = event_for_transfer
+                            .try_send(SshEvent::TransferUpdated(final_snapshot));
+                        cancellations_for_transfer.lock().remove(&transfer_id);
+                    });
+                if let Err(error) = spawn_result {
+                    cancellations.lock().remove(&transfer_id);
+                    let _ = event_tx.try_send(SshEvent::TransferUpdated(failed_transfer(
+                        &request,
+                        &format!("failed to start transfer worker: {error}"),
+                    )));
+                }
+            }
+            ServiceCommand::StartForward(spec, reply) => {
+                let result = broker
+                    .as_mut()
+                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
+                    .and_then(|broker| broker.start_forward(spec));
+                let _ = reply.send(result);
+            }
+            ServiceCommand::StopForward(id, reply) => {
+                let result = broker
+                    .as_mut()
+                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
+                    .map(|broker| broker.stop_forward(id));
+                let _ = reply.send(result);
+            }
+            ServiceCommand::Capabilities(reply) => {
+                let result = broker
+                    .as_ref()
+                    .ok_or_else(|| anyhow::anyhow!("SSH runtime is unavailable"))
+                    .map(ConnectionBroker::capabilities);
+                let _ = reply.send(result);
+            }
+        }
+    }
+}
+
+fn transfer_snapshot(request: &TransferRequest, state: TransferState) -> TransferSnapshot {
+    TransferSnapshot {
+        id: request.id,
+        host_id: request.host_id,
+        direction: request.direction,
+        local_path: request.local_path.clone(),
+        remote_path: request.remote_path.clone(),
+        state,
+        bytes_done: 0,
+        bytes_total: None,
+        bytes_per_second: 0.0,
+        eta: None,
+        attempts: 1,
+        error: None,
+    }
+}
+
+fn failed_transfer(request: &TransferRequest, message: &str) -> TransferSnapshot {
+    let mut snapshot = transfer_snapshot(request, TransferState::Failed);
+    snapshot.error = Some(message.to_owned());
+    snapshot
+}
+
+fn map_try_send(error: flume::TrySendError<ServiceCommand>) -> anyhow::Error {
+    match error {
+        flume::TrySendError::Full(_) => anyhow::anyhow!("SSH service queue is busy"),
+        flume::TrySendError::Disconnected(_) => anyhow::anyhow!("SSH service is closed"),
+    }
+}
+
+#[must_use]
+pub fn session_command(spec: &SshTerminalSpec) -> nexus_session::SessionCommand {
+    terminal_command(spec)
+}
````

# 2. Frontend, GPUI и composition root


**Изменения в файле: `crates/nexus-ui/Cargo.toml`**

````diff
--- crates/nexus-ui/Cargo.toml
+++ crates/nexus-ui/Cargo.toml
@@ -12,6 +12,7 @@
 nexus-history = { path = "../nexus-history" }
 nexus-intelligence = { path = "../nexus-intelligence" }
 nexus-picker = { path = "../nexus-picker" }
+nexus-ssh = { path = "../nexus-ssh" }
 anyhow.workspace = true
 gpui.workspace = true
 gpui-component.workspace = true
````

**Изменения в файле: `crates/nexus-ui/src/actions.rs`**

````diff
--- crates/nexus-ui/src/actions.rs
+++ crates/nexus-ui/src/actions.rs
@@ -35,6 +35,7 @@
         ClearVisualHistory,
         PreviousBlock,
         NextBlock,
+        ToggleSshManager,
     ]
 );
 
@@ -68,6 +69,7 @@
         KeyBinding::new("cmd-k", ClearVisualHistory, Some("NexusWorkspace")),
         KeyBinding::new("cmd-up", PreviousBlock, Some("NexusWorkspace")),
         KeyBinding::new("cmd-down", NextBlock, Some("NexusWorkspace")),
+        KeyBinding::new("cmd-shift-s", ToggleSshManager, Some("NexusWorkspace")),
     ]);
 }
 
````

**Изменения в файле: `crates/nexus-ui/src/services.rs`**

````diff
--- crates/nexus-ui/src/services.rs
+++ crates/nexus-ui/src/services.rs
@@ -2,6 +2,7 @@
 use nexus_ergonomics::CompletionBroker;
 use nexus_history::HistoryService;
 use nexus_intelligence::{FileScanner, GitContextService, PathIntelligenceService};
+use nexus_ssh::SshService;
 
 #[derive(Clone, Debug)]
 pub struct AppServices {
@@ -10,6 +11,7 @@
     pub git: GitContextService,
     pub paths: PathIntelligenceService,
     pub completion: CompletionBroker,
+    pub ssh: SshService,
 }
 
 impl AppServices {
@@ -20,12 +22,14 @@
         let git = GitContextService::default();
         let paths = PathIntelligenceService::default();
         let completion = CompletionBroker::new(history.clone(), filesystem.clone(), git.clone());
+        let ssh = SshService::open(config.ssh.clone());
         Self {
             history,
             filesystem,
             git,
             paths,
             completion,
+            ssh,
         }
     }
 }
````

**Изменения в файле: `crates/nexus-ui/src/pane.rs`**

````diff
--- crates/nexus-ui/src/pane.rs
+++ crates/nexus-ui/src/pane.rs
@@ -10,9 +10,9 @@
 use gpui_component::input::{Input, InputEvent, InputState, Position};
 use gpui_terminal::{TerminalConfig as GpuiTerminalConfig, TerminalView};
 use nexus_domain::{
-    AppConfig, BlockId, BlockRecord, BlockStatus, ByteRange, CommandSource, HistoryEntryId,
-    InteractionMode, ProjectionSnapshot, RequestId, SessionId, SessionStatus, ShellFamily,
-    StyledLine, TerminalDimensions,
+    AppConfig, BlockId, BlockRecord, BlockStatus, ByteRange, ClipboardRequest, CommandSource,
+    HistoryEntryId, InteractionMode, Osc52Policy, PaneKind, ProjectionSnapshot, RequestId, SessionId,
+    SessionStatus, ShellFamily, StyledLine, TerminalDimensions,
 };
 use nexus_ergonomics::{
     CompletionBatch, CompletionCandidate, CompletionRequest, CompletionTrigger, EditorSnapshot,
@@ -25,7 +25,7 @@
     ShellCatalog as IntelligenceShellCatalog, quoter_for, token_at_cursor,
 };
 use nexus_picker::{OverlayKind, PickerItem, PickerState};
-use nexus_session::{SessionEvent, SessionHandle, SessionManager};
+use nexus_session::{SessionCommand, SessionEvent, SessionHandle, SessionManager};
 use std::{
     collections::{HashMap, HashSet},
     path::{Path, PathBuf},
@@ -99,6 +99,8 @@
     last_git_completed_block: Option<BlockId>,
     unread_output: bool,
     focused_block: Option<BlockId>,
+    open_block_menu: Option<BlockId>,
+    clipboard_confirmation: Option<ClipboardRequest>,
     pending_history_delete: Option<(HistoryEntryId, Instant)>,
     last_editor_text: String,
     paste_suppressed_until: Option<Instant>,
@@ -128,6 +130,26 @@
         cx: &mut Context<Self>,
         config: AppConfig,
         services: Arc<AppServices>,
+    ) -> Self {
+        Self::new_with_command(window, cx, config, services, None)
+    }
+
+    pub fn new_ssh(
+        window: &mut Window,
+        cx: &mut Context<Self>,
+        config: AppConfig,
+        services: Arc<AppServices>,
+        command: SessionCommand,
+    ) -> Self {
+        Self::new_with_command(window, cx, config, services, Some(command))
+    }
+
+    fn new_with_command(
+        window: &mut Window,
+        cx: &mut Context<Self>,
+        config: AppConfig,
+        services: Arc<AppServices>,
+        session_command: Option<SessionCommand>,
     ) -> Self {
         let composer = cx.new(|cx| {
             InputState::new(window, cx)
@@ -174,6 +196,8 @@
             last_git_completed_block: None,
             unread_output: false,
             focused_block: None,
+            open_block_menu: None,
+            clipboard_confirmation: None,
             pending_history_delete: None,
             last_editor_text: String::new(),
             paste_suppressed_until: None,
@@ -181,7 +205,11 @@
             _tasks: Vec::new(),
         };
 
-        match SessionManager::spawn(&config) {
+        let spawned = match session_command {
+            Some(command) => SessionManager::spawn_command(&config, command),
+            None => SessionManager::spawn(&config),
+        };
+        match spawned {
             Ok(io) => {
                 view.session_id = io.session_id;
                 view.controller = ErgonomicsController::new(io.session_id);
@@ -195,7 +223,7 @@
                     rows: 36,
                     scrollback: config.terminal.scrollback_lines,
                     line_height_multiplier: config.terminal.line_height,
-                    padding: Edges::all(px(12.0)),
+                    padding: Edges::all(px(0.0)),
                     colors: terminal_palette(),
                 };
                 let terminal = cx.new(|cx| {
@@ -220,6 +248,7 @@
                                 let old_generation = this.snapshot.generation;
                                 let old_mode = this.effective_mode();
                                 this.snapshot = snapshot;
+                                this.handle_clipboard_request(cx);
                                 this.reconcile_history();
                                 this.refresh_shell_catalog();
                                 this.request_git_refresh(window, cx);
@@ -347,6 +376,26 @@
     }
 
     #[must_use]
+    pub fn requires_close_confirmation(&self) -> bool {
+        self.has_running_job()
+            || matches!(
+                self.effective_mode(),
+                InteractionMode::InlinePassthrough | InteractionMode::AlternateScreenCapture
+            )
+            || (matches!(&self.snapshot.pane_kind, PaneKind::Ssh { .. })
+                && !matches!(
+                    self.snapshot.status,
+                    SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed
+                ))
+    }
+
+    pub fn terminate_session(&mut self) {
+        if let Some(session) = self.session.take() {
+            let _ = session.terminate();
+        }
+    }
+
+    #[must_use]
     pub fn has_draft(&self, cx: &gpui::App) -> bool {
         !self.composer.read(cx).value().is_empty()
     }
@@ -698,6 +747,126 @@
                 );
             }
         }
+    }
+
+    fn handle_clipboard_request(&mut self, cx: &mut Context<Self>) {
+        let Some(request) = self.snapshot.clipboard_request.clone() else {
+            return;
+        };
+        match self.config.security.osc52 {
+            Osc52Policy::Deny => {
+                if let Some(session) = &self.session {
+                    session.acknowledge_clipboard_request(request.id);
+                }
+                self.status_message = Some("Blocked an OSC 52 clipboard write by policy.".to_owned());
+            }
+            Osc52Policy::Allow => {
+                cx.write_to_clipboard(ClipboardItem::new_string(request.text));
+                if let Some(session) = &self.session {
+                    session.acknowledge_clipboard_request(request.id);
+                }
+                self.status_message = Some("Copied terminal-provided text to the clipboard.".to_owned());
+            }
+            Osc52Policy::Ask => {
+                if self
+                    .clipboard_confirmation
+                    .as_ref()
+                    .is_none_or(|pending| pending.id != request.id)
+                {
+                    self.clipboard_confirmation = Some(request);
+                }
+            }
+        }
+    }
+
+    fn resolve_clipboard_request(&mut self, allow: bool, cx: &mut Context<Self>) {
+        let Some(request) = self.clipboard_confirmation.take() else {
+            return;
+        };
+        if allow {
+            cx.write_to_clipboard(ClipboardItem::new_string(request.text));
+            self.status_message = Some("Copied terminal-provided text to the clipboard.".to_owned());
+        } else {
+            self.status_message = Some("Declined the OSC 52 clipboard request.".to_owned());
+        }
+        if let Some(session) = &self.session {
+            session.acknowledge_clipboard_request(request.id);
+        }
+        cx.notify();
+    }
+
+    fn render_clipboard_confirmation(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
+        let request = self
+            .clipboard_confirmation
+            .as_ref()
+            .expect("clipboard request checked by caller");
+        let preview = request.text.chars().take(240).collect::<String>();
+        div()
+            .absolute()
+            .inset_0()
+            .flex()
+            .items_center()
+            .justify_center()
+            .bg(gpui::rgba(0x00000099))
+            .child(
+                div()
+                    .w(px(460.0))
+                    .rounded_lg()
+                    .border_1()
+                    .border_color(Palette::border())
+                    .bg(Palette::surface_raised())
+                    .p_5()
+                    .child(
+                        div()
+                            .text_size(px(14.0))
+                            .text_color(Palette::foreground())
+                            .child("Allow terminal clipboard write?"),
+                    )
+                    .child(
+                        div()
+                            .mt_2()
+                            .text_size(px(10.5))
+                            .text_color(Palette::muted())
+                            .child(format!(
+                                "The foreground program requested OSC 52 selection {}.",
+                                request.selection
+                            )),
+                    )
+                    .child(
+                        div()
+                            .mt_3()
+                            .max_h(px(120.0))
+                            .overflow_y_scroll()
+                            .rounded_md()
+                            .bg(Palette::background())
+                            .p_3()
+                            .font_family("SF Mono")
+                            .text_size(px(10.5))
+                            .text_color(Palette::muted())
+                            .child(preview),
+                    )
+                    .child(
+                        div()
+                            .mt_4()
+                            .flex()
+                            .justify_end()
+                            .gap_2()
+                            .child(action_button(
+                                "deny-osc52",
+                                "Deny",
+                                cx.listener(|this, _, _, cx| {
+                                    this.resolve_clipboard_request(false, cx);
+                                }),
+                            ))
+                            .child(action_button(
+                                "allow-osc52",
+                                "Allow once",
+                                cx.listener(|this, _, _, cx| {
+                                    this.resolve_clipboard_request(true, cx);
+                                }),
+                            )),
+                    ),
+            )
     }
 
     fn handle_session_event(&mut self, event: SessionEvent) {
@@ -1447,6 +1616,7 @@
     ) -> impl IntoElement {
         let id = block.id;
         let collapsed = self.collapsed.contains(&id);
+        let menu_open = self.open_block_menu == Some(id);
         let command = block.command.clone();
         let command_for_rerun = command.clone();
         let block_for_copy = block.clone();
@@ -1498,12 +1668,23 @@
 
         div()
             .id(("block", index))
+            .relative()
             .flex()
             .flex_col()
             .border_b_1()
-            .border_color(if focused { Palette::accent() } else { Palette::border() })
-            .when(block.flags.used_alternate_screen, |this| this.bg(Palette::block_tint()))
-            .when(focused, |this| this.bg(Palette::surface()))
+            .border_color(if focused {
+                Palette::accent_soft()
+            } else {
+                Palette::border()
+            })
+            .bg(if focused {
+                Palette::block_tint()
+            } else {
+                Palette::background()
+            })
+            .when(block.flags.used_alternate_screen && !focused, |this| {
+                this.bg(Palette::surface_muted())
+            })
             .child(
                 div()
                     .flex()
@@ -1514,10 +1695,17 @@
                     .pb_2()
                     .child(
                         div()
+                            .id(("focus-block", index))
                             .flex()
                             .flex_col()
                             .min_w_0()
                             .gap_1()
+                            .cursor_pointer()
+                            .on_click(cx.listener(move |this, _, _, cx| {
+                                this.focused_block = Some(id);
+                                this.open_block_menu = None;
+                                cx.notify();
+                            }))
                             .child(
                                 div()
                                     .text_size(px(10.5))
@@ -1538,98 +1726,150 @@
                     )
                     .child(
                         div()
-                            .flex()
-                            .items_center()
-                            .gap_1()
-                            .child(action_button(
-                                ("collapse", index),
-                                if collapsed { "Expand" } else { "Collapse" },
-                                cx.listener(move |this, _, _, cx| {
-                                    if !this.collapsed.insert(id) {
-                                        this.collapsed.remove(&id);
-                                    }
-                                    cx.notify();
-                                }),
-                            ))
-                            .child(action_button(
-                                ("copy-command-output", index),
-                                "Copy all",
-                                cx.listener(move |this, _, _, cx| {
-                                    this.copy_block(&block_for_copy, true, cx);
-                                }),
-                            ))
-                            .child(action_button(
-                                ("copy-command", index),
-                                "Copy command",
-                                cx.listener(move |this, _, _, cx| {
-                                    this.copy_command(&block_for_command_copy, cx);
-                                }),
-                            ))
-                            .child(action_button(
-                                ("copy-output", index),
-                                "Copy output",
-                                cx.listener(move |this, _, _, cx| {
-                                    this.copy_block(&block_for_output_copy, false, cx);
-                                }),
-                            ))
-                            .when(visible_start > 0, |this| {
-                                this.child(action_button(
-                                    ("copy-visible-output", index),
-                                    "Copy visible",
-                                    cx.listener(move |this, _, _, cx| {
-                                        this.copy_visible_output(
-                                            &block_for_visible_copy,
-                                            visible_start,
-                                            cx,
-                                        );
-                                    }),
-                                ))
-                            })
-                            .child(action_button(
-                                ("search", index),
-                                "Search",
-                                cx.listener(move |this, _, window, cx| {
-                                    this.active_search_block = Some(id);
-                                    let query = this.block_search_queries.get(&id).cloned().unwrap_or_default();
-                                    this.block_search.update(cx, |input, cx| {
-                                        set_input_value(input, &query, window, cx);
-                                        input.focus(window, cx);
-                                    });
-                                    cx.notify();
-                                }),
-                            ))
-                            .child(action_button(
-                                ("rerun", index),
-                                "Run again",
-                                cx.listener(move |this, _, _, cx| {
-                                    this.rerun(command_for_rerun.clone(), cx);
-                                }),
-                            ))
-                            .when(block.is_running(), |this| {
-                                this.child(action_button(
-                                    ("interrupt", index),
-                                    "Interrupt",
-                                    cx.listener(|this, _, _, cx| {
-                                        if let Some(session) = &this.session
-                                            && let Err(error) = session.interrupt()
-                                        {
-                                            this.status_message = Some(error.to_string());
-                                        }
+                            .relative()
+                            .child(
+                                div()
+                                    .id(("block-menu-toggle", index))
+                                    .flex()
+                                    .items_center()
+                                    .justify_center()
+                                    .size(px(28.0))
+                                    .rounded_md()
+                                    .cursor_pointer()
+                                    .text_size(px(17.0))
+                                    .text_color(Palette::muted())
+                                    .hover(|this| {
+                                        this.bg(Palette::surface_raised())
+                                            .text_color(Palette::foreground())
+                                    })
+                                    .child("⋮")
+                                    .on_click(cx.listener(move |this, _, _, cx| {
+                                        this.open_block_menu =
+                                            (this.open_block_menu != Some(id)).then_some(id);
                                         cx.notify();
-                                    }),
-                                ))
-                            })
-                            .child(action_button(
-                                ("hide", index),
-                                "Hide",
-                                cx.listener(move |this, _, _, cx| {
-                                    this.hidden_blocks.insert(id);
-                                    if let Some(session) = &this.session {
-                                        let _ = session.remove_block(id);
-                                    }
-                                    cx.notify();
-                                }),
-                            )),
+                                    })),
+                            )
+                            .when(menu_open, |this| {
+                                this.child(
+                                    div()
+                                        .absolute()
+                                        .top(px(31.0))
+                                        .right_0()
+                                        .w(px(188.0))
+                                        .rounded_lg()
+                                        .border_1()
+                                        .border_color(Palette::border())
+                                        .bg(Palette::surface_raised())
+                                        .shadow_lg()
+                                        .p_1()
+                                        .child(block_menu_action(
+                                            ("collapse", index),
+                                            if collapsed { "Expand output" } else { "Collapse output" },
+                                            cx.listener(move |this, _, _, cx| {
+                                                if !this.collapsed.insert(id) {
+                                                    this.collapsed.remove(&id);
+                                                }
+                                                this.open_block_menu = None;
+                                                cx.notify();
+                                            }),
+                                        ))
+                                        .child(block_menu_action(
+                                            ("copy-command-output", index),
+                                            "Copy command and output",
+                                            cx.listener(move |this, _, _, cx| {
+                                                this.copy_block(&block_for_copy, true, cx);
+                                                this.open_block_menu = None;
+                                                cx.notify();
+                                            }),
+                                        ))
+                                        .child(block_menu_action(
+                                            ("copy-command", index),
+                                            "Copy command",
+                                            cx.listener(move |this, _, _, cx| {
+                                                this.copy_command(&block_for_command_copy, cx);
+                                                this.open_block_menu = None;
+                                                cx.notify();
+                                            }),
+                                        ))
+                                        .child(block_menu_action(
+                                            ("copy-output", index),
+                                            "Copy full output",
+                                            cx.listener(move |this, _, _, cx| {
+                                                this.copy_block(&block_for_output_copy, false, cx);
+                                                this.open_block_menu = None;
+                                                cx.notify();
+                                            }),
+                                        ))
+                                        .when(visible_start > 0, |this| {
+                                            this.child(block_menu_action(
+                                                ("copy-visible-output", index),
+                                                "Copy visible output",
+                                                cx.listener(move |this, _, _, cx| {
+                                                    this.copy_visible_output(
+                                                        &block_for_visible_copy,
+                                                        visible_start,
+                                                        cx,
+                                                    );
+                                                    this.open_block_menu = None;
+                                                    cx.notify();
+                                                }),
+                                            ))
+                                        })
+                                        .child(block_menu_action(
+                                            ("search", index),
+                                            "Search in block",
+                                            cx.listener(move |this, _, window, cx| {
+                                                this.active_search_block = Some(id);
+                                                let query = this
+                                                    .block_search_queries
+                                                    .get(&id)
+                                                    .cloned()
+                                                    .unwrap_or_default();
+                                                this.block_search.update(cx, |input, cx| {
+                                                    set_input_value(input, &query, window, cx);
+                                                    input.focus(window, cx);
+                                                });
+                                                this.open_block_menu = None;
+                                                cx.notify();
+                                            }),
+                                        ))
+                                        .child(block_menu_action(
+                                            ("rerun", index),
+                                            "Run again",
+                                            cx.listener(move |this, _, _, cx| {
+                                                this.rerun(command_for_rerun.clone(), cx);
+                                                this.open_block_menu = None;
+                                            }),
+                                        ))
+                                        .when(block.is_running(), |this| {
+                                            this.child(block_menu_action(
+                                                ("interrupt", index),
+                                                "Interrupt",
+                                                cx.listener(|this, _, _, cx| {
+                                                    if let Some(session) = &this.session
+                                                        && let Err(error) = session.interrupt()
+                                                    {
+                                                        this.status_message = Some(error.to_string());
+                                                    }
+                                                    this.open_block_menu = None;
+                                                    cx.notify();
+                                                }),
+                                            ))
+                                        })
+                                        .child(block_menu_action(
+                                            ("hide", index),
+                                            "Remove from timeline",
+                                            cx.listener(move |this, _, _, cx| {
+                                                this.hidden_blocks.insert(id);
+                                                if let Some(session) = &this.session {
+                                                    let _ = session.remove_block(id);
+                                                }
+                                                this.open_block_menu = None;
+                                                cx.notify();
+                                            }),
+                                        )),
+                                )
+                            }),
                     ),
             )
             .when(search_open, |this| {
@@ -1659,7 +1899,9 @@
                                     .py_1()
                                     .text_size(px(10.5))
                                     .text_color(Palette::faint())
-                                    .child(format!("{visible_start} older lines virtualized in this block")),
+                                    .child(format!(
+                                        "{visible_start} older lines virtualized in this block"
+                                    )),
                             )
                         })
                         .children(
@@ -1675,15 +1917,21 @@
                                     )
                                 }),
                         )
-                        .when(block.flags.output_truncated_before || block.flags.output_truncated_after, |this| {
-                            this.child(
-                                div()
-                                    .mt_2()
-                                    .text_size(px(10.5))
-                                    .text_color(Palette::warning())
-                                    .child("Output was truncated by the configured retention limit"),
-                            )
-                        })
+                        .when(
+                            block.flags.output_truncated_before
+                                || block.flags.output_truncated_after,
+                            |this| {
+                                this.child(
+                                    div()
+                                        .mt_2()
+                                        .text_size(px(10.5))
+                                        .text_color(Palette::warning())
+                                        .child(
+                                            "Output was truncated by the configured retention limit",
+                                        ),
+                                )
+                            },
+                        )
                         .when(block.flags.used_alternate_screen, |this| {
                             this.child(
                                 div()
@@ -2055,6 +2303,9 @@
             .when(matches!(mode, InteractionMode::NativePrompt), |this| {
                 this.child(self.render_timeline(window, cx))
             })
+            .when(self.clipboard_confirmation.is_some(), |this| {
+                this.child(self.render_clipboard_confirmation(cx))
+            })
     }
 }
 
@@ -2265,6 +2516,25 @@
         .on_click(listener)
 }
 
+fn block_menu_action(
+    id: impl Into<gpui::ElementId>,
+    label: &'static str,
+    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
+) -> impl IntoElement {
+    div()
+        .id(id)
+        .w_full()
+        .cursor_pointer()
+        .rounded_md()
+        .px_3()
+        .py_2()
+        .text_size(px(10.5))
+        .text_color(Palette::foreground())
+        .hover(|this| this.bg(Palette::surface()))
+        .child(label)
+        .on_click(listener)
+}
+
 fn chip(icon: &'static str, value: impl Into<String>) -> impl IntoElement {
     div()
         .flex()
@@ -2300,8 +2570,18 @@
         .text_size(px(12.0))
         .when(matched, |this| this.bg(Palette::accent_soft()))
         .children(line.runs.iter().map(|run| {
-            let color = run.style.foreground.map(domain_color).unwrap_or(fallback);
-            div().text_color(color).child(run.text.clone())
+            let linked = run.hyperlink.is_some();
+            let color = if linked {
+                Palette::accent()
+            } else {
+                run.style.foreground.map(domain_color).unwrap_or(fallback)
+            };
+            div()
+                .text_color(color)
+                .when(linked, |this| {
+                    this.cursor_pointer().border_b_1().border_color(Palette::accent_soft())
+                })
+                .child(run.text.clone())
         }))
 }
 
````

**Изменения в файле: `crates/nexus-ui/src/workspace.rs`**

````diff
--- crates/nexus-ui/src/workspace.rs
+++ crates/nexus-ui/src/workspace.rs
@@ -1,13 +1,21 @@
 use crate::{PaneView, actions::*, services::AppServices, theme::Palette};
 use gpui::{
-    Context, Entity, IntoElement, Render, SharedString, Window, WindowControlArea, div, prelude::*,
-    px,
+    Context, Entity, IntoElement, Render, SharedString, Task, Window, WindowControlArea, div,
+    prelude::*, px,
 };
 use gpui_component::input::{Input, InputState};
 use nexus_domain::{AppConfig, SessionStatus, TabId};
 use nexus_history::HistoryClearScope;
 use nexus_session::{IntegrationInstaller, IntegrationPlan};
-use std::{collections::VecDeque, sync::Arc};
+use nexus_ssh::{
+    AuthPrompt, AuthPromptKind, ConnectionStatus, RemotePath, SshEvent, SshHost, SshHostDraft,
+    SshHostId, TransferId, TransferRequest, TransferSnapshot, session_command,
+};
+use std::{
+    collections::{HashMap, VecDeque},
+    path::PathBuf,
+    sync::Arc,
+};
 
 #[derive(Clone, Copy, Debug, Eq, PartialEq)]
 enum WorkspaceScreen {
@@ -19,6 +27,7 @@
     id: TabId,
     pane: Entity<PaneView>,
     pinned: bool,
+    ssh_host_id: Option<SshHostId>,
 }
 
 #[derive(Clone, Debug)]
@@ -40,6 +49,23 @@
     pending_integration_plan: Option<IntegrationPlan>,
     history_clear_pending: bool,
     close_confirmation: Option<usize>,
+    ssh_panel_open: bool,
+    ssh_hosts: Vec<SshHost>,
+    ssh_status: HashMap<SshHostId, ConnectionStatus>,
+    ssh_filter: Entity<InputState>,
+    ssh_form_open: bool,
+    ssh_label: Entity<InputState>,
+    ssh_hostname: Entity<InputState>,
+    ssh_username: Entity<InputState>,
+    ssh_auth_prompt: Option<AuthPrompt>,
+    ssh_auth_response: Entity<InputState>,
+    ssh_remember_password: bool,
+    ssh_connecting: Option<SshHostId>,
+    transfers: HashMap<TransferId, TransferSnapshot>,
+    remote_browser_host: Option<SshHostId>,
+    remote_browser_path: Option<RemotePath>,
+    remote_entries: Vec<nexus_ssh::RemoteEntry>,
+    _tasks: Vec<Task<()>>,
 }
 
 impl std::fmt::Debug for WorkspaceView {
@@ -73,13 +99,29 @@
                 .placeholder("Search settings")
                 .clean_on_escape()
         });
-        Self {
+        let ssh_filter = cx.new(|cx| {
+            InputState::new(window, cx)
+                .placeholder("Search hosts")
+                .clean_on_escape()
+        });
+        let ssh_label = cx.new(|cx| InputState::new(window, cx).placeholder("Production API"));
+        let ssh_hostname =
+            cx.new(|cx| InputState::new(window, cx).placeholder("server.example.com"));
+        let ssh_username = cx.new(|cx| InputState::new(window, cx).placeholder("deploy"));
+        let ssh_auth_response = cx.new(|cx| {
+            InputState::new(window, cx)
+                .placeholder("Authentication response")
+                .masked(true)
+                .clean_on_escape()
+        });
+        let mut view = Self {
             config,
-            services,
+            services: Arc::clone(&services),
             tabs: vec![Tab {
                 id: TabId::new(),
                 pane,
                 pinned: false,
+                ssh_host_id: None,
             }],
             active_tab: 0,
             recently_closed: VecDeque::with_capacity(20),
@@ -90,7 +132,56 @@
             pending_integration_plan: None,
             history_clear_pending: false,
             close_confirmation: None,
+            ssh_panel_open: false,
+            ssh_hosts: Vec::new(),
+            ssh_status: HashMap::new(),
+            ssh_filter,
+            ssh_form_open: false,
+            ssh_label,
+            ssh_hostname,
+            ssh_username,
+            ssh_auth_prompt: None,
+            ssh_auth_response,
+            ssh_remember_password: false,
+            ssh_connecting: None,
+            transfers: HashMap::new(),
+            remote_browser_host: None,
+            remote_browser_path: None,
+            remote_entries: Vec::new(),
+            _tasks: Vec::new(),
+        };
+
+        let events = services.ssh.events();
+        let event_task = cx.spawn_in(window, async move |this, cx| {
+            while let Ok(event) = events.recv_async().await {
+                if this
+                    .update_in(cx, |this, window, cx| {
+                        this.handle_ssh_event(event, window, cx);
+                        cx.notify();
+                    })
+                    .is_err()
+                {
+                    break;
+                }
+            }
+        });
+        view._tasks.push(event_task);
+
+        if let Ok(hosts) = services.ssh.list_hosts() {
+            let host_task = cx.spawn_in(window, async move |this, cx| {
+                if let Ok(result) = hosts.recv_async().await {
+                    let _ = this.update_in(cx, |this, _, cx| {
+                        match result {
+                            Ok(hosts) => this.ssh_hosts = hosts,
+                            Err(error) => this.settings_notice = Some(error.to_string()),
+                        }
+                        cx.notify();
+                    });
+                }
+            });
+            view._tasks.push(host_task);
         }
+        view
     }
 
     fn create_tab(
@@ -109,6 +200,7 @@
                 id: TabId::new(),
                 pane,
                 pinned,
+                ssh_host_id: None,
             },
         );
         self.active_tab = index;
@@ -118,6 +210,354 @@
         cx.notify();
     }
 
+    fn create_ssh_tab(
+        &mut self,
+        host_id: SshHostId,
+        spec: nexus_ssh::SshTerminalSpec,
+        window: &mut Window,
+        cx: &mut Context<Self>,
+    ) {
+        let command = session_command(&spec);
+        let pane = cx.new(|cx| {
+            PaneView::new_ssh(
+                window,
+                cx,
+                self.config.clone(),
+                Arc::clone(&self.services),
+                command,
+            )
+        });
+        self.tabs.push(Tab {
+            id: TabId::new(),
+            pane,
+            pinned: false,
+            ssh_host_id: Some(host_id),
+        });
+        self.active_tab = self.tabs.len().saturating_sub(1);
+        self.screen = WorkspaceScreen::Terminal;
+        self.ssh_connecting = None;
+        self.focus_active(window, cx);
+        cx.notify();
+    }
+
+    fn toggle_ssh_manager_action(
+        &mut self,
+        _: &ToggleSshManager,
+        _: &mut Window,
+        cx: &mut Context<Self>,
+    ) {
+        self.ssh_panel_open = !self.ssh_panel_open;
+        self.screen = WorkspaceScreen::Terminal;
+        self.menu_open = false;
+        cx.notify();
+    }
+
+    fn connect_ssh_host(
+        &mut self,
+        host_id: SshHostId,
+        window: &mut Window,
+        cx: &mut Context<Self>,
+    ) {
+        if self.ssh_connecting.is_some() {
+            return;
+        }
+        self.ssh_connecting = Some(host_id);
+        self.ssh_status
+            .insert(host_id, ConnectionStatus::Authenticating);
+        let receiver = match self.services.ssh.open_terminal(host_id) {
+            Ok(receiver) => receiver,
+            Err(error) => {
+                self.ssh_connecting = None;
+                self.settings_notice = Some(error.to_string());
+                cx.notify();
+                return;
+            }
+        };
+        let task = cx.spawn_in(window, async move |this, cx| {
+            if let Ok(result) = receiver.recv_async().await {
+                let _ = this.update_in(cx, |this, window, cx| match result {
+                    Ok(spec) => this.create_ssh_tab(host_id, spec, window, cx),
+                    Err(error) => {
+                        this.ssh_connecting = None;
+                        this.ssh_status.insert(host_id, ConnectionStatus::Failed);
+                        this.settings_notice = Some(error.to_string());
+                        cx.notify();
+                    }
+                });
+            }
+        });
+        self._tasks.push(task);
+    }
+
+    fn save_ssh_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
+        let label = self.ssh_label.read(cx).value().trim().to_owned();
+        let hostname = self.ssh_hostname.read(cx).value().trim().to_owned();
+        let username = self.ssh_username.read(cx).value().trim().to_owned();
+        let draft = SshHostDraft {
+            label,
+            hostname,
+            username,
+            port: 22,
+            ..SshHostDraft::default()
+        };
+        let receiver = match self.services.ssh.save_host(draft) {
+            Ok(receiver) => receiver,
+            Err(error) => {
+                self.settings_notice = Some(error.to_string());
+                cx.notify();
+                return;
+            }
+        };
+        let task = cx.spawn_in(window, async move |this, cx| {
+            if let Ok(result) = receiver.recv_async().await {
+                let _ = this.update_in(cx, |this, window, cx| match result {
+                    Ok(host) => {
+                        this.ssh_form_open = false;
+                        this.ssh_hosts.retain(|item| item.id != host.id);
+                        this.ssh_hosts.push(host.clone());
+                        this.ssh_hosts.sort_by(|left, right| left.label.cmp(&right.label));
+                        clear_input(&this.ssh_label, window, cx);
+                        clear_input(&this.ssh_hostname, window, cx);
+                        clear_input(&this.ssh_username, window, cx);
+                        this.settings_notice = Some("SSH host saved locally.".to_owned());
+                        cx.notify();
+                    }
+                    Err(error) => {
+                        this.settings_notice = Some(error.to_string());
+                        cx.notify();
+                    }
+                });
+            }
+        });
+        self._tasks.push(task);
+    }
+
+    fn import_ssh_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
+        let path = std::env::var_os("HOME")
+            .map(PathBuf::from)
+            .unwrap_or_else(|| PathBuf::from("."))
+            .join(".ssh/config");
+        let receiver = match self.services.ssh.import_ssh_config(path) {
+            Ok(receiver) => receiver,
+            Err(error) => {
+                self.settings_notice = Some(error.to_string());
+                cx.notify();
+                return;
+            }
+        };
+        let task = cx.spawn_in(window, async move |this, cx| {
+            if let Ok(result) = receiver.recv_async().await {
+                let _ = this.update_in(cx, |this, _, cx| {
+                    this.settings_notice = Some(match result {
+                        Ok(0) => "No new concrete aliases were found in ~/.ssh/config.".to_owned(),
+                        Ok(count) => format!("Imported {count} SSH config aliases."),
+                        Err(error) => error.to_string(),
+                    });
+                    cx.notify();
+                });
+            }
+        });
+        self._tasks.push(task);
+    }
+
+    fn answer_ssh_prompt(
+        &mut self,
+        accepted: bool,
+        window: &mut Window,
+        cx: &mut Context<Self>,
+    ) {
+        let Some(prompt) = self.ssh_auth_prompt.take() else {
+            return;
+        };
+        let response = if accepted {
+            if prompt.kind == AuthPromptKind::HostKeyConfirmation {
+                Some("yes".to_owned())
+            } else {
+                Some(self.ssh_auth_response.read(cx).value().to_string())
+            }
+        } else {
+            None
+        };
+        let _ = self.services.ssh.respond_to_prompt(
+            prompt.id,
+            response,
+            self.ssh_remember_password && prompt.kind == AuthPromptKind::Password,
+        );
+        clear_input(&self.ssh_auth_response, window, cx);
+        self.ssh_remember_password = false;
+        cx.notify();
+    }
+
+    fn browse_remote_home(
+        &mut self,
+        host_id: SshHostId,
+        window: &mut Window,
+        cx: &mut Context<Self>,
+    ) {
+        self.browse_remote_path(host_id, RemotePath::home(), window, cx);
+    }
+
+    fn browse_remote_path(
+        &mut self,
+        host_id: SshHostId,
+        path: RemotePath,
+        window: &mut Window,
+        cx: &mut Context<Self>,
+    ) {
+        let receiver = match self.services.ssh.list_directory(host_id, path.clone()) {
+            Ok(receiver) => receiver,
+            Err(error) => {
+                self.settings_notice = Some(error.to_string());
+                cx.notify();
+                return;
+            }
+        };
+        self.remote_browser_host = Some(host_id);
+        self.remote_browser_path = Some(path);
+        let task = cx.spawn_in(window, async move |this, cx| {
+            if let Ok(Err(error)) = receiver.recv_async().await {
+                let _ = this.update_in(cx, |this, _, cx| {
+                    this.settings_notice = Some(error.to_string());
+                    cx.notify();
+                });
+            }
+        });
+        self._tasks.push(task);
+    }
+
+    fn download_remote_file(
+        &mut self,
+        host_id: SshHostId,
+        remote_path: RemotePath,
+        file_name: String,
+        cx: &mut Context<Self>,
+    ) {
+        let downloads = std::env::var_os("HOME")
+            .map(PathBuf::from)
+            .unwrap_or_else(|| PathBuf::from("."))
+            .join("Downloads");
+        let local_path = downloads.join(file_name);
+        match self
+            .services
+            .ssh
+            .start_transfer(TransferRequest::download(host_id, remote_path, local_path.clone()))
+        {
+            Ok(_) => {
+                self.settings_notice = Some(format!(
+                    "Download queued for {}.",
+                    local_path.display()
+                ));
+            }
+            Err(error) => self.settings_notice = Some(error.to_string()),
+        }
+        cx.notify();
+    }
+
+    fn upload_to_active_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
+        let Some(host_id) = self
+            .tabs
+            .get(self.active_tab)
+            .and_then(|tab| tab.ssh_host_id)
+        else {
+            self.settings_notice = Some("Open an SSH tab before uploading a file.".to_owned());
+            cx.notify();
+            return;
+        };
+        let (sender, receiver) = flume::bounded(1);
+        std::thread::Builder::new()
+            .name("nexus-file-dialog".to_owned())
+            .spawn(move || {
+                let selected = choose_local_file();
+                let _ = sender.send(selected);
+            })
+            .ok();
+        let task = cx.spawn_in(window, async move |this, cx| {
+            if let Ok(Some(local_path)) = receiver.recv_async().await {
+                let _ = this.update_in(cx, |this, _, cx| {
+                    let file_name = local_path
+                        .file_name()
+                        .map(|value| value.to_string_lossy().into_owned())
+                        .unwrap_or_else(|| "upload".to_owned());
+                    let destination_directory = if this.remote_browser_host == Some(host_id) {
+                        this.remote_browser_path
+                            .clone()
+                            .unwrap_or_else(RemotePath::home)
+                    } else {
+                        RemotePath::home()
+                    };
+                    let remote_path = destination_directory.join(&file_name);
+                    match remote_path.and_then(|remote_path| {
+                        this.services
+                            .ssh
+                            .start_transfer(TransferRequest::upload(
+                                host_id,
+                                local_path,
+                                remote_path,
+                            ))
+                            .map_err(|error| error.to_string())
+                    }) {
+                        Ok(_) => {
+                            this.settings_notice = Some(
+                                format!("Upload queued for {destination_directory}."),
+                            );
+                        }
+                        Err(error) => this.settings_notice = Some(error),
+                    }
+                    cx.notify();
+                });
+            }
+        });
+        self._tasks.push(task);
+    }
+
+    fn handle_ssh_event(
+        &mut self,
+        event: SshEvent,
+        window: &mut Window,
+        cx: &mut Context<Self>,
+    ) {
+        match event {
+            SshEvent::HostsChanged(hosts) => self.ssh_hosts = hosts,
+            SshEvent::ConnectionStatus {
+                host_id,
+                status,
+                detail,
+                ..
+            } => {
+                self.ssh_status.insert(host_id, status);
+                if let Some(detail) = detail {
+                    self.settings_notice = Some(detail);
+                }
+            }
+            SshEvent::AuthenticationPrompt(prompt) => {
+                self.ssh_auth_prompt = Some(prompt);
+                self.ssh_auth_response
+                    .update(cx, |input, cx| input.focus(window, cx));
+            }
+            SshEvent::AuthenticationCancelled { host_id } => {
+                self.ssh_status.insert(host_id, ConnectionStatus::Failed);
+            }
+            SshEvent::RemoteDirectory {
+                host_id,
+                path,
+                entries,
+            } => {
+                self.remote_browser_host = Some(host_id);
+                self.remote_browser_path = Some(path);
+                self.remote_entries = entries;
+            }
+            SshEvent::TransferUpdated(snapshot) => {
+                self.transfers.insert(snapshot.id, snapshot);
+            }
+            SshEvent::ForwardStatus { detail, .. } => {
+                if let Some(detail) = detail {
+                    self.settings_notice = Some(detail);
+                }
+            }
+            SshEvent::Warning(message) => self.settings_notice = Some(message),
+        }
+    }
+
     fn new_tab_action(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
         let index = self.tabs.len();
         self.create_tab(index, false, window, cx);
@@ -128,31 +568,28 @@
     }
 
     fn request_close_active(&mut self, cx: &mut Context<Self>) {
-        let Some(tab) = self.tabs.get(self.active_tab) else {
+        self.request_close_at(self.active_tab, cx);
+    }
+
+    fn request_close_at(&mut self, index: usize, cx: &mut Context<Self>) {
+        let Some(tab) = self.tabs.get(index) else {
             return;
         };
-        if tab.pane.read(cx).has_running_job() {
-            self.close_confirmation = Some(self.active_tab);
+        if tab.pane.read(cx).requires_close_confirmation() {
+            self.close_confirmation = Some(index);
             cx.notify();
             return;
         }
-        self.close_tab_at(self.active_tab, cx);
+        self.close_tab_at(index, cx);
     }
 
     fn close_tab_at(&mut self, index: usize, cx: &mut Context<Self>) {
         if self.tabs.is_empty() || index >= self.tabs.len() {
             return;
         }
-        if self.tabs.len() == 1 {
-            self.settings_notice = Some(
-                "The last tab stays open. Close the application window to terminate it.".to_owned(),
-            );
-            self.close_confirmation = None;
-            cx.notify();
-            return;
-        }
         let tab = self.tabs.remove(index);
         let title = tab.pane.read(cx).title();
+        tab.pane.update(cx, |pane, _| pane.terminate_session());
         self.recently_closed.push_front(ClosedTab {
             title,
             pinned: tab.pinned,
@@ -432,6 +869,479 @@
             Err(error) => format!("Settings were rejected: {error}"),
         });
         cx.notify();
+    }
+
+    fn render_ssh_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
+        let query = self.ssh_filter.read(cx).value().to_lowercase();
+        let hosts = self
+            .ssh_hosts
+            .iter()
+            .filter(|host| {
+                query.is_empty()
+                    || host.label.to_lowercase().contains(&query)
+                    || host.display_address().to_lowercase().contains(&query)
+                    || host.tags.iter().any(|tag| tag.to_lowercase().contains(&query))
+            })
+            .cloned()
+            .collect::<Vec<_>>();
+        let remote_entries = self.remote_entries.clone();
+        let remote_path = self.remote_browser_path.clone();
+        let remote_browser_host = self.remote_browser_host;
+        let active_is_remote = self
+            .tabs
+            .get(self.active_tab)
+            .is_some_and(|tab| tab.ssh_host_id.is_some());
+        let transfers = self
+            .transfers
+            .values()
+            .cloned()
+            .collect::<Vec<_>>();
+
+        div()
+            .flex()
+            .flex_col()
+            .w(px(310.0))
+            .min_h_0()
+            .border_r_1()
+            .border_color(Palette::border())
+            .bg(Palette::surface_muted())
+            .child(
+                div()
+                    .flex()
+                    .items_center()
+                    .justify_between()
+                    .px_3()
+                    .py_3()
+                    .child(
+                        div()
+                            .text_size(px(12.5))
+                            .text_color(Palette::foreground())
+                            .child("SSH Manager"),
+                    )
+                    .child(
+                        div()
+                            .id("close-ssh-panel")
+                            .cursor_pointer()
+                            .rounded_md()
+                            .px_2()
+                            .py_1()
+                            .text_color(Palette::muted())
+                            .hover(|this| this.bg(Palette::surface_raised()))
+                            .child("×")
+                            .on_click(cx.listener(|this, _, _, cx| {
+                                this.ssh_panel_open = false;
+                                cx.notify();
+                            })),
+                    ),
+            )
+            .child(
+                div()
+                    .mx_3()
+                    .rounded_md()
+                    .border_1()
+                    .border_color(Palette::border())
+                    .bg(Palette::background())
+                    .px_2()
+                    .py_1()
+                    .child(Input::new(&self.ssh_filter).appearance(false)),
+            )
+            .child(
+                div()
+                    .flex()
+                    .items_center()
+                    .gap_2()
+                    .px_3()
+                    .py_3()
+                    .child(sidebar_button(
+                        "add-ssh-host",
+                        if self.ssh_form_open { "Cancel" } else { "+ Host" },
+                        cx.listener(|this, _, _, cx| {
+                            this.ssh_form_open = !this.ssh_form_open;
+                            cx.notify();
+                        }),
+                    ))
+                    .child(sidebar_button(
+                        "import-ssh-config",
+                        "Import config",
+                        cx.listener(|this, _, window, cx| {
+                            this.import_ssh_config(window, cx);
+                        }),
+                    ))
+                    .when(active_is_remote, |this| {
+                        this.child(sidebar_button(
+                            "upload-active-ssh",
+                            "Upload…",
+                            cx.listener(|this, _, window, cx| {
+                                this.upload_to_active_host(window, cx);
+                            }),
+                        ))
+                    }),
+            )
+            .when(self.ssh_form_open, |this| {
+                this.child(
+                    div()
+                        .mx_3()
+                        .mb_3()
+                        .rounded_lg()
+                        .border_1()
+                        .border_color(Palette::border())
+                        .bg(Palette::background())
+                        .p_3()
+                        .flex()
+                        .flex_col()
+                        .gap_2()
+                        .child(form_input("Label", &self.ssh_label))
+                        .child(form_input("Hostname", &self.ssh_hostname))
+                        .child(form_input("Username", &self.ssh_username))
+                        .child(
+                            div()
+                                .flex()
+                                .justify_end()
+                                .child(sidebar_button(
+                                    "save-ssh-host",
+                                    "Save host",
+                                    cx.listener(|this, _, window, cx| {
+                                        this.save_ssh_host(window, cx);
+                                    }),
+                                )),
+                        ),
+                )
+            })
+            .child(
+                div()
+                    .flex_1()
+                    .min_h_0()
+                    .overflow_y_scroll()
+                    .when_some(remote_path, |this, path| {
+                        this.child(
+                            div()
+                                .px_3()
+                                .pb_2()
+                                .child(
+                                    div()
+                                        .flex()
+                                        .items_center()
+                                        .justify_between()
+                                        .child(
+                                            div()
+                                                .flex()
+                                                .items_center()
+                                                .gap_2()
+                                                .when_some(path.parent(), |this, parent| {
+                                                    this.child(
+                                                        div()
+                                                            .id("remote-parent")
+                                                            .cursor_pointer()
+                                                            .text_size(px(10.0))
+                                                            .text_color(Palette::accent())
+                                                            .child("Up")
+                                                            .on_click(cx.listener(move |this, _, window, cx| {
+                                                                if let Some(host_id) = remote_browser_host {
+                                                                    this.browse_remote_path(
+                                                                        host_id,
+                                                                        parent.clone(),
+                                                                        window,
+                                                                        cx,
+                                                                    );
+                                                                }
+                                                            })),
+                                                    )
+                                                })
+                                                .child(
+                                                    div()
+                                                        .text_size(px(10.5))
+                                                        .text_color(Palette::muted())
+                                                        .child(format!("Remote · {path}")),
+                                                ),
+                                        )
+                                        .child(
+                                            div()
+                                                .id("close-remote-browser")
+                                                .cursor_pointer()
+                                                .text_size(px(10.0))
+                                                .text_color(Palette::accent())
+                                                .child("Hosts")
+                                                .on_click(cx.listener(|this, _, _, cx| {
+                                                    this.remote_browser_host = None;
+                                                    this.remote_browser_path = None;
+                                                    this.remote_entries.clear();
+                                                    cx.notify();
+                                                })),
+                                        ),
+                                )
+                                .children(remote_entries.into_iter().enumerate().map(
+                                    |(index, entry)| {
+                                        let kind = entry.kind;
+                                        let operable = entry.operable;
+                                        let entry_path = entry.path.clone();
+                                        let entry_name = entry.name.clone();
+                                        let icon = match kind {
+                                            nexus_ssh::RemoteFileKind::Directory => "▸",
+                                            nexus_ssh::RemoteFileKind::Symlink => "↗",
+                                            nexus_ssh::RemoteFileKind::File => "▤",
+                                            nexus_ssh::RemoteFileKind::Other => "·",
+                                        };
+                                        div()
+                                            .id(("remote-entry", index))
+                                            .flex()
+                                            .items_center()
+                                            .gap_2()
+                                            .rounded_md()
+                                            .px_2()
+                                            .py_2()
+                                            .when(operable, |this| this.cursor_pointer())
+                                            .text_size(px(10.5))
+                                            .text_color(if operable {
+                                                Palette::foreground()
+                                            } else {
+                                                Palette::faint()
+                                            })
+                                            .hover(|this| this.bg(Palette::surface()))
+                                            .child(icon)
+                                            .child(entry.name)
+                                            .on_click(cx.listener(move |this, _, window, cx| {
+                                                if !operable {
+                                                    this.settings_notice = Some(
+                                                        "This remote filename is not valid UTF-8; the MVP shows it read-only to avoid addressing the wrong byte path."
+                                                            .to_owned(),
+                                                    );
+                                                    cx.notify();
+                                                    return;
+                                                }
+                                                if let Some(host_id) = remote_browser_host {
+                                                    if kind == nexus_ssh::RemoteFileKind::Directory {
+                                                        this.browse_remote_path(
+                                                            host_id,
+                                                            entry_path.clone(),
+                                                            window,
+                                                            cx,
+                                                        );
+                                                    } else if kind == nexus_ssh::RemoteFileKind::File {
+                                                        this.download_remote_file(
+                                                            host_id,
+                                                            entry_path.clone(),
+                                                            entry_name.clone(),
+                                                            cx,
+                                                        );
+                                                    }
+                                                }
+                                            }))
+                                    },
+                                )),
+                        )
+                    })
+                    .when(self.remote_browser_path.is_none(), |this| {
+                        this.children(hosts.into_iter().enumerate().map(|(index, host)| {
+                            let host_id = host.id;
+                            let status = self
+                                .ssh_status
+                                .get(&host_id)
+                                .copied()
+                                .unwrap_or(ConnectionStatus::Offline);
+                            let connecting = self.ssh_connecting == Some(host_id);
+                            div()
+                                .id(("ssh-host", index))
+                                .mx_2()
+                                .mb_1()
+                                .rounded_md()
+                                .px_3()
+                                .py_2()
+                                .hover(|this| this.bg(Palette::surface()))
+                                .child(
+                                    div()
+                                        .flex()
+                                        .items_center()
+                                        .justify_between()
+                                        .child(
+                                            div()
+                                                .flex()
+                                                .flex_col()
+                                                .min_w_0()
+                                                .child(
+                                                    div()
+                                                        .text_size(px(11.0))
+                                                        .text_color(Palette::foreground())
+                                                        .child(host.label.clone()),
+                                                )
+                                                .child(
+                                                    div()
+                                                        .text_size(px(9.5))
+                                                        .text_color(Palette::faint())
+                                                        .child(host.display_address()),
+                                                ),
+                                        )
+                                        .child(
+                                            div()
+                                                .text_size(px(9.0))
+                                                .text_color(status_color(status))
+                                                .child(if connecting {
+                                                    "connecting"
+                                                } else {
+                                                    connection_status_label(status)
+                                                }),
+                                        ),
+                                )
+                                .child(
+                                    div()
+                                        .mt_2()
+                                        .flex()
+                                        .gap_2()
+                                        .child(sidebar_button(
+                                            ("connect-ssh-host", index),
+                                            "Open",
+                                            cx.listener(move |this, _, window, cx| {
+                                                this.connect_ssh_host(host_id, window, cx);
+                                            }),
+                                        ))
+                                        .when(status == ConnectionStatus::Connected, |this| {
+                                            this.child(sidebar_button(
+                                                ("browse-ssh-host", index),
+                                                "Files",
+                                                cx.listener(move |this, _, window, cx| {
+                                                    this.browse_remote_home(host_id, window, cx);
+                                                }),
+                                            ))
+                                        }),
+                                )
+                        }))
+                    }),
+            )
+            .when(!transfers.is_empty(), |this| {
+                this.child(
+                    div()
+                        .border_t_1()
+                        .border_color(Palette::border())
+                        .px_3()
+                        .py_2()
+                        .child(
+                            div()
+                                .mb_1()
+                                .text_size(px(10.0))
+                                .text_color(Palette::muted())
+                                .child("Transfers"),
+                        )
+                        .children(transfers.into_iter().take(4).map(|transfer| {
+                            let percent = transfer.bytes_total.map_or_else(
+                                || format_bytes(transfer.bytes_done),
+                                |total| {
+                                    format!(
+                                        "{} / {}",
+                                        format_bytes(transfer.bytes_done),
+                                        format_bytes(total)
+                                    )
+                                },
+                            );
+                            div()
+                                .flex()
+                                .items_center()
+                                .justify_between()
+                                .py_1()
+                                .text_size(px(9.5))
+                                .text_color(Palette::muted())
+                                .child(
+                                    transfer
+                                        .local_path
+                                        .file_name()
+                                        .map(|value| value.to_string_lossy().into_owned())
+                                        .unwrap_or_else(|| "transfer".to_owned()),
+                                )
+                                .child(percent)
+                        })),
+                )
+            })
+    }
+
+    fn render_ssh_auth_prompt(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
+        let prompt = self.ssh_auth_prompt.clone().expect("prompt checked by caller");
+        let secret = prompt.kind.is_secret();
+        div()
+            .absolute()
+            .inset_0()
+            .flex()
+            .items_center()
+            .justify_center()
+            .bg(gpui::rgba(0x000000aa))
+            .child(
+                div()
+                    .w(px(470.0))
+                    .rounded_lg()
+                    .border_1()
+                    .border_color(Palette::border())
+                    .bg(Palette::surface_raised())
+                    .p_5()
+                    .child(
+                        div()
+                            .text_size(px(14.0))
+                            .text_color(Palette::foreground())
+                            .child(auth_prompt_title(prompt.kind)),
+                    )
+                    .child(
+                        div()
+                            .mt_2()
+                            .text_size(px(10.5))
+                            .text_color(Palette::muted())
+                            .child(prompt.message),
+                    )
+                    .when(prompt.kind != AuthPromptKind::HostKeyConfirmation, |this| {
+                        this.child(
+                            div()
+                                .mt_4()
+                                .rounded_md()
+                                .border_1()
+                                .border_color(Palette::border())
+                                .bg(Palette::background())
+                                .px_3()
+                                .py_2()
+                                .child(Input::new(&self.ssh_auth_response).appearance(false)),
+                        )
+                    })
+                    .when(secret && prompt.kind == AuthPromptKind::Password, |this| {
+                        this.child(
+                            div()
+                                .id("remember-ssh-password")
+                                .mt_3()
+                                .cursor_pointer()
+                                .text_size(px(10.5))
+                                .text_color(Palette::muted())
+                                .child(if self.ssh_remember_password {
+                                    "☑ Remember in system keychain"
+                                } else {
+                                    "☐ Remember in system keychain"
+                                })
+                                .on_click(cx.listener(|this, _, _, cx| {
+                                    this.ssh_remember_password = !this.ssh_remember_password;
+                                    cx.notify();
+                                })),
+                        )
+                    })
+                    .child(
+                        div()
+                            .mt_5()
+                            .flex()
+                            .justify_end()
+                            .gap_2()
+                            .child(dialog_button(
+                                "cancel-ssh-auth",
+                                "Cancel",
+                                false,
+                                cx.listener(|this, _, window, cx| {
+                                    this.answer_ssh_prompt(false, window, cx);
+                                }),
+                            ))
+                            .child(dialog_button(
+                                "confirm-ssh-auth",
+                                if prompt.kind == AuthPromptKind::HostKeyConfirmation {
+                                    "Trust and connect"
+                                } else {
+                                    "Continue"
+                                },
+                                false,
+                                cx.listener(|this, _, window, cx| {
+                                    this.answer_ssh_prompt(true, window, cx);
+                                }),
+                            )),
+                    ),
+            )
     }
 
     fn render_top_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
@@ -480,6 +1390,7 @@
                 let running = pane.has_running_job();
                 let failed = pane.last_exit_failed();
                 let unread = pane.unread_output();
+                let remote = tab.ssh_host_id.is_some();
                 let status_color = match status {
                     SessionStatus::Ready if failed => Palette::danger(),
                     SessionStatus::Ready => Palette::success(),
@@ -492,12 +1403,9 @@
                     .id(SharedString::from(tab.id.to_string()))
                     .flex()
                     .items_center()
-                    .justify_center()
-                    .gap_2()
                     .min_w(px(176.0))
                     .max_w(px(280.0))
-                    .px_3()
-                    .cursor_pointer()
+                    .h_full()
                     .text_size(px(11.0))
                     .text_color(if selected {
                         Palette::foreground()
@@ -511,32 +1419,67 @@
                     })
                     .border_r_1()
                     .border_color(Palette::border())
-                    .hover(|this| this.bg(Palette::surface_raised()))
-                    .when(tab.pinned, |this| this.child("⌖"))
-                    .child(div().size(px(6.0)).rounded_full().bg(status_color))
-                    .child(div().flex().flex_col().min_w_0().child(title).when_some(
-                        branch,
-                        |this, branch| {
-                            this.child(
-                                div()
-                                    .text_size(px(8.5))
-                                    .text_color(Palette::faint())
-                                    .child(branch),
-                            )
-                        },
-                    ))
-                    .when(running, |this| this.child("◌"))
-                    .when(draft, |this| this.child("✎"))
-                    .when(unread, |this| {
-                        this.child(div().size(px(5.0)).rounded_full().bg(Palette::accent()))
-                    })
-                    .on_click(cx.listener(move |this, _, window, cx| {
-                        this.active_tab = index;
-                        this.screen = WorkspaceScreen::Terminal;
-                        this.menu_open = false;
-                        this.focus_active(window, cx);
-                        cx.notify();
-                    }))
+                    .child(
+                        div()
+                            .id(("select-tab", index))
+                            .flex()
+                            .flex_1()
+                            .min_w_0()
+                            .h_full()
+                            .items_center()
+                            .justify_center()
+                            .gap_2()
+                            .px_2()
+                            .cursor_pointer()
+                            .hover(|this| this.bg(Palette::surface_raised()))
+                            .when(tab.pinned, |this| this.child("⌖"))
+                            .when(remote, |this| this.child("⌁"))
+                            .child(div().size(px(6.0)).rounded_full().bg(status_color))
+                            .child(div().flex().flex_col().min_w_0().child(title).when_some(
+                                branch,
+                                |this, branch| {
+                                    this.child(
+                                        div()
+                                            .text_size(px(8.5))
+                                            .text_color(Palette::faint())
+                                            .child(branch),
+                                    )
+                                },
+                            ))
+                            .when(running, |this| this.child("◌"))
+                            .when(draft, |this| this.child("✎"))
+                            .when(unread, |this| {
+                                this.child(div().size(px(5.0)).rounded_full().bg(Palette::accent()))
+                            })
+                            .on_click(cx.listener(move |this, _, window, cx| {
+                                this.active_tab = index;
+                                this.screen = WorkspaceScreen::Terminal;
+                                this.menu_open = false;
+                                this.focus_active(window, cx);
+                                cx.notify();
+                            })),
+                    )
+                    .child(
+                        div()
+                            .id(("close-tab-button", index))
+                            .flex()
+                            .items_center()
+                            .justify_center()
+                            .size(px(22.0))
+                            .mr_1()
+                            .rounded_md()
+                            .cursor_pointer()
+                            .text_size(px(15.0))
+                            .text_color(Palette::faint())
+                            .hover(|this| {
+                                this.bg(Palette::surface_raised())
+                                    .text_color(Palette::foreground())
+                            })
+                            .child("×")
+                            .on_click(cx.listener(move |this, _, _, cx| {
+                                this.request_close_at(index, cx);
+                            })),
+                    )
             }))
             .when(self.screen == WorkspaceScreen::Settings, |this| {
                 this.child(
@@ -572,6 +1515,30 @@
                     })),
             )
             .child(div().flex_1().window_control_area(WindowControlArea::Drag))
+            .child(
+                div()
+                    .id("ssh-manager-toggle")
+                    .flex()
+                    .items_center()
+                    .justify_center()
+                    .w(px(42.0))
+                    .h_full()
+                    .cursor_pointer()
+                    .text_size(px(15.0))
+                    .text_color(if self.ssh_panel_open {
+                        Palette::accent()
+                    } else {
+                        Palette::muted()
+                    })
+                    .hover(|this| this.bg(Palette::surface_raised()))
+                    .child("⌁")
+                    .on_click(cx.listener(|this, _, _, cx| {
+                        this.ssh_panel_open = !this.ssh_panel_open;
+                        this.screen = WorkspaceScreen::Terminal;
+                        this.menu_open = false;
+                        cx.notify();
+                    })),
+            )
             .child(
                 div()
                     .id("workspace-menu")
@@ -1051,6 +2018,7 @@
             .on_action(cx.listener(Self::clear_visual_history))
             .on_action(cx.listener(Self::previous_block))
             .on_action(cx.listener(Self::next_block))
+            .on_action(cx.listener(Self::toggle_ssh_manager_action))
             .flex()
             .flex_col()
             .size_full()
@@ -1058,7 +2026,18 @@
             .text_color(Palette::foreground())
             .child(self.render_top_bar(cx))
             .when(self.screen == WorkspaceScreen::Terminal, |this| {
-                this.when_some(active_pane, |this, pane| this.child(pane))
+                this.child(
+                    div()
+                        .flex()
+                        .flex_1()
+                        .min_h_0()
+                        .when(self.ssh_panel_open, |this| {
+                            this.child(self.render_ssh_panel(cx))
+                        })
+                        .when_some(active_pane, |this, pane| {
+                            this.child(div().flex_1().min_w_0().min_h_0().child(pane))
+                        }),
+                )
             })
             .when(self.screen == WorkspaceScreen::Settings, |this| {
                 this.child(self.render_settings(cx))
@@ -1066,6 +2045,9 @@
             .when(self.menu_open, |this| this.child(self.render_menu(cx)))
             .when(self.close_confirmation.is_some(), |this| {
                 this.child(self.render_close_confirmation(cx))
+            })
+            .when(self.ssh_auth_prompt.is_some(), |this| {
+                this.child(self.render_ssh_auth_prompt(cx))
             })
     }
 }
@@ -1281,3 +2263,131 @@
         .on_click(listener)
 }
 
+
+fn sidebar_button(
+    id: impl Into<gpui::ElementId>,
+    label: &'static str,
+    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
+) -> impl IntoElement {
+    div()
+        .id(id)
+        .rounded_md()
+        .border_1()
+        .border_color(Palette::border())
+        .bg(Palette::surface())
+        .px_3()
+        .py_1()
+        .cursor_pointer()
+        .text_size(px(9.5))
+        .text_color(Palette::muted())
+        .hover(|this| {
+            this.bg(Palette::surface_raised())
+                .text_color(Palette::foreground())
+        })
+        .child(label)
+        .on_click(listener)
+}
+
+fn form_input(label: &'static str, input: &Entity<InputState>) -> impl IntoElement {
+    div()
+        .flex()
+        .flex_col()
+        .gap_1()
+        .child(
+            div()
+                .text_size(px(9.5))
+                .text_color(Palette::faint())
+                .child(label),
+        )
+        .child(
+            div()
+                .rounded_md()
+                .border_1()
+                .border_color(Palette::border())
+                .bg(Palette::surface_muted())
+                .px_2()
+                .py_1()
+                .child(Input::new(input).appearance(false)),
+        )
+}
+
+fn clear_input(input: &Entity<InputState>, window: &mut Window, cx: &mut gpui::App) {
+    input.update(cx, |input, cx| {
+        input.set_value(String::new(), window, cx);
+    });
+}
+
+fn connection_status_label(status: ConnectionStatus) -> &'static str {
+    match status {
+        ConnectionStatus::Offline => "offline",
+        ConnectionStatus::Resolving => "resolving",
+        ConnectionStatus::TrustRequired => "trust required",
+        ConnectionStatus::Authenticating => "authenticating",
+        ConnectionStatus::Connected => "connected",
+        ConnectionStatus::Degraded => "degraded",
+        ConnectionStatus::Reconnecting => "reconnecting",
+        ConnectionStatus::Failed => "failed",
+        ConnectionStatus::Closing => "closing",
+    }
+}
+
+fn status_color(status: ConnectionStatus) -> gpui::Rgba {
+    match status {
+        ConnectionStatus::Connected => Palette::success(),
+        ConnectionStatus::Resolving
+        | ConnectionStatus::Authenticating
+        | ConnectionStatus::Reconnecting => Palette::warning(),
+        ConnectionStatus::TrustRequired => Palette::accent(),
+        ConnectionStatus::Degraded | ConnectionStatus::Failed => Palette::danger(),
+        ConnectionStatus::Offline | ConnectionStatus::Closing => Palette::faint(),
+    }
+}
+
+fn auth_prompt_title(kind: AuthPromptKind) -> &'static str {
+    match kind {
+        AuthPromptKind::Password => "SSH password",
+        AuthPromptKind::Passphrase => "Private-key passphrase",
+        AuthPromptKind::OneTimeCode => "One-time authentication code",
+        AuthPromptKind::HostKeyConfirmation => "Verify SSH host key",
+        AuthPromptKind::SecurityKeyTouch => "Touch security key",
+        AuthPromptKind::Other => "SSH authentication",
+    }
+}
+
+fn choose_local_file() -> Option<PathBuf> {
+    #[cfg(target_os = "macos")]
+    {
+        let output = std::process::Command::new("/usr/bin/osascript")
+            .args([
+                "-e",
+                r#"POSIX path of (choose file with prompt "Choose a file to upload")"#,
+            ])
+            .output()
+            .ok()?;
+        if !output.status.success() {
+            return None;
+        }
+        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
+        (!path.is_empty()).then(|| PathBuf::from(path))
+    }
+    #[cfg(not(target_os = "macos"))]
+    {
+        None
+    }
+}
+
+fn format_bytes(bytes: u64) -> String {
+    const KIB: f64 = 1024.0;
+    const MIB: f64 = KIB * 1024.0;
+    const GIB: f64 = MIB * 1024.0;
+    let bytes = bytes as f64;
+    if bytes >= GIB {
+        format!("{:.1} GiB", bytes / GIB)
+    } else if bytes >= MIB {
+        format!("{:.1} MiB", bytes / MIB)
+    } else if bytes >= KIB {
+        format!("{:.1} KiB", bytes / KIB)
+    } else {
+        format!("{} B", bytes as u64)
+    }
+}
````

**Изменения в файле: `crates/nexus-app/Cargo.toml`**

````diff
--- crates/nexus-app/Cargo.toml
+++ crates/nexus-app/Cargo.toml
@@ -14,6 +14,7 @@
 gpui.workspace = true
 gpui-component.workspace = true
 nexus-ui = { path = "../nexus-ui" }
+nexus-ssh = { path = "../nexus-ssh" }
 tracing.workspace = true
 tracing-subscriber.workspace = true
 
````

**Изменения в файле: `crates/nexus-app/src/main.rs`**

````diff
--- crates/nexus-app/src/main.rs
+++ crates/nexus-app/src/main.rs
@@ -4,6 +4,9 @@
 use tracing_subscriber::EnvFilter;
 
 fn main() -> anyhow::Result<()> {
+    if nexus_ssh::maybe_run_askpass_helper() {
+        return Ok(());
+    }
     init_tracing();
 
     Application::new().run(move |cx: &mut App| {
@@ -32,7 +35,7 @@
 
 fn init_tracing() {
     let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
-        EnvFilter::new("nexus_app=info,nexus_session=info,nexus_terminal=info,nexus_ui=info")
+        EnvFilter::new("nexus_app=info,nexus_session=info,nexus_terminal=info,nexus_ssh=info,nexus_ui=info")
     });
     let _ = tracing_subscriber::fmt()
         .with_env_filter(filter)
````

# 3. Проверки, документация и описание результата


**Изменения в файле: `fuzz/fuzz_targets/projection_bytes.rs`**

````diff
--- fuzz/fuzz_targets/projection_bytes.rs
+++ fuzz/fuzz_targets/projection_bytes.rs
@@ -1,10 +1,10 @@
 #![no_main]
 use libfuzzer_sys::fuzz_target;
-use nexus_domain::PaneId;
+use nexus_domain::{PaneId, SessionId};
 use nexus_terminal::ProjectionEngine;
 
 fuzz_target!(|data: &[u8]| {
-    let mut engine = ProjectionEngine::new(PaneId::new(), 2_000);
+    let mut engine = ProjectionEngine::with_defaults(SessionId::new(), PaneId::new(), 2_000);
     engine.advance(data);
     let _ = engine.snapshot();
 });
````

**Изменения в файле: `README.md`**

````diff
--- README.md
+++ README.md
@@ -21,10 +21,13 @@
 - native `Ctrl+R` history, `Ctrl+T` filesystem navigation and `Ctrl+Space` completion overlays;
 - typed completion providers, replacement ranges, deterministic merge/dedup/ranking, generation checks and cancellation;
 - ghost suggestions, conservative syntax decoration, safe path validation and Git context;
-- tab draft/overlay isolation, pin/reorder/duplicate/reopen metadata and running/failure/unread indicators;
+- tab draft/overlay isolation, pin/reorder/duplicate/reopen metadata, explicit close controls and running/failure/unread indicators;
+- session-local zsh/Bash integration bootstrap, so native prompt and semantic blocks work without modifying the user's rc files;
+- system-OpenSSH connection broker with reusable ControlMaster sessions, native askpass routing and host-key confirmation;
+- saved SSH hosts, classic/enhanced remote pane metadata, structured SFTP directory listing, bounded transfer queues and port forwarding;
 - configuration, theme tokens, accessibility roles, CI, packaging, fuzz targets and stress fixtures.
 
-The optional shell-completion sidecar is deliberately disabled and not required for the enhanced release. Deep remote-shell semantics, output persistence, AI, split panes, image protocols and plugin runtimes remain outside the approved scope.
+The optional shell-completion sidecar remains disabled. Cloud sync, team vaults, proprietary SSH cryptography, transparent restoration of remote processes, output persistence, AI, split panes, image protocols and plugin runtimes remain outside the approved scope.
 
 ## Platform and toolchain
 
````

**Изменения в файле: `docs/adr/0016-session-local-shell-integration.md`**

````diff
--- /dev/null
+++ docs/adr/0016-session-local-shell-integration.md
@@ -0,0 +1,26 @@
+# ADR-0016: Session-local shell integration bootstrap
+
+## Status
+
+Accepted for the block-terminal release.
+
+## Context
+
+The native composer and semantic block lifecycle require trusted OSC 133/OSC 7 markers. A separately installed rc-file hook left a fresh Nexus installation in `ClassicTerminalFallback`, which made the application look like an ordinary terminal and kept the prompt inside the terminal grid.
+
+Mutating `.zshrc` or `.bashrc` automatically is not acceptable. It is invasive, difficult to recover from, and can conflict with shell frameworks.
+
+## Decision
+
+Local zsh and Bash sessions use a temporary, session-scoped bootstrap directory:
+
+- zsh receives a temporary `ZDOTDIR` containing `.zshenv`;
+- the bootstrap sources the user's original `.zshenv`, restores the original `ZDOTDIR`, and sources the bundled Nexus integration before zsh continues its normal startup sequence;
+- Bash receives a temporary `--rcfile` that sources the appropriate user startup files and then the bundled integration;
+- the temporary directory is owned by the session handle and remains alive for the lifetime of the PTY;
+- `persistent` installation remains an explicit user action;
+- unsupported shells and disabled integration fail open to classic terminal mode.
+
+## Consequences
+
+A new local tab can reach `NativePrompt` without modifying user files. Existing shell startup behavior remains authoritative. Bootstrap failure is surfaced as a session spawn error instead of silently presenting a non-functional block UI.
````

**Изменения в файле: `docs/adr/0017-system-openssh-connection-broker.md`**

````diff
--- /dev/null
+++ docs/adr/0017-system-openssh-connection-broker.md
@@ -0,0 +1,30 @@
+# ADR-0017: System OpenSSH connection broker
+
+## Status
+
+Accepted for SSH Manager 1.0 on macOS and Linux.
+
+## Context
+
+Interactive remote terminals, SFTP operations and port forwarding must share one authenticated connection. Re-authenticating every background operation is slow and cannot safely handle password, passphrase or OTP prompts without a UI bridge. Implementing SSH cryptography inside Nexus would materially increase security and compatibility risk.
+
+## Decision
+
+Nexus delegates transport, host configuration, authentication and cryptography to the system OpenSSH client.
+
+A dedicated broker owns ControlMaster processes keyed by all security-relevant connection options. It:
+
+- uses short hashed `ControlPath` sockets under the Nexus data directory;
+- probes OpenSSH and multiplexing capability at runtime;
+- opens terminal channels, SFTP subsystem channels and forwarding clients through the master;
+- routes interactive prompts through a one-shot native askpass Unix socket;
+- keeps `StrictHostKeyChecking` enabled and blocks changed host keys;
+- disables agent forwarding and X11 forwarding unless explicitly configured;
+- uses `BatchMode=yes` for background clients so they cannot wait on hidden prompts;
+- reference-counts connection users independently from terminal panes.
+
+Imported `~/.ssh/config` aliases remain references. Nexus does not attempt to reproduce the full OpenSSH configuration language.
+
+## Consequences
+
+Nexus gains mature OpenSSH behavior without owning protocol cryptography. macOS/Linux multiplexing is a release requirement. Platforms without a compatible ControlMaster implementation require a separate capability strategy rather than silent insecure degradation.
````

**Изменения в файле: `docs/adr/0018-structured-sftp-transfer.md`**

````diff
--- /dev/null
+++ docs/adr/0018-structured-sftp-transfer.md
@@ -0,0 +1,30 @@
+# ADR-0018: Structured SFTP for remote files and Smart Transfer
+
+## Status
+
+Accepted.
+
+## Context
+
+Parsing remote `ls` output is not a safe filesystem API. File names can contain whitespace and control bytes, output varies by locale, metadata is incomplete, and shell quoting creates injection risk. Running `scp` as an opaque process also gives insufficient control over directory listing, progress, cancellation and partial-file handling.
+
+## Decision
+
+The UI name **Smart Transfer** is backed by an SFTP v3 adapter opened through the existing OpenSSH master connection.
+
+The adapter:
+
+- exchanges framed SFTP packets over `ssh -s <target> sftp`;
+- exposes typed directory entries and metadata;
+- never sends remote paths through a shell command;
+- validates paths before operations;
+- uploads to a transfer-specific remote `.nexus-part-*` file and renames only after success;
+- downloads to a local hidden part file and atomically renames after success;
+- handles conflict policy explicitly; `Ask` never overwrites;
+- does not claim resumability until size/content validation is implemented;
+- reports progress through bounded latest-state events;
+- supports cancellation and global/per-host concurrency limits.
+
+## Consequences
+
+Remote file operations are independent of terminal parsing and locale. Partial files cannot be reported as completed. Unsupported or unsafe conflict modes fail explicitly rather than silently overwriting data.
````


---

# 4. Итоговая карта приёмки

После применения diff пользовательский local flow должен выглядеть так:

```text
spawn local shell
→ session-local integration wrapper
→ trusted OSC 633 + paired OSC 133
→ NativePrompt
→ block timeline + bottom composer
→ Enter
→ Submitted/Running block
→ PTY output preserved
→ Completed block
→ next NativePrompt
```

Remote flow:

```text
saved host / imported alias
→ OpenSSH master + native trust/auth
→ reusable connection
├── interactive PTY tab (Classic by default)
├── second PTY tab
├── structured SFTP browser/transfer
└── port forwarding
```

Критическим условием принятия остаётся не визуальное сходство само по себе, а одновременное выполнение трёх инвариантов:

1. PTY/TUI compatibility не ухудшается.
2. Native composer появляется только при доказанном владении prompt.
3. Remote/filesystem/security I/O не выполняется на GPUI thread и не сохраняет секреты в обычном storage.
