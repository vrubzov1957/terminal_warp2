//! Native prompt ergonomics coordinated independently for every pane.
//!
//! The native editor remains the only owner of the draft. Providers only
//! return immutable, generation-bound suggestions and replacement ranges.

pub mod next_command;

use flume::{Receiver, Sender};
use next_command::{
    NextCommandCandidate, NextCommandFeedback, NextCommandSource, NextCommandState,
    NextCommandSuppressReason, ZeroStatePredictionContext, command_reintroduces_draft,
};
use nexus_domain::{
    ByteRange, CandidateId, CompletionConfig, InteractionMode, RequestId, SessionId, ShellFamily,
};
use nexus_history::{HistoryEntry, HistoryService, HistoryTransitionResult};
use nexus_intelligence::{
    CancellationToken, CommandTokenState, FileCandidate, FileScanOptions, FileScanRequest,
    FileScanner, GitContext, GitContextService, GitRefRequest, QuoteContext, ShellCatalog,
    ShellSymbolKind, SyntaxAnalysis, analyze_shell, command_segments, command_tokens,
    extract_path_highlight_tokens, quoter_for,
};
use parking_lot::RwLock;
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

#[derive(Clone, Debug, Default)]
pub struct StaticCommandSpec {
    pub command: String,
    pub options: Vec<(String, String)>,
    pub subcommands: Vec<(String, String)>,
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
    history: HistoryService,
    filesystem: FileScanner,
    git: GitContextService,
    catalog: Arc<RwLock<ShellCatalog>>,
    path_cache: Arc<RwLock<Vec<String>>>,
    specs: Arc<Vec<StaticCommandSpec>>,
}

