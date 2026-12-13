//! Native prompt ergonomics coordinated independently for every pane.
//!
//! The native editor remains the only owner of the draft. Providers only
//! return immutable, generation-bound suggestions and replacement ranges.

pub mod next_command;
mod specs;

use flume::{Receiver, Sender};
use next_command::{
    NextCommandCandidate, NextCommandFeedback, NextCommandSource, NextCommandState,
    NextCommandSuppressReason, ZeroStatePredictionContext, command_reintroduces_draft,
};
use nexus_domain::{
    ByteRange, CandidateId, CompletionConfig, InteractionMode, RequestId, SessionId, ShellFamily,
};
use nexus_history::{HistoryService, HistoryTransitionResult};
use nexus_intelligence::{
    CancellationToken, CommandTokenState, FileCandidate, FileScanOptions, FileScanRequest,
    FileScanner, GitContext, GitContextService, GitRefRequest, QuoteContext, ShellCatalog,
    ShellSymbolKind, SyntaxAnalysis, analyze_shell, command_segments, command_tokens,
    extract_path_highlight_tokens, quoter_for,
};
use parking_lot::{Mutex, RwLock};
use smallvec::SmallVec;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    env,
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};
use thiserror::Error;
use unicode_segmentation::UnicodeSegmentation;

const COMPLETION_QUEUE_CAPACITY: usize = 64;
const COMPLETION_RESULT_CAPACITY: usize = 8;
const MAX_ACTIVE_COMPLETION_BYTES: usize = 16 * 1024 * 1024;
const MAX_ENVIRONMENT_PATH_CACHES: usize = 64;
const SHELL_PATH_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ErgonomicsMode {
    Disabled,
    Disconnected,
    TerminalFallback,
    #[default]
    PromptIdle,
    Editing,
    CompletionOpen,
    HistoryOpen,
    FilePickerOpen,
    Submitting,
    Running,
    InlinePassthrough,
    AlternateScreen,
}

impl ErgonomicsMode {
    #[must_use]
    pub fn from_interaction(mode: InteractionMode, prompt_has_text: bool) -> Self {
        match mode {
            InteractionMode::NativePrompt if prompt_has_text => Self::Editing,
            InteractionMode::NativePrompt => Self::PromptIdle,
            InteractionMode::InlinePassthrough => Self::InlinePassthrough,
            InteractionMode::AlternateScreenCapture => Self::AlternateScreen,
            InteractionMode::ClassicTerminalFallback => Self::TerminalFallback,
        }
    }

    #[must_use]
    pub const fn allows_prompt_features(self) -> bool {
        matches!(
            self,
            Self::PromptIdle
                | Self::Editing
                | Self::CompletionOpen
                | Self::HistoryOpen
                | Self::FilePickerOpen
        )
    }
}

// These flags are independent snapshots of editor/input state, not a single state machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug)]
pub struct EditorSnapshot {
    pub session_id: SessionId,
    pub generation: u64,
    pub text: Arc<str>,
    pub cursor_byte: usize,
    pub selection: Option<ByteRange>,
    pub cwd: Option<Arc<PathBuf>>,
    pub git_root: Option<Arc<PathBuf>>,
    pub shell_family: ShellFamily,
    pub prompt_confirmed: bool,
    pub interaction_mode: InteractionMode,
    pub ime_active: bool,
    pub paste_active: bool,
    pub password_like: bool,
    pub remote_context: bool,
}

impl EditorSnapshot {
    #[must_use]
    pub fn empty(session_id: SessionId) -> Self {
        Self {
            session_id,
            generation: 0,
            text: Arc::from(""),
            cursor_byte: 0,
            selection: None,
            cwd: None,
            git_root: None,
            shell_family: ShellFamily::Unknown,
            prompt_confirmed: false,
            interaction_mode: InteractionMode::ClassicTerminalFallback,
            ime_active: false,
            paste_active: false,
            password_like: false,
            remote_context: false,
        }
    }

    #[must_use]
    pub fn valid_cursor(&self) -> usize {
        let mut cursor = self.cursor_byte.min(self.text.len());
        while cursor > 0 && !self.text.is_char_boundary(cursor) {
            cursor -= 1;
        }
        cursor
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Suggestion {
    pub generation: u64,
    pub replacement: ByteRange,
    pub full_text: Arc<str>,
    pub suffix: Arc<str>,
    pub source: CompletionSource,
}

impl Suggestion {
    #[must_use]
    pub fn accept_all(&self, buffer: &str) -> Option<String> {
        apply_replacement(buffer, self.replacement, &self.full_text)
    }

    #[must_use]
    pub fn accept_next_word(&self, buffer: &str) -> Option<String> {
        let accepted = self
            .suffix
            .split_word_bound_indices()
            .find_map(|(index, segment)| {
                if segment.trim().is_empty() {
                    None
                } else {
                    Some(index + segment.len())
                }
            })
            .unwrap_or(self.suffix.len());
        let insertion = &self.suffix[..accepted];
        let cursor = self.replacement.end;
        apply_replacement(buffer, ByteRange::new(cursor, cursor), insertion)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CompletionKind {
    Command,
    Alias,
    Function,
    Builtin,
    Subcommand,
    Option,
    Argument,
    File,
    Directory,
    GitRef,
    History,
    Environment,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum CompletionGroup {
    Commands,
    AliasesAndFunctions,
    Subcommands,
    Options,
    Arguments,
    Files,
    Directories,
    GitBranchesAndTags,
    History,
    Environment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandValidityState {
    KnownExecutable,
    KnownBuiltin,
    KnownAlias,
    KnownFunction,
    /// The typed command is not exact yet, but at least one command available
    /// in the current environment starts with this prefix.
    KnownPrefix,
    /// Exact command from the curated per-OS dictionary. It is a known word even when the
    /// client cannot verify the remote executable (remote SSH panes have no remote PATH
    /// catalog), so it must not fall back to the neutral "unknown" colour.
    KnownDictionary,
    ExistingExecutablePath,
    Missing,
    NotExecutablePath,
    PermissionDenied,
    Dynamic,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandDecoration {
    pub range: ByteRange,
    pub state: CommandValidityState,
    pub detail: Option<Arc<str>>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum InputSemanticKind {
    CommandExact,
    CommandPrefix,
    CommandMissing,
    Subcommand,
    PlainText,
    ExistingPath,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InputSemanticSpan {
    pub range: ByteRange,
    pub kind: InputSemanticKind,
}

/// Immutable, generation-bound presentation snapshot for composer semantics.
///
/// The snapshot intentionally contains no editor or completion UI state. It is
/// safe to discard wholesale when a newer editor generation is available.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticDecorationSnapshot {
    pub generation: u64,
    pub text: Arc<str>,
    pub spans: Vec<InputSemanticSpan>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CompletionSource {
    ShellCatalog,
    StaticSpec,
    Executable,
    Filesystem,
    History,
    ContextualHistory,
    ContextualPrefix,
    Environment,
    Git,
    Project,
    /// A candidate computed by the user's own shell completion system (bash-completion,
    /// PowerShell `TabExpansion2`). This is the native, per-command layer.
    ShellBridge,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompletionTrigger {
    Explicit,
    Tab,
    PathContext,
    Prefetch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathCandidateMetadata {
    pub absolute_path: PathBuf,
    pub directory: bool,
}

#[derive(Clone, Debug)]
pub struct CompletionCandidate {
    pub candidate_id: CandidateId,
    pub replacement: ByteRange,
    pub insert_text: Arc<str>,
    pub display_text: Arc<str>,
    pub description: Option<Arc<str>>,
    pub kind: CompletionKind,
    pub group: CompletionGroup,
    pub source: CompletionSource,
    pub match_positions: SmallVec<[u32; 16]>,
    pub score: f32,
    pub append_space: bool,
    pub append_separator: bool,
    pub path_metadata: Option<PathCandidateMetadata>,
}

impl CompletionCandidate {
    #[must_use]
    pub fn apply(&self, buffer: &str) -> Option<String> {
        let mut value = self.insert_text.to_string();
        if self.append_separator && !ends_with_shell_separator(&value) {
            value.push(std::path::MAIN_SEPARATOR);
        }
        if self.append_space {
            value.push(' ');
        }
        apply_replacement(buffer, self.replacement, &value)
    }
}

#[derive(Clone, Debug)]
pub struct CompletionRequest {
    pub request_id: RequestId,
    pub generation: u64,
    pub session_id: SessionId,
    pub shell_family: ShellFamily,
    pub buffer: Arc<str>,
    pub cursor_byte: usize,
    pub cwd: Arc<PathBuf>,
    pub git_root: Option<Arc<PathBuf>>,
    pub trigger: CompletionTrigger,
    pub deadline: Instant,
    pub remote_context: bool,
    pub remote_platform: Option<Arc<str>>,
    pub cancellation: CancellationToken,
}

#[derive(Clone, Debug)]
pub struct CompletionBatch {
    pub request_id: RequestId,
    pub generation: u64,
    pub candidates: Vec<CompletionCandidate>,
    pub complete: bool,
    pub degraded_providers: Vec<CompletionSource>,
}

#[derive(Debug, Error)]
pub enum CompletionError {
    #[error("completion service is busy")]
    Busy,
    #[error("completion service is unavailable")]
    Unavailable,
}

/// How a command consumes its first non-option argument. The completion worker uses this to
/// choose a filesystem provider instead of dumping files after every command.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ArgumentPolicy {
    /// No filesystem arguments worth completing.
    #[default]
    None,
    /// Existing files and directories.
    Entries,
    /// Existing directories only (`cd`, `pushd`).
    Directories,
}

/// Where a command's named tasks come from. The dictionary decides, so the provider does not
/// keep a list of package managers and build tools in Rust.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TaskSource {
    #[default]
    None,
    /// `package.json` scripts (`npm run`, `pnpm`, `yarn`, `bun`).
    Node,
    /// `justfile` recipes.
    Just,
    /// `Makefile` targets.
    Make,
}

#[derive(Clone, Debug, Default)]
pub struct StaticCommandSpec {
    pub command: String,
    pub options: Vec<(String, String)>,
    pub subcommands: Vec<(String, String)>,
    pub argument_policy: ArgumentPolicy,
    /// The argument slot accepts Git branches, tags and revisions (`git checkout`).
    pub accepts_refs: bool,
    /// Named tasks to read from the project (`package.json`, `justfile`, `Makefile`).
    pub task_source: TaskSource,
    /// Platforms where the command exists (`linux`, `macos`, `windows`). Empty means all.
    pub platforms: Vec<String>,
    /// Linux distributions for package managers. Empty means every distribution.
    pub distros: Vec<String>,
    /// Platform names that must hide the command (for example `alpine` for systemctl).
    pub exclude_platforms: Vec<String>,
    /// Nested subcommand nodes (`docker compose up`).
    pub children: Vec<StaticCommandSpec>,
}

impl StaticCommandSpec {
    #[must_use]
    pub fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|child| child.command == name)
    }

    /// Case-insensitive child lookup for shells such as PowerShell and cmd.
    #[must_use]
    pub fn child_ignore_case(&self, name: &str) -> Option<&Self> {
        self.children
            .iter()
            .find(|child| child.command.eq_ignore_ascii_case(name))
    }
}

type EnvironmentPathCatalog = Option<Vec<String>>;
type EnvironmentPathCacheMap = HashMap<String, EnvironmentPathCatalog>;
type EnvironmentPathCaches = Arc<RwLock<EnvironmentPathCacheMap>>;

#[derive(Clone)]
pub struct CompletionBroker {
    sender: Sender<CompletionJob>,
    catalog: Arc<RwLock<ShellCatalog>>,
    path_cache: Arc<RwLock<Vec<String>>>,
    environment_path_caches: EnvironmentPathCaches,
    specs: Arc<Vec<StaticCommandSpec>>,
}

impl std::fmt::Debug for CompletionBroker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompletionBroker").finish_non_exhaustive()
    }
}

struct CompletionJob {
    request: CompletionRequest,
    result: Sender<CompletionBatch>,
}

struct ProviderContext {
    filesystem: FileScanner,
    git: GitContextService,
    catalog: Arc<RwLock<ShellCatalog>>,
    path_cache: Arc<RwLock<Vec<String>>>,
    specs: Arc<Vec<StaticCommandSpec>>,
}

impl CompletionBroker {
    #[must_use]
    pub fn new(_history: HistoryService, filesystem: FileScanner, git: GitContextService) -> Self {
        let (sender, receiver) = flume::bounded::<CompletionJob>(COMPLETION_QUEUE_CAPACITY);
        let catalog = Arc::new(RwLock::new(ShellCatalog::default()));
        let path_cache = Arc::new(RwLock::new(Vec::new()));
        spawn_path_cache_refresh(&path_cache);
        let specs = Arc::new(specs::load_specs());
        let context = Arc::new(ProviderContext {
            filesystem,
            git,
            catalog: Arc::clone(&catalog),
            path_cache: Arc::clone(&path_cache),
            specs: Arc::clone(&specs),
        });
        for index in 0..4 {
            let receiver = receiver.clone();
            let context = Arc::clone(&context);
            thread::Builder::new()
                .name(format!("nexus-completion-{index}"))
                .spawn(move || completion_worker(&receiver, &context))
                .expect("spawn completion worker");
        }
        Self {
            sender,
            catalog,
            path_cache,
            environment_path_caches: Arc::new(RwLock::new(HashMap::new())),
            specs,
        }
    }

    pub fn request(
        &self,
        request: CompletionRequest,
    ) -> Result<Receiver<CompletionBatch>, CompletionError> {
        let (result, receiver) = flume::bounded(COMPLETION_RESULT_CAPACITY);
        self.sender
            .try_send(CompletionJob { request, result })
            .map_err(|error| match error {
                flume::TrySendError::Full(_) => CompletionError::Busy,
                flume::TrySendError::Disconnected(_) => CompletionError::Unavailable,
            })?;
        Ok(receiver)
    }

    #[must_use]
    pub fn update_shell_catalog(&self, catalog: ShellCatalog) -> bool {
        let mut current = self.catalog.write();
        if *current == catalog {
            return false;
        }
        *current = catalog;
        true
    }

    pub fn refresh_path_cache(&self) {
        spawn_path_cache_refresh(&self.path_cache);
    }

    pub fn refresh_environment_path_cache(&self, digest: &str, path: OsString) {
        {
            let mut caches = self.environment_path_caches.write();
            if caches.contains_key(digest) {
                return;
            }
            if caches.len() >= MAX_ENVIRONMENT_PATH_CACHES {
                tracing::warn!(
                    digest,
                    "workspace PATH catalog cache limit reached; command validity remains neutral"
                );
                return;
            }
            caches.insert(digest.to_owned(), None);
        }
        spawn_environment_path_cache_refresh(&self.environment_path_caches, digest, path);
    }

    /// Returns true when a known static CLI specification confirms that the current buffer is
    /// already a shell invocation (for example `docker ps` or `git status`). This lets command
    /// tips distinguish product-prefixed natural language such as `docker processes` from a real
    /// CLI subcommand without adding human-language keyword rules.
    #[must_use]
    pub fn is_known_static_invocation(&self, buffer: &str) -> bool {
        static_invocation_is_known(self.specs.as_slice(), buffer)
    }

    /// Returns whether the executable catalog for the active environment has finished loading.
    ///
    /// Command tips use this to distinguish "definitely unavailable" from "capability cache not
    /// ready yet". Treating an empty loading cache as authoritative would suppress otherwise valid
    /// SSH/traceroute/Docker intents during startup.
    #[must_use]
    pub fn command_availability_known_for_environment(
        &self,
        environment_digest: Option<&str>,
    ) -> bool {
        let process_executables = self.path_cache.read();
        let environment_caches = self.environment_path_caches.read();
        match environment_digest {
            Some(digest) => matches!(environment_caches.get(digest), Some(Some(_))),
            None => !process_executables.is_empty(),
        }
    }

    #[must_use]
    pub fn available_commands_for_environment(
        &self,
        names: &[String],
        shell_family: ShellFamily,
        environment_digest: Option<&str>,
    ) -> HashSet<String> {
        if names.is_empty() {
            return HashSet::new();
        }
        let catalog = self.catalog.read();
        let aliases = catalog
            .names_by_kind(ShellSymbolKind::Alias)
            .collect::<HashSet<_>>();
        let functions = catalog
            .names_by_kind(ShellSymbolKind::Function)
            .collect::<HashSet<_>>();
        let builtins = catalog
            .names_by_kind(ShellSymbolKind::Builtin)
            .chain(static_builtins(shell_family).iter().copied())
            .collect::<HashSet<_>>();
        let process_executables = self.path_cache.read();
        let environment_caches = self.environment_path_caches.read();
        let environment_catalog =
            environment_digest.and_then(|digest| environment_caches.get(digest));
        let executables: &[String] = match (environment_digest, environment_catalog) {
            (Some(_), Some(Some(values))) => values.as_slice(),
            (Some(_), Some(None) | None) => &[],
            (None, _) => process_executables.as_slice(),
        };
        names
            .iter()
            .filter(|name| {
                aliases.contains(name.as_str())
                    || functions.contains(name.as_str())
                    || builtins.contains(name.as_str())
                    || executables
                        .binary_search_by(|candidate| candidate.as_str().cmp(name.as_str()))
                        .is_ok()
            })
            .cloned()
            .collect()
    }

    #[must_use]
    pub fn command_decorations(&self, snapshot: &EditorSnapshot) -> Vec<CommandDecoration> {
        self.command_decorations_for_environment(snapshot, None)
    }

    #[must_use]
    pub fn command_decorations_for_environment(
        &self,
        snapshot: &EditorSnapshot,
        environment_digest: Option<&str>,
    ) -> Vec<CommandDecoration> {
        if snapshot.text.trim().is_empty() || !snapshot.prompt_confirmed {
            return Vec::new();
        }
        let catalog = self.catalog.read();
        let aliases = catalog
            .names_by_kind(ShellSymbolKind::Alias)
            .collect::<HashSet<_>>();
        let functions = catalog
            .names_by_kind(ShellSymbolKind::Function)
            .collect::<HashSet<_>>();
        let builtins = catalog
            .names_by_kind(ShellSymbolKind::Builtin)
            .chain(static_builtins(snapshot.shell_family).iter().copied())
            .collect::<HashSet<_>>();

        let process_executables = self.path_cache.read();
        let environment_caches = self.environment_path_caches.read();
        let environment_catalog =
            environment_digest.and_then(|digest| environment_caches.get(digest));
        let (executables, catalog_loading): (&[String], bool) =
            match (environment_digest, environment_catalog) {
                (Some(_), Some(Some(values))) => (values.as_slice(), false),
                (Some(_), Some(None) | None) => (&[], true),
                (None, _) => (
                    process_executables.as_slice(),
                    process_executables.is_empty(),
                ),
            };

        let case_insensitive = shell_resolves_case_insensitively(snapshot.shell_family);

        command_tokens(&snapshot.text)
            .into_iter()
            .filter_map(|token| {
                let raw = snapshot.text.get(token.range.start..token.range.end)?;
                if token.state == CommandTokenState::Dynamic {
                    return Some(CommandDecoration {
                        range: token.range,
                        state: CommandValidityState::Dynamic,
                        detail: Some(Arc::from(
                            "Dynamic command; validity is resolved by the shell",
                        )),
                    });
                }
                let command = strip_command_quotes(raw);
                if command.is_empty() {
                    return None;
                }
                // A verified environment catalog (a managed workspace) is the only PATH truth
                // for this pane. On a plain remote pane `environment_digest` is `None`, and the
                // local process PATH belongs to the *client* machine: letting it answer made a
                // Debian host show `hto` green because macOS had `htop` on PATH, while the
                // exact `htop` landed on the neutral static-spec branch.
                let local_catalog_authoritative = !snapshot.remote_context
                    || environment_digest.is_some_and(|_| {
                        matches!(environment_catalog, Some(Some(_)))
                    });
                let executable_known = local_catalog_authoritative
                    && catalog_contains_name(executables, command, case_insensitive);
                let prefix_known = names_have_prefix(&aliases, command, case_insensitive)
                    || names_have_prefix(&functions, command, case_insensitive)
                    || names_have_prefix(&builtins, command, case_insensitive)
                    // The curated dictionary is the remote platform truth available to the
                    // client; a prefix that matches one of its commands is a useful hint.
                    || self.specs.iter().any(|spec| {
                        command_name_starts_with(&spec.command, command, case_insensitive)
                    })
                    || (local_catalog_authoritative
                        && catalog_has_name_prefix(executables, command, case_insensitive));
                let (state, detail) = if command.contains('/') || command.starts_with('~') {
                    (
                        CommandValidityState::Unknown,
                        Some(Arc::from(
                            "Direct command path validation is pending filesystem validation",
                        )),
                    )
                } else if names_contain(&aliases, command, case_insensitive) {
                    (
                        CommandValidityState::KnownAlias,
                        Some(Arc::from("Shell alias")),
                    )
                } else if names_contain(&functions, command, case_insensitive) {
                    (
                        CommandValidityState::KnownFunction,
                        Some(Arc::from("Shell function")),
                    )
                } else if names_contain(&builtins, command, case_insensitive) {
                    (
                        CommandValidityState::KnownBuiltin,
                        Some(Arc::from("Shell builtin")),
                    )
                } else if executable_known {
                    (
                        CommandValidityState::KnownExecutable,
                        Some(Arc::from("Executable from current PATH")),
                    )
                } else if self
                    .specs
                    .iter()
                    .any(|spec| command_name_eq(&spec.command, command, case_insensitive))
                {
                    (
                        if snapshot.remote_context {
                            CommandValidityState::KnownDictionary
                        } else {
                            CommandValidityState::Unknown
                        },
                        Some(Arc::from(
                            if snapshot.remote_context {
                                "Command from the curated dictionary for the remote OS"
                            } else {
                                "Known completion command; executable not detected in the current environment"
                            },
                        )),
                    )
                } else if prefix_known && command_prefix_is_live(&snapshot.text, token.range) {
                    (
                        CommandValidityState::KnownPrefix,
                        Some(Arc::from(
                            "At least one command in the current environment matches this prefix while the token is live",
                        )),
                    )
                } else if snapshot.remote_context || catalog_loading {
                    (
                        CommandValidityState::Unknown,
                        Some(Arc::from(if snapshot.remote_context {
                            "Remote command catalog unavailable"
                        } else {
                            "Command catalog is still loading"
                        })),
                    )
                } else {
                    (
                        CommandValidityState::Missing,
                        Some(Arc::from("Command not found in the current environment")),
                    )
                };
                Some(CommandDecoration {
                    range: token.range,
                    state,
                    detail,
                })
            })
            .collect()
    }

    /// Build the semantic presentation model for the current editor snapshot.
    ///
    /// This method is intentionally in-memory only. It reuses the already
    /// loaded command catalog and static completion signatures; filesystem
    /// path truth is merged later by the existing async path-validation service.
    #[must_use]
    pub fn semantic_decorations_for_environment(
        &self,
        snapshot: &EditorSnapshot,
        environment_digest: Option<&str>,
    ) -> SemanticDecorationSnapshot {
        let command_decorations =
            self.command_decorations_for_environment(snapshot, environment_digest);
        self.semantic_decorations_from_commands(snapshot, &command_decorations)
    }

    /// Build composer semantics from command validity that was already computed
    /// for the same editor snapshot. UI callers use this variant to avoid doing
    /// the command-catalog lookup twice on every edit.
    #[must_use]
    pub fn semantic_decorations_from_commands(
        &self,
        snapshot: &EditorSnapshot,
        command_decorations: &[CommandDecoration],
    ) -> SemanticDecorationSnapshot {
        let mut spans = command_decorations
            .iter()
            .filter_map(|decoration| {
                let kind = match decoration.state {
                    CommandValidityState::KnownExecutable
                    | CommandValidityState::KnownBuiltin
                    | CommandValidityState::KnownAlias
                    | CommandValidityState::KnownFunction
                    | CommandValidityState::KnownDictionary
                    | CommandValidityState::ExistingExecutablePath => {
                        InputSemanticKind::CommandExact
                    }
                    CommandValidityState::KnownPrefix => InputSemanticKind::CommandPrefix,
                    CommandValidityState::Missing
                    | CommandValidityState::NotExecutablePath
                    | CommandValidityState::PermissionDenied => InputSemanticKind::CommandMissing,
                    CommandValidityState::Dynamic | CommandValidityState::Unknown => return None,
                };
                Some(InputSemanticSpan {
                    range: decoration.range,
                    kind,
                })
            })
            .collect::<Vec<_>>();

        for segment in command_segments(&snapshot.text) {
            let Some(command_token) = segment.commands.last() else {
                continue;
            };
            let Some(raw_command) = snapshot
                .text
                .get(command_token.range.start..command_token.range.end)
            else {
                continue;
            };
            let command = strip_command_quotes(raw_command);
            let case_insensitive = shell_resolves_case_insensitively(snapshot.shell_family);
            let command_is_resolved = command_decorations.iter().any(|decoration| {
                decoration.range == command_token.range
                    && matches!(
                        decoration.state,
                        CommandValidityState::KnownExecutable
                            | CommandValidityState::KnownBuiltin
                            | CommandValidityState::KnownAlias
                            | CommandValidityState::KnownFunction
                            | CommandValidityState::KnownDictionary
                            | CommandValidityState::ExistingExecutablePath
                    )
            });
            // Walk the nested dictionary and mark every exact subcommand token. This is what
            // makes `docker compose up` read as three known words instead of one command and two
            // anonymous arguments.
            let mut subcommands = Vec::new();
            if command_is_resolved
                && let Some(mut node) = self
                    .specs
                    .iter()
                    .find(|spec| command_name_eq(&spec.command, command, case_insensitive))
            {
                for argument in &segment.arguments {
                    let Some(raw_argument) = snapshot.text.get(argument.start..argument.end) else {
                        break;
                    };
                    let argument_text = strip_command_quotes(raw_argument);
                    if argument_text.is_empty() || argument_text.starts_with('-') {
                        continue;
                    }
                    let Some(child) = node.child(argument_text).or_else(|| {
                        case_insensitive
                            .then(|| node.child_ignore_case(argument_text))
                            .flatten()
                    }) else {
                        break;
                    };
                    subcommands.push(*argument);
                    node = child;
                }
            }

            for argument in segment.arguments {
                spans.push(InputSemanticSpan {
                    range: argument,
                    kind: if subcommands.contains(&argument) {
                        InputSemanticKind::Subcommand
                    } else {
                        InputSemanticKind::PlainText
                    },
                });
            }
        }

        spans.sort_by_key(|span| (span.range.start, span.range.end, span.kind));
        spans.dedup();
        SemanticDecorationSnapshot {
            generation: snapshot.generation,
            text: snapshot.text.clone(),
            spans,
        }
    }
}

fn command_prefix_is_live(buffer: &str, range: ByteRange) -> bool {
    // Prefix coloring is an editing affordance, not permission to treat a completed shell token
    // as executable. Once whitespace/operator/text follows the token, only an exact command may
    // stay green. This makes `freeb` green while typing `freebuff`, but `freeb ` red.
    range.start < range.end && range.end == buffer.len()
}

fn sorted_catalog_contains(catalog: &[String], needle: &str) -> bool {
    catalog
        .binary_search_by(|candidate| candidate.as_str().cmp(needle))
        .is_ok()
}

fn sorted_catalog_has_prefix(catalog: &[String], prefix: &str) -> bool {
    if prefix.is_empty() || catalog.is_empty() {
        return false;
    }
    let index = catalog.partition_point(|candidate| candidate.as_str() < prefix);
    catalog
        .get(index)
        .is_some_and(|candidate| candidate.starts_with(prefix))
}

/// Whether the shell resolves command names without case. PowerShell and cmd do; POSIX shells
/// do not. The rule follows the *shell family*, not the host OS, so a Bash pane on an SSH host
/// keeps case-sensitive matching.
fn shell_resolves_case_insensitively(shell: ShellFamily) -> bool {
    matches!(shell, ShellFamily::PowerShell | ShellFamily::Cmd)
}

fn command_name_eq(candidate: &str, command: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        candidate.eq_ignore_ascii_case(command)
    } else {
        candidate == command
    }
}

fn command_name_starts_with(candidate: &str, prefix: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        candidate
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    } else {
        candidate.starts_with(prefix)
    }
}

fn catalog_contains_name(catalog: &[String], command: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        catalog
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(command))
    } else {
        sorted_catalog_contains(catalog, command)
    }
}

fn catalog_has_name_prefix(catalog: &[String], prefix: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        catalog
            .iter()
            .any(|candidate| command_name_starts_with(candidate, prefix, true))
    } else {
        sorted_catalog_has_prefix(catalog, prefix)
    }
}

