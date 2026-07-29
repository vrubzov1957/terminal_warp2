# Дополнение к ТЗ и Architecture Decision Record
## Nexus Terminal — SSH Connection Manager, Remote Sessions, Smart Transfer и Port Forwarding

**Версия документа:** 1.0  
**Статус:** Proposed / Ready for Engineering Review  
**Дата:** 29 июля 2026  
**Базовый документ:** `TZ_ADR_Nexus_Terminal_Block_Architecture_v2.md`, версия 2.0  
**Предыдущее дополнение:** `TZ_ADR_Nexus_Terminal_Ergonomics_Addendum_v1.md`, версия 1.0  
**Исходный ориентир:** `TZ_Addendum_SSH_Manager_SmartSCP.md`  
**Этап применения:** после выполнения и стабилизации базового ТЗ и дополнения по эргономике  
**Приоритетная платформа:** macOS  
**Следующая платформа:** Linux  
**Windows:** отдельный последующий этап после capability spike  
**Основной стек:** Rust, GPUI, `portable-pty`, `alacritty_terminal`, системный OpenSSH, SFTP v3, SQLite/FTS5, OS Keychain  
**Аудитория:** Rust-разработчики, системные инженеры, security engineers, UI-инженеры, QA, Product Manager

---

# 0. Статус и назначение документа

Настоящий документ является третьей частью технического задания Nexus Terminal.

Порядок реализации:

1. Базовое ТЗ:
   - PTY runtime;
   - терминальное ядро;
   - блоки;
   - native input;
   - shell integration;
   - вкладки;
   - alternate screen;
   - renderer и совместимость.

2. Дополнение по эргономике:
   - SQLite history;
   - `Ctrl+R`;
   - `Ctrl+T`;
   - completion;
   - ghost text;
   - syntax/path highlighting;
   - Git context;
   - native overlays.

3. Настоящее дополнение:
   - SSH connection manager;
   - сохранённые hosts/folders/tags;
   - безопасная аутентификация;
   - host-key trust;
   - управляемое connection multiplexing;
   - интерактивные remote sessions;
   - SFTP file browser;
   - Smart Transfer;
   - drag-and-drop;
   - transfer queue;
   - port forwarding;
   - ProxyJump;
   - reconnect;
   - optional remote shell integration.

Документ не заменяет первые два ТЗ. Их архитектурные инварианты сохраняются.

---

## 0.1. Product summary

Nexus получает встроенный SSH-клиент уровня современного connection manager:

- пользователь сохраняет host один раз;
- подключается из боковой панели или quick connect;
- доверяет host key через явный security flow;
- использует `ssh-agent`, identity file, hardware key, password или keyboard-interactive;
- открывает несколько terminal tabs через одно SSH-соединение;
- просматривает remote filesystem;
- загружает и скачивает файлы;
- перетаскивает файлы из Finder;
- видит очередь, скорость, прогресс и ошибки передачи;
- создаёт local/remote/dynamic port forwarding;
- использует bastion/ProxyJump;
- при наличии remote integration получает native input и semantic blocks;
- без remote integration получает полностью совместимый classic terminal mode.

Продукт не реализует собственный SSH transport в первом релизе. Шифрование, negotiation, authentication methods, `ssh_config`, agents, certificates, hardware keys и ProxyJump делегируются системному OpenSSH.

---

## 0.2. Главные изменения относительно исходного SSH-черновика

### 0.2.1. Отдельный SSH master broker

Интерактивная terminal session не должна одновременно быть единственным владельцем master connection.

Принимается схема:

```text
SshConnectionBroker
    └── dedicated OpenSSH master process
           ├── interactive PTY channel 1
           ├── interactive PTY channel 2
           ├── SFTP subsystem channel
           ├── port forwarding
           └── background command channel
```

Это позволяет:

- закрывать terminal tab без разрыва transfer;
- открывать несколько tabs;
- сохранять forwarding;
- управлять idle timeout централизованно;
- не повторять password/OTP;
- не связывать SFTP lifecycle с одним pane.

### 0.2.2. SFTP вместо парсинга `ls`

Удалённый file browser не парсит текст `ls`.

Причины:

- имена файлов могут содержать пробелы, tabs, переносы строк и управляющие байты;
- формат зависит от locale и реализации;
- тип файла нельзя надёжно определять по suffix `/`;
- shell quoting создаёт риск injection;
- metadata теряется;
- resume и random access невозможны.

Remote filesystem реализуется через SFTP protocol.

### 0.2.3. Smart SCP — название UX, SFTP — transport

Название функции в UI может оставаться **Smart SCP**, поскольку оно понятно пользователям.

Внутренняя архитектура:

```text
Smart Transfer UI
    -> Transfer Service
        -> SFTP adapter
            -> OpenSSH master channel
```

Современный `scp` сам использует SFTP по умолчанию. Однако запуск `scp` как внешнего CLI не даёт достаточно структурированного контроля над directory listing, metadata, resume, cancellation и progress.

### 0.2.4. OpenSSH config остаётся source of truth

Для imported host:

- Nexus сохраняет alias/reference;
- фактическое подключение выполняется через `ssh <alias>`;
- effective configuration при необходимости запрашивается через `ssh -G <alias>`;
- Nexus не пытается полностью воспроизвести `Include`, `Match`, canonicalization, `ProxyCommand` и иные правила.

### 0.2.5. Host key verification — обязательная часть MVP

Нельзя считать SSH manager готовым без:

- unknown-host flow;
- fingerprint;
- changed-key hard stop;
- known_hosts integration;
- policy;
- native askpass bridge.

`StrictHostKeyChecking=no/off` запрещён.

### 0.2.6. Remote shell compatibility имеет два режима

1. **Classic Remote** — полностью терминальный passthrough.
2. **Enhanced Remote** — native input и blocks после подтверждённой remote integration.

Nexus не угадывает remote prompt по regex.

### 0.2.7. ControlMaster capability определяется runtime

Документ не делает жёсткого предположения о всех будущих OpenSSH builds и платформах.

Backend выполняет capability probe.

Для macOS/Linux multiplexing является обязательным release criterion.

Windows получает отдельную platform strategy.

---

## 0.3. Архитектурные инварианты

1. UI thread не выполняет network, process, SFTP или keychain I/O.
2. Секреты не сохраняются в SQLite.
3. Private key bytes не импортируются в базу.
4. Unknown host key требует явного решения.
5. Changed host key блокирует подключение.
6. Background operations работают с `BatchMode=yes`.
7. Background operation никогда не открывает скрытый password prompt.
8. Interactive PTY и background SFTP — разные execution paths.
9. SFTP не проходит через terminal parser.
10. Remote filesystem path не строится через shell command.
11. `Ctrl+T` не перехватывается внутри remote TUI.
12. Closing pane не закрывает shared master, если есть другие references.
13. Reconnect не обещает восстановление remote processes.
14. Remote OSC считается недоверенным.
15. Destructive file operation требует подтверждённой target path.
16. Все queues bounded.
17. Все remote operations имеют timeout/cancellation.
18. Connection options, влияющие на security, входят в connection pool key.
19. Agent forwarding выключен по умолчанию.
20. X11 forwarding выключен по умолчанию.

---

# Часть I. Product Requirements

# 1. Цели и задачи

## 1.1. Бизнес-цели

- дать пользователю единое приложение для local и remote terminal work;
- конкурировать с Termius/Tabby в базовых SSH-сценариях;
- повысить retention DevOps/SRE;
- уменьшить зависимость от ручного редактирования команд `ssh`, `scp`, `sftp`;
- сохранить local-first модель;
- создать foundation для team inventory без включения cloud sync;
- не превращать small-team project в самостоятельную SSH implementation.

## 1.2. Технические цели

- переиспользовать системный OpenSSH;
- обеспечить one-auth-many-channels;
- корректно работать с password, OTP и key passphrase;
- не ломать existing `~/.ssh/config`;
- предоставить structured remote file operations;
- поддержать large transfers;
- обеспечить host key security;
- позволить нескольким tabs использовать одну connection;
- интегрировать remote sessions с существующим Pane/Tab/Block model;
- реализовать deterministic connection lifecycle;
- обеспечить graceful degradation.

## 1.3. Целевые пользователи

1. Backend-разработчик с несколькими VPS.
2. DevOps/SRE с десятками/сотнями hosts.
3. Администратор с bastion host и MFA.
4. Разработчик, использующий remote tmux.
5. Пользователь, регулярно передающий logs/builds/configs.
6. Пользователь `~/.ssh/config`, agent и hardware key.
7. Пользователь password/keyboard-interactive authentication.

---

# 2. Scope

## 2.1. Must для SSH Manager 1.0

- host CRUD;
- folders;
- tags;
- favorites;
- fuzzy search;
- quick connect;
- import references from `~/.ssh/config`;
- system OpenSSH discovery;
- host-key verification;
- `ssh-agent`;
- identity file;
- password;
- keyboard-interactive/OTP;
- ProxyJump;
- shared OpenSSH master;
- multiple interactive tabs;
- disconnect/reconnect;
- keepalive settings;
- SFTP capability detection;
- remote file browser;
- upload/download;
- transfer queue;
- progress/cancel/retry;
- drag-and-drop upload;
- local file picker fallback;
- local/dynamic forwarding;
- remote forwarding with warning;
- history metadata for enhanced remote commands;
- security/redaction/diagnostics.

## 2.2. Should

- remote shell integration;
- native input/blocks on remote host;
- resumable transfer;
- atomic `.part` finalize;
- recursive directory transfer;
- permission/timestamp preservation;
- remote path completion in Enhanced Remote;
- recently closed SSH tabs;
- tmux reconnect profile;
- key generation UI;
- copy public key helper;
- host health indicator;
- per-host color/icon.