impl CompletionBroker {
    #[must_use]
    pub fn new(history: HistoryService, filesystem: FileScanner, git: GitContextService) -> Self {
        let (sender, receiver) = flume::bounded::<CompletionJob>(COMPLETION_QUEUE_CAPACITY);
        let catalog = Arc::new(RwLock::new(ShellCatalog::default()));
        let path_cache = Arc::new(RwLock::new(Vec::new()));
        spawn_path_cache_refresh(&path_cache);
        let specs = Arc::new(default_specs());
        let context = Arc::new(ProviderContext {
            history,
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
                let executable_known = sorted_catalog_contains(executables, command);
                let prefix_known = aliases
                    .iter()
                    .any(|candidate| candidate.starts_with(command))
                    || functions
                        .iter()
                        .any(|candidate| candidate.starts_with(command))
                    || builtins
                        .iter()
                        .any(|candidate| candidate.starts_with(command))
                    || sorted_catalog_has_prefix(executables, command);
                let (state, detail) = if command.contains('/') || command.starts_with('~') {
                    (
                        CommandValidityState::Unknown,
                        Some(Arc::from(
                            "Direct command path validation is pending filesystem validation",
                        )),
                    )
                } else if aliases.contains(command) {
                    (
                        CommandValidityState::KnownAlias,
                        Some(Arc::from("Shell alias")),
                    )
                } else if functions.contains(command) {
                    (
                        CommandValidityState::KnownFunction,
                        Some(Arc::from("Shell function")),
                    )
                } else if builtins.contains(command) {
                    (
                        CommandValidityState::KnownBuiltin,
                        Some(Arc::from("Shell builtin")),
                    )
                } else if executable_known {
                    (
                        CommandValidityState::KnownExecutable,
                        Some(Arc::from("Executable from current PATH")),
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
            let command_is_resolved = command_decorations.iter().any(|decoration| {
                decoration.range == command_token.range
                    && matches!(
                        decoration.state,
                        CommandValidityState::KnownExecutable
                            | CommandValidityState::KnownBuiltin
                            | CommandValidityState::KnownAlias
                            | CommandValidityState::KnownFunction
                            | CommandValidityState::ExistingExecutablePath
                    )
            });
            let spec = if command_is_resolved {
                self.specs.iter().find(|spec| spec.command == command)
            } else {
                None
            };
            let mut semantic_subcommand = None;
            if let (Some(spec), Some(argument)) = (spec, segment.arguments.first())
                && let Some(raw_argument) = snapshot.text.get(argument.start..argument.end)
            {
                let argument_text = strip_command_quotes(raw_argument);
                if !argument_text.is_empty()
                    && !argument_text.starts_with('-')
                    && spec
                        .subcommands
                        .iter()
                        .any(|(candidate, _)| candidate.starts_with(argument_text))
                {
                    semantic_subcommand = Some(*argument);
                }
            }

            for argument in segment.arguments {
                spans.push(InputSemanticSpan {
                    range: argument,
                    kind: if Some(argument) == semantic_subcommand {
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
            "start",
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
        let mut candidates = Vec::new();
        let mut degraded = Vec::new();

        candidates.extend(history_candidates(context, &job.request, &token));
        candidates.extend(executable_candidates(context, &job.request, &token));
        candidates.extend(catalog_candidates(context, &job.request, &token));
        candidates.extend(static_command_candidates(context, &job.request, &token));
        candidates.extend(environment_candidates(&job.request, &token));
        candidates.extend(static_candidates(context, &job.request, &token));
        candidates.extend(project_task_candidates(&job.request, &token));
        candidates = rank_and_dedupe(candidates, &token.query, job.request.trigger);
        cap_completion_memory(&mut candidates);
        if !send_completion_batch(&job, candidates.clone(), false, degraded.clone()) {
            continue;
        }

        if Instant::now() < job.request.deadline && !job.request.remote_context {
            match filesystem_candidates(context, &job.request, &token) {
                Ok(mut values) => candidates.append(&mut values),
                Err(()) => degraded.push(CompletionSource::Filesystem),
            }
        }
        if Instant::now() < job.request.deadline && !token.command_position {
            match git_candidates(context, &job.request, &token) {
                Ok(mut values) => candidates.append(&mut values),
                Err(()) => degraded.push(CompletionSource::Git),
            }
        }
        candidates = rank_and_dedupe(candidates, &token.query, job.request.trigger);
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

#[derive(Clone, Debug)]
struct TokenContext {
    replacement: ByteRange,
    query: String,
    command_position: bool,
    path_context: bool,
}

fn token_context(buffer: &str, cursor_byte: usize) -> TokenContext {
    let cursor = clamp_boundary(buffer, cursor_byte);
    let prefix = &buffer[..cursor];
    let start = prefix
        .char_indices()
        .rev()
        .find_map(|(index, character)| {
            character
                .is_whitespace()
                .then_some(index + character.len_utf8())
        })
        .unwrap_or(0);
    let query = prefix[start..].to_owned();
    let before = prefix[..start].trim();
    TokenContext {
        replacement: ByteRange::new(start, cursor),
        path_context: query.contains('/')
            || (cfg!(windows) && query.contains('\\'))
            || query.starts_with('.')
            || query.starts_with('~'),
        command_position: before.is_empty()
            || before.ends_with('|')
            || before.ends_with("&&")
            || before.ends_with(';'),
        query,
    }
}

fn history_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    let typed_prefix = request
        .buffer
        .get(..request.cursor_byte.min(request.buffer.len()))
        .unwrap_or_default();
    let history_query = if request.trigger == CompletionTrigger::Tab {
        typed_prefix
    } else {
        &token.query
    };
    context
        .history
        .hot_candidates_scoped(history_query, 100, Some(request.remote_context))
        .into_iter()
        .filter(|entry| {
            request.trigger != CompletionTrigger::Tab
                || completion_prefix_matches(&entry.command, typed_prefix)
        })
        // A history row that glues or repeats the whole draft is the residue of an earlier
        // full-line acceptance on top of an unchanged buffer. Replacing the draft with it would
        // turn `sleep 20` into `sleep 20sleep 20`; never offer it, whichever trigger opened the
        // overlay. The internal-duplication check also catches the row when the draft is only a
        // prefix (`sleep`).
        .filter(|entry| {
            nexus_domain::collapsed_repeated_command(&entry.command).is_none()
                && !command_reintroduces_draft(typed_prefix, &entry.command)
        })
        .filter_map(|entry| candidate_from_history(request, token, &entry))
        .collect()
}

fn candidate_from_history(
    request: &CompletionRequest,
    _token: &TokenContext,
    entry: &HistoryEntry,
) -> Option<CompletionCandidate> {
    if entry.command.chars().any(char::is_control) {
        return None;
    }
    let typed_prefix = request
        .buffer
        .get(..request.cursor_byte.min(request.buffer.len()))
        .unwrap_or_default();
    if nexus_domain::collapsed_repeated_command(&entry.command).is_some()
        || command_reintroduces_draft(typed_prefix, &entry.command)
    {
        return None;
    }
    // History candidates represent complete command lines. Replacing only the
    // current token would turn `git ch` into `git git checkout ...`.
    let replacement = ByteRange::new(0, request.cursor_byte.min(request.buffer.len()));
    let failure_penalty = entry
        .exit_code
        .filter(|code| *code != 0)
        .map_or(0.0, |_| 15.0);
    let repetition_bonus = f32::from(u16::try_from(entry.repeated_count.min(20)).unwrap_or(20));
    Some(make_candidate(
        replacement,
        &entry.command,
        Some("command history"),
        CompletionKind::History,
        CompletionGroup::History,
        CompletionSource::History,
        45.0 + repetition_bonus - failure_penalty,
        false,
        false,
        None,
        request
            .buffer
            .get(..request.cursor_byte)
            .unwrap_or_default(),
    ))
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
    let mut words = buffer.split_ascii_whitespace();
    let Some(command) = words.next() else {
        return false;
    };
    let Some(spec) = specs.iter().find(|spec| spec.command == command) else {
        return false;
    };
    let Some(argument) = words.next() else {
        return true;
    };
    argument.starts_with('-')
        || spec.subcommands.iter().any(|(value, _)| value == argument)
        || spec.options.iter().any(|(value, _)| value == argument)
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

fn static_spec_available(spec: &StaticCommandSpec, request: &CompletionRequest) -> bool {
    if !request.remote_context {
        return true;
    }
    let platform = request
        .remote_platform
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match spec.command.as_str() {
        "apt" | "apt-get" | "apt-cache" | "dpkg" => {
            platform.contains("ubuntu") || platform.contains("debian")
        }
        "dnf" | "yum" => {
            platform.contains("fedora")
                || platform.contains("rhel")
                || platform.contains("centos")
                || platform.contains("rocky")
                || platform.contains("alma")
        }
        "pacman" => platform.contains("arch"),
        "zypper" => platform.contains("suse"),
        "systemctl" | "journalctl" => !platform.contains("alpine"),
        _ => true,
    }
}

fn static_candidates(
    context: &ProviderContext,
    request: &CompletionRequest,
    token: &TokenContext,
) -> Vec<CompletionCandidate> {
    let command = request
        .buffer
        .split_ascii_whitespace()
        .next()
        .unwrap_or_default();
    let Some(spec) = context
        .specs
        .iter()
        .find(|spec| spec.command == command && static_spec_available(spec, request))
    else {
        return Vec::new();
    };
    let mut values = Vec::new();
    for (value, description) in &spec.options {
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
    for (value, description) in &spec.subcommands {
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
    let command = words.first().copied().unwrap_or_default();
    let mut values = Vec::<(String, String)>::new();
    if matches!(command, "npm" | "pnpm" | "yarn" | "bun")
        && (words.len() <= 2 || words.get(1).is_some_and(|value| *value == "run"))
    {
        values.extend(package_script_names(cwd));
    } else if command == "just" {
        values.extend(conservative_just_recipes(cwd));
    } else if command == "make" {
        values.extend(conservative_make_targets(cwd));
    } else {
        return Vec::new();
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
                max_depth: if tab_completion { 1 } else { 25 },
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
                    !tab_completion || tab_file_candidate_matches(candidate, &typed_prefix)
                })
                .map(|candidate| {
                    candidate_from_file(request.shell_family, token, candidate, &root)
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
    make_candidate(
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
    )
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

/// Order two candidates for the trigger that produced them.
///
/// Every trigger except `Tab` keeps the historical relevance-first order: the best textual match
/// wins regardless of which provider produced it, and the completion group is only a tie-breaker.
///
/// `Tab` is a *navigation* gesture rather than a "best match" lookup, so it ranks by source class
/// first: commands, then the entries of the directory currently being browsed, then providers that
/// can only offer results from elsewhere (history lines, git refs, environment). Without that,
/// a long historical command line or a distant path can outrank the folder sitting in the current
/// directory, which makes `cd <prefix><Tab>` jump past the entry the user is looking at.
/// Relevance still decides *within* a class, so typing more characters keeps narrowing one list.
fn compare_candidates(
    left: &CompletionCandidate,
    right: &CompletionCandidate,
    trigger: CompletionTrigger,
) -> Ordering {
    let by_relevance = || right.score.total_cmp(&left.score);
    let by_text = || left.display_text.cmp(&right.display_text);
    if trigger == CompletionTrigger::Tab {
        left.group
            .cmp(&right.group)
            .then_with(by_relevance)
            .then_with(by_text)
    } else {
        by_relevance()
            .then_with(|| left.group.cmp(&right.group))
            .then_with(by_text)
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

fn default_specs() -> Vec<StaticCommandSpec> {
    fn spec(command: &str, subcommands: &[&str], options: &[&str]) -> StaticCommandSpec {
        StaticCommandSpec {
            command: command.to_owned(),
            options: options
                .iter()
                .map(|value| ((*value).to_owned(), format!("{command} option {value}")))
                .collect(),
            subcommands: subcommands
                .iter()
                .map(|value| ((*value).to_owned(), format!("{command} {value}")))
                .collect(),
        }
    }
    vec![
        spec("uv", &["run"], &["--help", "--version"]),
        spec(
            "git",
            &[
                "add", "branch", "checkout", "clone", "commit", "diff", "fetch", "log", "merge",
                "pull", "push", "rebase", "restore", "status", "switch", "tag", "worktree",
            ],
            &["--help", "--version", "-C"],
        ),
        spec(
            "cargo",
            &[
                "add",
                "bench",
                "build",
                "check",
                "clean",
                "clippy",
                "doc",
                "fetch",
                "fix",
                "fmt",
                "generate-lockfile",
                "install",
                "metadata",
                "publish",
                "remove",
                "run",
                "search",
                "test",
                "tree",
                "update",
            ],
            &[
                "--locked",
                "--offline",
                "--release",
                "--workspace",
                "--all-features",
            ],
        ),
        spec(
            "docker",
            &[
                "build",
                "compose",
                "container",
                "exec",
                "image",
                "images",
                "inspect",
                "logs",
                "network",
                "ps",
                "pull",
                "push",
                "rm",
                "run",
                "start",
                "stats",
                "stop",
                "system",
                "volume",
            ],
            &["--help", "--version", "--context", "--config"],
        ),
        spec(
            "kubectl",
            &[
                "apply",
                "config",
                "create",
                "delete",
                "describe",
                "edit",
                "exec",
                "explain",
                "get",
                "logs",
                "port-forward",
                "rollout",
                "scale",
                "top",
                "version",
            ],
            &[
                "--namespace",
                "--context",
                "--kubeconfig",
                "--output",
                "--selector",
            ],
        ),
        spec(
            "npm",
            &[
                "ci",
                "exec",
                "install",
                "outdated",
                "publish",
                "run",
                "start",
                "test",
                "uninstall",
                "update",
                "version",
            ],
            &["--workspace", "--global", "--save-dev", "--silent"],
        ),
        spec(
            "pnpm",
            &[
                "add", "build", "deploy", "exec", "install", "list", "outdated", "publish",
                "remove", "run", "test", "update",
            ],
            &["--filter", "--recursive", "--workspace-root", "--offline"],
        ),
        spec(
            "yarn",
            &[
                "add", "build", "config", "exec", "install", "remove", "run", "set", "test", "up",
                "why",
            ],
            &["--cwd", "--immutable", "--silent"],
        ),
        spec(
            "bun",
            &[
                "add", "build", "create", "install", "link", "remove", "run", "test", "update", "x",
            ],
            &["--cwd", "--filter", "--production"],
        ),
        spec(
            "gh",
            &[
                "api", "auth", "browse", "issue", "pr", "release", "repo", "run", "search",
                "workflow",
            ],
            &["--help", "--hostname", "--repo"],
        ),
        spec(
            "brew",
            &[
                "bundle",
                "cleanup",
                "doctor",
                "info",
                "install",
                "list",
                "services",
                "tap",
                "uninstall",
                "update",
                "upgrade",
            ],
            &["--cask", "--formula", "--quiet"],
        ),
        spec(
            "go",
            &[
                "build", "clean", "env", "fmt", "generate", "get", "install", "list", "mod", "run",
                "test", "tool", "version", "vet", "work",
            ],
            &["-C", "-mod", "-race", "-v"],
        ),
        spec("python", &["-m"], &["--version", "-c", "-m", "-O"]),
        spec(
            "pip",
            &[
                "cache",
                "check",
                "download",
                "freeze",
                "install",
                "list",
                "show",
                "uninstall",
                "wheel",
            ],
            &["--requirement", "--upgrade", "--user", "--no-cache-dir"],
        ),
        spec(
            "terraform",
            &[
                "apply",
                "destroy",
                "fmt",
                "force-unlock",
                "get",
                "graph",
                "import",
                "init",
                "output",
                "plan",
                "providers",
                "refresh",
                "show",
                "state",
                "validate",
                "workspace",
            ],
            &["-chdir", "-var", "-var-file", "-auto-approve"],
        ),
        spec(
            "ansible",
            &["all"],
            &[
                "--inventory",
                "--module-name",
                "--args",
                "--limit",
                "--check",
            ],
        ),
        spec(
            "ansible-playbook",
            &[],
            &[
                "--inventory",
                "--limit",
                "--tags",
                "--skip-tags",
                "--check",
                "--diff",
            ],
        ),
        spec(
            "helm",
            &[
                "create",
                "dependency",
                "get",
                "history",
                "install",
                "lint",
                "list",
                "package",
                "plugin",
                "repo",
                "rollback",
                "search",
                "show",
                "status",
                "template",
                "test",
                "uninstall",
                "upgrade",
            ],
            &["--namespace", "--kube-context", "--values", "--set"],
        ),
        spec(
            "just",
            &["--list", "--dump", "--choose"],
            &[
                "--justfile",
                "--working-directory",
                "--dry-run",
                "--unsorted",
            ],
        ),
        spec("make", &[], &["-C", "-f", "-j", "-n", "-s"]),
        spec(
            "jq",
            &[],
            &[
                "--raw-output",
                "--compact-output",
                "--slurp",
                "--arg",
                "--argjson",
            ],
        ),
        spec(
            "rg",
            &[],
            &[
                "--hidden",
                "--glob",
                "--type",
                "--type-not",
                "--files",
                "--json",
                "--fixed-strings",
            ],
        ),
        spec(
            "ssh",
            &[],
            &["-F", "-i", "-J", "-L", "-R", "-D", "-p", "-t", "-v"],
        ),
        spec("scp", &[], &["-F", "-i", "-J", "-P", "-r", "-v"]),
        spec(
            "rsync",
            &[],
            &[
                "--archive",
                "--delete",
                "--dry-run",
                "--exclude",
                "--progress",
                "--recursive",
            ],
        ),
        spec(
            "apt",
            &[
                "autoremove",
                "install",
                "list",
                "remove",
                "search",
                "show",
                "update",
                "upgrade",
            ],
            &[
                "--fix-broken",
                "--no-install-recommends",
                "--reinstall",
                "-y",
            ],
        ),
        spec(
            "apt-get",
            &[
                "autoremove",
                "dist-upgrade",
                "download",
                "install",
                "remove",
                "source",
                "update",
                "upgrade",
            ],
            &[
                "--download-only",
                "--fix-broken",
                "--no-install-recommends",
                "-y",
            ],
        ),
        spec(
            "apt-cache",
            &["depends", "madison", "policy", "rdepends", "search", "show"],
            &["--installed-names", "--names-only"],
        ),
        spec(
            "dpkg",
            &[],
            &[
                "--configure",
                "--install",
                "--list",
                "--purge",
                "--remove",
                "--status",
            ],
        ),
        spec(
            "journalctl",
            &[],
            &[
                "--boot",
                "--follow",
                "--no-pager",
                "--priority",
                "--since",
                "--unit",
                "--until",
                "--user-unit",
            ],
        ),
        spec(
            "systemctl",
            &[
                "daemon-reload",
                "disable",
                "enable",
                "is-active",
                "list-units",
                "reload",
                "restart",
                "show",
                "start",
                "status",
                "stop",
            ],
            &["--user", "--system", "--now", "--no-pager"],
        ),
        spec(
            "rustup",
            &[
                "component",
                "default",
                "doc",
                "override",
                "run",
                "self",
                "show",
                "target",
                "toolchain",
                "update",
                "which",
            ],
            &["--help", "--version"],
        ),
    ]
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

fn clamp_boundary(value: &str, cursor: usize) -> usize {
    let mut cursor = cursor.min(value.len());
    while cursor > 0 && !value.is_char_boundary(cursor) {
        cursor -= 1;
    }
    cursor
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
            "uv run summaries /Users/user/Desktop/subtitles/ --modes default#mistral",
        );
        let tokens = likely_path_decorations(&snapshot);
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].raw, "/Users/user/Desktop/subtitles/");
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
        let text = "uv run summaries /Users/user/Desktop/subtitles/ --modes default#mistral";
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
            "/Users/user/Desktop/subtitles/",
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
            history: HistoryService::open(HistoryConfig::default()),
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
            specs: Arc::new(default_specs()),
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
            history: HistoryService::open(HistoryConfig::default()),
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::default())),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(vec![StaticCommandSpec {
                command: "demo".to_owned(),
                options: Vec::new(),
                subcommands: vec![
                    ("checkout".to_owned(), "prefix match".to_owned()),
                    ("feature-checkout".to_owned(), "inner match".to_owned()),
                ],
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
            history: HistoryService::open(HistoryConfig::default()),
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::default())),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(default_specs()),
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
        let candidates = filesystem_candidates(&context, &request, &token).expect("filesystem");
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
            history: HistoryService::open(HistoryConfig::default()),
            filesystem: FileScanner::new(1),
            git: GitContextService::new(1),
            catalog: Arc::new(RwLock::new(ShellCatalog::default())),
            path_cache: Arc::new(RwLock::new(Vec::new())),
            specs: Arc::new(default_specs()),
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
            filesystem_candidates(&context, request, &token)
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
    fn history_completion_replaces_the_command_prefix() {
        let request = CompletionRequest {
            request_id: RequestId::new(),
            generation: 1,
            session_id: SessionId::new(),
            shell_family: ShellFamily::Zsh,
            buffer: Arc::from("git ch"),
            cursor_byte: 6,
            cwd: Arc::new(PathBuf::from("/tmp")),
            git_root: None,
            trigger: CompletionTrigger::Explicit,
            deadline: Instant::now() + Duration::from_secs(1),
            remote_context: false,
            remote_platform: None,
            cancellation: CancellationToken::new(),
        };
        let token = token_context(&request.buffer, request.cursor_byte);
        let now = time::OffsetDateTime::now_utc();
        let entry = HistoryEntry {
            id: nexus_domain::HistoryEntryId::new(),
            command: "git checkout feature".to_owned(),
            normalized_command: "git checkout feature".to_owned(),
            shell_family: "zsh".to_owned(),
            profile_id: None,
            session_id: Some(request.session_id),
            tab_lineage_id: None,
            block_id: None,
            source: nexus_domain::CommandSource::History,
            cwd: Some(PathBuf::from("/tmp")),
            git_root: None,
            git_branch: None,
            project_workspace_id: None,
            session_template_id: None,
            workspace_generation: None,
            remote_context: false,
            started_at: now,
            duration_ms: Some(10),
            exit_code: Some(0),
            signal: None,
            repeated_count: 1,
            first_seen_at: now,
            last_seen_at: now,
            privacy_class: nexus_history::HistoryPrivacyClass::Normal,
        };
        let candidate = candidate_from_history(&request, &token, &entry).expect("candidate");
        assert_eq!(candidate.replacement, ByteRange::new(0, 6));
        assert_eq!(
            candidate.apply("git ch"),
            Some("git checkout feature".to_owned())
        );
    }

    #[test]
    fn history_candidate_rejects_a_repeated_draft() {
        let request = CompletionRequest {
            request_id: RequestId::new(),
            generation: 1,
            session_id: SessionId::new(),
            shell_family: ShellFamily::Zsh,
            buffer: Arc::from("sleep 20"),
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
        let now = time::OffsetDateTime::now_utc();
        for command in ["sleep 20sleep 20", "sleep 20 sleep 20"] {
            let entry = HistoryEntry {
                id: nexus_domain::HistoryEntryId::new(),
                command: command.to_owned(),
                normalized_command: command.to_lowercase(),
                shell_family: "zsh".to_owned(),
                profile_id: None,
                session_id: Some(request.session_id),
                tab_lineage_id: None,
                block_id: None,
                source: nexus_domain::CommandSource::History,
                cwd: Some(PathBuf::from("/tmp")),
                git_root: None,
                git_branch: None,
                project_workspace_id: None,
                session_template_id: None,
                workspace_generation: None,
                remote_context: false,
                started_at: now,
                duration_ms: Some(10),
                exit_code: Some(0),
                signal: None,
                repeated_count: 1,
                first_seen_at: now,
                last_seen_at: now,
                privacy_class: nexus_history::HistoryPrivacyClass::Normal,
            };
            assert!(
                candidate_from_history(&request, &token, &entry).is_none(),
                "duplicated history row {command:?} must not be offered"
            );
        }
    }

    #[test]
    fn filesystem_candidate_preserves_typed_directory_prefix() {
        let token = TokenContext {
            replacement: ByteRange::new(4, 12),
            query: "./src/ut".to_owned(),
            command_position: false,
            path_context: true,
        };
        let candidate = FileCandidate {
            absolute_path: PathBuf::from("/repo/src/utils.rs"),
            relative_path: PathBuf::from("utils.rs"),
            display_text: "utils.rs".to_owned(),
            is_directory: false,
            depth: 1,
        };
        let value =
            candidate_from_file(ShellFamily::Zsh, &token, candidate, Path::new("/repo/src"));
        assert_eq!(value.insert_text.as_ref(), "./src/utils.rs");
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
        let specs = default_specs();
        assert!(static_invocation_is_known(&specs, "docker ps"));
        assert!(static_invocation_is_known(&specs, "git status"));
        assert!(static_invocation_is_known(&specs, "cargo check"));
        assert!(!static_invocation_is_known(&specs, "docker processes"));
        assert!(!static_invocation_is_known(&specs, "docker процессы"));
    }

    #[test]
    fn static_completion_pack_contains_high_value_cli_specs() {
        let commands = default_specs()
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
        let apt = default_specs()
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
}