fn names_contain(names: &HashSet<&str>, command: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        names
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(command))
    } else {
        names.contains(command)
    }
}

fn names_have_prefix(names: &HashSet<&str>, prefix: &str, case_insensitive: bool) -> bool {
    names
        .iter()
        .any(|candidate| command_name_starts_with(candidate, prefix, case_insensitive))
}

fn strip_command_quotes(value: &str) -> &str {
    value
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .or_else(|| {
            value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
        })
        .unwrap_or(value)
}

fn static_builtins(shell: ShellFamily) -> &'static [&'static str] {
    match shell {
        ShellFamily::Zsh => &[
            "alias", "bg", "builtin", "cd", "command", "echo", "eval", "exec", "exit", "export",
            "false", "fg", "jobs", "printf", "pwd", "read", "set", "source", "test", "true",
            "typeset", "unalias", "unset", "wait", "whence",
        ],
        ShellFamily::Bash | ShellFamily::Unknown => &[
            "alias", "bg", "bind", "builtin", "cd", "command", "declare", "echo", "eval", "exec",
            "exit", "export", "false", "fg", "jobs", "printf", "pwd", "read", "set", "source",
            "test", "true", "type", "unalias", "unset", "wait",
        ],
        ShellFamily::Fish => &[
            "alias",
            "bg",
            "builtin",
            "cd",
            "command",
            "echo",
            "eval",
            "exec",
            "exit",
            "fg",
            "functions",
            "jobs",
            "printf",
            "pwd",
            "read",
            "set",
            "source",
            "test",
            "true",
            "type",
            "wait",
        ],
        // PowerShell and cmd.exe have their own builtins and aliases. Without them `cd ` is
        // classified as a missing executable as soon as a space follows the token, even though
        // the shell resolves it (the Windows composer feedback bug fixed in 156K).
        ShellFamily::PowerShell => &[
            "cd",
            "chdir",
            "clear",
            "cls",
            "copy",
            "cp",
            "del",
            "dir",
            "echo",
            "erase",
            "exit",
            "get-childitem",
            "get-location",
            "ls",
            "md",
            "mkdir",
            "move",
            "mv",
            "popd",
            "pushd",
            "pwd",
            "rd",
            "ren",
            "rename",
            "rm",
            "rmdir",
            "set",
            "set-location",
            "sleep",
            "start",
            "start-process",
            "stop-process",
            "test-connection",
            "test-path",
            "type",
            "where",
            "write-host",
        ],
        ShellFamily::Cmd => &[
            "cd", "chdir", "cls", "copy", "date", "del", "dir", "echo", "erase", "exit", "md",
            "mkdir", "move", "path", "pause", "popd", "prompt", "pushd", "rd", "ren", "rename",
            "rmdir", "set", "start", "time", "title", "type", "ver", "verify", "vol",
        ],
    }
}
fn spawn_path_cache_refresh(path_cache: &Arc<RwLock<Vec<String>>>) {
    let path_cache = Arc::clone(path_cache);
    if let Err(error) = thread::Builder::new()
        .name("nexus-path-catalog".to_owned())
        .spawn(move || {
            *path_cache.write() = read_path_executables();
        })
    {
        tracing::warn!(%error, "failed to spawn PATH catalog refresh");
    }
}

fn spawn_environment_path_cache_refresh(
    caches: &EnvironmentPathCaches,
    digest: &str,
    path: OsString,
) {
    let worker_caches = Arc::clone(caches);
    let worker_digest = digest.to_owned();
    if let Err(error) = thread::Builder::new()
        .name("nexus-workspace-path-catalog".to_owned())
        .spawn(move || {
            let values = read_path_executables_from(&path);
            worker_caches.write().insert(worker_digest, Some(values));
        })
    {
        caches.write().remove(digest);
        tracing::warn!(%error, "failed to spawn workspace PATH catalog refresh");
    }
}

#[derive(Clone, Debug)]
pub struct ErgonomicsController {
    pub session_id: SessionId,
    pub mode: ErgonomicsMode,
    pub editor_generation: u64,
    pub editor_snapshot: EditorSnapshot,
    pub suggestion: Option<Suggestion>,
    pub next_command_state: NextCommandState,
    pub syntax: SyntaxAnalysis,
    pub git_context: GitContext,
    pub overlay_generation: u64,
    hidden_suggestion_generation: Option<u64>,
    next_command_generation: u64,
    next_command_context: Option<ZeroStatePredictionContext>,
    active_next_command_candidate: Option<NextCommandCandidate>,
    active_next_command_accepted: bool,
    last_next_command_feedback: Option<NextCommandFeedback>,
    cancellation: HashMap<&'static str, CancellationToken>,
}

impl ErgonomicsController {
    #[must_use]
    pub fn new(session_id: SessionId) -> Self {
        Self {
            session_id,
            mode: ErgonomicsMode::TerminalFallback,
            editor_generation: 0,
            editor_snapshot: EditorSnapshot::empty(session_id),
            suggestion: None,
            next_command_state: NextCommandState::Idle,
            syntax: SyntaxAnalysis::default(),
            git_context: GitContext::default(),
            overlay_generation: 0,
            hidden_suggestion_generation: None,
            next_command_generation: 0,
            next_command_context: None,
            active_next_command_candidate: None,
            active_next_command_accepted: false,
            last_next_command_feedback: None,
            cancellation: HashMap::new(),
        }
    }

    pub fn update_snapshot(
        &mut self,
        snapshot: EditorSnapshot,
        history: &HistoryService,
        max_buffer_bytes: usize,
        max_suggestion_bytes: usize,
    ) {
        self.update_snapshot_with_suggestion_policy(
            snapshot,
            history,
            max_buffer_bytes,
            max_suggestion_bytes,
            true,
            true,
        );
    }