## 2.3. Post-MVP

- cloud sync;
- team vault;
- shared credentials;
- Mosh;
- Kubernetes exec manager;
- serial console;
- RDP/VNC;
- arbitrary remote file editor;
- remote search via `find`/ripgrep;
- remote agent daemon;
- two-panel file manager;
- terminal session recording;
- multi-hop password prompts in background;
- transparent process restoration;
- Windows native SSH transport;
- S3/object storage transfers;
- rsync integration;
- checksum verification via remote command;
- remote filesystem watch;
- ACL editor.

## 2.4. Out of scope

- implementation of SSH cryptography;
- storage of plaintext passwords;
- storage of private key contents in SQLite;
- use of `sshpass`;
- automatic host-key acceptance by disabling checks;
- auto execution of downloaded files;
- hidden remote shell commands for file listing;
- automatic agent forwarding;
- automatic remote dotfile modification;
- arbitrary local `ProxyCommand` generation from untrusted input;
- full Termius cloud/account feature parity.

---

# 3. User Experience

# 3.1. SSH Manager sidebar

Добавляется `SshManagerPanel`.

Панель содержит:

- Quick Connect;
- Favorites;
- Recent;
- Folders;
- Tags;
- Imported from SSH Config;
- Managed Hosts;
- Active Connections;
- Port Forwarding;
- Transfers.

Host row:

- icon/color;
- label;
- hostname/alias;
- username;
- connection status;
- active tabs count;
- transfer indicator;
- favorite;
- optional environment badge;
- last connected.

Статусы:

```text
Offline
Resolving
Trust Required
Authenticating
Connected
Degraded
Reconnecting
Failed
Closing
```

Tree и search виртуализированы.

---

# 3.2. Quick Connect

Пользователь вводит:

```text
user@host
user@host:port
ssh-config-alias
```

Quick Connect:

1. валидирует syntax;
2. не сохраняет host автоматически;
3. предлагает сохранить после успешного подключения;
4. использует system config;
5. показывает host-key flow;
6. открывает new SSH tab.

Quick Connect не принимает shell command string.

---

# 3.3. Создание managed host

Форма:

- label;
- hostname;
- port;
- username;
- folder;
- tags;
- authentication mode;
- identity;
- ProxyJump;
- initial remote path;
- remote shell;
- keepalive;
- remote integration mode;
- forwarding profiles;
- color/icon;
- environment classification.

Authentication modes:

```text
Auto / SSH Config
SSH Agent
Identity File
Hardware / Security Key
Password
Keyboard Interactive
GSSAPI passthrough
```

`Auto` делегирует selection OpenSSH.

---

# 3.4. Import from `~/.ssh/config`

Import является opt-in.

UX:

1. Nexus обнаруживает config.
2. Показывает aliases, которые можно импортировать.
3. Пользователь выбирает aliases.
4. Nexus сохраняет:
   - alias;
   - display label;
   - tags/folder;
   - source reference.
5. При подключении выполняется `ssh alias`.
6. Nexus не копирует effective secrets/options в DB.

`Host *` и wildcard blocks не отображаются как concrete hosts без отдельной логики alias discovery.

Изменения config применяются автоматически при следующем connection.

---

# 3.5. Connection flow

```text
OpenSshSession(host_id)
  -> Resolve profile/config
  -> Build SshConnectionKey
  -> Reuse connected master?
       yes -> Open interactive channel
       no  -> Start master
              -> Host-key trust
              -> Authentication
              -> Master ready
              -> Open interactive channel
  -> Create PaneKind::Ssh
  -> Detect remote integration
  -> Classic Remote or Enhanced Remote
```

---

# 3.6. Host-key trust flow

Для unknown host:

Native dialog показывает:

- host/port;
- resolved address при наличии;
- key type;
- SHA-256 fingerprint;
- source profile;
- ProxyJump context;
- кнопки:
  - Connect and remember;
  - Cancel;
  - Copy fingerprint;
  - Show technical details.

Default policy: `ask`.

`accept-new` разрешается как explicit per-profile policy, но не default.

Для changed key:

- connection blocked;
- красный security dialog;
- old/new fingerprint;
- известный known_hosts location;
- объяснение MITM/reinstallation possibility;
- действия:
  - Cancel;
  - Copy diagnostics;
  - Open known_hosts location;
  - Explicitly remove old key after second confirmation.

Кнопки «подключиться всё равно» без изменения trust database нет.

---

# 3.7. Authentication UX

## Agent

Если agent содержит подходящую identity:

- connection происходит без prompt;
- Nexus не показывает секреты;
- agent confirmation может вызвать native askpass.

## Identity file

- путь выбирается file dialog;
- passphrase запрашивается через native secure dialog;
- рекомендуется загрузить key в agent;
- optional save passphrase требует отдельного consent;
- private key не копируется в DB.

## Password

- secure native prompt;
- optional “Remember in system keychain”;
- password никогда не логируется;
- background channel не запрашивает password повторно после master connection.

## Keyboard-interactive/OTP

- каждый challenge показывается отдельно;
- OTP не сохраняется;
- ambiguous prompt не auto-filled;
- maximum prompt count;
- cancellation закрывает connection attempt.

## Hardware key

- Nexus показывает “Touch security key”;
- actual protocol обрабатывает OpenSSH/provider;
- timeout и retry;
- PIN может запрашиваться native askpass.

---

# 3.8. SSH tab

`PaneKind` расширяется:

```rust
enum PaneKind {
    LocalShell,
    Ssh {
        host_id: HostId,
        connection_id: ConnectionId,
        channel_id: SshChannelId,
        remote_mode: RemoteInteractionMode,
    },
}
```

Tab показывает:

- SSH icon;
- host label;
- remote CWD, если known;
- connection status;
- latency/activity indicator;
- reconnect marker;
- active transfer marker;
- last command failure in Enhanced Remote.

---

# 3.9. Classic Remote mode

Default compatible mode.

- keyboard идёт в PTY;
- `ssh` session полностью terminal-owned;
- Vim/tmux/htop работают без special logic;
- native editor скрыт;
- semantic blocks не гарантируются;
- session отображается как long-running SSH session block;
- app shortcuts используют macOS `Cmd`, не `Ctrl`;
- `Ctrl+R`/`Ctrl+T` уходят remote shell/TUI;
- remote file browser открывается sidebar/button action.

Classic Remote работает без remote installation.

---

# 3.10. Enhanced Remote mode

Enhanced mode активируется только если Nexus подтвердил remote integration.

Возможности:

- `OSC 133`;
- trusted private session marker;
- `OSC 7`;
- native input;
- command blocks;
- exit code/duration;
- remote CWD;
- remote history;
- ghost text/history;
- `Ctrl+R`;
- remote `Ctrl+T`;
- remote path completion.

Remote integration имеет version/session nonce.

Plain third-party OSC 133 может использоваться для visual marks, но не даёт права на native input mutation без sufficient confidence.

---

# 3.11. Remote CWD semantics

```rust
enum RemoteCwdConfidence {
    VerifiedByNexusIntegration,
    Osc7Advisory,
    SftpBrowserDirectory,
    Unknown,
}
```

Различаются:

1. shell CWD;
2. SFTP browser directory;
3. configured upload directory;
4. remote home.

UI не подменяет одно другим.

Upload dialog всегда показывает final destination.

При `Osc7Advisory` destructive transfer требует confirmation.

---

# 3.12. Disconnect and reconnect

При network loss:

- pane переходит в `Disconnected`;
- не закрывается автоматически;
- текущий block помечается interrupted;
- transfer channels fail/pausing;
- port forwards помечаются down;
- user получает:
  - Reconnect;
  - Close;
  - Open new connection;
  - Reconnect and attach tmux, если profile configured.

Nexus не утверждает, что remote process сохранился.

Auto reconnect:

- opt-in;
- exponential backoff;
- max attempts/time;
- не повторяет destructive command;
- не replay-ит keystrokes;
- открывает новый shell channel;
- attach command выполняется только из explicit reconnect profile.

---

# 3.13. Smart Transfer

Smart Transfer включает:

- upload;
- download;
- recursive directory transfer;
- drag-and-drop;
- conflict handling;
- progress;
- speed;
- ETA;
- cancel;
- retry;
- resume where safe;
- transfer center;
- notifications;
- partial file policy.

Transfer не создаёт command block.

Допускается compact system event в timeline:

```text
Uploaded build.tar.zst → /srv/releases/
1.8 GiB · 42 s
```

Событие не является shell command.

---

# 3.14. Drag-and-drop upload

```text
File drop
  -> Determine active SSH pane
  -> Determine candidate destination
  -> Show confirmation
  -> Validate local source
  -> Check remote conflict
  -> Enqueue transfer
  -> Stream via SFTP
  -> Finalize
  -> Notify
```

Destination priority:

1. selected remote browser directory;
2. verified remote shell CWD;
3. configured default upload directory;
4. remote home.

Путь всегда видим в confirmation dialog.

Alternative:

- “Upload file…”
- “Upload folder…”

через native file dialog.

---

# 3.15. Remote file browser

Remote browser является lightweight single-pane browser, не полноценным file manager.

Функции:

- current path;
- breadcrumbs;
- list/grid;
- sort;
- hidden toggle;
- metadata;
- symlink;
- refresh;
- upload;
- download;
- create folder;
- rename;
- delete with confirmation;
- permissions read-only view;
- fuzzy filter current directory;
- bounded recursive search optional;
- open terminal at path in Enhanced mode.

Не входят:

- remote text editor;
- diff;
- preview arbitrary file content;
- archive extraction;
- shell command actions.

---

# 3.16. Transfer conflict UX

Conflict strategies:

```text
Ask
Overwrite
Skip
Rename
Resume
```

Resume предлагается только если validation passed.

Для directories:

- merge;
- overwrite files;
- skip existing;
- cancel.

Default: Ask.

---

# 3.17. Transfer Center

Transfer Center показывает:

- queued;
- active;
- paused;
- completed;
- failed;
- canceled.

Row:

- file/folder;
- direction;
- host;
- source;
- destination;
- bytes;
- speed;
- ETA;
- retries;
- error;
- action buttons.

Global limits:

- active transfers;
- per-host transfers;
- bandwidth limit;
- history retention.

---

# 3.18. Port forwarding

Поддерживаются:

- Local Forward;
- Remote Forward;
- Dynamic SOCKS.

UI profile:

- name;
- host;
- type;
- bind address;
- local port;
- destination host/port;
- auto-start;
- connection dependency.

Defaults:

- local bind `127.0.0.1`;
- dynamic bind `127.0.0.1`;
- remote bind server default;
- `ExitOnForwardFailure=yes`.

Binding to `0.0.0.0`, `::` или non-loopback требует warning.

---

# 3.19. ProxyJump

Поддержка:

- imported `ProxyJump`;
- one managed jump host in MVP;
- chain from ssh_config passthrough;
- multiple hops from explicit config should be delegated OpenSSH.

MVP restriction:

- managed password-based jump host without reusable master/agent is not guaranteed;
- user receives explicit compatibility warning;
- background operations require established target master.

Agent forwarding не включается для ProxyJump автоматически.

---

# 4. Functional Requirements

## 4.1. Host manager

| ID | Требование | Priority |
|---|---|---|
| FR-SSH-HOST-001 | CRUD managed hosts | Must |
| FR-SSH-HOST-002 | Folders | Must |
| FR-SSH-HOST-003 | Tags | Must |
| FR-SSH-HOST-004 | Favorites | Must |
| FR-SSH-HOST-005 | Fuzzy search | Must |
| FR-SSH-HOST-006 | Recent hosts | Must |
| FR-SSH-HOST-007 | Quick connect | Must |
| FR-SSH-HOST-008 | SSH config references | Must |
| FR-SSH-HOST-009 | Duplicate host | Should |
| FR-SSH-HOST-010 | Export without secrets | Should |

## 4.2. Connection

| ID | Требование | Priority |
|---|---|---|
| FR-SSH-CONN-001 | System OpenSSH backend | Must |
| FR-SSH-CONN-002 | Dedicated master broker | Must |
| FR-SSH-CONN-003 | Connection multiplexing | Must macOS/Linux |
| FR-SSH-CONN-004 | Multiple tabs per master | Must |
| FR-SSH-CONN-005 | Connection reference counting | Must |
| FR-SSH-CONN-006 | Idle timeout | Must |
| FR-SSH-CONN-007 | Keepalive | Must |
| FR-SSH-CONN-008 | Reconnect | Must |
| FR-SSH-CONN-009 | Sleep/wake recovery | Must |
| FR-SSH-CONN-010 | Runtime capability detection | Must |

## 4.3. Authentication

| ID | Требование | Priority |
|---|---|---|
| FR-SSH-AUTH-001 | ssh-agent | Must |
| FR-SSH-AUTH-002 | Identity file | Must |
| FR-SSH-AUTH-003 | Password | Must |
| FR-SSH-AUTH-004 | Keyboard-interactive | Must |
| FR-SSH-AUTH-005 | Hardware key passthrough | Must |
| FR-SSH-AUTH-006 | OS keychain references | Must |
| FR-SSH-AUTH-007 | OTP never persisted | Must |
| FR-SSH-AUTH-008 | Native askpass bridge | Must |
| FR-SSH-AUTH-009 | GSSAPI passthrough | Should |
| FR-SSH-AUTH-010 | Key generation | Should |

## 4.4. Host keys

| ID | Требование | Priority |
|---|---|---|
| FR-SSH-KEY-001 | Unknown host dialog | Must |
| FR-SSH-KEY-002 | SHA-256 fingerprint | Must |
| FR-SSH-KEY-003 | System known_hosts | Must |
| FR-SSH-KEY-004 | Changed key hard stop | Must |
| FR-SSH-KEY-005 | Explicit key removal flow | Must |
| FR-SSH-KEY-006 | StrictHostKeyChecking=no prohibited | Must |
| FR-SSH-KEY-007 | accept-new explicit policy | Should |
| FR-SSH-KEY-008 | Host key rotation support | Should |

## 4.5. Remote terminal

| ID | Требование | Priority |
|---|---|---|
| FR-SSH-TERM-001 | Interactive PTY channel | Must |
| FR-SSH-TERM-002 | Classic Remote mode | Must |
| FR-SSH-TERM-003 | TUI/resize/mouse | Must |
| FR-SSH-TERM-004 | Enhanced Remote mode | Should |
| FR-SSH-TERM-005 | Remote OSC validation | Must |
| FR-SSH-TERM-006 | Remote blocks | Should |
| FR-SSH-TERM-007 | Remote CWD confidence | Must |
| FR-SSH-TERM-008 | Remote history only when reliable | Must |

## 4.6. File browser

| ID | Требование | Priority |
|---|---|---|
| FR-SSH-FS-001 | SFTP structured listing | Must |
| FR-SSH-FS-002 | No `ls` parsing | Must |
| FR-SSH-FS-003 | Breadcrumb navigation | Must |
| FR-SSH-FS-004 | File metadata | Must |
| FR-SSH-FS-005 | Hidden files toggle | Must |
| FR-SSH-FS-006 | Fuzzy current-dir filter | Must |
| FR-SSH-FS-007 | Create folder | Should |
| FR-SSH-FS-008 | Rename | Should |
| FR-SSH-FS-009 | Delete confirmation | Should |
| FR-SSH-FS-010 | Remote edit | Out of scope |

## 4.7. Transfers

| ID | Требование | Priority |
|---|---|---|
| FR-SSH-XFER-001 | Upload | Must |
| FR-SSH-XFER-002 | Download | Must |
| FR-SSH-XFER-003 | Progress bytes | Must |
| FR-SSH-XFER-004 | Cancel | Must |
| FR-SSH-XFER-005 | Retry | Must |
| FR-SSH-XFER-006 | Conflict strategy | Must |
| FR-SSH-XFER-007 | Drag-and-drop | Must macOS |
| FR-SSH-XFER-008 | File dialog fallback | Must |
| FR-SSH-XFER-009 | Resume | Should |
| FR-SSH-XFER-010 | Atomic partial finalize | Should |
| FR-SSH-XFER-011 | Recursive directories | Should |
| FR-SSH-XFER-012 | Bandwidth limit | Should |
| FR-SSH-XFER-013 | Transfer persistence | Should |

## 4.8. Forwarding

| ID | Требование | Priority |
|---|---|---|
| FR-SSH-FWD-001 | Local forwarding | Must |
| FR-SSH-FWD-002 | Dynamic SOCKS | Must |
| FR-SSH-FWD-003 | Remote forwarding | Must |
| FR-SSH-FWD-004 | Loopback default | Must |
| FR-SSH-FWD-005 | Exposure warning | Must |
| FR-SSH-FWD-006 | Start/stop without new auth | Must |
| FR-SSH-FWD-007 | Auto-start profiles | Should |
| FR-SSH-FWD-008 | Allocated port 0 support | Should |

---

# Часть II. System Architecture

# 5. Архитектурный обзор

```mermaid
flowchart LR
    UI[GPUI UI Thread]
    PANEL[SSH Manager Panel]
    VM[SSH View Models]
    SERVICE[SshService]
    BROKER[SshConnectionBroker]
    MASTER[OpenSSH Master Process]
    PTY[Interactive PTY Child]
    TERM[Terminal Core]
    SFTP[SFTP Channel]
    FS[Remote File Service]
    XFER[Transfer Service]
    FWD[Forwarding Service]
    ASK[Askpass Broker]
    KEYRING[OS Keychain]
    DB[SQLite]
    HOST[Remote sshd]

    UI --> PANEL
    PANEL --> VM
    VM --> SERVICE
    SERVICE --> BROKER
    BROKER --> MASTER
    MASTER --> HOST
    BROKER --> PTY
    PTY --> TERM
    BROKER --> SFTP
    SFTP --> FS
    FS --> XFER
    BROKER --> FWD
    BROKER --> ASK
    ASK --> KEYRING
    SERVICE --> DB
```

---

# 6. Слои

## 6.1. `nexus-ssh-domain`

- IDs;
- host profiles;
- connection keys;
- auth policy;
- forwarding;
- transfer models;
- errors;
- state machines.

## 6.2. `nexus-ssh-open`

- OpenSSH discovery;
- config resolution;
- command builders;
- master lifecycle;
- control socket;
- askpass;
- `ssh -O`;
- capability detection.

## 6.3. `nexus-ssh-sftp`

- SFTP adapter;
- filesystem metadata;
- directory handles;
- upload/download streams;
- extensions;
- resume;
- atomic finalize.

## 6.4. `nexus-ssh-service`

- connection pool;
- refs;
- commands/events;
- transfer scheduler;
- forwarding manager;
- persistence integration.

## 6.5. `nexus-ssh-ui`

- sidebar;
- forms;
- dialogs;
- transfer center;
- file browser;
- security prompts;
- status.

---

# 7. Recommended Cargo workspace extension

```text
crates/
├── nexus-ssh-domain/
│   ├── src/host.rs
│   ├── src/connection.rs
│   ├── src/auth.rs
│   ├── src/host_key.rs
│   ├── src/forward.rs
│   ├── src/transfer.rs
│   └── src/error.rs
├── nexus-ssh-openssh/
│   ├── src/discovery.rs
│   ├── src/config.rs
│   ├── src/args.rs
│   ├── src/master.rs
│   ├── src/control.rs
│   ├── src/askpass.rs
│   ├── src/capabilities.rs
│   └── src/process.rs
├── nexus-ssh-sftp/
│   ├── src/client.rs
│   ├── src/fs.rs
│   ├── src/path.rs
│   ├── src/upload.rs
│   ├── src/download.rs
│   ├── src/resume.rs
│   └── src/extensions.rs
├── nexus-ssh-service/
│   ├── src/service.rs
│   ├── src/pool.rs
│   ├── src/scheduler.rs
│   ├── src/forwarding.rs
│   ├── src/reconnect.rs
│   └── src/persistence.rs
├── nexus-ssh-ui/
│   ├── src/panel.rs
│   ├── src/host_form.rs
│   ├── src/quick_connect.rs
│   ├── src/auth_dialog.rs
│   ├── src/host_key_dialog.rs
│   ├── src/file_browser.rs
│   ├── src/transfer_center.rs
│   └── src/forwarding.rs
└── nexus-ssh-testkit/

tools/
└── nexus-ssh-askpass/
```

`nexus-terminal` и `nexus-session` не зависят от concrete SFTP implementation.

---

# 8. System OpenSSH discovery

## 8.1. Detection

При startup background:

- locate `ssh`;
- locate `ssh-keygen`;
- locate `ssh-add`;
- locate `sftp`/`scp` for fallback diagnostics;
- read `ssh -V`;
- probe `ssh -G`;
- test control socket support on platform-specific fixture where possible.

Результат:

```rust
struct OpenSshCapabilities {
    executable: PathBuf,
    version: Option<OpenSshVersion>,
    config_dump: bool,
    control_master: bool,
    control_commands: HashSet<ControlCommand>,
    sftp_subsystem: bool,
    askpass_require: bool,
}
```

Startup terminal не ждёт probe.

## 8.2. Unsupported/missing OpenSSH

UI показывает:

- executable not found;
- selected path;
- install guidance;
- retry;
- custom executable path.

Nexus не скачивает SSH binary автоматически.

---

# 9. SSH configuration model

## 9.1. Profile variants

```rust
enum SshProfileSource {
    Managed,
    OpenSshConfigAlias { alias: String },
    QuickConnect,
}
```

## 9.2. Managed profile

Managed profile строит typed options.

Запрещено хранить arbitrary raw command line как основной model.

Advanced options допускаются через allowlisted key/value model.

## 9.3. OpenSSH alias

Для alias:

```text
ssh alias
```

является source of truth.

`ssh -G alias` используется для:

- preview;
- validation;
- connection key hints;
- diagnostics.

Nexus не обещает отобразить все semantics config.

## 9.4. Config precedence

1. explicit Nexus safe override;
2. profile configuration;
3. user ssh_config;
4. system ssh_config;
5. OpenSSH defaults.

Security override не должен ослаблять user policy silently.

---

# 10. Connection identity and pooling

## 10.1. Connection key

```rust
struct SshConnectionKey {
    profile_source: ProfileSourceFingerprint,
    destination: String,
    effective_user: Option<String>,
    effective_port: Option<u16>,
    proxy_chain_fingerprint: Option<Hash>,
    identity_policy_fingerprint: Hash,
    known_hosts_policy: KnownHostsPolicy,
    agent_forwarding: bool,
    x11_forwarding: bool,
    config_file: Option<PathBuf>,
}
```

Нельзя pool-ить соединения только по `user@host:port`.

Master-scoped security options должны совпадать.

## 10.2. Runtime state

```rust
enum SshConnectionState {
    Disconnected,
    Resolving,
    StartingMaster,
    TrustPending,
    Authenticating,
    Connected,
    Degraded,
    Reconnecting,
    Closing,
    Failed(SshConnectionError),
}
```

## 10.3. References

Master имеет references:

- terminal channels;
- SFTP channels;
- active transfers;
- forwardings;
- background commands;
- keepalive lease.

Idle timer начинается при zero refs.

---

# 11. Dedicated OpenSSH master broker

## 11.1. Master process

Conceptual command:

```text
ssh
  -M
  -N
  -S <control_path>
  -o ControlMaster=yes
  -o ControlPersist=<policy>
  <destination>
```

Master:

- не получает PTY;
- не исполняет remote shell;
- проходит host-key/auth once;
- остаётся supervised;
- создаёт control socket;
- является transport owner.

## 11.2. Interactive channel

Conceptual command:

```text
ssh
  -S <control_path>
  -o ControlMaster=no
  -o BatchMode=yes
  -tt
  <destination>
```

Этот process запускается через `portable-pty`.

`-tt`/`RequestTTY=force` относится только к interactive channel.

## 11.3. Background SFTP channel

Conceptual command:

```text
ssh
  -S <control_path>
  -o ControlMaster=no
  -o BatchMode=yes
  -T
  -s
  <destination>
  sftp
```

stdin/stdout передаются SFTP client adapter.

Никакого `vte` parser.

## 11.4. Background command channel

Разрешён только для строго типизированных внутренних действий, которых нет в SFTP.

MVP по возможности не использует remote shell commands.

Любой command:

- argv/remote command builder reviewed;
- no user string concatenation;
- `BatchMode=yes`;
- timeout;
- output cap;
- no PTY;
- redacted logs.

---

# 12. Control socket

## 12.1. Path

Используется короткая secure runtime directory:

```text
<platform-runtime-dir>/nexus-ssh-<uid>/cm/%C
```

Требования:

- directory owner-only;
- mode `0700` on Unix;
- no shared writable parent without protected child;
- path length validated;
- OpenSSH `%C` token preferred;
- app records exact socket/destination association.

## 12.2. Stale sockets

Startup не выполняет blind operations against arbitrary files.

Для app-owned runtime record:

1. execute exact `ssh -O check -S <socket> <destination>`;
2. if invalid:
   - verify path is inside owned directory;
   - remove socket;
   - remove runtime record;
3. never delete user `ControlPath`.

## 12.3. Closing

Tab close decrements ref.

Master closes only if:

- no terminal;
- no transfer;
- no forwarding;
- idle timeout reached;
- user selected Disconnect All;
- fatal error.

Control command:

```text
ssh -O exit -S <socket> <destination>
```

---

# 13. Process and runtime model

## 13.1. Interactive path

Остаётся базовая модель Nexus:

- PTY reader;
- terminal core worker;
- writer;
- child waiter;
- immutable snapshots.

## 13.2. SSH async runtime

SFTP и process supervision требуют dedicated Tokio runtime.

```text
nexus-ssh runtime
  - 2 worker threads initial
  - bounded task submission
  - no UI ownership
  - no terminal core ownership
```

Tokio не проникает в `nexus-terminal`.

## 13.3. Channels

| Channel | Policy |
|---|---|
| UI → SSH Service | bounded commands |
| SSH Service → UI events | bounded critical events |
| Transfer progress | latest-wins per job |
| Directory listing | progressive bounded batches |
| Askpass | one request/one response |
| Logs | bounded/drop non-critical |

---

# 14. Authentication broker and AskPass

## 14.1. Architecture

```text
OpenSSH process
  -> nexus-ssh-askpass helper
      -> authenticated local IPC
          -> SshCredentialBroker
              -> GPUI secure dialog
                  -> OS keychain / user input
```

## 14.2. Environment

Per connection attempt:

```text
SSH_ASKPASS=<trusted helper>
SSH_ASKPASS_REQUIRE=force
NEXUS_SSH_ASKPASS_ENDPOINT=<random endpoint>
NEXUS_SSH_ASKPASS_NONCE=<nonce>
```

Helper:

- accepts prompt from OpenSSH;
- connects to app;
- sends prompt/context;
- prints response to stdout;
- exits;
- never logs secret.

## 14.3. Prompt types

```rust
enum CredentialPromptKind {
    Password,
    PrivateKeyPassphrase,
    KeyboardInteractive,
    HostKeyConfirmation,
    AgentConfirmation,
    SecurityKeyPin,
    Unknown,
}
```

Prompt classification is not trusted enough for automatic persistence.

Only explicit password field may be stored.

OTP/keyboard-interactive default: never store.

## 14.4. Secret memory

- use zeroizing buffers;
- no clone where avoidable;
- no debug;
- no panic formatting;
- short TTL;
- keyring read only during prompt;
- response destroyed after handoff.

## 14.5. OS keychain

SQLite stores:

```text
credential_ref
```

Keychain item key includes:

- app service;
- host profile ID;
- username;
- credential kind.

Deleting host offers deleting credential separately.

---

# 15. Host-key management

## 15.1. Source of truth

OpenSSH known_hosts remains authoritative.

Nexus stores only UI metadata/cache:

- last fingerprint;
- last verified time;
- trust result;
- known_hosts path hint.

## 15.2. Policies

```rust
enum KnownHostsPolicy {
    SystemDefaultAsk,
    Strict,
    AcceptNew,
}
```

`Disabled` отсутствует.

## 15.3. Changed key

Changed key:

- no retry loop;
- no auto removal;
- no background bypass;
- requires explicit user action outside failing connection.

## 15.4. Key removal

Use safe system operation such as `ssh-keygen -R` only after:

- preview target;
- known_hosts path;
- second confirmation;
- process result.

---

# 16. Remote terminal lifecycle

## 16.1. Session creation