    pub fn update_snapshot_with_suggestion_policy(
        &mut self,
        mut snapshot: EditorSnapshot,
        history: &HistoryService,
        max_buffer_bytes: usize,
        max_suggestion_bytes: usize,
        allow_history_suggestions: bool,
        allow_contextual_next_command: bool,
    ) {
        if !allow_contextual_next_command
            && (self.next_command_context.is_some()
                || matches!(
                    self.next_command_state,
                    NextCommandState::Pending { .. } | NextCommandState::Ready(_)
                ))
        {
            self.invalidate_next_command(NextCommandSuppressReason::Disabled);
        }
        if snapshot.session_id != self.editor_snapshot.session_id {
            self.invalidate_next_command(NextCommandSuppressReason::SessionChanged);
        } else if matches!(self.next_command_state, NextCommandState::Pending { .. })
            && snapshot.text != self.editor_snapshot.text
        {
            self.invalidate_next_command(NextCommandSuppressReason::Stale);
        }
        self.cancel_all();
        self.editor_generation = self.editor_generation.saturating_add(1);
        snapshot.generation = self.editor_generation;
        snapshot.cursor_byte = snapshot.valid_cursor();
        self.mode =
            ErgonomicsMode::from_interaction(snapshot.interaction_mode, !snapshot.text.is_empty());
        self.syntax = if snapshot.text.len() <= max_buffer_bytes {
            analyze_shell(&snapshot.text)
        } else {
            SyntaxAnalysis::default()
        };
        self.editor_snapshot = snapshot;
        self.suggestion = if allow_history_suggestions {
            let contextual = if allow_contextual_next_command {
                self.compute_contextual_next_command_suggestion(max_suggestion_bytes)
            } else {
                None
            };
            contextual.or_else(|| {
                self.compute_history_suggestion(history, max_buffer_bytes, max_suggestion_bytes)
            })
        } else {
            None
        };
    }

    pub fn transition(&mut self, mode: ErgonomicsMode) {
        if !mode.allows_prompt_features() {
            self.cancel_all();
            self.suppress_next_command(NextCommandSuppressReason::PromptUnavailable);
            self.suggestion = None;
        }
        self.mode = mode;
        self.overlay_generation = self.overlay_generation.saturating_add(1);
    }

    pub fn hide_suggestion(&mut self) {
        self.hidden_suggestion_generation = Some(self.editor_generation);
        self.suggestion = None;
    }

    #[must_use]
    pub fn suggestion_is_current(&self) -> bool {
        self.suggestion
            .as_ref()
            .is_some_and(|value| value.generation == self.editor_generation)
    }

    pub fn begin_next_command_prediction(
        &mut self,
        completed_block_id: nexus_domain::BlockId,
    ) -> u64 {
        self.next_command_generation = self.next_command_generation.saturating_add(1);
        self.next_command_context = None;
        self.active_next_command_candidate = None;
        self.active_next_command_accepted = false;
        if self.suggestion.as_ref().is_some_and(|suggestion| {
            matches!(
                suggestion.source,
                CompletionSource::ContextualHistory | CompletionSource::ContextualPrefix
            )
        }) {
            self.suggestion = None;
        }
        self.next_command_state = NextCommandState::Pending {
            generation: self.next_command_generation,
            completed_block_id,
        };
        self.next_command_generation
    }

    #[must_use]
    pub fn next_command_result_is_current(
        &self,
        generation: u64,
        completed_block_id: nexus_domain::BlockId,
    ) -> bool {
        matches!(
            self.next_command_state,
            NextCommandState::Pending {
                generation: pending_generation,
                completed_block_id: pending_block_id,
            } if pending_generation == generation && pending_block_id == completed_block_id
        )
    }

    pub fn apply_contextual_history_result(
        &mut self,
        completed_block_id: nexus_domain::BlockId,
        result: HistoryTransitionResult,
        max_suggestion_bytes: usize,
    ) -> Option<NextCommandCandidate> {
        if !self.next_command_result_is_current(result.request_generation, completed_block_id) {
            return None;
        }
        let context = ZeroStatePredictionContext::from_history_result(completed_block_id, result);
        self.next_command_context = Some(context);
        let candidate = self.contextual_candidate_for_current_snapshot(max_suggestion_bytes);
        if let Some(candidate) = candidate.as_ref() {
            self.install_contextual_candidate(candidate.clone(), max_suggestion_bytes);
        } else {
            self.next_command_state = NextCommandState::Idle;
            self.active_next_command_candidate = None;
        }
        candidate
    }

    pub fn reselect_contextual_candidate_excluding(
        &mut self,
        excluded_commands: &HashSet<String>,
        max_suggestion_bytes: usize,
    ) -> Option<NextCommandCandidate> {
        let snapshot = &self.editor_snapshot;
        if !self.mode.allows_prompt_features()
            || !snapshot.prompt_confirmed
            || snapshot.selection.is_some()
            || snapshot.ime_active
            || snapshot.paste_active
            || snapshot.password_like
            || snapshot.valid_cursor() != snapshot.text.len()
            || self.hidden_suggestion_generation == Some(snapshot.generation)
        {
            return None;
        }
        let candidate = self
            .next_command_context
            .as_ref()?
            .candidate_for_prefix_excluding(
                &snapshot.text,
                max_suggestion_bytes,
                excluded_commands,
            );
        if let Some(candidate) = candidate.as_ref() {
            self.install_contextual_candidate(candidate.clone(), max_suggestion_bytes);
        } else {
            if self.suggestion.as_ref().is_some_and(|suggestion| {
                matches!(
                    suggestion.source,
                    CompletionSource::ContextualHistory | CompletionSource::ContextualPrefix
                )
            }) {
                self.suggestion = None;
            }
            self.active_next_command_candidate = None;
            self.next_command_state = NextCommandState::Idle;
        }
        candidate
    }

    pub fn suppress_next_command(&mut self, reason: NextCommandSuppressReason) {
        self.next_command_generation = self.next_command_generation.saturating_add(1);
        if reason == NextCommandSuppressReason::PrivateMode {
            self.last_next_command_feedback = None;
        }
        self.next_command_context = None;
        self.active_next_command_candidate = None;
        self.active_next_command_accepted = false;
        if self.suggestion.as_ref().is_some_and(|suggestion| {
            matches!(
                suggestion.source,
                CompletionSource::ContextualHistory | CompletionSource::ContextualPrefix
            )
        }) {
            self.suggestion = None;
        }
        self.next_command_state = NextCommandState::Suppressed {
            generation: self.next_command_generation,
            reason,
        };
    }

    pub fn invalidate_next_command(&mut self, reason: NextCommandSuppressReason) {
        self.suppress_next_command(reason);
        self.next_command_state = NextCommandState::Idle;
    }

    #[must_use]
    pub fn next_command_context(&self) -> Option<&ZeroStatePredictionContext> {
        self.next_command_context.as_ref()
    }

    #[must_use]
    pub fn last_next_command_feedback(&self) -> Option<NextCommandFeedback> {
        self.last_next_command_feedback.clone()
    }

    #[must_use]
    pub fn active_next_command_candidate(&self) -> Option<NextCommandCandidate> {
        self.active_next_command_candidate.clone()
    }

    pub fn note_next_command_suggestion_accepted(&mut self, suggestion: &Suggestion) {
        let Some(candidate) = self.active_next_command_candidate.as_ref() else {
            return;
        };
        if candidate.command.as_ref() == suggestion.full_text.as_ref()
            && matches!(
                suggestion.source,
                CompletionSource::ContextualHistory | CompletionSource::ContextualPrefix
            )
        {
            self.active_next_command_accepted = true;
        }
    }

    pub fn note_submitted_command(&mut self, command: &str) {
        if let Some(candidate) = self.active_next_command_candidate.take() {
            self.last_next_command_feedback = Some(NextCommandFeedback {
                predicted_command: candidate.command,
                source: candidate.source,
                accepted: self.active_next_command_accepted,
                actual_command: Some(Arc::from(command)),
                confidence: candidate.confidence,
                observations: candidate.observations,
            });
        }
        self.active_next_command_accepted = false;
    }

    pub fn clear_next_command_feedback(&mut self) {
        self.active_next_command_candidate = None;
        self.active_next_command_accepted = false;
        self.last_next_command_feedback = None;
    }

    pub fn register_cancellation(&mut self, key: &'static str, token: CancellationToken) {
        if let Some(previous) = self.cancellation.insert(key, token) {
            previous.cancel();
        }
    }

    pub fn cancel_all(&mut self) {
        for (_, token) in self.cancellation.drain() {
            token.cancel();
        }
    }

    fn contextual_candidate_for_current_snapshot(
        &self,
        max_suggestion_bytes: usize,
    ) -> Option<NextCommandCandidate> {
        let snapshot = &self.editor_snapshot;
        if !self.mode.allows_prompt_features()
            || !snapshot.prompt_confirmed
            || snapshot.selection.is_some()
            || snapshot.ime_active
            || snapshot.paste_active
            || snapshot.password_like
            || snapshot.valid_cursor() != snapshot.text.len()
            || self.hidden_suggestion_generation == Some(snapshot.generation)
        {
            return None;
        }
        self.next_command_context
            .as_ref()?
            .candidate_for_prefix(&snapshot.text, max_suggestion_bytes)
    }

    fn install_contextual_candidate(
        &mut self,
        candidate: NextCommandCandidate,
        max_suggestion_bytes: usize,
    ) {
        let prefix = self.editor_snapshot.text.as_ref();
        if !candidate.command.starts_with(prefix)
            || candidate.command.as_ref() == prefix
            || nexus_domain::collapsed_repeated_command(&candidate.command).is_some()
            || command_reintroduces_draft(prefix, &candidate.command)
        {
            return;
        }
        let suffix = &candidate.command[prefix.len()..];
        if suffix.len() > max_suggestion_bytes {
            return;
        }
        let source = match candidate.source {
            NextCommandSource::ContextualHistory => CompletionSource::ContextualHistory,
            NextCommandSource::PrefixHistory => CompletionSource::ContextualPrefix,
            NextCommandSource::Completion => CompletionSource::History,
            NextCommandSource::RemoteAi | NextCommandSource::LocalModel => {
                CompletionSource::ContextualHistory
            }
        };
        self.suggestion = Some(Suggestion {
            generation: self.editor_generation,
            replacement: ByteRange::new(0, prefix.len()),
            full_text: Arc::clone(&candidate.command),
            suffix: Arc::from(suffix),
            source,
        });
        self.active_next_command_candidate = Some(candidate.clone());
        self.next_command_state = NextCommandState::Ready(candidate);
    }

    fn compute_contextual_next_command_suggestion(
        &mut self,
        max_suggestion_bytes: usize,
    ) -> Option<Suggestion> {
        let candidate = self.contextual_candidate_for_current_snapshot(max_suggestion_bytes)?;
        let prefix = self.editor_snapshot.text.as_ref();
        if nexus_domain::collapsed_repeated_command(&candidate.command).is_some()
            || command_reintroduces_draft(prefix, &candidate.command)
        {
            return None;
        }
        let suffix: Arc<str> = Arc::from(&candidate.command[prefix.len()..]);
        let source = match candidate.source {
            NextCommandSource::ContextualHistory => CompletionSource::ContextualHistory,
            NextCommandSource::PrefixHistory => CompletionSource::ContextualPrefix,
            NextCommandSource::Completion => CompletionSource::History,
            NextCommandSource::RemoteAi | NextCommandSource::LocalModel => {
                CompletionSource::ContextualHistory
            }
        };
        self.active_next_command_candidate = Some(candidate.clone());
        self.next_command_state = NextCommandState::Ready(candidate.clone());
        Some(Suggestion {
            generation: self.editor_generation,
            replacement: ByteRange::new(0, prefix.len()),
            full_text: Arc::clone(&candidate.command),
            suffix,
            source,
        })
    }

    fn compute_history_suggestion(
        &self,
        history: &HistoryService,
        max_buffer_bytes: usize,
        max_suggestion_bytes: usize,
    ) -> Option<Suggestion> {
        let snapshot = &self.editor_snapshot;
        if !self.mode.allows_prompt_features()
            || !snapshot.prompt_confirmed
            || snapshot.text.is_empty()
            || snapshot.text.len() > max_buffer_bytes
            || snapshot.selection.is_some()
            || snapshot.ime_active
            || snapshot.paste_active
            || snapshot.password_like
            || snapshot.remote_context
            || self.hidden_suggestion_generation == Some(snapshot.generation)
        {
            return None;
        }
        let cursor = snapshot.valid_cursor();
        if cursor != snapshot.text.len() {
            return None;
        }
        let entry = history.hot_suggestion_scoped(
            &snapshot.text,
            Some(snapshot.session_id),
            snapshot.cwd.as_deref().map(PathBuf::as_path),
            snapshot.git_root.as_deref().map(PathBuf::as_path),
            Some(snapshot.remote_context),
        )?;
        if !entry.command.starts_with(snapshot.text.as_ref())
            || entry.command == snapshot.text.as_ref()
        {
            return None;
        }
        let suffix_text = entry.command[snapshot.text.len()..].to_owned();
        if suffix_text.len() > max_suggestion_bytes || suffix_text.chars().any(char::is_control) {
            return None;
        }
        Some(Suggestion {
            generation: snapshot.generation,
            replacement: ByteRange::new(0, snapshot.text.len()),
            full_text: Arc::from(entry.command.as_str()),
            suffix: Arc::from(suffix_text.as_str()),
            source: CompletionSource::History,
        })
    }
}

fn completion_worker(receiver: &Receiver<CompletionJob>, context: &Arc<ProviderContext>) {
    while let Ok(job) = receiver.recv() {
        if job.request.cancellation.is_cancelled() {
            continue;
        }
        let token = token_context(&job.request.buffer, job.request.cursor_byte);
        // One selector for every slot: the same Fig dictionary, filesystem and presentation as
        // macOS. There is no second surface to fall back to; an empty list means the prefix
        // matched nothing at the first level.
        let scan_filesystem = token.wants_filesystem(context.specs.as_slice());
        let directories_only =
            token.argument_policy(context.specs.as_slice()) == ArgumentPolicy::Directories;
        let mut candidates = Vec::new();
        let mut degraded = Vec::new();

        candidates.extend(executable_candidates(context, &job.request, &token));
        candidates.extend(catalog_candidates(context, &job.request, &token));
        candidates.extend(static_command_candidates(context, &job.request, &token));
        candidates.extend(environment_candidates(&job.request, &token));
        candidates.extend(static_candidates(context, &job.request, &token));
        candidates.extend(project_task_candidates(context, &job.request, &token));
        candidates = rank_and_dedupe(candidates, &token.query, job.request.trigger);
        canonicalize_command_case(&mut candidates, job.request.shell_family);
        cap_completion_memory(&mut candidates);
        if !send_completion_batch(&job, candidates.clone(), false, degraded.clone()) {
            continue;
        }

        if Instant::now() < job.request.deadline && !job.request.remote_context && scan_filesystem {
            match filesystem_candidates(context, &job.request, &token, directories_only) {
                Ok(mut values) => candidates.append(&mut values),
                Err(()) => degraded.push(CompletionSource::Filesystem),
            }
        }
        candidates.extend(shell_bridge_candidates(context, &job.request, &token));
        let git_refs = token
            .resolved_spec(&context.specs)
            .is_some_and(|(node, depth)| node.accepts_refs && token.argument_index > depth);
        if Instant::now() < job.request.deadline && git_refs {
            match git_candidates(context, &job.request, &token) {
                Ok(mut values) => candidates.append(&mut values),
                Err(()) => degraded.push(CompletionSource::Git),
            }
        }
        candidates = rank_and_dedupe(candidates, &token.query, job.request.trigger);
        canonicalize_command_case(&mut candidates, job.request.shell_family);
        cap_completion_memory(&mut candidates);
        let _ = send_completion_batch(&job, candidates, true, degraded);
    }
}