1. Acquire connection lease.
2. Open PTY.
3. Spawn interactive slave.
4. Start terminal core.
5. Wait for remote output.
6. Detect remote mode.
7. Publish tab ready.

## 16.2. Channel exit

- release connection lease;
- preserve completed block/timeline;
- mark exit reason;
- do not terminate master if other refs.

## 16.3. Resize

Base PTY resize automatically propagates through local `ssh` to remote PTY.

No separate SSH resize protocol implementation in Nexus.

## 16.4. Escape character

OpenSSH local escape processing can conflict with terminal UX.

Recommended:

```text
EscapeChar=none
```

для managed Nexus channel, поскольку Nexus имеет собственные disconnect actions.

Imported config may preserve user behavior unless override policy chosen.

---

# 17. Remote shell integration

## 17.1. Compatibility levels

```rust
enum RemoteIntegrationLevel {
    None,
    StandardOsc,
    NexusVerified,
}
```

### None

Classic Remote.

### StandardOsc

Visual semantic regions permitted, but native input remains conservative.

### NexusVerified

Native input/blocks allowed.

## 17.2. Remote integration package

Versioned scripts:

```text
~/.local/share/nexus-terminal/shell/
  zsh-integration.zsh
  bash-integration.bash
  manifest.json
```

Installation:

- explicit;
- SFTP upload;
- checksum;
- user-only permissions;
- no root;
- preview.

## 17.3. Activation modes

### Persistent source

- explicit remote rc edit;
- diff;
- backup;
- idempotent marker;
- uninstall.

### Session wrapper

- no dotfile modification;
- experimental;
- shell-specific;
- must preserve startup semantics;
- separate compatibility matrix.

Persistent source is more reliable; session wrapper is opt-in.

## 17.4. Security

Private Nexus marker includes session nonce.

Remote program can emit arbitrary OSC, so state machine validates order and nonce.

Remote OSC 7 path is advisory for file transfer until verified.

---

# 18. Integration with native ergonomics

## 18.1. History

Enhanced Remote command history extends model:

```rust
is_remote: bool,
ssh_host_id: Option<HostId>,
remote_cwd: Option<PathBuf>,
remote_identity: Option<RemoteIdentity>,
```

Classic Remote keystrokes are not scraped into history.

## 18.2. `Ctrl+R`

- Enhanced Remote prompt: remote-scoped history overlay;
- filters current host/repository/CWD;
- Classic Remote: key goes to remote process.

## 18.3. `Ctrl+T`

- Enhanced Remote prompt: remote SFTP picker;
- Classic Remote: key goes to remote process;
- remote browser opens via app action/sidebar.

## 18.4. Completion

Remote providers:

- remote history;
- remote current directory via SFTP;
- cached remote executables only if safe catalog exists;
- remote Git refs only if remote integration/service provides them.

Nexus does not run arbitrary remote completion shell commands per keystroke.

## 18.5. Ghost text

Only Enhanced Remote.

Sources never mix local path suggestions into remote context.

---

# 19. SFTP architecture

## 19.1. Decision

Use a Rust SFTP v3 client over stdin/stdout of OpenSSH SFTP subsystem.

Recommended candidate:

- `openssh-sftp-client` behind Nexus adapter;
- exact version pin;
- audit;
- conformance tests;
- fork contingency.

## 19.2. Why not external `sftp` UI parsing

External `sftp` output remains human-oriented.

Structured client provides:

- paths as protocol fields;
- metadata;
- directory handles;
- file handles;
- offsets;
- concurrent requests;
- deterministic errors;
- progress accounting;
- rename/fsync extensions.

## 19.3. Adapter boundary

```rust
trait RemoteFileSystem {
    async fn canonicalize(&self, path: RemotePath) -> Result<RemotePath>;
    async fn read_dir(&self, path: RemotePath) -> Result<DirectoryPage>;
    async fn metadata(&self, path: RemotePath) -> Result<RemoteMetadata>;
    async fn open_read(&self, path: RemotePath, offset: u64) -> Result<RemoteReader>;
    async fn open_write(&self, path: RemotePath, offset: u64) -> Result<RemoteWriter>;
    async fn create_dir(&self, path: RemotePath) -> Result<()>;
    async fn rename(&self, from: RemotePath, to: RemotePath) -> Result<()>;
    async fn remove(&self, path: RemotePath) -> Result<()>;
}
```

UI не зависит от crate types.

## 19.4. Cancellation caveat

Cancellation future не гарантирует, что уже отправленная mutation не выполнится.

Поэтому:

- destructive requests имеют explicit state;
- after cancel client refreshes metadata;
- transfer cancellation closes channel/handle;
- UI показывает `Cancel requested`;
- final state определяется remote result/reconciliation.

---

# 20. Remote paths

## 20.1. Type

```rust
struct RemotePath {
    raw: Vec<u8>,
    display: Arc<str>,
}
```

На Unix remote filenames могут быть non-UTF-8.

Rules:

- protocol raw bytes preserved;
- UI display escaped;
- no lossy round-trip for mutation;
- control bytes escaped;
- path separator semantics remote POSIX by default.

## 20.2. Tilde

SFTP path `~` expansion не assumed.

Use:

- `realpath(".")`;
- `expand-path` extension when supported;
- configured remote home;
- shell CWD only when verified.

## 20.3. Path safety

- no shell interpolation;
- no glob unless explicitly implemented client-side;
- `..` normalized carefully;
- symlink traversal policy;
- path shown before destructive action.

---

# 21. Remote file browser architecture

## 21.1. Model

```rust
struct RemoteDirectoryView {
    connection_id: ConnectionId,
    path: RemotePath,
    generation: u64,
    entries: Arc<[RemoteDirEntry]>,
    sort: SortMode,
    hidden: bool,
    loading: bool,
    error: Option<RemoteFsError>,
}
```

## 21.2. Listing

- one directory at a time;
- progressive batches if large;
- max entry cap;
- lazy metadata;
- cancel on navigation;
- cache short TTL;
- explicit refresh.

## 21.3. Recursive search

Optional and bounded:

- SFTP traversal;
- max depth;
- max entries;
- max duration;
- no symlink follow by default;
- not started automatically.

---

# 22. Transfer engine

## 22.1. State machine

```text
Created
Queued
WaitingForConnection
Preparing
CheckingConflict
Transferring
Pausing
Paused
Finalizing
Verifying
Completed
Failed
CancelRequested
Canceled
```

## 22.2. Transfer job

```rust
struct TransferJob {
    id: TransferId,
    direction: TransferDirection,
    host_id: HostId,
    connection_key: SshConnectionKey,
    local_path: PathBuf,
    remote_path: RemotePath,
    kind: TransferKind,
    conflict: ConflictPolicy,
    preserve: PreservePolicy,
    total_bytes: Option<u64>,
    transferred_bytes: u64,
    source_fingerprint: Option<FileFingerprint>,
    partial_path: Option<TransferPath>,
    retry_count: u32,
    state: TransferState,
}
```

## 22.3. Upload

Recommended:

```text
local file
  -> remote .<name>.nexus-part-<id>
  -> fsync if supported/configured
  -> rename to final
```

If `posix-rename` unavailable:

- check destination;
- standard rename;
- document atomicity limit.

## 22.4. Download

```text
remote file
  -> local .<name>.nexus-part-<id>
  -> flush/fsync local
  -> atomic local rename
```

## 22.5. Resume

Resume only if:

- same source size;
- source mtime/fingerprint compatible;
- partial size ≤ source size;
- explicit or safe automatic policy;
- user warned that remote content identity cannot always be proven.

If uncertain: restart.

## 22.6. Concurrency

Defaults:

- 4 active global;
- 2 per host;
- 1 metadata-heavy recursive job per host;
- bounded queued jobs.

## 22.7. Progress

Progress events coalesced to max 10 Hz/job.

Metrics:

- bytes;
- rate;
- ETA;
- total;
- files count;
- current file.

---

# 23. SCP fallback

## 23.1. Normal fallback

If Rust SFTP adapter fails but OpenSSH `scp` SFTP mode is available:

- simple upload/download allowed;
- no remote browser;
- limited progress parsing;
- no structured resume guarantee.

## 23.2. Legacy SCP protocol

`scp -O`:

- disabled by default;
- explicit per-host opt-in;
- security warning;
- no wildcard;
- strict literal path validation;
- no arbitrary shell expansion;
- separate test matrix.

Legacy SCP is not the Smart Transfer foundation.

---

# 24. Port Forwarding architecture

## 24.1. Forward models

```rust
enum ForwardKind {
    Local {
        bind: IpAddr,
        local_port: u16,
        target_host: String,
        target_port: u16,
    },
    Remote {
        bind: Option<String>,
        remote_port: u16,
        target_host: String,
        target_port: u16,
    },
    Dynamic {
        bind: IpAddr,
        local_port: u16,
    },
}
```

## 24.2. Start/stop

Use active master control operations where supported.

State:

```text
Stopped
Starting
Active
Failed
Stopping
ConnectionLost
```

## 24.3. Safety

- loopback default;
- public bind warning;
- privileged port error;
- conflict detection;
- remote forwarding warns about server `GatewayPorts`;
- no auto-start before trust/auth complete.

---

# 25. ProxyJump and bastions

## 25.1. Imported config

Delegate chain entirely to OpenSSH.

## 25.2. Managed profile

MVP supports:

```rust
jump_host_id: Option<HostId>
```

Generated `ProxyJump`.

## 25.3. Authentication

Destination master establishment owns full chain auth.

Background operation starts only after destination master is ready.

No separate hidden auth for jump.

## 25.4. Security

Agent forwarding is not substitute for ProxyJump.

ForwardAgent:

- default false;
- dedicated warning;
- master key separation;
- displayed in host details.

---

# 26. Persistence

## 26.1. SQLite tables

```sql
CREATE TABLE ssh_folder (
    id              TEXT PRIMARY KEY,
    parent_id       TEXT REFERENCES ssh_folder(id) ON DELETE CASCADE,
    name            TEXT NOT NULL,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    created_at_ms   INTEGER NOT NULL,
    updated_at_ms   INTEGER NOT NULL
);

CREATE TABLE ssh_host (
    id                      TEXT PRIMARY KEY,
    folder_id               TEXT REFERENCES ssh_folder(id) ON DELETE SET NULL,
    source                  TEXT NOT NULL,
    config_alias            TEXT,
    label                   TEXT NOT NULL,
    hostname                TEXT,
    port                    INTEGER,
    username                TEXT,
    auth_mode               TEXT NOT NULL,
    identity_path           TEXT,
    credential_ref          TEXT,
    jump_host_id            TEXT REFERENCES ssh_host(id) ON DELETE SET NULL,
    known_hosts_policy      TEXT NOT NULL DEFAULT 'system_default_ask',
    remote_shell            TEXT,
    initial_remote_path     TEXT,
    upload_default_path     TEXT,
    remote_integration      TEXT NOT NULL DEFAULT 'none',
    server_alive_interval   INTEGER,
    server_alive_count_max  INTEGER,
    agent_forwarding        INTEGER NOT NULL DEFAULT 0,
    x11_forwarding          INTEGER NOT NULL DEFAULT 0,
    color_token             TEXT,
    icon_token              TEXT,
    favorite                INTEGER NOT NULL DEFAULT 0,
    last_connected_at_ms    INTEGER,
    created_at_ms           INTEGER NOT NULL,
    updated_at_ms           INTEGER NOT NULL
);

CREATE TABLE ssh_tag (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    color_token TEXT
);

CREATE TABLE ssh_host_tag (
    host_id TEXT NOT NULL REFERENCES ssh_host(id) ON DELETE CASCADE,
    tag_id  TEXT NOT NULL REFERENCES ssh_tag(id) ON DELETE CASCADE,
    PRIMARY KEY(host_id, tag_id)
);

CREATE TABLE ssh_forward_profile (
    id              TEXT PRIMARY KEY,
    host_id         TEXT NOT NULL REFERENCES ssh_host(id) ON DELETE CASCADE,
    label           TEXT NOT NULL,
    kind            TEXT NOT NULL,
    bind_address    TEXT,
    listen_port     INTEGER NOT NULL,
    target_host     TEXT,
    target_port     INTEGER,
    auto_start      INTEGER NOT NULL DEFAULT 0,
    created_at_ms   INTEGER NOT NULL,
    updated_at_ms   INTEGER NOT NULL
);

CREATE TABLE ssh_transfer_job (
    id                  TEXT PRIMARY KEY,
    host_id             TEXT NOT NULL REFERENCES ssh_host(id) ON DELETE CASCADE,
    direction           TEXT NOT NULL,
    local_path          TEXT,
    remote_path_blob    BLOB,
    display_name        TEXT NOT NULL,
    state               TEXT NOT NULL,
    total_bytes         INTEGER,
    transferred_bytes   INTEGER NOT NULL DEFAULT 0,
    partial_path        TEXT,
    source_fingerprint  BLOB,
    error_code          TEXT,
    created_at_ms       INTEGER NOT NULL,
    updated_at_ms       INTEGER NOT NULL,
    completed_at_ms     INTEGER
);
```

## 26.2. Secret invariant

`credential_ref` is a keychain reference.

Database migration test rejects columns named:

```text
password
passphrase
private_key
secret_value
otp
```

unless security ADR explicitly changes policy.

## 26.3. Transfer privacy

Local/remote paths are sensitive.

Settings:

- persist active jobs;
- retain completed history;
- retention days;
- clear transfer history;
- incognito connection.

Incognito mode stores no recent/history/transfer persistence.

---

# 27. State management

## 27.1. Application state

```rust
struct SshWorkspaceState {
    hosts: HostIndex,
    active_connections: HashMap<ConnectionId, ConnectionViewState>,
    transfers: TransferQueueView,
    forwards: ForwardingView,
    selected_host: Option<HostId>,
}
```

## 27.2. GPUI entities

- `SshManagerPanel`;
- `SshHostForm`;
- `SshConnectionViewModel`;
- `RemoteFileBrowser`;
- `TransferCenter`;
- `PortForwardingPanel`;
- `CredentialDialog`;
- `HostKeyDialog`.

Runtime state is not held under GPUI mutex.

---

# 28. Commands and events

```rust
enum SshCommand {
    ConnectHost(HostId),
    QuickConnect(QuickConnectSpec),
    Disconnect(ConnectionId),
    Reconnect(ConnectionId),
    OpenTerminal(ConnectionId),
    OpenSftp(ConnectionId),
    ListDirectory { connection_id: ConnectionId, path: RemotePath, generation: u64 },
    EnqueueTransfer(TransferSpec),
    CancelTransfer(TransferId),
    RetryTransfer(TransferId),
    StartForward(ForwardProfileId),
    StopForward(ForwardId),
    ResolveCredential(CredentialRequestId, CredentialResponse),
    ResolveHostKey(HostKeyRequestId, HostKeyDecision),
}

enum SshEvent {
    ConnectionStateChanged(ConnectionSnapshot),
    CredentialRequested(CredentialRequest),
    HostKeyDecisionRequired(HostKeyRequest),
    InteractiveChannelReady(InteractiveChannelHandle),
    DirectoryBatch(RemoteDirectoryBatch),
    TransferChanged(TransferSnapshot),
    ForwardChanged(ForwardSnapshot),
    Error(SshErrorEvent),
}
```

---

# Часть III. Architecture Decision Records

# ADR-S001. System OpenSSH as SSH transport

**Status:** Accepted.

Nexus delegates SSH protocol to system OpenSSH.

Consequences:

- config/agent/hardware-key compatibility;
- no own cryptography;
- dependency on installed binary;
- need version/capability diagnostics.

---

# ADR-S002. Dedicated master connection broker

**Status:** Accepted.

Master process is separate from terminal panes.

Consequences:

- tabs/transfers/forwarding share connection;
- deterministic lifecycle;
- more process supervision;
- connection reference counting required.

---

# ADR-S003. Dedicated Tokio runtime for SSH background subsystem

**Status:** Accepted.

Tokio is isolated in SSH crates.

Terminal core remains thread/channel-based.

---

# ADR-S004. Interactive PTY and SFTP channels are separate

**Status:** Accepted.

No SFTP bytes through terminal parser.

No `scp` through pane PTY.

---

# ADR-S005. SFTP protocol is Smart Transfer foundation

**Status:** Accepted.

`scp` is fallback/UX terminology, not core API.

---

# ADR-S006. No remote `ls` parsing

**Status:** Accepted.

Remote listing is structured SFTP.

---

# ADR-S007. OpenSSH config is source of truth

**Status:** Accepted.

Imported profile stores alias reference.

Nexus does not implement full ssh_config semantics.

---

# ADR-S008. Native askpass broker

**Status:** Accepted.

Password/OTP/passphrase/host-key prompts route through helper and local IPC.

---

# ADR-S009. OS keychain for optional secrets

**Status:** Accepted.

SQLite stores references only.

---

# ADR-S010. System known_hosts is authoritative

**Status:** Accepted.

Changed keys hard-fail.

---

# ADR-S011. Classic Remote is default compatibility mode

**Status:** Accepted.

Enhanced native input requires verified remote integration.

---

# ADR-S012. Remote integration is optional and explicit

**Status:** Accepted.

No automatic remote dotfile edits.

---

# ADR-S013. Remote CWD uses confidence levels

**Status:** Accepted.

OSC 7 is not blindly trusted for transfer target.

---

# ADR-S014. Port forwarding attaches to managed master

**Status:** Accepted.

Loopback default.

---

# ADR-S015. No transparent session recovery promise

**Status:** Accepted.

Reconnect opens new channel; tmux attach is explicit profile behavior.

---

# ADR-S016. Legacy SCP disabled by default

**Status:** Accepted.

Enable only per host with warning.

---

# ADR-S017. Windows strategy is capability-driven

**Status:** Accepted.

macOS is release blocker; Linux follows; Windows requires separate backend/capability work.

---

# ADR-S018. Agent forwarding disabled by default

**Status:** Accepted.

ProxyJump preferred for bastion routing.

---

# ADR-S019. Transfer partial files and atomic finalize

**Status:** Accepted where protocol/server supports required operations.

---

# ADR-S020. Remote paths preserve raw bytes

**Status:** Accepted.

UI display may escape, but mutations use original bytes.

---

# Часть IV. Non-functional Requirements

# 29. Performance budgets

## 29.1. Connection

| Metric | Target |
|---|---:|
| Reuse master → terminal ready | ≤ 250 ms p95 excluding remote shell startup |
| Reuse master → SFTP ready | ≤ 300 ms p95 |
| Host manager open | ≤ 16 ms p95 |
| Search 10k hosts | ≤ 16 ms p95 |
| Connection state UI update | ≤ 1 frame |

Initial network/auth latency is external and separately measured.

## 29.2. File browser

| Metric | Target |
|---|---:|
| Cached directory open | ≤ 16 ms |
| First remote batch | ≤ 300 ms after SFTP ready |
| 10k entries filter | ≤ 16 ms p95 |
| UI stall | none > 50 ms |
| Metadata memory | bounded |

## 29.3. Transfers