fn send_completion_batch(
    job: &CompletionJob,
    candidates: Vec<CompletionCandidate>,
    complete: bool,
    degraded: Vec<CompletionSource>,
) -> bool {
    if job.request.cancellation.is_cancelled() {
        return false;
    }
    job.result
        .send(CompletionBatch {
            request_id: job.request.request_id,
            generation: job.request.generation,
            candidates,
            complete,
            degraded_providers: degraded,
        })
        .is_ok()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionAnchor {
    /// Byte range in the composer draft that an accepted row replaces.
    pub replacement: ByteRange,
    /// The token text used for matching, with shell quotes removed and an escaped space
    /// unescaped. The replacement range still covers the raw token, quotes and all.
    pub query: String,
    /// Raw text before the final path component, including a trailing separator and any opening
    /// quote. Empty when the token has no directory part.
    pub dir_prefix: String,
    /// The final path component, with shell quotes removed; this is what the selector's own
    /// filter shows and edits.
    pub filter: String,
    /// True when the token names a filesystem path.
    pub path_context: bool,
    /// True when the token starts a new command invocation.
    pub command_position: bool,
}

/// Locate the completion token and split it into the directory prefix and the filter tail.
///
/// The UI uses this wrapper so the selector's replacement range and filter come from the same
/// shell lexer as the engine's provider request. `dir_prefix` is kept raw (quoted) for requests;
/// `filter` is the unquoted tail shown in the selector filter.
#[must_use]
pub fn completion_anchor(buffer: &str, cursor_byte: usize) -> CompletionAnchor {
    let shell = nexus_intelligence::completion_anchor(buffer, cursor_byte);
    let raw = &buffer[shell.token.start..shell.token.end];
    let query = unquoted_completion_text(raw);
    let (dir_prefix, filter) = completion_path_split(raw, &query);
    let path_context = query.contains('/')
        || (cfg!(windows) && query.contains('\\'))
        || query.starts_with('.')
        || query.starts_with('~');
    CompletionAnchor {
        replacement: shell.token,
        query,
        dir_prefix,
        filter,
        path_context,
        command_position: shell.command_position,
    }
}

/// Remove shell quotes from a token and unescape a backslash-escaped space on Unix.
///
/// Windows keeps backslashes verbatim: they are path separators, not escapes. The raw token is
/// never modified; this value is only used for filesystem lookup and matching.
#[must_use]
pub fn unquoted_completion_text(raw: &str) -> String {
    let mut value = String::with_capacity(raw.len());
    let mut quote = None;
    let mut escaped = false;
    for character in raw.chars() {
        if escaped {
            if matches!(character, ' ' | '\\' | '\'' | '"') {
                value.push(character);
            } else {
                value.push('\\');
                value.push(character);
            }
            escaped = false;
            continue;
        }
        if character == '\\' && quote != Some('\'') {
            if cfg!(windows) {
                value.push(character);
            } else {
                escaped = true;
            }
            continue;
        }
        if let Some(active) = quote {
            if character == active {
                quote = None;
            } else {
                value.push(character);
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            _ => value.push(character),
        }
    }
    if escaped {
        value.push('\\');
    }
    value
}

/// Split a raw token at the last unquoted shell path separator.
///
/// `~`, `..` and `~/…` are directory references even when they have no trailing separator, so the
/// selector opens their contents instead of filtering the current directory by those literal
/// names. A plain `.` stays a filter: it is the hidden-file request, not a directory jump.
fn completion_path_split(raw: &str, query: &str) -> (String, String) {
    let mut escaped = false;
    let mut separator_end = None;
    for (index, character) in raw.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' && !cfg!(windows) {
            escaped = true;
            continue;
        }
        if is_shell_separator(character) {
            separator_end = Some(index + character.len_utf8());
        }
    }
    if let Some(end) = separator_end {
        return (raw[..end].to_owned(), unquoted_completion_text(&raw[end..]));
    }
    match raw {
        "~" | ".." => (format!("{raw}{}", std::path::MAIN_SEPARATOR), String::new()),
        _ => (String::new(), query.to_owned()),
    }
}

#[derive(Clone, Debug)]
struct TokenContext {
    replacement: ByteRange,
    query: String,
    command_position: bool,
    path_context: bool,
    /// First word of the line: the command being invoked.
    command_word: Option<String>,
    /// Complete words before the token. Zero means the token is the command itself.
    argument_index: usize,
    /// Completed words before the token, in order.
    words: Vec<String>,
}

impl TokenContext {
    /// Deepest static node matched by the completed words, plus the number of matched
    /// subcommands. `docker compose ` resolves to the `docker compose` node at depth 1.
    fn resolved_spec<'a>(
        &self,
        specs: &'a [StaticCommandSpec],
    ) -> Option<(&'a StaticCommandSpec, usize)> {
        let words = self.words.iter().map(String::as_str).collect::<Vec<_>>();
        resolve_spec_chain(specs, &words)
    }

    /// Policy of the command currently being typed. Unknown commands are quiet: completion is a
    /// navigation surface, and an unrelated file list is worse than no list.
    fn argument_policy(&self, specs: &[StaticCommandSpec]) -> ArgumentPolicy {
        self.resolved_spec(specs)
            .map_or(ArgumentPolicy::None, |(node, _)| node.argument_policy)
    }

    /// True when the token can name a filesystem entry: a path-like token, or an argument of a
    /// command whose policy reads paths.
    fn wants_filesystem(&self, specs: &[StaticCommandSpec]) -> bool {
        self.path_context
            || (!self.command_position && self.argument_policy(specs) != ArgumentPolicy::None)
    }
}

fn token_context(buffer: &str, cursor_byte: usize) -> TokenContext {
    let anchor = completion_anchor(buffer, cursor_byte);
    let shell = nexus_intelligence::completion_anchor(buffer, cursor_byte);
    let words = shell
        .words
        .iter()
        .map(|range| buffer[range.start..range.end].to_owned())
        .collect::<Vec<_>>();
    TokenContext {
        replacement: anchor.replacement,
        query: anchor.query,
        command_position: shell.command_position,
        path_context: anchor.path_context,
        command_word: words.first().cloned(),
        argument_index: words.len(),
        words,
    }
}

fn executable_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    if !token.command_position {
        return Vec::new();
    }
    context
        .path_cache
        .read()
        .iter()
        .filter(|value| completion_query_matches(request.trigger, value, &token.query))
        .take(500)
        .map(|value| {
            make_candidate(
                token.replacement,
                value,
                Some("executable in PATH"),
                CompletionKind::Command,
                CompletionGroup::Commands,
                CompletionSource::Executable,
                80.0,
                true,
                false,
                None,
                &token.query,
            )
        })
        .collect()
}

fn catalog_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    if !token.command_position {
        return Vec::new();
    }
    context
        .catalog
        .read()
        .symbols
        .iter()
        .filter(|symbol| completion_query_matches(request.trigger, &symbol.name, &token.query))
        .take(500)
        .map(|symbol| {
            let (kind, group) = match symbol.kind {
                ShellSymbolKind::Alias => {
                    (CompletionKind::Alias, CompletionGroup::AliasesAndFunctions)
                }
                ShellSymbolKind::Function => (
                    CompletionKind::Function,
                    CompletionGroup::AliasesAndFunctions,
                ),
                ShellSymbolKind::Builtin => (CompletionKind::Builtin, CompletionGroup::Commands),
                ShellSymbolKind::Option => (CompletionKind::Option, CompletionGroup::Options),
                ShellSymbolKind::Environment => {
                    (CompletionKind::Environment, CompletionGroup::Environment)
                }
            };
            make_candidate(
                token.replacement,
                &symbol.name,
                Some("active shell catalog"),
                kind,
                group,
                CompletionSource::ShellCatalog,
                100.0,
                true,
                false,
                None,
                &token.query,
            )
        })
        .collect()
}

fn environment_candidates(
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    if !(token.query.starts_with('$') || token.query.starts_with("${")) {
        return Vec::new();
    }
    let prefix = token.query.trim_start_matches("${").trim_start_matches('$');
    env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok())
        .filter(|key| completion_query_matches(request.trigger, key, prefix))
        .take(500)
        .map(|key| {
            let insert = if token.query.starts_with("${") {
                format!("${{{key}}}")
            } else {
                format!("${key}")
            };
            make_candidate(
                token.replacement,
                &insert,
                Some("environment variable name"),
                CompletionKind::Environment,
                CompletionGroup::Environment,
                CompletionSource::Environment,
                65.0,
                false,
                false,
                None,
                prefix,
            )
        })
        .collect()
}

fn static_invocation_is_known(specs: &[StaticCommandSpec], buffer: &str) -> bool {
    let words = buffer.split_ascii_whitespace().collect::<Vec<_>>();
    let Some((node, depth)) = resolve_spec_chain(specs, &words) else {
        return false;
    };
    let Some(argument) = words.get(depth + 1) else {
        return true;
    };
    argument.starts_with('-')
        || node.subcommands.iter().any(|(value, _)| value == argument)
        || node.options.iter().any(|(value, _)| value == argument)
}

fn static_command_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    if !request.remote_context || !token.command_position {
        return Vec::new();
    }
    context
        .specs
        .iter()
        .filter(|spec| static_spec_available(spec, request))
        .filter(|spec| completion_query_matches(request.trigger, &spec.command, &token.query))
        .map(|spec| {
            make_candidate(
                token.replacement,
                &spec.command,
                Some("command for remote platform"),
                CompletionKind::Command,
                CompletionGroup::Commands,
                CompletionSource::StaticSpec,
                82.0,
                true,
                false,
                None,
                &token.query,
            )
        })
        .collect()
}

/// Platform filtering belongs to the command root (`apt` is Linux-only) and applies to every
/// nested node below it.
fn root_spec_available(
    specs: &[StaticCommandSpec],
    words: &[String],
    request: &CompletionRequest,
) -> bool {
    words
        .first()
        .and_then(|word| specs.iter().find(|spec| &spec.command == word))
        .is_none_or(|spec| static_spec_available(spec, request))
}

/// Walk the completed words through the nested dictionary. Matching stops at the first word
/// that is not a child node (an option or an argument value), so `docker compose -f x up`
/// resolves to `docker compose`, while `docker compose up` resolves to the `up` node.
fn resolve_spec_chain<'a>(
    specs: &'a [StaticCommandSpec],
    words: &[&str],
) -> Option<(&'a StaticCommandSpec, usize)> {
    let mut node = specs
        .iter()
        .find(|spec| Some(spec.command.as_str()) == words.first().copied())?;
    let mut depth = 0;
    for word in &words[1..] {
        if word.starts_with('-') {
            break;
        }
        let Some(child) = node.child(word) else {
            break;
        };
        node = child;
        depth += 1;
    }
    Some((node, depth))
}

fn static_spec_available(spec: &StaticCommandSpec, request: &CompletionRequest) -> bool {
    let platform = if request.remote_context {
        request
            .remote_platform
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase()
    } else {
        std::env::consts::OS.to_owned()
    };
    let matches = |candidate: &str| platform_matches(&platform, candidate);
    if !spec.platforms.is_empty() && !spec.platforms.iter().any(|value| matches(value)) {
        return false;
    }
    if spec.exclude_platforms.iter().any(|value| matches(value)) {
        return false;
    }
    if !spec.distros.is_empty() {
        // The local distro is not known without reading `/etc/os-release`; the platform filter
        // above is the honest gate there. A remote platform string names the distro directly.
        if !request.remote_context {
            return true;
        }
        return spec.distros.iter().any(|value| matches(value));
    }
    true
}

/// Map a platform string to a coarse family. Remote platforms are distro names (`ubuntu`,
/// `fedora`, ...), while local platforms are `std::env::consts::OS` values.
fn platform_matches(platform: &str, candidate: &str) -> bool {
    if platform.contains(candidate) {
        return true;
    }
    match candidate {
        "linux" => [
            "ubuntu", "debian", "fedora", "rhel", "centos", "rocky", "alma", "arch", "suse",
            "alpine",
        ]
        .iter()
        .any(|distro| platform.contains(distro)),
        "macos" => platform.contains("darwin"),
        "windows" => platform.contains("windows"),
        _ => false,
    }
}

fn static_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    if token.argument_index == 0 {
        return Vec::new();
    }
    let Some((spec, depth)) = token.resolved_spec(&context.specs) else {
        return Vec::new();
    };
    if !root_spec_available(&context.specs, &token.words, request) {
        return Vec::new();
    }
    // Subcommands belong to the next slot of the deepest resolved node: `docker ` offers the
    // top-level verbs and `docker compose ` offers compose verbs. Flags join only after `-`.
    let subcommands = if token.argument_index == depth + 1 {
        spec.subcommands.as_slice()
    } else {
        &[]
    };
    let mut values = Vec::new();
    // Options belong to the option slot, exactly like zsh: `touch ` lists files, `touch -`
    // lists flags. Offering flags in an empty argument slot pushes the real entries off screen.
    for (value, description) in spec.options.iter().filter(|_| token.query.starts_with('-')) {
        if completion_query_matches(request.trigger, value, &token.query) {
            values.push(make_candidate(
                token.replacement,
                value,
                Some(description),
                CompletionKind::Option,
                CompletionGroup::Options,
                CompletionSource::StaticSpec,
                95.0,
                true,
                false,
                None,
                &token.query,
            ));
        }
    }
    for (value, description) in subcommands {
        if completion_query_matches(request.trigger, value, &token.query) {
            values.push(make_candidate(
                token.replacement,
                value,
                Some(description),
                CompletionKind::Subcommand,
                CompletionGroup::Subcommands,
                CompletionSource::StaticSpec,
                95.0,
                true,
                false,
                None,
                &token.query,
            ));
        }
    }
    values
}

fn project_task_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    let cwd = request.cwd.as_path();
    let words = request
        .buffer
        .get(..request.cursor_byte.min(request.buffer.len()))
        .unwrap_or_default()
        .split_ascii_whitespace()
        .collect::<Vec<_>>();
    let source = token
        .resolved_spec(&context.specs)
        .map_or(TaskSource::None, |(node, _)| node.task_source);
    let mut values = Vec::<(String, String)>::new();
    match source {
        TaskSource::Node
            if words.len() <= 2 || words.get(1).is_some_and(|value| *value == "run") =>
        {
            values.extend(package_script_names(cwd));
        }
        TaskSource::Just => values.extend(conservative_just_recipes(cwd)),
        TaskSource::Make => values.extend(conservative_make_targets(cwd)),
        TaskSource::Node | TaskSource::None => return Vec::new(),
    }
    values
        .into_iter()
        .filter(|(value, _)| completion_query_matches(request.trigger, value, &token.query))
        .take(200)
        .map(|(value, description)| {
            make_candidate(
                token.replacement,
                &value,
                Some(&description),
                CompletionKind::Argument,
                CompletionGroup::Arguments,
                CompletionSource::Project,
                92.0,
                true,
                false,
                None,
                &token.query,
            )
        })
        .collect()
}

fn package_script_names(cwd: &Path) -> Vec<(String, String)> {
    let path = cwd.join("package.json");
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    if bytes.len() > 2 * 1024 * 1024 {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Vec::new();
    };
    value
        .get("scripts")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flat_map(|scripts| scripts.keys())
        .filter(|name| !name.is_empty() && name.len() <= 128 && !name.chars().any(char::is_control))
        .take(200)
        .map(|name| (name.clone(), "package.json script".to_owned()))
        .collect()
}

fn conservative_just_recipes(cwd: &Path) -> Vec<(String, String)> {
    let path = ["justfile", "Justfile", ".justfile"]
        .into_iter()
        .map(|name| cwd.join(name))
        .find(|path| path.is_file());
    let Some(path) = path else {
        return Vec::new();
    };
    conservative_target_lines(&path, false)
        .into_iter()
        .map(|target| (target, "Just recipe (static parse)".to_owned()))
        .collect()
}

fn conservative_make_targets(cwd: &Path) -> Vec<(String, String)> {
    let path = ["Makefile", "makefile", "GNUmakefile"]
        .into_iter()
        .map(|name| cwd.join(name))
        .find(|path| path.is_file());
    let Some(path) = path else {
        return Vec::new();
    };
    conservative_target_lines(&path, true)
        .into_iter()
        .map(|target| (target, "Make target (static parse)".to_owned()))
        .collect()
}

fn conservative_target_lines(path: &Path, make: bool) -> Vec<String> {
    let Ok(metadata) = std::fs::metadata(path) else {
        return Vec::new();
    };
    if !metadata.is_file() || metadata.len() > 2 * 1024 * 1024 {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut values = BTreeSet::<String>::new();
    for line in text.lines().take(20_000) {
        if line.chars().next().is_some_and(char::is_whitespace) || line.starts_with('#') {
            continue;
        }
        let Some((head, _)) = line.split_once(':') else {
            continue;
        };
        for candidate in head.split_ascii_whitespace() {
            if candidate.is_empty()
                || candidate.starts_with('.')
                || candidate.contains('%')
                || candidate.contains('$')
                || candidate.contains('=')
                || candidate.len() > 128
                || !candidate.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '/')
                })
            {
                continue;
            }
            if make && matches!(candidate, "include" | "define" | "override") {
                continue;
            }
            values.insert(candidate.to_owned());
        }
    }
    values.into_iter().take(200).collect()
}

fn filesystem_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
    directories_only: bool,
) -> Result<Vec<CompletionCandidate>, ()> {
    if !(token.path_context
        || matches!(
            request.trigger,
            CompletionTrigger::Explicit | CompletionTrigger::Tab | CompletionTrigger::PathContext
        ))
    {
        return Ok(Vec::new());
    }
    let root = path_search_root(&request.cwd, &token.query);
    let typed_prefix = file_name_prefix(&token.query);
    let tab_completion = request.trigger == CompletionTrigger::Tab;
    let receiver = context
        .filesystem
        .request(FileScanRequest {
            request_id: request.request_id,
            session_id: request.session_id,
            generation: request.generation,
            root: root.clone(),
            replacement: token.replacement,
            typed_prefix: typed_prefix.clone(),
            remote_context: request.remote_context,
            options: FileScanOptions {
                deadline: request.deadline.saturating_duration_since(Instant::now()),
                max_candidates: 10_000,
                // `cd` is a navigation surface: only the immediate children of the current
                // directory are useful. The deep walk is for explicit file searches, and a
                // second, non-Tab trigger must not turn `cd ` into a nested tree.
                max_depth: if tab_completion || directories_only {
                    1
                } else {
                    25
                },
                // A dot in the typed token is the explicit hidden-file request (the selector
                // sends a bare `.` when its filter starts with one). The scanner must include
                // dot entries or `cat .` can never list them.
                show_hidden: token.query.starts_with('.'),
                ..FileScanOptions::default()
            },
            cancellation: request.cancellation.clone(),
        })
        .map_err(|_| ())?;
    let mut values = Vec::new();
    while Instant::now() < request.deadline && !request.cancellation.is_cancelled() {
        let remaining = request.deadline.saturating_duration_since(Instant::now());
        let Ok(batch) = receiver.recv_timeout(remaining.min(Duration::from_millis(50))) else {
            break;
        };
        values.extend(
            batch
                .candidates
                .into_iter()
                .filter(|candidate| {
                    (!directories_only || candidate.is_directory)
                        && (!tab_completion || tab_file_candidate_matches(candidate, &typed_prefix))
                })
                .map(|candidate| {
                    candidate_from_file(
                        request.shell_family,
                        token,
                        candidate,
                        &root,
                        matches!(
                            request.trigger,
                            CompletionTrigger::Tab | CompletionTrigger::PathContext
                        ),
                    )
                }),
        );
        if batch.complete {
            break;
        }
    }
    Ok(values)
}