- progress update max 10 Hz/job;
- no UI update per packet;
- global memory buffer default ≤ 64 MiB;
- per transfer bounded in-flight requests;
- configurable concurrency;
- zero copy where practical;
- file I/O off UI.

## 29.4. Idle

- no busy polling;
- master process idle according to OpenSSH;
- SSH service idle CPU < 0.5% core excluding OpenSSH;
- file browser cache bounded.

---

# 30. Security requirements

## 30.1. Host trust

- no host-key bypass;
- fingerprints visible;
- changed key hard stop;
- known_hosts permissions respected;
- no trust decision in background.

## 30.2. Credentials

- no plaintext DB;
- no logs;
- no clipboard by default;
- OTP not stored;
- keychain explicit;
- zeroize;
- rate limit;
- helper path trusted;
- IPC authenticated.

## 30.3. Processes

- argv, not shell, for local commands;
- executable path pinned/resolved;
- environment allowlist;
- output caps;
- timeouts;
- child reaping;
- no inherited unnecessary file descriptors.

## 30.4. SFTP

- remote filename untrusted;
- control chars escaped;
- symlink policy;
- overwrite confirmation;
- local path traversal prevented;
- downloaded executable not auto-run;
- remote mutation permission errors surfaced.

## 30.5. Forwarding

- loopback default;
- public exposure warning;
- auto-start visible;
- remote forwarding warning;
- connection status visible.

## 30.6. Agent forwarding

- false by default;
- warning;
- not inherited silently;
- connection pool isolated by value.

---

# 31. Reliability

## 31.1. Invariants

1. Master process is reaped.
2. Every terminal channel releases lease.
3. Transfer failure does not crash connection broker.
4. Connection loss propagates to all dependents.
5. No stale socket reuse without check.
6. Background auth cannot hang indefinitely.
7. SFTP channel failure can be recreated.
8. Transfer cancellation reconciles remote state.
9. UI remains functional without OpenSSH.
10. SQLite failure does not block terminal.

## 31.2. Sleep/wake

On wake:

- validate masters;
- mark failed channels;
- restart keepalive;
- pause/retry transfers;
- refresh forwarding state;
- do not replay commands.

## 31.3. Crash recovery

Startup:

- load pending transfers;
- validate partial files;
- quarantine invalid runtime records;
- check app-owned sockets;
- mark prior active jobs `Interrupted`;
- allow user resume/retry.

---

# 32. Observability

Local metrics:

- OpenSSH version;
- capability flags;
- connection attempts;
- auth duration by method without secrets;
- host-key decisions;
- master reuse rate;
- control check failures;
- channel open latency;
- disconnect reasons;
- SFTP negotiation;
- directory latency/count;
- transfer throughput/retry;
- forwarding failures;
- askpass timeout;
- reconnect attempts.

Logs exclude:

- password;
- OTP;
- passphrase;
- private key;
- full command;
- full remote path by default;
- remote file contents;
- config secrets;
- host key decision text beyond fingerprint.

Diagnostics may include sanitized host IDs and hashes.

---

# 33. Accessibility

- keyboard-only host manager;
- screen reader labels;
- status not color-only;
- secure fields announced correctly;
- focus trapped in security dialog;
- transfer progress accessible;
- high contrast;
- reduced motion;
- error actions reachable.

---

# Часть V. Implementation Plan

# 34. Gate 0 — prerequisite completion

SSH work begins after:

- base terminal MVP stable;
- ergonomics E1–E5 stable;
- SQLite repository production-ready;
- picker framework production-ready;
- tab model supports `PaneKind`;
- file drop spike possible;
- child lifecycle stable;
- no P0/P1 PTY defects.

---

# 35. Stage S0 — Architecture and security spike (1–2 weeks)

Tasks:

- OpenSSH capability probe;
- master process prototype;
- interactive slave PTY;
- SFTP subsystem prototype;
- askpass prototype;
- host-key prompt;
- GPUI file-drop spike;
- keychain spike;
- Windows capability note;
- threat model.

Exit:

- one auth opens terminal + SFTP;
- no repeated prompt;
- changed host key blocked;
- password/OTP native flow proven;
- no secret logs;
- decision on exact SFTP crate.

---

# 36. Stage S1 — Host manager and persistence (2 weeks)

Tasks:

- schema/migrations;
- folders/tags/favorites;
- quick connect;
- managed host form;
- ssh_config alias import;
- fuzzy search;
- OpenSSH diagnostics;
- keychain references.

Exit:

- 10k hosts virtualized;
- import does not rewrite config;
- secret invariant tests;
- CRUD stable.

---

# 37. Stage S2 — Connection broker and SSH tabs (2–3 weeks)

Tasks:

- connection key;
- master pool;
- socket lifecycle;
- PTY slave;
- refs;
- idle timeout;
- keepalive;
- disconnect/reconnect;
- multiple tabs;
- ProxyJump;
- error UX.

Exit:

- multiple tabs one auth;
- tab close does not kill transfer/master incorrectly;
- stale socket recovery;
- sleep/wake tests;
- TUI matrix remote.

---

# 38. Stage S3 — SFTP file browser (2–3 weeks)

Tasks:

- SFTP adapter;
- remote path model;
- directory listing;
- metadata;
- breadcrumbs;
- cache;
- hidden files;
- errors;
- remote browser UI;
- bounded recursive search.

Exit:

- filenames with whitespace/newline safe;
- no `ls` parsing;
- 10k directory responsive;
- non-UTF-8 policy tested;
- permission errors safe.

---

# 39. Stage S4 — Smart Transfer (2–3 weeks)

Tasks:

- transfer queue;
- upload/download;
- progress;
- conflict;
- `.part`;
- finalize;
- cancel/retry;
- drag-and-drop;
- file dialog;
- recursive directories;
- notifications.

Exit:

- large file stress;
- interrupted transfer;
- disk full;
- network loss;
- no partial target corruption under supported finalize path;
- file drop fallback.

---

# 40. Stage S5 — Port forwarding and hardening (2 weeks)

Tasks:

- local/dynamic/remote;
- start/stop;
- profiles;
- loopback warnings;
- reconnect state;
- observability;
- diagnostics;
- accessibility;
- security review.

Exit:

- forwarding matrix;
- conflicts;
- public bind warning;
- master loss propagation;
- 24-hour soak.

---

# 41. Stage S6 — Enhanced Remote integration (2–3 weeks, can follow 1.0)

Tasks:

- remote script package;
- SFTP install;
- version/nonce;
- zsh/bash hooks;
- remote OSC state machine;
- native remote input;
- remote blocks/history;
- remote `Ctrl+R`/`Ctrl+T`;
- uninstall.

Exit:

- Oh My Zsh/Starship/P10k remote;
- classic fallback;
- no regex prompt guessing;
- remote TUI protection;
- explicit install/uninstall.

---

# 42. Realistic estimate

For two senior Rust engineers:

- minimum SSH Manager with terminal + basic upload/download: 6–8 weeks;
- production SSH Manager 1.0 from this document: 10–14 weeks;
- Enhanced Remote blocks: additional 2–3 weeks;
- Windows parity: separate estimate after spike.

The original estimate of 2.5–3 weeks is suitable only for a narrow prototype and does not cover host-key UX, native askpass, structured SFTP, transfer recovery, port forwarding, security review and full test matrix.

---

# Часть VI. Testing

# 43. Unit tests

- connection key;
- pool refs;
- state machines;
- socket path;
- stale cleanup;
- argument builders;
- auth prompt classification;
- secret redaction;
- known-host policy;
- remote path;
- conflict policy;
- resume validation;
- transfer scheduler;
- forwarding validation;
- SQLite migrations.

---

# 44. OpenSSH integration matrix

## Authentication

- agent;
- encrypted key;
- password;
- keyboard-interactive;
- OTP;
- FIDO/security key;
- certificates;
- wrong credential;
- prompt timeout;
- canceled prompt.

## Config

- Include;
- Host wildcard;
- Match;
- ProxyJump;
- ProxyCommand passthrough;
- custom port/user;
- IdentityFile;
- IdentitiesOnly;
- custom known_hosts;
- canonicalization.

## Host keys

- unknown;
- known;
- changed;
- hashed known_hosts;
- multiple keys;
- rotation;
- accept-new;
- strict.

---

# 45. Remote terminal matrix

- zsh;
- bash;
- fish classic mode;
- Vim/Neovim;
- tmux/screen;
- htop/btop;
- less;
- fzf;
- lazygit;
- sudo;
- REPL;
- resize;
- mouse;
- clipboard;
- signals;
- disconnect;
- sleep/wake.

---

# 46. SFTP matrix

- OpenSSH server;
- server without SFTP;
- permission denied;
- read-only;
- chroot;
- symlink;
- broken symlink;
- large directory;
- 0-byte file;
- sparse file;
- >4 GiB;
- Unicode;
- non-UTF-8;
- newline filename;
- long path;
- disk full;
- quota;
- server restart;
- extension missing.

---

# 47. Transfer stress

- 100 GiB file;
- 100k small files;
- 10 concurrent queued;
- cancel at each state;
- reconnect mid-transfer;
- resume mismatch;
- source changes;
- destination changes;
- local disk full;
- remote disk full;
- app crash;
- master crash;
- SFTP channel crash;
- overwrite conflict;
- symlink cycle;
- bandwidth limit.

---

# 48. Forwarding tests

- local loopback;
- dynamic SOCKS;
- remote;
- port conflict;
- privileged port;
- public bind;
- server rejects forwarding;
- allocated remote port;
- master disconnect;
- restart;
- multiple forwards;
- cancel.

---

# 49. Security tests

- malicious askpass prompt;
- IPC spoof;
- stale nonce;
- helper replacement;
- path traversal;
- control characters;
- malicious filename;
- changed host key;
- hostile `ssh_config`;
- ProxyCommand timeout;
- secret in logs;
- crash dump redaction;
- keychain denial;
- known_hosts permission failure.

---

# 50. Fuzz targets

- remote path decoder;
- SFTP metadata conversion;
- host config model;
- askpass messages;
- transfer state events;
- fingerprint parser;
- OpenSSH diagnostic parser;
- non-UTF-8 display;
- file conflict resolver;
- forwarding spec.

---

# Часть VII. Risks

# 51. Key risks

| ID | Risk | Impact | Mitigation |
|---|---|---:|---|
| R-SSH-01 | OpenSSH version/platform divergence | High | capability probe, adapter, macOS gate |
| R-SSH-02 | Askpass prompt ambiguity | High | no auto-store OTP, explicit UX |
| R-SSH-03 | Host-key bypass temptation | Critical | hard invariant, tests |
| R-SSH-04 | Stale control socket | High | owned runtime records, exact check |
| R-SSH-05 | Master option collision | High | complete connection key |
| R-SSH-06 | SFTP crate defects | High | adapter, pin, audit, fork plan |
| R-SSH-07 | Transfer cancel already sent | Medium | reconciliation, state UX |
| R-SSH-08 | Remote non-UTF-8 names | Medium | raw-byte path type |
| R-SSH-09 | Network loss | High | state propagation, resume/retry |
| R-SSH-10 | Drag/drop GPUI limitations | Medium | file-dialog fallback |
| R-SSH-11 | ProxyJump auth complexity | High | master-first, restrictions |
| R-SSH-12 | Remote OSC spoofing | High | nonce/confidence |
| R-SSH-13 | Agent forwarding exposure | Critical | off by default |
| R-SSH-14 | Public forwarding exposure | Critical | loopback default, warning |
| R-SSH-15 | Scope growth into file manager | High | explicit out-of-scope |

---

# 52. Failure and degradation matrix

| Failure | Degradation |
|---|---|
| OpenSSH missing | local terminal works; SSH disabled |
| ControlMaster unsupported | interactive fallback; Smart Transfer gated |
| SFTP unavailable | simple transfer fallback; browser disabled |
| Keychain unavailable | session-only secrets |
| Askpass helper fails | terminal auth fallback only if explicit |
| SQLite unavailable | in-memory host list unavailable; config aliases still quick-connect |
| Remote integration absent | Classic Remote |
| Transfer persistence corrupt | quarantine; new queue |
| Git/ergonomics unavailable | SSH terminal unaffected |
| Drag/drop unavailable | file dialog |
| Forwarding unsupported | terminal remains usable |

---

# Часть VIII. Acceptance Criteria

# 53. SSH Manager

- host can be created and found;
- config alias can be imported as reference;
- no dotfile rewrite;
- one click starts connection;
- folders/tags/favorites work;
- 10k hosts remain responsive.

# 54. Security

- unknown key shown with fingerprint;
- changed key blocked;
- no `StrictHostKeyChecking=no`;
- password optionally stored only in OS keychain;
- OTP never stored;
- agent forwarding off;
- public forwarding warning;
- no raw secrets in DB/logs.

# 55. Connection multiplexing

- initial auth once;
- second terminal tab no repeated auth;
- SFTP no repeated auth;
- closing one tab preserves others;
- transfer preserves master lease;
- idle master closes according to policy;
- stale socket recovered.

# 56. Remote terminal

- Vim/tmux/htop work;
- resize works;
- signals work;
- network loss is visible;
- reconnect opens new channel;
- no false promise of process restoration;
- Classic Remote works without hooks.

# 57. Smart Transfer

- structured browser;
- upload/download;
- progress;
- cancel/retry;
- conflict;
- safe paths;
- large files;
- drag/drop + file dialog;
- no remote `ls` parsing;
- no command block pollution.

# 58. Port forwarding

- local/dynamic/remote;
- loopback default;
- start/stop;
- connection failure visible;
- public exposure requires warning;
- forwarding state follows master.

# 59. Enhanced Remote

When included:

- verified integration;
- native input;
- remote blocks;
- remote CWD;
- remote history;
- remote `Ctrl+R`;
- remote `Ctrl+T`;
- TUI keys untouched;
- uninstall works.

---

# 60. Definition of Done

Каждый SSH feature должен иметь:

1. domain model;
2. typed error;
3. state machine;
4. timeout;
5. cancellation;
6. bounded resources;
7. redacted logs;
8. security review;
9. unit tests;
10. integration tests;
11. performance benchmark;
12. accessibility;
13. settings;
14. documentation;
15. failure UX;
16. platform capability matrix;
17. child reaping;
18. no UI blocking I/O;
19. no secret persistence in SQLite;
20. no terminal-core regression;
21. no hidden authentication prompt;
22. no host-key bypass;
23. no local shell interpolation;
24. no remote `ls` parsing;
25. no stale response application.

---

# 61. Settings

```toml
[ssh]
enabled = true
openssh_path = "auto"
connection_idle_timeout = "10m"
server_alive_interval = 15
server_alive_count_max = 3
host_key_policy = "ask"
remember_recent_hosts = true

[ssh.authentication]
prefer_agent = true
allow_password_storage = true
store_key_passphrases = false
max_prompt_count = 8
prompt_timeout_seconds = 120

[ssh.multiplexing]
enabled = true
runtime_directory = "auto"
control_persist = "10m"
max_connections = 32

[ssh.remote]
default_mode = "classic"
enhanced_integration = "ask"
default_upload_path = "~"

[ssh.sftp]
enabled = true
directory_cache_ttl_ms = 1000
max_directory_entries = 100000
max_recursive_depth = 25
follow_symlinks = false

[ssh.transfers]
global_concurrency = 4
per_host_concurrency = 2
persist_active_jobs = true
retain_completed_days = 14
partial_file_policy = "keep"
overwrite_policy = "ask"
preserve_timestamps = true
preserve_permissions = false
bandwidth_limit_kib = 0

[ssh.forwarding]
allow_remote = true
default_bind = "127.0.0.1"
warn_public_bind = true

[ssh.security]
agent_forwarding_default = false
x11_forwarding_default = false
legacy_scp_default = false
```

---

# 62. Theme tokens

```toml
[ssh_colors]
host_online = "#a6da95"
host_connecting = "#eed49f"
host_error = "#ed8796"
host_offline = "#7f8790"
trust_warning = "#f5a97f"
transfer_upload = "#8bd5ca"
transfer_download = "#7dc4e4"
forward_active = "#c6a0f6"
remote_badge_bg = "#263445"
remote_badge_fg = "#b8c0cc"
```

No state is color-only.

---

# 63. Open questions before engineering kickoff

1. Exact OpenSSH minimum version for macOS release?
2. Exact pinned `openssh-sftp-client` version?
3. Should password storage be enabled by default or opt-in globally?
4. Should Enhanced Remote ship in SSH 1.0 or 1.1?
5. Transfer history persistence default?
6. Should recursive directory transfer be blocking Must or Should?
7. Is remote delete included in 1.0?
8. Should `accept-new` be exposed in UI?
9. Should local port forwarding auto-start on app launch?
10. Should host environment classifications influence warning UX?
11. Is key generation part of 1.0?
12. What is the Windows fallback backend?
13. Is Linux Secret Service a release dependency or session-only fallback?
14. Should remote wrapper mode be experimental?
15. Should completed transfer events appear in block timeline?

---

# 64. Final architecture decision

Nexus SSH is implemented as a layered extension, not as a second terminal engine and not as a custom SSH stack.

Final model:

1. System OpenSSH owns secure transport and authentication semantics.
2. Dedicated master broker owns shared connection lifecycle.
3. Interactive SSH channels use existing `portable-pty` and terminal core.
4. SFTP channels bypass terminal emulation.
5. Rust SFTP adapter provides structured filesystem operations.
6. OS keychain stores optional secrets; SQLite stores references.
7. System known_hosts remains authoritative.
8. Classic Remote guarantees compatibility.
9. Enhanced Remote restores Nexus native input and blocks only after verified integration.
10. Transfer queue provides reliable upload/download UX.
11. Port forwarding is attached to managed masters.
12. All failure paths degrade without breaking local terminal operation.

This architecture provides the practical value of a Termius-class SSH client while preserving the core strengths of Nexus: native GPUI UX, semantic blocks, controlled state ownership, bounded resources and terminal compatibility.

---

# 65. Проверенные технические основания

1. OpenSSH `ssh_config`: `ControlMaster`, `ControlPath`, `ControlPersist`, `StrictHostKeyChecking`, `UpdateHostKeys`, `ServerAliveInterval`.
   - https://man.openbsd.org/ssh_config

2. OpenSSH `ssh`: `-G`, `-O`, `-S`, `-T`, `-t`, `SSH_ASKPASS`, `SSH_ASKPASS_REQUIRE`.
   - https://man.openbsd.org/ssh

3. OpenSSH `scp`: SFTP transport by default since OpenSSH 9.0; legacy SCP via `-O`.
   - https://man.openbsd.org/scp

4. OpenSSH `sftp`: batch behavior, resume, fsync, recursive transfer and request limits.
   - https://man.openbsd.org/sftp

5. `openssh-sftp-client`: Rust SFTP v3 API over an SSH-launched SFTP subsystem.
   - https://docs.rs/openssh-sftp-client

6. `openssh` Rust crate: OpenSSH ControlMaster-based command multiplexing.
   - https://docs.rs/openssh

7. `keyring` Rust crate: platform credential stores.
   - https://docs.rs/keyring

---

**Конец документа.**