fn candidate_from_file(
    shell_family: ShellFamily,
    token: &TokenContext,
    candidate: FileCandidate,
    root: &Path,
    relative_display: bool,
) -> CompletionCandidate {
    let unquoted_query = strip_matching_quotes(&token.query);
    let relative = candidate
        .absolute_path
        .strip_prefix(root)
        .unwrap_or(&candidate.absolute_path);
    let unquoted_insert = format!(
        "{}{}",
        typed_directory_prefix(unquoted_query),
        relative.to_string_lossy()
    );
    let insert = quoter_for(shell_family)
        .and_then(|quoter| {
            quoter
                .quote_path(
                    std::ffi::OsStr::new(&unquoted_insert),
                    QuoteContext {
                        append_separator: candidate.is_directory,
                        ..QuoteContext::default()
                    },
                )
                .ok()
        })
        .unwrap_or_else(|| {
            let mut value = unquoted_insert;
            if candidate.is_directory && !ends_with_shell_separator(&value) {
                value.push(std::path::MAIN_SEPARATOR);
            }
            value
        });
    let kind = if candidate.is_directory {
        CompletionKind::Directory
    } else {
        CompletionKind::File
    };
    let group = if candidate.is_directory {
        CompletionGroup::Directories
    } else {
        CompletionGroup::Files
    };
    // Tab completion shows the name relative to the scanned directory, so the selector's filter
    // matches what the user sees (`co` matches `components/`, not the whole `src/components/`).
    // Explicit completion keeps the full insertion text as its label for context.
    let display = if relative_display {
        let mut display = relative.to_string_lossy().into_owned();
        if candidate.is_directory && !ends_with_shell_separator(&display) {
            display.push(std::path::MAIN_SEPARATOR);
        }
        display
    } else {
        insert.clone()
    };
    let mut candidate = make_candidate(
        token.replacement,
        &insert,
        Some(if candidate.is_directory {
            "directory"
        } else {
            "file"
        }),
        kind,
        group,
        CompletionSource::Filesystem,
        if candidate.is_directory { 76.0 } else { 72.0 },
        false,
        false,
        Some(PathCandidateMetadata {
            absolute_path: candidate.absolute_path,
            directory: candidate.is_directory,
        }),
        &token.query,
    );
    candidate.display_text = Arc::from(display);
    candidate
}

fn git_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Result<Vec<CompletionCandidate>, ()> {
    let refs = context
        .git
        .complete_refs(&GitRefRequest {
            cwd: request.cwd.as_ref().clone(),
            prefix: token.query.clone(),
            timeout: request.deadline.saturating_duration_since(Instant::now()),
        })
        .map_err(|_| ())?;
    Ok(refs
        .into_iter()
        .filter(|value| completion_query_matches(request.trigger, value, &token.query))
        .map(|value| {
            make_candidate(
                token.replacement,
                &value,
                Some("local Git branch or tag"),
                CompletionKind::GitRef,
                CompletionGroup::GitBranchesAndTags,
                CompletionSource::Git,
                70.0,
                true,
                false,
                None,
                &token.query,
            )
        })
        .collect())
}

/// Native shell completion is the per-command layer that oh-my-zsh gets from zsh's
/// `compinit`: bash-completion registers a function per command (`complete -F _docker docker`)
/// and PowerShell exposes `TabExpansion2`. Both can be queried on demand in a short-lived
/// process, so Nexus does not need to index man pages or reimplement every tool.
///
/// Results are cached per (shell, command, token, cwd) for a few minutes. The probe is bounded
/// by a deadline and never runs for remote sessions, path commands, or commands whose first
/// argument the static dictionary already owns.
const SHELL_BRIDGE_TIMEOUT: Duration = Duration::from_millis(1_200);
const SHELL_BRIDGE_TTL: Duration = Duration::from_secs(300);
const SHELL_BRIDGE_CACHE_CAPACITY: usize = 256;
const SHELL_BRIDGE_MAX_VALUES: usize = 300;

const BASH_BRIDGE_SCRIPT: &str = include_str!("../../../assets/completions/shell/bash-bridge.sh");

const POWERSHELL_BRIDGE_SCRIPT: &str =
    include_str!("../../../assets/completions/shell/powershell-bridge.ps1");

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ShellBridgeKey {
    shell: ShellFamily,
    command: String,
    query: String,
    cwd: PathBuf,
}

#[derive(Clone)]
struct ShellBridgeEntry {
    created: Instant,
    values: Arc<[String]>,
}

fn shell_bridge_cache() -> &'static Mutex<HashMap<ShellBridgeKey, ShellBridgeEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<ShellBridgeKey, ShellBridgeEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn shell_bridge_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    if request.remote_context || token.argument_index == 0 || request.cancellation.is_cancelled() {
        return Vec::new();
    }
    let Some(command) = token.command_word.as_deref() else {
        return Vec::new();
    };
    if !root_spec_available(&context.specs, &token.words, request) {
        return Vec::new();
    }
    if let Some((spec, depth)) = token.resolved_spec(&context.specs) {
        // The shell bridge is a fallback, not a second opinion. Once the static dictionary owns a
        // command, its subcommands and file policy are authoritative; bash-completion falls back
        // to the current directory for arguments it does not know, which is the noise this
        // iteration removes. PowerShell parameters are the exception: the dictionary lists paths
        // for a cmdlet, but only `TabExpansion2` knows `-Path`, `-Recurse` and the rest.
        let powershell_parameter =
            request.shell_family == ShellFamily::PowerShell && token.query.starts_with('-');
        if !powershell_parameter {
            if spec.argument_policy != ArgumentPolicy::None {
                return Vec::new();
            }
            if !(spec.subcommands.is_empty() && token.argument_index == depth + 1) {
                return Vec::new();
            }
        }
    }
    match request.shell_family {
        ShellFamily::Bash => {}
        ShellFamily::PowerShell => {
            // `TabExpansion2` knows cmdlets and parameters. For a native command it falls back to
            // the current directory, which is exactly the noise this iteration removes.
            if !(token.query.starts_with('-') || command.contains('-')) {
                return Vec::new();
            }
        }
        _ => return Vec::new(),
    }
    let values = shell_bridge_values(request, token);
    values
        .into_iter()
        .filter(|value| completion_query_matches(request.trigger, value, &token.query))
        .map(|value| {
            let parameter = value.starts_with('-');
            make_candidate(
                token.replacement,
                &value,
                Some("shell completion"),
                if parameter {
                    CompletionKind::Option
                } else {
                    CompletionKind::Argument
                },
                if parameter {
                    CompletionGroup::Options
                } else {
                    CompletionGroup::Arguments
                },
                CompletionSource::ShellBridge,
                85.0,
                !parameter,
                false,
                None,
                &token.query,
            )
        })
        .collect()
}

fn shell_bridge_values(request: &CompletionRequest, token: &TokenContext) -> Vec<String> {
    let Some(command) = token.command_word.as_deref() else {
        return Vec::new();
    };
    let key = ShellBridgeKey {
        shell: request.shell_family,
        command: command.to_owned(),
        query: token.query.clone(),
        cwd: request.cwd.as_ref().clone(),
    };
    {
        let mut cache = shell_bridge_cache().lock();
        if let Some(entry) = cache.get(&key) {
            if entry.created.elapsed() < SHELL_BRIDGE_TTL {
                return entry.values.to_vec();
            }
            cache.remove(&key);
        }
    }
    let line = request
        .buffer
        .get(..request.cursor_byte.min(request.buffer.len()))
        .unwrap_or_default();
    let values = match request.shell_family {
        ShellFamily::Bash => run_bash_bridge(line, &request.cwd),
        ShellFamily::PowerShell => run_powershell_bridge(line, &request.cwd),
        _ => Vec::new(),
    };
    let values = Arc::<[String]>::from(values);
    let mut cache = shell_bridge_cache().lock();
    if cache.len() >= SHELL_BRIDGE_CACHE_CAPACITY {
        cache.retain(|_, entry| entry.created.elapsed() < SHELL_BRIDGE_TTL);
        if cache.len() >= SHELL_BRIDGE_CACHE_CAPACITY {
            cache.clear();
        }
    }
    cache.insert(
        key,
        ShellBridgeEntry {
            created: Instant::now(),
            values: values.clone(),
        },
    );
    values.to_vec()
}

fn run_bash_bridge(line: &str, cwd: &Path) -> Vec<String> {
    #[cfg(windows)]
    let mut command = nexus_process::silent_command("bash");
    #[cfg(not(windows))]
    let mut command = Command::new("bash");
    command
        .arg("-c")
        .arg(BASH_BRIDGE_SCRIPT)
        .current_dir(cwd)
        .env("NEXUS_COMPLETION_LINE", line)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    run_bridge_command(command).map_or_default(|text| parse_bridge_lines(&text))
}

fn run_powershell_bridge(line: &str, cwd: &Path) -> Vec<String> {
    #[cfg(windows)]
    let mut command = nexus_process::silent_command("powershell");
    #[cfg(not(windows))]
    let mut command = Command::new("pwsh");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(POWERSHELL_BRIDGE_SCRIPT)
        .current_dir(cwd)
        .env("NEXUS_COMPLETION_LINE", line)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    run_bridge_command(command).map_or_default(|text| parse_bridge_lines(&text))
}

fn run_bridge_command(mut command: Command) -> Option<String> {
    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + SHELL_BRIDGE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }
    let mut stdout = child.stdout.take()?;
    let mut bytes = Vec::new();
    stdout.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn parse_bridge_lines(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    text.lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && line.len() <= 512
                && !line.starts_with("bash:")
                && !line.starts_with("compgen:")
                && !line.chars().any(char::is_control)
        })
        .filter(|line| seen.insert((*line).to_owned()))
        .take(SHELL_BRIDGE_MAX_VALUES)
        .map(str::to_owned)
        .collect()
}

fn stable_candidate_id(
    replacement: ByteRange,
    insert_text: &str,
    source: CompletionSource,
) -> CandidateId {
    let key = format!(
        "{}:{}:{source:?}:{insert_text}",
        replacement.start, replacement.end
    );
    CandidateId::from_stable_bytes(key.as_bytes())
}

// This leaf constructor mirrors the CompletionCandidate fields at call sites; keeping the
// arguments explicit prevents opaque builder state while preserving ranking semantics.
#[allow(clippy::too_many_arguments)]
fn make_candidate(
    replacement: ByteRange,
    value: &str,
    description: Option<&str>,
    kind: CompletionKind,
    group: CompletionGroup,
    source: CompletionSource,
    base_score: f32,
    append_space: bool,
    append_separator: bool,
    path_metadata: Option<PathCandidateMetadata>,
    query: &str,
) -> CompletionCandidate {
    let positions = fuzzy_positions(value, query).unwrap_or_default();
    let exact = if value == query {
        30.0
    } else if value.starts_with(query) {
        20.0
    } else {
        0.0
    };
    CompletionCandidate {
        candidate_id: stable_candidate_id(replacement, value, source),
        replacement,
        insert_text: Arc::from(value),
        display_text: Arc::from(value),
        description: description.map(Arc::from),
        kind,
        group,
        source,
        match_positions: positions
            .iter()
            .copied()
            .map(saturating_u32_index)
            .collect(),
        score: base_score + exact + fuzzy_score(&positions),
        append_space,
        append_separator,
        path_metadata,
    }
}

fn saturating_u32_index(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

/// Normalise command spelling on shells that resolve names case-insensitively.
///
/// PowerShell's command catalog frequently carries `PascalCase` names (`Where-Object`) and a PATH
/// probe can return an executable whose on-disk spelling is uppercase (`WATCH.EXE`). The shell
/// accepts the lowercase spelling, and lowercase is what the user typed and expects to see; the
/// old list inserted the stored spelling, which then also failed the case-sensitive highlighter.
fn canonicalize_command_case(candidates: &mut [CompletionCandidate], shell: ShellFamily) {
    if !shell_resolves_case_insensitively(shell) {
        return;
    }
    for candidate in candidates {
        if !matches!(
            candidate.kind,
            CompletionKind::Command
                | CompletionKind::Alias
                | CompletionKind::Function
                | CompletionKind::Builtin
                | CompletionKind::Subcommand
        ) {
            continue;
        }
        let lower = candidate.insert_text.to_ascii_lowercase();
        if lower != candidate.insert_text.as_ref() {
            candidate.insert_text = Arc::from(lower.clone());
            candidate.display_text = Arc::from(lower);
            candidate.candidate_id = stable_candidate_id(
                candidate.replacement,
                candidate.insert_text.as_ref(),
                candidate.source,
            );
        }
    }
}

fn rank_and_dedupe(
    mut values: Vec<CompletionCandidate>,
    query: &str,
    trigger: CompletionTrigger,
) -> Vec<CompletionCandidate> {
    let mut best = BTreeMap::<(usize, usize, String), CompletionCandidate>::new();
    for mut value in values.drain(..) {
        if value
            .insert_text
            .chars()
            .any(|ch| ch == '\0' || (ch.is_control() && ch != '\t'))
        {
            continue;
        }
        if value.match_positions.is_empty() && !query.is_empty() {
            let Some(positions) = fuzzy_positions(&value.display_text, query) else {
                continue;
            };
            value.match_positions = positions.into_iter().map(saturating_u32_index).collect();
        }
        let key = (
            value.replacement.start,
            value.replacement.end,
            value.insert_text.to_lowercase(),
        );
        match best.get(&key) {
            Some(previous) if previous.score >= value.score => {}
            _ => {
                best.insert(key, value);
            }
        }
    }
    let mut values = best.into_values().collect::<Vec<_>>();
    values.sort_by(|left, right| compare_candidates(left, right, trigger));
    values.truncate(10_000);
    values
}

/// Class of a completion group for Tab navigation. Files and directories share a class so the
/// listing is one alphabetical column, like `ls`, instead of all files followed by all folders.
fn tab_group_rank(group: CompletionGroup) -> u8 {
    match group {
        CompletionGroup::Commands => 0,
        CompletionGroup::AliasesAndFunctions => 1,
        CompletionGroup::Subcommands => 2,
        CompletionGroup::Options => 3,
        CompletionGroup::Arguments => 4,
        // zsh's `list-dirs-first`: directories are places to enter, so they lead the list and
        // files follow, each block still sorted by name.
        CompletionGroup::Directories => 5,
        CompletionGroup::Files => 6,
        CompletionGroup::GitBranchesAndTags => 7,
        CompletionGroup::History => 8,
        CompletionGroup::Environment => 9,
    }
}

/// Order two candidates for the trigger that produced them.
///
/// Every trigger except `Tab` keeps the historical relevance-first order: the best textual match
/// wins regardless of which provider produced it, and the completion group is only a tie-breaker.
///
/// `Tab` is a *navigation* gesture rather than a "best match" lookup: entries are sorted strictly
/// by name inside their class. Commands come first, then the directories of the folder currently
/// being browsed, then its files — zsh's `list-dirs-first`, so places to enter are visible before
/// names to type — and finally providers that can only offer results from elsewhere. Without the
/// class gate a long historical command line or a distant path can outrank the folder the user is
/// looking at.
fn compare_candidates(
    left: &CompletionCandidate,
    right: &CompletionCandidate,
    trigger: CompletionTrigger,
) -> Ordering {
    let by_relevance = || right.score.total_cmp(&left.score);
    let by_name = || {
        left.display_text
            .to_lowercase()
            .cmp(&right.display_text.to_lowercase())
            .then_with(|| left.display_text.cmp(&right.display_text))
    };
    if trigger == CompletionTrigger::Tab {
        tab_group_rank(left.group)
            .cmp(&tab_group_rank(right.group))
            .then_with(by_name)
            .then_with(by_relevance)
    } else {
        by_relevance()
            .then_with(|| left.group.cmp(&right.group))
            .then_with(by_name)
    }
}

fn cap_completion_memory(values: &mut Vec<CompletionCandidate>) {
    let mut bytes = 0usize;
    let keep = values
        .iter()
        .position(|value| {
            bytes = bytes
                .saturating_add(value.insert_text.len())
                .saturating_add(value.display_text.len())
                .saturating_add(value.description.as_ref().map_or(0, |text| text.len()));
            bytes > MAX_ACTIVE_COMPLETION_BYTES
        })
        .unwrap_or(values.len());
    values.truncate(keep);
}

fn fuzzy_positions(value: &str, query: &str) -> Option<Vec<usize>> {
    if query.is_empty() {
        return Some(Vec::new());
    }
    let lower = value.to_lowercase();
    let mut search_from = 0usize;
    let mut positions = Vec::new();
    for character in query.to_lowercase().chars() {
        let remainder = &lower[search_from..];
        let offset = remainder.find(character)?;
        let index = search_from + offset;
        positions.push(index);
        search_from = index + character.len_utf8();
    }
    Some(positions)
}

fn completion_query_matches(trigger: CompletionTrigger, value: &str, query: &str) -> bool {
    if trigger == CompletionTrigger::Tab {
        return completion_prefix_matches(value, query);
    }
    fuzzy_positions(value, query).is_some()
}

fn completion_prefix_matches(value: &str, prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let prefix = prefix.to_lowercase();
    value.to_lowercase().starts_with(&prefix)
}

fn tab_file_candidate_matches(candidate: &FileCandidate, typed_prefix: &str) -> bool {
    let Some(name) = candidate.relative_path.file_name() else {
        return typed_prefix.is_empty();
    };
    completion_prefix_matches(name.to_string_lossy().as_ref(), typed_prefix)
}

fn fuzzy_score(positions: &[usize]) -> f32 {
    if positions.is_empty() {
        return 0.0;
    }
    let gaps = positions
        .windows(2)
        .map(|pair| pair[1].saturating_sub(pair[0] + 1))
        .sum::<usize>();
    12.0 - f32::from(u8::try_from(gaps.min(12)).unwrap_or(12))
}

/// Separator a shell token may use. macOS/Linux shells only understand `/`; Windows shells
/// accept both `/` and `\`, so completion has to recognize both there. On Unix this reduces to
/// `character == '/'`, where `\` is a legal filename character and must stay one.
fn is_shell_separator(character: char) -> bool {
    character == '/' || (cfg!(windows) && character == '\\')
}

fn ends_with_shell_separator(value: &str) -> bool {
    value.chars().next_back().is_some_and(is_shell_separator)
}

/// `~/rest` — and on Windows `~\rest` — resolves below the home directory.
fn home_relative_query(query: &str) -> Option<&str> {
    query.strip_prefix("~/").or_else(|| {
        if cfg!(windows) {
            query.strip_prefix("~\\")
        } else {
            None
        }
    })
}

fn path_search_root(cwd: &Path, query: &str) -> PathBuf {
    let home = env::var_os("HOME").map(PathBuf::from);
    let expanded = if query == "~" {
        // A bare `~` is the home directory itself, not a child literally named "~".
        // The old `home.join(trim_start_matches("~/"))` resolved it to `<home>/~`
        // (a path that never exists), so Tab on `~` never listed the home directory.
        home.clone().unwrap_or_else(|| cwd.join(query))
    } else if let Some(rest) = home_relative_query(query) {
        home.map_or_else(|| cwd.join(query), |home| home.join(rest))
    } else {
        let path = PathBuf::from(query);
        if path.is_absolute() {
            path
        } else {
            cwd.join(path)
        }
    };
    // Descend into the directory only when the token trails a separator ("src/") or is a
    // pure directory reference ("", ".", ".."). An exact directory name without a
    // separator ("src") must stay a prefix of the *parent* listing: scanning the
    // directory's interior while filtering every child by the name "src" produced an
    // empty menu, so Tab on a bare directory never showed its contents (iteration 134,
    // item 3).
    let lists_directory_contents =
        query.is_empty() || matches!(query, "." | ".." | "~") || ends_with_shell_separator(query);
    if lists_directory_contents && expanded.is_dir() {
        expanded
    } else {
        expanded.parent().unwrap_or(cwd).to_path_buf()
    }
}

fn file_name_prefix(query: &str) -> String {
    // Everything typed after the last separator. The previous `Path::file_name` returned
    // "src" for "src/", which then filtered the directory's children by "src" and empty-
    // ed the menu exactly when the user had finished typing a directory (iteration 134).
    let after_separator = query.rsplit(is_shell_separator).next().unwrap_or_default();
    // Pure directory references contribute no typed prefix: the listing shows the
    // directory's whole interior. `~` is the home directory reference, so it filters
    // nothing either.
    match after_separator {
        "." | ".." | "~" => String::new(),
        other => other.to_owned(),
    }
}

fn strip_matching_quotes(value: &str) -> &str {
    if value.len() >= 2 {
        let bytes = value.as_bytes();
        if matches!(
            (bytes[0], bytes[value.len() - 1]),
            (b'\'', b'\'') | (b'"', b'"')
        ) {
            return &value[1..value.len() - 1];
        }
    }
    value
}

fn typed_directory_prefix(query: &str) -> String {
    // A bare `~` names the home directory, so an accepted child must be inserted as
    // `~/child`. Without this the insert dropped the `~/` and produced a bare name
    // relative to the wrong directory.
    if query == "~" {
        return format!("~{}", std::path::MAIN_SEPARATOR);
    }
    // A `~`-rooted reference is normalized to the platform separator; every other token keeps
    // the directory part exactly as typed, separator style included (`./src/ut` -> `./src/`),
    // so an accepted child lands where the user pointed.
    if query.starts_with('~') {
        let separator = std::path::MAIN_SEPARATOR.to_string();
        let normalized = query.replace(is_shell_separator, &separator);
        return normalized
            .rfind(std::path::MAIN_SEPARATOR)
            .map_or_else(String::new, |index| normalized[..=index].to_owned());
    }
    query
        .rfind(is_shell_separator)
        .map_or_else(String::new, |index| query[..=index].to_owned())
}

fn read_path_executables() -> Vec<String> {
    let mut values = HashSet::new();
    if let Some(path) = env::var_os("PATH") {
        collect_executables(&mut values, &path);
    }
    // GUI-launched .app bundles inherit macOS's minimal launchd PATH
    // (/usr/bin:/bin:/usr/sbin:/sbin), so user-installed tools such as uv or
    // cargo stay invisible to command highlighting even though the spawned
    // login shell sees them. Merge the user shell's own PATH into the default
    // catalog; on any probe failure the process-PATH-only behavior remains.
    if let Some(shell_path) = login_shell_path() {
        collect_executables(&mut values, shell_path);
    }
    let mut values = values.into_iter().collect::<Vec<_>>();
    values.sort();
    values
}

fn read_path_executables_from(path: &OsString) -> Vec<String> {
    let mut values = HashSet::new();
    collect_executables(&mut values, path);
    let mut values = values.into_iter().collect::<Vec<_>>();
    values.sort();
    values
}

fn collect_executables(values: &mut HashSet<String>, path: &OsString) {
    for directory in env::split_paths(path) {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok).take(100_000) {
            let entry_path = entry.path();
            let Ok(metadata) = std::fs::metadata(&entry_path) else {
                continue;
            };
            if metadata.is_file()
                && metadata_is_executable(&metadata)
                && let Some(name) = entry_path.file_name().and_then(|value| value.to_str())
            {
                values.insert(name.to_owned());
            }
        }
    }
}

/// The user shell's own PATH, resolved once per process.
///
/// Cached because the probe spawns the user's interactive shell; completion
/// workers and tests construct catalogs repeatedly and must not multiply
/// shells.
fn login_shell_path() -> Option<&'static OsString> {
    static CACHE: OnceLock<Option<OsString>> = OnceLock::new();
    CACHE.get_or_init(query_login_shell_path).as_ref()
}

fn query_login_shell_path() -> Option<OsString> {
    // The probe is a POSIX idiom: it runs the user's login shell with `-l -i -c 'printf %s "$PATH"'`.
    // Windows has no such construction — `SHELL` is normally unset and cmd/PowerShell do not accept
    // `-l -i -c` — so before iteration 137 this spawned `/bin/zsh` and logged a spawn failure on
    // every application start (measured on Windows 11 22621). The process PATH is the documented
    // fallback for a probe that cannot run, so Windows takes it immediately and deliberately.
    if !cfg!(unix) {
        tracing::debug!(
            "login-shell PATH probe is POSIX-only; command highlighting uses the process PATH"
        );
        return None;
    }
    let shell = env::var_os("SHELL").map_or_else(|| PathBuf::from("/bin/zsh"), PathBuf::from);
    let mut child = Command::new(&shell)
        .args(["-l", "-i", "-c", "printf '%s' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .inspect_err(|error| {
            tracing::warn!(shell = %shell.display(), %error, "login-shell PATH probe failed to spawn");
        })
        .ok()?;
    let deadline = Instant::now() + SHELL_PATH_PROBE_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                tracing::warn!(
                    shell = %shell.display(),
                    "login-shell PATH probe timed out; command highlighting falls back to process PATH"
                );
                return None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(error) => {
                tracing::warn!(shell = %shell.display(), %error, "login-shell PATH probe wait failed");
                return None;
            }
        }
    };
    if !status.success() {
        tracing::warn!(
            shell = %shell.display(),
            "login-shell PATH probe exited non-zero; command highlighting falls back to process PATH"
        );
        return None;
    }
    let mut stdout = Vec::new();
    child.stdout.take()?.read_to_end(&mut stdout).ok()?;
    if stdout.is_empty() {
        return None;
    }
    Some(OsString::from(String::from_utf8_lossy(&stdout).as_ref()))
}

#[cfg(unix)]
fn metadata_is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn metadata_is_executable(_metadata: &std::fs::Metadata) -> bool {
    true
}

fn apply_replacement(buffer: &str, range: ByteRange, insertion: &str) -> Option<String> {
    if range.start > range.end
        || range.end > buffer.len()
        || !buffer.is_char_boundary(range.start)
        || !buffer.is_char_boundary(range.end)
    {
        return None;
    }
    let mut value = String::with_capacity(buffer.len() - range.len() + insertion.len());
    value.push_str(&buffer[..range.start]);
    value.push_str(insertion);
    value.push_str(&buffer[range.end..]);
    Some(value)
}

#[must_use]
pub fn likely_path_decorations(snapshot: &EditorSnapshot) -> Vec<nexus_intelligence::PathToken> {
    if snapshot.remote_context
        || !matches!(snapshot.interaction_mode, InteractionMode::NativePrompt)
    {
        return Vec::new();
    }
    extract_path_highlight_tokens(
        &snapshot.text,
        snapshot.cwd.as_deref().map(PathBuf::as_path),
        true,
    )
}

#[must_use]
pub fn completion_config_enabled(config: &CompletionConfig, mode: ErgonomicsMode) -> bool {
    config.enabled && mode.allows_prompt_features()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::HistoryConfig;

    fn semantic_test_broker(commands: &[&str]) -> CompletionBroker {
        let history = HistoryService::open(HistoryConfig::default());
        let broker = CompletionBroker::new(history, FileScanner::new(1), GitContextService::new(1));
        let mut commands = commands
            .iter()
            .map(|value| (*value).to_owned())
            .collect::<Vec<_>>();
        commands.sort();
        broker
            .environment_path_caches
            .write()
            .insert("semantic-test".to_owned(), Some(commands));
        broker
    }

    fn semantic_test_snapshot(text: &str) -> EditorSnapshot {
        EditorSnapshot {
            session_id: SessionId::new(),
            generation: 17,
            text: Arc::from(text),
            cursor_byte: text.len(),
            selection: None,
            cwd: Some(Arc::new(PathBuf::from("/tmp"))),
            git_root: None,
            shell_family: ShellFamily::Zsh,
            prompt_confirmed: true,
            interaction_mode: InteractionMode::NativePrompt,
            ime_active: false,
            paste_active: false,
            password_like: false,
            remote_context: false,
        }
    }

    #[test]
    fn windows_builtin_stays_valid_after_a_space() {
        let broker = semantic_test_broker(&[]);
        for shell in [ShellFamily::PowerShell, ShellFamily::Cmd] {
            let mut snapshot = semantic_test_snapshot("cd ");
            snapshot.shell_family = shell;
            let decorations =
                broker.command_decorations_for_environment(&snapshot, Some("semantic-test"));
            assert_eq!(
                decorations[0].state,
                CommandValidityState::KnownBuiltin,
                "{shell:?} must keep cd valid after the argument separator"
            );
        }
    }

    #[test]
    fn command_validity_distinguishes_exact_prefix_and_missing_without_process_spawn() {
        let broker = semantic_test_broker(&["git", "uname", "unzip", "uv"]);
        let exact = broker.command_decorations_for_environment(
            &semantic_test_snapshot("uv"),
            Some("semantic-test"),
        );
        assert_eq!(exact[0].state, CommandValidityState::KnownExecutable);

        let prefix = broker.command_decorations_for_environment(
            &semantic_test_snapshot("u"),
            Some("semantic-test"),
        );
        assert_eq!(prefix[0].state, CommandValidityState::KnownPrefix);

        let missing = broker.command_decorations_for_environment(
            &semantic_test_snapshot("ds"),
            Some("semantic-test"),
        );
        assert_eq!(missing[0].state, CommandValidityState::Missing);
    }

    #[test]
    fn refs_and_project_tasks_are_data_driven() {
        let specs = specs::builtin_specs();
        let node = |path: &[&str]| resolve_spec_chain(&specs, path);
        let checkout = node(&["git", "checkout"]).expect("git checkout");
        assert!(checkout.0.accepts_refs, "git checkout accepts refs");
        let add = node(&["git", "add"]).expect("git add");
        assert!(!add.0.accepts_refs, "git add completes files, not refs");

        let npm = node(&["npm"]).expect("npm");
        assert_eq!(npm.0.task_source, TaskSource::Node);
        let make = node(&["make"]).expect("make");
        assert_eq!(make.0.task_source, TaskSource::Make);
        let just = node(&["just"]).expect("just");
        assert_eq!(just.0.task_source, TaskSource::Just);
        assert_eq!(npm.1, 0);
    }

    #[test]
    fn dictionary_commands_are_neutral_instead_of_red() {
        let broker = semantic_test_broker(&[]);
        let mut snapshot = semantic_test_snapshot("docker-compose ");
        snapshot.shell_family = ShellFamily::PowerShell;
        let decorations =
            broker.command_decorations_for_environment(&snapshot, Some("semantic-test"));
        assert_eq!(
            decorations[0].state,
            CommandValidityState::Unknown,
            "a dictionary command that is not on PATH must stay neutral"
        );

        let prefix = broker.command_decorations_for_environment(
            &semantic_test_snapshot("docke"),
            Some("semantic-test"),
        );
        assert_eq!(prefix[0].state, CommandValidityState::KnownPrefix);
    }

    #[test]
    fn nested_subcommands_follow_the_tree() {
        let context = completion_test_context();
        let values = |buffer: &str| {
            let request = completion_test_request(buffer, Path::new("/tmp"));
            let token = token_context(&request.buffer, request.cursor_byte);
            static_candidates(&context, &request, &token)
                .into_iter()
                .map(|candidate| candidate.display_text.to_string())
                .collect::<Vec<_>>()
        };
        let top = values("docker ");
        assert!(top.contains(&"compose".to_owned()), "{top:?}");
        let compose = values("docker compose ");
        assert!(compose.contains(&"up".to_owned()), "{compose:?}");
        assert!(compose.contains(&"down".to_owned()), "{compose:?}");
        let up = values("docker compose up ");
        assert!(
            !up.contains(&"-d".to_owned()),
            "flags wait for a dash: {up:?}"
        );
        let flags = values("docker compose up -");
        assert!(
            flags.contains(&"-d".to_owned()) || flags.contains(&"--detach".to_owned()),
            "{flags:?}"
        );
        // A node without nested children must not repeat its parent's subcommand list.
        let git_add = values("git add ");
        assert!(!git_add.contains(&"checkout".to_owned()), "{git_add:?}");

        let specs = specs::builtin_specs();
        let words = ["docker", "compose", "-f", "x", "up"];
        let (node, depth) = resolve_spec_chain(&specs, &words).expect("chain");
        assert_eq!(depth, 1);
        assert_eq!(node.command, "compose");
    }

    #[test]
    #[cfg(unix)]
    fn collect_executables_scans_directories_and_tolerates_missing_ones() {
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!("nexus-path-catalog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("nexus-fake-tool"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(
            bin.join("nexus-fake-tool"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::fs::write(bin.join("nexus-fake-data"), "not executable").unwrap();

        let paths = env::join_paths([bin.as_path(), &root.join("missing")]).unwrap();
        let mut values = HashSet::new();
        collect_executables(&mut values, &paths);

        assert!(values.contains("nexus-fake-tool"));
        assert!(!values.contains("nexus-fake-data"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn command_prefix_turns_missing_after_shell_token_is_committed() {
        let broker = semantic_test_broker(&["freebuff"]);

        let live = broker.command_decorations_for_environment(
            &semantic_test_snapshot("freeb"),
            Some("semantic-test"),
        );
        assert_eq!(live[0].state, CommandValidityState::KnownPrefix);

        let committed = broker.command_decorations_for_environment(
            &semantic_test_snapshot("freeb "),
            Some("semantic-test"),
        );
        assert_eq!(committed[0].state, CommandValidityState::Missing);

        let exact_live = broker.command_decorations_for_environment(
            &semantic_test_snapshot("freebuff"),
            Some("semantic-test"),
        );
        assert_eq!(exact_live[0].state, CommandValidityState::KnownExecutable);

        let exact_committed = broker.command_decorations_for_environment(
            &semantic_test_snapshot("freebuff "),
            Some("semantic-test"),
        );
        assert_eq!(
            exact_committed[0].state,
            CommandValidityState::KnownExecutable
        );
    }

    #[test]
    fn semantic_path_candidates_do_not_include_plain_command_or_argument_tokens() {
        let snapshot = semantic_test_snapshot(
            "uv run summaries /Users/example/Desktop/subtitles/ --modes default#mistral",
        );
        let tokens = likely_path_decorations(&snapshot);
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].raw, "/Users/example/Desktop/subtitles/");
    }

    #[test]
    fn windows_shells_expose_their_builtins() {
        for shell in [ShellFamily::PowerShell, ShellFamily::Cmd] {
            let builtins = static_builtins(shell);
            assert!(builtins.contains(&"cd"), "{shell:?} must know cd");
            assert!(builtins.contains(&"dir"), "{shell:?} must know dir");
            assert!(builtins.contains(&"echo"), "{shell:?} must know echo");
        }
    }

    #[test]
    fn identical_shell_catalog_update_is_a_noop() {
        let broker = semantic_test_broker(&[]);
        let catalog = ShellCatalog::from_lists(
            ShellFamily::Zsh,
            Some("test".to_owned()),
            ["github-backup".to_owned()],
            ["mkcd".to_owned()],
            ["cd".to_owned()],
            Vec::<String>::new(),
            ["PATH".to_owned()],
        );
        assert!(broker.update_shell_catalog(catalog.clone()));
        assert!(!broker.update_shell_catalog(catalog));
    }

    #[test]
    fn shell_alias_is_exact_command_semantic_and_not_a_subcommand() {
        let broker = semantic_test_broker(&[]);
        assert!(broker.update_shell_catalog(ShellCatalog::from_lists(
            ShellFamily::Zsh,
            Some("test".to_owned()),
            ["github-backup".to_owned()],
            Vec::<String>::new(),
            Vec::<String>::new(),
            Vec::<String>::new(),
            Vec::<String>::new(),
        )));
        let editor = semantic_test_snapshot("github-backup");
        let decorations =
            broker.command_decorations_for_environment(&editor, Some("semantic-test"));
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0].state, CommandValidityState::KnownAlias);

        let semantic = broker.semantic_decorations_from_commands(&editor, &decorations);
        assert_eq!(semantic.spans.len(), 1);
        assert_eq!(semantic.spans[0].kind, InputSemanticKind::CommandExact);
    }

    #[test]
    fn semantic_snapshot_matches_uv_acceptance_contract() {
        let broker = semantic_test_broker(&["uv"]);
        let text = "uv run summaries /Users/example/Desktop/subtitles/ --modes default#mistral";
        let snapshot = broker.semantic_decorations_for_environment(
            &semantic_test_snapshot(text),
            Some("semantic-test"),
        );
        let semantic = snapshot
            .spans
            .iter()
            .filter_map(|span| {
                text.get(span.range.start..span.range.end)
                    .map(|token| (token, span.kind))
            })
            .collect::<Vec<_>>();
        assert!(semantic.contains(&("uv", InputSemanticKind::CommandExact)));
        assert!(semantic.contains(&("run", InputSemanticKind::Subcommand)));
        assert!(semantic.contains(&("summaries", InputSemanticKind::PlainText)));
        assert!(semantic.contains(&(
            "/Users/example/Desktop/subtitles/",
            InputSemanticKind::PlainText,
        )));
        assert!(semantic.contains(&("--modes", InputSemanticKind::PlainText)));
        assert!(semantic.contains(&("default#mistral", InputSemanticKind::PlainText)));
    }

    #[test]
    fn unknown_remote_command_is_neutral_instead_of_false_missing() {
        let broker = semantic_test_broker(&[]);
        let mut editor = semantic_test_snapshot("ds");
        editor.remote_context = true;
        let decorations =
            broker.command_decorations_for_environment(&editor, Some("remote-missing"));
        assert_eq!(decorations[0].state, CommandValidityState::Unknown);
        let semantic = broker.semantic_decorations_for_environment(&editor, Some("remote-missing"));
        assert!(semantic.spans.is_empty());
    }

    #[test]
    fn powershell_matches_command_case_insensitively_but_bash_does_not() {
        let broker = semantic_test_broker(&["watch"]);
        *broker.path_cache.write() = vec!["watch".to_owned()];

        let mut powershell = semantic_test_snapshot("WATCH");
        powershell.shell_family = ShellFamily::PowerShell;
        let decorations = broker.command_decorations_for_environment(&powershell, None);
        assert_eq!(decorations[0].state, CommandValidityState::KnownExecutable);

        let mut bash = semantic_test_snapshot("WATCH");
        bash.shell_family = ShellFamily::Bash;
        let decorations = broker.command_decorations_for_environment(&bash, None);
        assert_eq!(decorations[0].state, CommandValidityState::Missing);
    }

    #[test]
    fn powershell_completion_lowercases_the_inserted_command_name() {
        let candidate = |value: &str| {
            make_candidate(
                ByteRange::new(0, 1),
                value,
                Some("executable in PATH"),
                CompletionKind::Command,
                CompletionGroup::Commands,
                CompletionSource::Executable,
                80.0,
                true,
                false,
                None,
                "w",
            )
        };
        let mut windows = vec![candidate("WATCH")];
        canonicalize_command_case(&mut windows, ShellFamily::PowerShell);
        assert_eq!(windows[0].insert_text.as_ref(), "watch");
        assert_eq!(windows[0].display_text.as_ref(), "watch");

        let mut bash = vec![candidate("WATCH")];
        canonicalize_command_case(&mut bash, ShellFamily::Bash);
        assert_eq!(bash[0].insert_text.as_ref(), "WATCH");
    }

    #[test]
    fn remote_prefix_never_uses_the_local_executable_path() {
        let broker = semantic_test_broker(&["htop"]);
        *broker.path_cache.write() = vec!["htop".to_owned()];

        // Without a verified remote catalog the local client PATH must not colour the remote
        // command. `hto` may use the curated remote dictionary as a prefix hint, but the exact
        // word must come from that dictionary too, not from the Mac's brew PATH. It used to
        // fall through to `Unknown` (no span) even though the prefix was green.
        let mut remote_prefix = semantic_test_snapshot("hto");
        remote_prefix.remote_context = true;
        let prefix = broker.command_decorations_for_environment(&remote_prefix, None);
        assert_eq!(prefix[0].state, CommandValidityState::KnownPrefix);
        let mut remote_exact = semantic_test_snapshot("htop");
        remote_exact.remote_context = true;
        let exact = broker.command_decorations_for_environment(&remote_exact, None);
        assert_eq!(exact[0].state, CommandValidityState::KnownDictionary);
        let exact_semantic = broker.semantic_decorations_for_environment(&remote_exact, None);
        assert!(
            exact_semantic
                .spans
                .iter()
                .any(|span| { span.kind == InputSemanticKind::CommandExact })
        );

        // A local pane still gets the real PATH answer.
        let local = broker.command_decorations_for_environment(
            &semantic_test_snapshot("hto"),
            Some("semantic-test"),
        );
        assert_eq!(local[0].state, CommandValidityState::KnownPrefix);

        // A verified environment catalog (managed workspace) is authoritative even remotely.
        let verified =
            broker.command_decorations_for_environment(&remote_prefix, Some("semantic-test"));
        assert_eq!(verified[0].state, CommandValidityState::KnownPrefix);
    }

    #[test]
    fn replacement_range_replaces_token_instead_of_appending() {
        assert_eq!(
            apply_replacement("git che foo", ByteRange::new(4, 7), "checkout"),
            Some("git checkout foo".to_owned())
        );
    }

    #[test]
    fn stale_generation_is_not_current() {
        let session = SessionId::new();
        let mut controller = ErgonomicsController::new(session);
        controller.editor_generation = 2;
        controller.suggestion = Some(Suggestion {
            generation: 1,
            replacement: ByteRange::new(0, 1),
            full_text: Arc::from("git"),
            suffix: Arc::from("it"),
            source: CompletionSource::History,
        });
        assert!(!controller.suggestion_is_current());
    }

    #[test]
    fn deterministic_dedupe_keeps_highest_score() {
        let low = make_candidate(
            ByteRange::new(0, 1),
            "git",
            None,
            CompletionKind::Command,
            CompletionGroup::Commands,
            CompletionSource::History,
            1.0,
            true,
            false,
            None,
            "g",
        );
        let high = make_candidate(
            ByteRange::new(0, 1),
            "git",
            None,
            CompletionKind::Command,
            CompletionGroup::Commands,
            CompletionSource::ShellCatalog,
            100.0,
            true,
            false,
            None,
            "g",
        );
        let result = rank_and_dedupe(vec![low, high], "g", CompletionTrigger::Explicit);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].source, CompletionSource::ShellCatalog);
    }

    #[test]
    fn tab_completion_ranks_local_paths_above_distant_history() {
        // A long historical command line that happens to match the typed prefix scores higher
        // than the plain entry sitting in the directory the user is browsing.
        let mut history = make_candidate(
            ByteRange::new(0, 3),
            "cd documents/2024/archive/deep",
            Some("command history"),
            CompletionKind::History,
            CompletionGroup::History,
            CompletionSource::History,
            45.0,
            false,
            false,
            None,
            "doc",
        );
        history.score = 95.0;
        let mut directory = make_candidate(
            ByteRange::new(0, 3),
            "documents/",
            Some("directory"),
            CompletionKind::Directory,
            CompletionGroup::Directories,
            CompletionSource::Filesystem,
            76.0,
            false,
            false,
            None,
            "doc",
        );
        directory.score = 76.0;
        assert!(history.score > directory.score);

        let ordered = |trigger| {
            rank_and_dedupe(vec![history.clone(), directory.clone()], "doc", trigger)
                .into_iter()
                .map(|value| value.insert_text.to_string())
                .collect::<Vec<_>>()
        };

        // Tab is a navigation gesture: the entry of the current directory comes first even
        // though the history line is a better textual match.
        assert_eq!(
            ordered(CompletionTrigger::Tab),
            vec![
                "documents/".to_owned(),
                "cd documents/2024/archive/deep".to_owned()
            ]
        );
        // Every other trigger keeps the historical relevance-first ordering.
        assert_eq!(
            ordered(CompletionTrigger::Explicit),
            vec![
                "cd documents/2024/archive/deep".to_owned(),
                "documents/".to_owned()
            ]
        );
    }

    #[test]
    fn tab_matching_is_prefix_only_while_explicit_completion_keeps_fuzzy_matching() {
        assert!(completion_query_matches(
            CompletionTrigger::Tab,
            "checkout",
            "che"
        ));
        assert!(!completion_query_matches(
            CompletionTrigger::Tab,
            "feature-checkout",
            "che"
        ));
        assert!(completion_query_matches(
            CompletionTrigger::Explicit,
            "feature-checkout",
            "che"
        ));
    }

    #[test]
    fn tab_shell_catalog_completion_rejects_inner_matches() {
        let context = ProviderContext {
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::from_lists(
                ShellFamily::Zsh,
                Some("test".to_owned()),
                Vec::<String>::new(),
                Vec::<String>::new(),
                ["checkout".to_owned(), "feature-checkout".to_owned()],
                Vec::<String>::new(),
                Vec::<String>::new(),
            ))),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(specs::builtin_specs()),
        };
        let request = CompletionRequest {
            request_id: RequestId::new(),
            generation: 1,
            session_id: SessionId::new(),
            shell_family: ShellFamily::Zsh,
            buffer: Arc::from("che"),
            cursor_byte: 3,
            cwd: Arc::new(PathBuf::from("/tmp")),
            git_root: None,
            trigger: CompletionTrigger::Tab,
            deadline: Instant::now() + Duration::from_secs(1),
            remote_context: false,
            remote_platform: None,
            cancellation: CancellationToken::new(),
        };
        let token = token_context(&request.buffer, request.cursor_byte);
        let candidates = catalog_candidates(&context, &request, &token);
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| candidate.display_text.as_ref())
                .collect::<Vec<_>>(),
            vec!["checkout"]
        );
    }

    #[test]
    fn tab_static_argument_completion_rejects_inner_matches() {
        let context = ProviderContext {
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::default())),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(vec![StaticCommandSpec {
                command: "demo".to_owned(),
                options: vec![("--help".to_owned(), "demo help".to_owned())],
                argument_policy: ArgumentPolicy::None,
                subcommands: vec![
                    ("checkout".to_owned(), "prefix match".to_owned()),
                    ("feature-checkout".to_owned(), "inner match".to_owned()),
                ],
                ..StaticCommandSpec::default()
            }]),
        };
        let request = CompletionRequest {
            request_id: RequestId::new(),
            generation: 1,
            session_id: SessionId::new(),
            shell_family: ShellFamily::Zsh,
            buffer: Arc::from("demo che"),
            cursor_byte: 8,
            cwd: Arc::new(PathBuf::from("/tmp")),
            git_root: None,
            trigger: CompletionTrigger::Tab,
            deadline: Instant::now() + Duration::from_secs(1),
            remote_context: false,
            remote_platform: None,
            cancellation: CancellationToken::new(),
        };
        let token = token_context(&request.buffer, request.cursor_byte);
        let candidates = static_candidates(&context, &request, &token);
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| candidate.display_text.as_ref())
                .collect::<Vec<_>>(),
            vec!["checkout"]
        );
    }

    #[test]
    fn tab_filesystem_completion_is_shallow_and_prefix_only() {
        let directory = tempfile::tempdir().expect("tempdir");
        std::fs::write(directory.path().join("alpha.txt"), "alpha").expect("alpha file");
        std::fs::write(directory.path().join("xalpha.txt"), "contains-only")
            .expect("contains-only file");
        std::fs::create_dir_all(directory.path().join("alpha-dir")).expect("alpha dir");
        std::fs::write(
            directory.path().join("alpha-dir").join("alpha-child.txt"),
            "nested",
        )
        .expect("nested file");

        let context = ProviderContext {
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::default())),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(specs::builtin_specs()),
        };
        let request = CompletionRequest {
            request_id: RequestId::new(),
            generation: 1,
            session_id: SessionId::new(),
            shell_family: ShellFamily::Zsh,
            buffer: Arc::from("al"),
            cursor_byte: 2,
            cwd: Arc::new(directory.path().to_path_buf()),
            git_root: None,
            trigger: CompletionTrigger::Tab,
            deadline: Instant::now() + Duration::from_secs(2),
            remote_context: false,
            remote_platform: None,
            cancellation: CancellationToken::new(),
        };
        let token = token_context(&request.buffer, request.cursor_byte);
        let candidates =
            filesystem_candidates(&context, &request, &token, false).expect("filesystem");
        let paths = candidates
            .iter()
            .filter_map(|candidate| candidate.path_metadata.as_ref())
            .map(|metadata| metadata.absolute_path.clone())
            .collect::<HashSet<_>>();

        assert!(paths.contains(&directory.path().join("alpha.txt")));
        assert!(paths.contains(&directory.path().join("alpha-dir")));
        assert!(!paths.contains(&directory.path().join("xalpha.txt")));
        assert!(!paths.contains(&directory.path().join("alpha-dir").join("alpha-child.txt")));
        assert!(
            paths
                .iter()
                .all(|path| path.parent() == Some(directory.path()))
        );
    }

    #[test]
    fn tab_completion_lists_entries_for_dot_slash_and_bare_directory_tokens() {
        let directory = tempfile::tempdir().expect("tempdir");
        std::fs::write(directory.path().join("alpha.txt"), "alpha").expect("alpha file");
        std::fs::create_dir_all(directory.path().join("alpha-dir")).expect("alpha dir");
        std::fs::write(directory.path().join("alpha-dir").join("beta.txt"), "beta")
            .expect("beta file");

        let context = ProviderContext {
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::default())),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(specs::builtin_specs()),
        };
        let request_for = |buffer: &str, cursor: usize| CompletionRequest {
            request_id: RequestId::new(),
            generation: 1,
            session_id: SessionId::new(),
            shell_family: ShellFamily::Zsh,
            buffer: Arc::from(buffer),
            cursor_byte: cursor,
            cwd: Arc::new(directory.path().to_path_buf()),
            git_root: None,
            trigger: CompletionTrigger::Tab,
            deadline: Instant::now() + Duration::from_secs(2),
            remote_context: false,
            remote_platform: None,
            cancellation: CancellationToken::new(),
        };
        let collect = |request: &CompletionRequest| -> Vec<String> {
            let token = token_context(&request.buffer, request.cursor_byte);
            filesystem_candidates(&context, request, &token, false)
                .expect("filesystem")
                .into_iter()
                .map(|candidate| candidate.insert_text.to_string())
                .collect()
        };

        // "./" with the caret right after the slash lists every entry of the current
        // directory; directories carry a trailing separator.
        let inserts = collect(&request_for("./", 2));
        assert!(inserts.contains(&"./alpha.txt".to_owned()), "{inserts:?}");
        assert!(inserts.contains(&"./alpha-dir/".to_owned()), "{inserts:?}");

        // An exact bare directory name completes to the directory itself instead of an
        // interior scan filtered by that same name (which used to return nothing).
        let inserts = collect(&request_for("alpha-dir", 9));
        assert_eq!(inserts, vec!["alpha-dir/".to_owned()]);

        // "alpha-dir/" with the trailing separator browses the directory's interior.
        let inserts = collect(&request_for("alpha-dir/", 10));
        assert_eq!(inserts, vec!["alpha-dir/beta.txt".to_owned()]);
    }

    #[test]
    fn controller_suppresses_suggestion_for_ime() {
        let history = HistoryService::open(HistoryConfig::default());
        let session = SessionId::new();
        let mut controller = ErgonomicsController::new(session);
        controller.update_snapshot(
            EditorSnapshot {
                session_id: session,
                generation: 0,
                text: Arc::from("git"),
                cursor_byte: 3,
                selection: None,
                cwd: None,
                git_root: None,
                shell_family: ShellFamily::Zsh,
                prompt_confirmed: true,
                interaction_mode: InteractionMode::NativePrompt,
                ime_active: true,
                paste_active: false,
                password_like: false,
                remote_context: false,
            },
            &history,
            8192,
            32768,
        );
        assert!(controller.suggestion.is_none());
    }
    #[test]
    fn filesystem_candidate_preserves_typed_directory_prefix() {
        let token = TokenContext {
            replacement: ByteRange::new(4, 12),
            query: "./src/ut".to_owned(),
            command_position: false,
            path_context: true,
            command_word: Some("cat".to_owned()),
            argument_index: 1,
            words: vec!["cat".to_owned()],
        };
        let candidate = FileCandidate {
            absolute_path: PathBuf::from("/repo/src/utils.rs"),
            relative_path: PathBuf::from("utils.rs"),
            display_text: "utils.rs".to_owned(),
            is_directory: false,
            depth: 1,
        };
        let value = candidate_from_file(
            ShellFamily::Zsh,
            &token,
            candidate,
            Path::new("/repo/src"),
            true,
        );
        assert_eq!(value.insert_text.as_ref(), "./src/utils.rs");
        assert_eq!(value.display_text.as_ref(), "utils.rs");
    }

    #[test]
    fn directory_reference_tokens_normalize_their_typed_prefix() {
        // Everything after the last separator is the filter prefix; a trailing separator or
        // a pure directory reference (".", "..", "~") contributes none.
        assert_eq!(file_name_prefix("./"), "");
        assert_eq!(file_name_prefix("src/"), "");
        assert_eq!(file_name_prefix("./src/ut"), "ut");
        assert_eq!(file_name_prefix("src"), "src");
        assert_eq!(file_name_prefix("."), "");
        assert_eq!(file_name_prefix(".."), "");
        assert_eq!(file_name_prefix("~"), "");

        // The insert prefix keeps the directory part that was typed, including a bare `~`
        // which must become `~/` so an accepted child lands in the home directory.
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(typed_directory_prefix("./src/ut"), "./src/");
        assert_eq!(typed_directory_prefix("src"), "");
        assert_eq!(typed_directory_prefix("~"), format!("~{sep}"));
        assert_eq!(typed_directory_prefix("~/doc"), format!("~{sep}"));

        // A bare `~` resolves to the home directory itself, not to a child literally
        // named "~" (which never exists and produced an empty menu). `~/` roots the
        // listing at home too.
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            assert_eq!(path_search_root(Path::new("/tmp"), "~"), home);
            assert_eq!(path_search_root(Path::new("/tmp"), "~/"), home);
        }
    }

    #[test]
    fn project_task_sources_are_static_and_bounded() {
        let directory = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            directory.path().join("package.json"),
            r#"{"scripts":{"build":"vite build","test":"vitest"}}"#,
        )
        .expect("package.json");
        std::fs::write(
            directory.path().join("Makefile"),
            "build: src\n\t@echo build\n.PHONY: ignored\nunsafe$(X):\n",
        )
        .expect("Makefile");
        assert_eq!(
            package_script_names(directory.path())
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>(),
            vec!["build".to_owned(), "test".to_owned()]
        );
        assert_eq!(
            conservative_make_targets(directory.path())
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>(),
            vec!["build".to_owned()]
        );
    }

    #[test]
    fn static_invocation_classifier_does_not_confuse_product_nouns_with_subcommands() {
        let specs = specs::builtin_specs();
        assert!(static_invocation_is_known(&specs, "docker ps"));
        assert!(static_invocation_is_known(&specs, "git status"));
        assert!(static_invocation_is_known(&specs, "cargo check"));
        assert!(!static_invocation_is_known(&specs, "docker processes"));
        assert!(!static_invocation_is_known(&specs, "docker процессы"));
    }

    #[test]
    fn static_completion_pack_contains_high_value_cli_specs() {
        let commands = specs::builtin_specs()
            .into_iter()
            .map(|spec| spec.command)
            .collect::<HashSet<_>>();
        for command in ["git", "docker", "kubectl", "cargo", "terraform", "helm"] {
            assert!(commands.contains(command), "missing {command}");
        }
        assert!(commands.len() >= 25);
    }

    #[test]
    fn ubuntu_remote_static_completion_exposes_apt_family() {
        let request = CompletionRequest {
            request_id: RequestId::new(),
            generation: 1,
            session_id: SessionId::new(),
            shell_family: ShellFamily::Bash,
            buffer: Arc::from("ap"),
            cursor_byte: 2,
            cwd: Arc::new(PathBuf::from("/")),
            git_root: None,
            trigger: CompletionTrigger::Tab,
            deadline: Instant::now() + Duration::from_millis(100),
            remote_context: true,
            remote_platform: Some(Arc::from("ubuntu")),
            cancellation: CancellationToken::new(),
        };
        let apt = specs::builtin_specs()
            .into_iter()
            .find(|spec| spec.command == "apt")
            .expect("apt static spec");
        assert!(static_spec_available(&apt, &request));
        let fedora = CompletionRequest {
            remote_platform: Some(Arc::from("fedora")),
            ..request
        };
        assert!(!static_spec_available(&apt, &fedora));
    }

    fn completion_test_context() -> ProviderContext {
        ProviderContext {
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::default())),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(specs::builtin_specs()),
        }
    }

    fn completion_test_request(buffer: &str, cwd: &Path) -> CompletionRequest {
        CompletionRequest {
            request_id: RequestId::new(),
            generation: 1,
            session_id: SessionId::new(),
            shell_family: ShellFamily::Zsh,
            buffer: Arc::from(buffer),
            cursor_byte: buffer.len(),
            cwd: Arc::new(cwd.to_path_buf()),
            git_root: None,
            trigger: CompletionTrigger::Tab,
            deadline: Instant::now() + Duration::from_secs(2),
            remote_context: false,
            remote_platform: None,
            cancellation: CancellationToken::new(),
        }
    }

    #[test]
    fn token_context_tracks_command_words_and_argument_slots() {
        let cd = token_context("cd ", 3);
        assert!(!cd.command_position);
        assert_eq!(cd.command_word.as_deref(), Some("cd"));
        assert_eq!(cd.argument_index, 1);
        assert_eq!(cd.query, "");

        let add = token_context("git add ", 8);
        assert_eq!(add.command_word.as_deref(), Some("git"));
        assert_eq!(add.argument_index, 2);

        let command = token_context("docker", 6);
        assert!(command.command_position);
        assert_eq!(command.argument_index, 0);
    }

    #[test]
    fn command_policy_selects_the_filesystem_provider() {
        let specs = specs::builtin_specs();
        let policy = |buffer: &str| {
            let token = token_context(buffer, buffer.len());
            (
                token.argument_policy(&specs),
                token.wants_filesystem(&specs),
            )
        };
        assert_eq!(policy("cd "), (ArgumentPolicy::Directories, true));
        assert_eq!(policy("pushd "), (ArgumentPolicy::Directories, true));
        assert_eq!(policy("touch "), (ArgumentPolicy::Entries, true));
        assert_eq!(policy("git "), (ArgumentPolicy::None, false));
        assert_eq!(policy("pwd "), (ArgumentPolicy::None, false));
        assert_eq!(policy("al"), (ArgumentPolicy::None, false));
        assert_eq!(policy("./"), (ArgumentPolicy::None, true));
        assert_eq!(policy("cat src/"), (ArgumentPolicy::Entries, true));
    }

    #[test]
    fn directories_only_slots_scan_directories_without_a_second_surface() {
        // `cd ne` used to reach the deep file browser when no first-level directory matched,
        // which listed `...\\Bin-w32\\*.dll`-style nested paths under a "Files and directories"
        // header. There is one selector now: the same provider macOS uses.
        let context = completion_test_context();
        let cd = token_context("cd ne", 5);
        assert!(cd.wants_filesystem(context.specs.as_slice()));
        assert_eq!(
            cd.argument_policy(context.specs.as_slice()),
            ArgumentPolicy::Directories
        );

        let file_slot = token_context("cat re", 6);
        assert_eq!(
            file_slot.argument_policy(context.specs.as_slice()),
            ArgumentPolicy::Entries
        );
        assert!(file_slot.wants_filesystem(context.specs.as_slice()));
    }

    #[test]
    fn completion_anchor_splits_the_prefix_and_the_selector_filter() {
        let anchor = completion_anchor("cat ass", 7);
        assert_eq!(anchor.replacement, ByteRange::new(4, 7));
        assert_eq!(anchor.query, "ass");
        assert_eq!(anchor.dir_prefix, "");
        assert_eq!(anchor.filter, "ass");

        let anchor = completion_anchor("cat src/co", 10);
        assert_eq!(anchor.replacement, ByteRange::new(4, 10));
        assert_eq!(anchor.dir_prefix, "src/");
        assert_eq!(anchor.filter, "co");

        let anchor = completion_anchor("cat .", 5);
        assert_eq!(anchor.dir_prefix, "");
        assert_eq!(anchor.filter, ".");
        assert!(anchor.path_context);

        let separator = std::path::MAIN_SEPARATOR;
        let anchor = completion_anchor("cat ~", 5);
        assert_eq!(anchor.dir_prefix, format!("~{separator}"));
        assert_eq!(anchor.filter, "");
        let anchor = completion_anchor("cat ..", 6);
        assert_eq!(anchor.dir_prefix, format!("..{separator}"));
        assert_eq!(anchor.filter, "");
    }

    #[test]
    fn completion_anchor_uses_quotes_and_escapes_for_matching_only() {
        let buffer = "cat \"my fol";
        let anchor = completion_anchor(buffer, buffer.len());
        assert_eq!(
            &buffer[anchor.replacement.start..anchor.replacement.end],
            "\"my fol"
        );
        assert_eq!(anchor.filter, "my fol");

        #[cfg(unix)]
        {
            let buffer = "cat my\\ fol";
            let anchor = completion_anchor(buffer, buffer.len());
            assert_eq!(
                &buffer[anchor.replacement.start..anchor.replacement.end],
                "my\\ fol"
            );
            assert_eq!(anchor.filter, "my fol");
        }
    }

    #[test]
    fn completion_anchor_resolves_wrappers_and_operators_for_the_engine() {
        let context = completion_test_context();
        let sudo = token_context("sudo cat ass", 12);
        assert_eq!(sudo.command_word.as_deref(), Some("cat"));
        assert_eq!(sudo.argument_index, 1);
        assert!(sudo.wants_filesystem(context.specs.as_slice()));

        let pipe = token_context("ls|gr", 5);
        assert!(pipe.command_position);
        assert!(pipe.command_word.is_none());

        let and = token_context("cd foo&&ca", 10);
        assert!(and.command_position);
        assert!(and.command_word.is_none());

        let flag = token_context("git log --format=js", 19);
        assert_eq!(flag.command_word.as_deref(), Some("git"));
        assert_eq!(flag.words, vec!["git".to_owned(), "log".to_owned()]);
        assert_eq!(
            &"git log --format=js"[flag.replacement.start..flag.replacement.end],
            "js"
        );
    }

    #[test]
    fn static_subcommands_are_offered_only_before_a_subcommand_is_typed() {
        let context = ProviderContext {
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::default())),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(vec![StaticCommandSpec {
                command: "demo".to_owned(),
                options: vec![("--help".to_owned(), "demo help".to_owned())],
                argument_policy: ArgumentPolicy::None,
                subcommands: vec![
                    ("checkout".to_owned(), "demo checkout".to_owned()),
                    ("status".to_owned(), "demo status".to_owned()),
                ],
                ..StaticCommandSpec::default()
            }]),
        };
        let values = |buffer: &str| {
            let request = completion_test_request(buffer, Path::new("/tmp"));
            let token = token_context(&request.buffer, request.cursor_byte);
            static_candidates(&context, &request, &token)
                .into_iter()
                .map(|candidate| candidate.display_text.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(values("demo "), vec!["checkout", "status"]);
        assert_eq!(values("demo -"), vec!["--help"]);
        assert_eq!(values("demo checkout "), Vec::<String>::new());
        assert_eq!(values("demo checkout -"), vec!["--help"]);
    }

    #[test]
    fn tab_lists_directories_before_files() {
        let candidate = |value: &str, kind, group| {
            make_candidate(
                ByteRange::new(0, 0),
                value,
                None,
                kind,
                group,
                CompletionSource::Filesystem,
                50.0,
                false,
                false,
                None,
                "",
            )
        };
        let ordered = rank_and_dedupe(
            vec![
                candidate("aardvark.txt", CompletionKind::File, CompletionGroup::Files),
                candidate(
                    "zeta/",
                    CompletionKind::Directory,
                    CompletionGroup::Directories,
                ),
                candidate("beta.txt", CompletionKind::File, CompletionGroup::Files),
                candidate(
                    "alpha/",
                    CompletionKind::Directory,
                    CompletionGroup::Directories,
                ),
            ],
            "",
            CompletionTrigger::Tab,
        )
        .into_iter()
        .map(|candidate| candidate.display_text.to_string())
        .collect::<Vec<_>>();
        // Directories first even when a file sorts before them alphabetically.
        assert_eq!(ordered, vec!["alpha/", "zeta/", "aardvark.txt", "beta.txt"]);
    }

    #[test]
    fn cd_completion_lists_only_directories() {
        let directory = tempfile::tempdir().expect("tempdir");
        std::fs::write(directory.path().join("alpha.txt"), "alpha").expect("alpha file");
        std::fs::create_dir_all(directory.path().join("alpha-dir")).expect("alpha dir");
        let context = completion_test_context();
        let request = completion_test_request("cd ", directory.path());
        let token = token_context(&request.buffer, request.cursor_byte);
        let values = filesystem_candidates(&context, &request, &token, true)
            .expect("filesystem")
            .into_iter()
            .map(|candidate| candidate.insert_text.to_string())
            .collect::<Vec<_>>();
        assert_eq!(values, vec!["alpha-dir/".to_owned()]);
    }

    #[test]
    fn cd_completion_stays_shallow_even_for_an_explicit_trigger() {
        let directory = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(directory.path().join("alpha/nested")).expect("nested dir");
        std::fs::create_dir_all(directory.path().join("beta")).expect("beta dir");
        let context = completion_test_context();
        let mut request = completion_test_request("cd ", directory.path());
        request.trigger = CompletionTrigger::Explicit;
        let token = token_context(&request.buffer, request.cursor_byte);
        let mut values = filesystem_candidates(&context, &request, &token, true)
            .expect("filesystem")
            .into_iter()
            .map(|candidate| candidate.insert_text.to_string())
            .collect::<Vec<_>>();
        values.sort();
        assert_eq!(values, vec!["alpha/".to_owned(), "beta/".to_owned()]);
    }

    #[test]
    fn shell_bridge_respects_the_static_dictionary_and_remote_context() {
        let context = completion_test_context();
        let candidates = |buffer: &str, shell: ShellFamily| {
            let mut request = completion_test_request(buffer, Path::new("/tmp"));
            request.shell_family = shell;
            let token = token_context(&request.buffer, request.cursor_byte);
            shell_bridge_candidates(&context, &request, &token)
        };
        // The filesystem provider owns `cd` and the static dictionary owns `git`'s first slot.
        assert!(candidates("cd ", ShellFamily::Bash).is_empty());
        assert!(candidates("git ", ShellFamily::Bash).is_empty());
        // PowerShell native commands fall back to files in TabExpansion2; only parameters and
        // cmdlets go through the bridge.
        assert!(candidates("docker ", ShellFamily::PowerShell).is_empty());
        // A command with subcommands is already served by the static dictionary.
        assert!(candidates("git checkout ", ShellFamily::Bash).is_empty());
        // Remote sessions never spawn a local shell.
        let mut remote = completion_test_request("git checkout ", Path::new("/tmp"));
        remote.shell_family = ShellFamily::Bash;
        remote.remote_context = true;
        let token = token_context(&remote.buffer, remote.cursor_byte);
        assert!(shell_bridge_candidates(&context, &remote, &token).is_empty());
        // zsh has no programmatic completion API; the static layer serves it.
        assert!(candidates("git checkout ", ShellFamily::Zsh).is_empty());
    }

    #[test]
    fn shell_bridge_output_is_trimmed_deduped_and_bounded() {
        let values = parse_bridge_lines(
            "  alpha  \nbeta\nbeta\n\nbash: warning: ignored\n\u{1b}[31mred\u{1b}[0m\n",
        );
        assert_eq!(values, vec!["alpha", "beta"]);
    }
}
