use crate::{
    actions::*,
    semantic_output::{IpSemanticColorReader, ipv4_ranges},
    services::AppServices,
    theme::{Palette, domain_color, terminal_palette},
};
use alacritty_terminal::term::TermMode;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Edges, Entity, EntityInputHandler, ExternalPaths,
    FocusHandle, FontId, FontWeight, GlyphId, HighlightStyle, Hsla, IntoElement, KeyDownEvent,
    Keystroke, ListAlignment, ListOffset, ListState, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, ScrollHandle, ScrollWheelEvent, SharedString,
    Subscription, Task, TextRun, Timer, UniformListScrollHandle, Window, bounds, canvas, deferred,
    div, fill, font, list, point, prelude::*, px, size, uniform_list,
};
use gpui_component::PixelsExt;
use gpui_component::input::{
    Copy as InputCopy, IndentInline, Input, InputEvent, InputState, MoveDown, MoveLeft, MoveRight,
    MoveToNextWord, MoveUp, Position, SelectAll as InputSelectAll,
    SelectToNextWordEnd as InputSelectToNextWordEnd,
};
use gpui_component::scroll::{ScrollableElement, Scrollbar, ScrollbarHandle, ScrollbarShow};
use gpui_component::spinner::Spinner;
use gpui_terminal::{
    TerminalConfig as GpuiTerminalConfig, TerminalView, input::keystroke_to_bytes,
};
use nexus_ai::{
    AiContextSnapshot, AiEvent, AiTurnControl, AiTurnRequest, parse_command_suggestion_json_result,
    sanitize_context_fragment,
};
use nexus_context::ActiveContextSnapshot;
use nexus_domain::{
    AppConfig, BlockId, BlockRecord, BlockStatus, ByteRange, ClipboardRequest, CommandSource,
    HistoryEntryId, IntegrationTrust, InteractionMode, Osc52Policy, PaneKind, ProjectionSnapshot,
    RemoteInteractionMode, RequestId, RgbColor, RunningCommandPresentation, SessionId,
    SessionStatus, ShellFamily, StyledLine, StyledRun, TabLineageId, TerminalDimensions,
    TerminalModes, TextStyle,
};
use nexus_ergonomics::next_command::{
    MAX_CONTEXTUAL_HISTORY_EXAMPLES, MAX_RANKED_CONTEXTUAL_CANDIDATES, MAX_RECENT_BLOCK_CONTEXT,
    NextCommandCandidate, NextCommandCompletedBlockContext, NextCommandRecentBlock,
    NextCommandRemotePreview, NextCommandSuppressReason, NextCommandSystemContext,
};
use nexus_ergonomics::{
    CommandDecoration, CommandValidityState, CompletionBatch, CompletionCandidate,
    CompletionRequest, CompletionSource, CompletionTrigger, EditorSnapshot, ErgonomicsController,
    ErgonomicsMode, InputSemanticKind, InputSemanticSpan, SemanticDecorationSnapshot, Suggestion,
};
use nexus_git_review::{
    DiffLine, DiffLineKind, GitDiffMode, GitFileDiff, GitFileStatus, GitReviewLimits,
    GitReviewRequest, GitReviewSnapshot,
};
use nexus_history::{
    HistoryCompletion, HistoryEntry, HistoryRecordDraft, HistorySearchRequest,
    HistoryTransitionRequest, HistoryTransitionResult,
};
use nexus_intelligence::{
    CancellationToken, FileCandidate, FileScanBatch, FileScanOptions, FileScanRequest, GitContext,
    GitRequest, OutputTargetCandidate, OutputTargetKind, PathDecoration, PathToken,
    PathValidationRequest, PathValidationState, QuoteContext,
    ShellCatalog as IntelligenceShellCatalog, ShellHistoryEntry, ShellHistoryRequest,
    ShellHistorySource, SyntaxKind, TargetLocation, analyze_shell, exact_uri_target,
    extract_output_targets, open_local_target as open_target_local,
    open_local_target_with_system_checked, parse_shell_history_bytes, quoter_for,
    reveal_local_target, token_at_cursor,
};
use nexus_local_intent::{
    ActionRouter, EligibilityDecision, EligibilityInput, IntentTipInvocation, IntentTipRequest,
    IntentTipResult, IntentTipState, IntentTipSuppressReason, RepositoryContext,
    STRONG_ACTION_MARGIN, STRONG_ACTION_PROBABILITY, TargetPlatform, evaluate_eligibility,
};
use nexus_picker::{OverlayKind, PickerItem, PickerState};
use nexus_project_workspace::{
    StartupFailurePolicy, WorkspacePaneContext, WorkspaceSessionPlan, WorkspaceStartupStep,
};
use nexus_session::{
    ResizeHandle, SessionCommand, SessionEvent, SessionHandle, SessionIo, SessionManager,
    ShellProfile,
};
use nexus_skills::{
    FileAccessKind, MiniAppRunResult, MiniAppRuntimeEvent, PackageKind, PermissionPrompt,
    PermissionRequestKind, PreparedSkillAction, SkillArgumentType, SkillCommandNotice,
    SkillCommandOutcome, SkillNoticeLevel, SkillSummary, parse_skill_cli,
};
use nexus_ssh::{RemotePath, SshHostId};
use nexus_workspace_search::{
    SearchCompletionState as WorkspaceSearchCompletionState, WorkspaceSearchMatch,
    WorkspaceSearchMode, WorkspaceSearchRequest,
};
use parking_lot::Mutex;
use regex::{Regex, RegexBuilder};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Debug)]
enum OverlayPayload {
    History(HistoryEntry),
    ShellHistory(ShellHistoryEntry),
    Completion(CompletionCandidate),
    File {
        candidate: FileCandidate,
        replacement: ByteRange,
        token_raw: String,
    },
    DirectoryNavigation(PathBuf),
    WorkspaceSearch(WorkspaceSearchMatch),
    InternalCommand(InternalCommandSummary),
    Skill(SkillSummary),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct InternalCommandSummary {
    name: &'static str,
    description: &'static str,
    insertion: &'static str,
}

const INTERNAL_COMMANDS: [InternalCommandSummary; 1] = [InternalCommandSummary {
    name: "/skill",
    description: "Run, inspect, or manage a trusted-local skill or mini-app",
    insertion: "/skill ",
}];

#[derive(Clone, Debug, Default)]
enum OnlineCactusState {
    #[default]
    Idle,
    InFlight {
        generation: u64,
    },
    Ready {
        generation: u64,
        command: String,
    },
    Failed {
        generation: u64,
    },
}

#[derive(Clone, Debug)]
pub struct RestoredSessionContext {
    pub title: String,
    pub previous_cwd: Option<PathBuf>,
    pub command_count: usize,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum OverlayBadgeTone {
    #[default]
    Neutral,
    Bash,
    Zsh,
}

#[derive(Clone, Debug)]
struct OverlayItem {
    id: String,
    primary: String,
    secondary: String,
    badge: String,
    badge_tone: OverlayBadgeTone,
    payload: OverlayPayload,
}

impl PickerItem for OverlayItem {
    type Id = String;

    fn stable_id(&self) -> Self::Id {
        self.id.clone()
    }

    fn search_text(&self) -> &str {
        &self.primary
    }
}

#[derive(Clone, Debug)]
struct OverlayModel {
    picker: PickerState<OverlayItem>,
    request_generation: u64,
    cwd_filter: bool,
    repository_filter: bool,
    workspace_search_mode: Option<WorkspaceSearchMode>,
    workspace_search_root: Option<PathBuf>,
    directory_navigation_root: Option<PathBuf>,
    opening_target: bool,
}

#[derive(Clone, Debug)]
struct MiniAppLaunchState {
    summary: SkillSummary,
    paths: Vec<PathBuf>,
    arguments: Vec<String>,
    argument_editor_open: bool,
}

#[derive(Clone, Debug)]
enum MiniAppPanelState {
    Launch(MiniAppLaunchState),
    Preparing {
        id: String,
        name: String,
    },
    Permission {
        name: String,
        prompt: Arc<PermissionPrompt>,
    },
    Running {
        name: String,
    },
    Completed {
        result: Arc<MiniAppRunResult>,
    },
    Notice {
        title: String,
        message: String,
        level: SkillNoticeLevel,
    },
    Failed {
        name: String,
        message: String,
    },
}

const MAX_VIRTUALIZED_GIT_DIFF_ROWS: usize = 100_000;
const GIT_DIFF_ROW_HEIGHT: f32 = 22.0;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum GitReviewLayout {
    #[default]
    Unified,
    Split,
}

impl GitReviewLayout {
    const fn label(self) -> &'static str {
        match self {
            Self::Unified => "Unified",
            Self::Split => "Split",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum BlockSyntaxMode {
    #[default]
    Text,
    Bash,
    Python,
}

impl BlockSyntaxMode {
    const fn label(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Bash => "bash",
            Self::Python => "python",
        }
    }

    const fn next(self) -> Self {
        match self {
            Self::Text => Self::Bash,
            Self::Bash => Self::Python,
            Self::Python => Self::Text,
        }
    }
}

#[derive(Clone, Debug)]
enum TimelineOutputStorage {
    Shared(Arc<Vec<StyledLine>>),
    Live(Arc<VecDeque<StyledLine>>),
}

impl TimelineOutputStorage {
    fn len(&self) -> usize {
        match self {
            Self::Shared(lines) => lines.len(),
            Self::Live(lines) => lines.len(),
        }
    }

    fn get(&self, index: usize) -> Option<&StyledLine> {
        match self {
            Self::Shared(lines) => lines.get(index),
            Self::Live(lines) => lines.get(index),
        }
    }

    fn to_arc(&self) -> Arc<Vec<StyledLine>> {
        match self {
            Self::Shared(lines) => Arc::clone(lines),
            Self::Live(lines) => Arc::new(lines.iter().cloned().collect()),
        }
    }
}

#[derive(Clone, Debug)]
struct PendingLiveLineRewrite {
    absolute_line: usize,
    line: StyledLine,
}

#[derive(Clone, Debug)]
struct TimelineVirtualBlock {
    record: Arc<BlockRecord>,
    output: TimelineOutputStorage,
    output_start_line: usize,
    output_total_lines: usize,
    item_start: usize,
    collapsed: bool,
    presentation_signature: u64,
    live_gap_before: usize,
    filter_query: Option<Arc<str>>,
    filter_source_lines: usize,
    // Running TUI/progress renderers often publish `erase line` and its redraw in separate PTY
    // reads. Quarantine a shrink-only rewrite for one subsequent non-empty output snapshot so
    // the presentation never paints that transport boundary as a one-frame width flash.
    pending_live_rewrites: Vec<PendingLiveLineRewrite>,
}

impl TimelineVirtualBlock {
    fn visible_output_len(&self) -> usize {
        if self.collapsed { 0 } else { self.output.len() }
    }

    fn visible_output_chunk_len(&self) -> usize {
        self.visible_output_len()
            .div_ceil(TIMELINE_OUTPUT_CHUNK_LINES)
    }

    fn output_chunk_range(&self, chunk_index: usize) -> std::ops::Range<usize> {
        let start = chunk_index.saturating_mul(TIMELINE_OUTPUT_CHUNK_LINES);
        let end = start
            .saturating_add(TIMELINE_OUTPUT_CHUNK_LINES)
            .min(self.visible_output_len());
        start..end
    }

    fn item_count(&self) -> usize {
        self.visible_output_chunk_len().saturating_add(2)
    }

    fn footer_index(&self) -> usize {
        self.item_start
            .saturating_add(1)
            .saturating_add(self.visible_output_chunk_len())
    }
}

#[derive(Clone, Debug)]
enum TimelineVirtualItem {
    Restored(RestoredSessionContext),
    StartupHeader(String),
    StartupLine {
        index: usize,
        line: StyledLine,
    },
    BlockHeader(TimelineVirtualBlock),
    BlockOutputChunk {
        block: TimelineVirtualBlock,
        line_offset: usize,
        line_count: usize,
    },
    BlockFooter(TimelineVirtualBlock),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TerminalRowGeometry {
    wrap_ranges: Arc<[std::ops::Range<usize>]>,
    fits_terminal_row: bool,
}

#[derive(Clone, Debug, Default)]
struct TimelineVirtualModel {
    restored_context: Option<RestoredSessionContext>,
    startup_title: String,
    startup_lines: Arc<Vec<StyledLine>>,
    blocks: Vec<TimelineVirtualBlock>,
    item_count: usize,
    source_generation: u64,
    structure_signature: u64,
    typography_signature: u64,
    wrap_columns: usize,
}

impl TimelineVirtualModel {
    fn prefix_item_count(&self) -> usize {
        usize::from(self.restored_context.is_some())
            .saturating_add(usize::from(!self.startup_lines.is_empty()))
            .saturating_add(self.startup_lines.len())
    }

    fn recalculate_item_starts(&mut self) {
        let mut item_start = self.prefix_item_count();
        for block in &mut self.blocks {
            block.item_start = item_start;
            item_start = item_start.saturating_add(block.item_count());
        }
        self.item_count = item_start;
    }

    fn item(&self, index: usize) -> Option<TimelineVirtualItem> {
        let mut prefix_index = 0usize;
        if let Some(restored) = self.restored_context.as_ref() {
            if index == prefix_index {
                return Some(TimelineVirtualItem::Restored(restored.clone()));
            }
            prefix_index = prefix_index.saturating_add(1);
        }
        if !self.startup_lines.is_empty() {
            if index == prefix_index {
                return Some(TimelineVirtualItem::StartupHeader(
                    self.startup_title.clone(),
                ));
            }
            prefix_index = prefix_index.saturating_add(1);
            let startup_end = prefix_index.saturating_add(self.startup_lines.len());
            if index < startup_end {
                let line_index = index.saturating_sub(prefix_index);
                return self.startup_lines.get(line_index).cloned().map(|line| {
                    TimelineVirtualItem::StartupLine {
                        index: line_index,
                        line,
                    }
                });
            }
        }

        let block_index = self
            .blocks
            .partition_point(|block| block.item_start <= index)
            .checked_sub(1)?;
        let block = self.blocks.get(block_index)?;
        let local_index = index.checked_sub(block.item_start)?;
        if local_index == 0 {
            return Some(TimelineVirtualItem::BlockHeader(block.clone()));
        }
        let output_chunk_len = block.visible_output_chunk_len();
        if local_index <= output_chunk_len {
            let chunk_index = local_index.saturating_sub(1);
            let range = block.output_chunk_range(chunk_index);
            return Some(TimelineVirtualItem::BlockOutputChunk {
                block: block.clone(),
                line_offset: range.start,
                line_count: range.len(),
            });
        }
        (local_index == output_chunk_len.saturating_add(1))
            .then(|| TimelineVirtualItem::BlockFooter(block.clone()))
    }

    fn block_id_for_item(&self, index: usize) -> Option<BlockId> {
        let block_index = self
            .blocks
            .partition_point(|block| block.item_start <= index)
            .checked_sub(1)?;
        let block = self.blocks.get(block_index)?;
        (index <= block.footer_index()).then_some(block.record.id)
    }

    fn footer_index_for_block(&self, block_id: BlockId) -> Option<usize> {
        self.blocks
            .iter()
            .find(|block| block.record.id == block_id)
            .map(TimelineVirtualBlock::footer_index)
    }

    fn transcript_blocks(&self) -> Vec<BlockRecord> {
        self.blocks
            .iter()
            .map(|block| {
                let mut record = block.record.as_ref().clone();
                record.output = block.output.to_arc();
                record.output_start_line = block.output_start_line;
                record.output_total_lines = block.output_total_lines;
                record
            })
            .collect()
    }
}

const TIMELINE_VIEWPORT_CACHE_LIMIT: usize = 256;
const TIMELINE_VIEWPORT_CACHE_MARGIN: usize = 64;
const TIMELINE_VIEWPORT_CACHE_GUARD: usize = 24;
const TIMELINE_OUTPUT_CHUNK_LINES: usize = 24;
const NEXT_COMMAND_OUTPUT_TOP_LINES: usize = 100;
const NEXT_COMMAND_OUTPUT_BOTTOM_LINES: usize = 200;
const NEXT_COMMAND_MIN_BLOCK_CONTEXT_BYTES: usize = 4 * 1024;
const NEXT_COMMAND_MAX_BLOCK_CONTEXT_BYTES: usize = 32 * 1024;
const TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT: usize = 4;
const TERMINAL_DYNAMIC_GLYPH_CACHE_LIMIT: usize = 4_096;
const TERMINAL_ASCII_REPERTOIRE_START: u8 = 0x21;
const TERMINAL_ASCII_REPERTOIRE_END: u8 = 0x7e;

fn output_line_offset_to_item_index(item_start: usize, line_offset: usize) -> usize {
    item_start
        .saturating_add(1)
        .saturating_add(line_offset / TIMELINE_OUTPUT_CHUNK_LINES)
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct TerminalFontVariant {
    bold: bool,
    italic: bool,
}

impl TerminalFontVariant {
    const NORMAL: Self = Self {
        bold: false,
        italic: false,
    };

    const fn atlas_index(self) -> usize {
        (self.bold as usize) | ((self.italic as usize) << 1)
    }

    const ALL: [Self; TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT] = [
        Self::NORMAL,
        Self {
            bold: true,
            italic: false,
        },
        Self {
            bold: false,
            italic: true,
        },
        Self {
            bold: true,
            italic: true,
        },
    ];

    const fn from_style(style: TextStyle) -> Self {
        Self {
            bold: style.bold,
            italic: style.italic,
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TerminalAsciiCell {
    byte: u8,
    column: usize,
    style: TextStyle,
}

#[cfg(test)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct TerminalAsciiRow {
    cells: Arc<[TerminalAsciiCell]>,
    columns: usize,
}

#[derive(Clone, Copy, Debug)]
struct TerminalPaintGlyph {
    font_id: FontId,
    glyph_id: GlyphId,
    position: Point<Pixels>,
    is_emoji: bool,
}

#[derive(Clone, Debug)]
struct TerminalGlyphTemplate {
    glyphs: Arc<[TerminalPaintGlyph]>,
    ascent: Pixels,
    descent: Pixels,
}

const TERMINAL_ASCII_GLYPH_TABLE_LEN: usize = 128;

#[derive(Clone, Debug)]
struct TerminalGlyphVariant {
    glyphs: [Option<Arc<TerminalGlyphTemplate>>; TERMINAL_ASCII_GLYPH_TABLE_LEN],
    cell_width: Pixels,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TerminalColorToken {
    DefaultForeground,
    DefaultBackground,
    Rgb(RgbColor),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TerminalPaintColor {
    color: TerminalColorToken,
    faint: bool,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct TerminalSceneGlyphKey {
    text: String,
    variant: u8,
}

#[derive(Clone, Debug)]
struct TerminalSceneGlyph {
    text: SharedString,
    variant: u8,
}

#[derive(Clone, Copy, Debug)]
struct TerminalScenePaintCell {
    column: u16,
    glyph_index: u16,
    color_index: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TerminalSceneRowSpan {
    start: u32,
    end: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TerminalBackgroundSpan {
    row: u16,
    start_column: u16,
    end_column: u16,
    color_index: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TerminalDecorationKind {
    Underline,
    Strikethrough,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TerminalDecorationSpan {
    row: u16,
    start_column: u16,
    end_column: u16,
    color_index: u16,
    kind: TerminalDecorationKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TerminalSceneRejectReason {
    MissingLine,
    UnsupportedControl,
    Capacity,
    MissingGlyph,
}

#[derive(Clone, Debug)]
struct TerminalSceneSource {
    cells: Arc<[TerminalScenePaintCell]>,
    row_spans: Arc<[TerminalSceneRowSpan]>,
    visual_row_count: u16,
    glyphs: Arc<[TerminalSceneGlyph]>,
    foreground_colors: Arc<[TerminalPaintColor]>,
    background_colors: Arc<[TerminalColorToken]>,
    background_spans: Arc<[TerminalBackgroundSpan]>,
    decoration_spans: Arc<[TerminalDecorationSpan]>,
}

#[derive(Clone, Debug)]
struct TerminalScenePaintChunk {
    source: Arc<TerminalSceneSource>,
    cell_width: Pixels,
    glyphs: Arc<[Arc<TerminalGlyphTemplate>]>,
    foreground_colors: Arc<[Hsla]>,
    background_colors: Arc<[Hsla]>,
}

#[derive(Clone, Debug)]
enum TimelineOutputChunkPresentation {
    Direct(Arc<TerminalScenePaintChunk>),
    DisplayFallback,
    Rich,
}

#[derive(Clone, Copy, Debug, Default)]
struct TimelineGlyphActivity {
    cache_hits: u64,
    cache_misses: u64,
    cache_evictions: u64,
    variant_shape_samples: u64,
    variant_shape_total: Duration,
    variant_shape_max: Duration,
    terminal_cell_rows: u64,
    terminal_cell_glyphs: u64,
    terminal_chunk_preparations: u64,
    terminal_chunk_rows: u64,
    terminal_chunk_cache_hits: u64,
    terminal_chunk_cache_misses: u64,
    terminal_chunk_fallbacks: u64,
    terminal_chunk_interaction_fallbacks: u64,
    terminal_chunk_source_fallbacks: u64,
    terminal_chunk_display_fallbacks: u64,
    terminal_chunk_direct_frames: u64,
    terminal_chunk_layers: u64,
    dynamic_shape_samples: u64,
    dynamic_shape_total: Duration,
    dynamic_shape_max: Duration,
    terminal_source_reject_missing_line: u64,
    terminal_source_reject_control: u64,
    terminal_source_reject_capacity: u64,
    terminal_source_reject_glyph: u64,
}

#[derive(Clone, Copy, Debug, Default)]
struct TimelineRenderPhaseSnapshot {
    source_build_samples: u64,
    source_build_total_ns: u64,
    source_build_max_ns: u64,
    source_build_rows: u64,
    source_build_cells: u64,
    display_fallback_build_samples: u64,
    display_fallback_build_total_ns: u64,
    display_fallback_build_max_ns: u64,
    display_fallback_lines: u64,
    display_fallback_runs: u64,
    rich_build_samples: u64,
    rich_build_total_ns: u64,
    rich_build_max_ns: u64,
    direct_paint_samples: u64,
    direct_paint_total_ns: u64,
    direct_paint_max_ns: u64,
    direct_paint_rows: u64,
    direct_paint_glyphs: u64,
    direct_paint_background_spans: u64,
    direct_paint_decoration_spans: u64,
}

#[derive(Debug, Default)]
struct TimelineRenderPhaseTelemetry {
    source_build_samples: AtomicU64,
    source_build_total_ns: AtomicU64,
    source_build_max_ns: AtomicU64,
    source_build_rows: AtomicU64,
    source_build_cells: AtomicU64,
    display_fallback_build_samples: AtomicU64,
    display_fallback_build_total_ns: AtomicU64,
    display_fallback_build_max_ns: AtomicU64,
    display_fallback_lines: AtomicU64,
    display_fallback_runs: AtomicU64,
    rich_build_samples: AtomicU64,
    rich_build_total_ns: AtomicU64,
    rich_build_max_ns: AtomicU64,
    direct_paint_samples: AtomicU64,
    direct_paint_total_ns: AtomicU64,
    direct_paint_max_ns: AtomicU64,
    direct_paint_rows: AtomicU64,
    direct_paint_glyphs: AtomicU64,
    direct_paint_background_spans: AtomicU64,
    direct_paint_decoration_spans: AtomicU64,
}

impl TimelineRenderPhaseTelemetry {
    fn duration_ns(duration: Duration) -> u64 {
        u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
    }

    fn record_source_build(&self, elapsed: Duration, source: Option<&TerminalSceneSource>) {
        let elapsed_ns = Self::duration_ns(elapsed);
        self.source_build_samples.fetch_add(1, Ordering::Relaxed);
        self.source_build_total_ns
            .fetch_add(elapsed_ns, Ordering::Relaxed);
        self.source_build_max_ns
            .fetch_max(elapsed_ns, Ordering::Relaxed);
        if let Some(source) = source {
            self.source_build_rows
                .fetch_add(u64::from(source.visual_row_count), Ordering::Relaxed);
            self.source_build_cells.fetch_add(
                u64::try_from(source.cells.len()).unwrap_or(u64::MAX),
                Ordering::Relaxed,
            );
        }
    }

    fn record_display_fallback_build(&self, elapsed: Duration, lines: usize, runs: usize) {
        let elapsed_ns = Self::duration_ns(elapsed);
        self.display_fallback_build_samples
            .fetch_add(1, Ordering::Relaxed);
        self.display_fallback_build_total_ns
            .fetch_add(elapsed_ns, Ordering::Relaxed);
        self.display_fallback_build_max_ns
            .fetch_max(elapsed_ns, Ordering::Relaxed);
        self.display_fallback_lines
            .fetch_add(u64::try_from(lines).unwrap_or(u64::MAX), Ordering::Relaxed);
        self.display_fallback_runs
            .fetch_add(u64::try_from(runs).unwrap_or(u64::MAX), Ordering::Relaxed);
    }

    fn record_rich_build(&self, elapsed: Duration) {
        let elapsed_ns = Self::duration_ns(elapsed);
        self.rich_build_samples.fetch_add(1, Ordering::Relaxed);
        self.rich_build_total_ns
            .fetch_add(elapsed_ns, Ordering::Relaxed);
        self.rich_build_max_ns
            .fetch_max(elapsed_ns, Ordering::Relaxed);
    }

    fn record_direct_paint(
        &self,
        elapsed: Duration,
        rows: usize,
        glyphs: usize,
        background_spans: usize,
        decoration_spans: usize,
    ) {
        let elapsed_ns = Self::duration_ns(elapsed);
        self.direct_paint_samples.fetch_add(1, Ordering::Relaxed);
        self.direct_paint_total_ns
            .fetch_add(elapsed_ns, Ordering::Relaxed);
        self.direct_paint_max_ns
            .fetch_max(elapsed_ns, Ordering::Relaxed);
        self.direct_paint_rows
            .fetch_add(u64::try_from(rows).unwrap_or(u64::MAX), Ordering::Relaxed);
        self.direct_paint_glyphs
            .fetch_add(u64::try_from(glyphs).unwrap_or(u64::MAX), Ordering::Relaxed);
        self.direct_paint_background_spans.fetch_add(
            u64::try_from(background_spans).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        self.direct_paint_decoration_spans.fetch_add(
            u64::try_from(decoration_spans).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }

    fn take(&self) -> TimelineRenderPhaseSnapshot {
        TimelineRenderPhaseSnapshot {
            source_build_samples: self.source_build_samples.swap(0, Ordering::Relaxed),
            source_build_total_ns: self.source_build_total_ns.swap(0, Ordering::Relaxed),
            source_build_max_ns: self.source_build_max_ns.swap(0, Ordering::Relaxed),
            source_build_rows: self.source_build_rows.swap(0, Ordering::Relaxed),
            source_build_cells: self.source_build_cells.swap(0, Ordering::Relaxed),
            display_fallback_build_samples: self
                .display_fallback_build_samples
                .swap(0, Ordering::Relaxed),
            display_fallback_build_total_ns: self
                .display_fallback_build_total_ns
                .swap(0, Ordering::Relaxed),
            display_fallback_build_max_ns: self
                .display_fallback_build_max_ns
                .swap(0, Ordering::Relaxed),
            display_fallback_lines: self.display_fallback_lines.swap(0, Ordering::Relaxed),
            display_fallback_runs: self.display_fallback_runs.swap(0, Ordering::Relaxed),
            rich_build_samples: self.rich_build_samples.swap(0, Ordering::Relaxed),
            rich_build_total_ns: self.rich_build_total_ns.swap(0, Ordering::Relaxed),
            rich_build_max_ns: self.rich_build_max_ns.swap(0, Ordering::Relaxed),
            direct_paint_samples: self.direct_paint_samples.swap(0, Ordering::Relaxed),
            direct_paint_total_ns: self.direct_paint_total_ns.swap(0, Ordering::Relaxed),
            direct_paint_max_ns: self.direct_paint_max_ns.swap(0, Ordering::Relaxed),
            direct_paint_rows: self.direct_paint_rows.swap(0, Ordering::Relaxed),
            direct_paint_glyphs: self.direct_paint_glyphs.swap(0, Ordering::Relaxed),
            direct_paint_background_spans: self
                .direct_paint_background_spans
                .swap(0, Ordering::Relaxed),
            direct_paint_decoration_spans: self
                .direct_paint_decoration_spans
                .swap(0, Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Default)]
struct TerminalGlyphAtlas {
    typography_signature: Option<u64>,
    variants: [Option<Arc<TerminalGlyphVariant>>; TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT],
    dynamic_glyphs: HashMap<TerminalDynamicGlyphKey, Option<Arc<TerminalGlyphTemplate>>>,
    dynamic_glyph_order: VecDeque<TerminalDynamicGlyphKey>,
    activity: TimelineGlyphActivity,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct TerminalDynamicGlyphKey {
    text: String,
    variant: u8,
}

impl TerminalGlyphAtlas {
    fn reset_for_typography(&mut self, typography_signature: u64) {
        if self.typography_signature == Some(typography_signature) {
            return;
        }
        self.activity.cache_evictions = self
            .activity
            .cache_evictions
            .saturating_add(u64::try_from(self.glyph_count()).unwrap_or(u64::MAX));
        self.variants = std::array::from_fn(|_| None);
        self.dynamic_glyphs.clear();
        self.dynamic_glyph_order.clear();
        self.typography_signature = Some(typography_signature);
    }

    fn glyph_count(&self) -> usize {
        self.variants
            .iter()
            .flatten()
            .map(|variant| {
                variant
                    .glyphs
                    .iter()
                    .filter(|glyph| glyph.is_some())
                    .count()
            })
            .sum::<usize>()
            .saturating_add(
                self.dynamic_glyphs
                    .values()
                    .filter(|glyph| glyph.is_some())
                    .count(),
            )
    }

    fn shape_variant(
        &mut self,
        variant: TerminalFontVariant,
        state: &TimelineVirtualRenderState,
        window: &mut Window,
    ) -> Option<Arc<TerminalGlyphVariant>> {
        let variant_index = variant.atlas_index();
        debug_assert!(variant_index < TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT);
        if let Some(cached) = self.variants.get(variant_index)?.clone() {
            self.activity.cache_hits = self.activity.cache_hits.saturating_add(1);
            return Some(cached);
        }

        let (text, indexed_bytes) = terminal_ascii_repertoire();
        let mut run_font = font(state.font_family.clone());
        if variant.bold {
            run_font = run_font.bold();
        }
        if variant.italic {
            run_font = run_font.italic();
        }
        let text: SharedString = text.into();
        let run = TextRun {
            len: text.len(),
            font: run_font,
            color: Palette::terminal_foreground().into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let started = Instant::now();
        let shaped = window
            .text_system()
            .shape_line(text, px(state.font_size), &[run], None);
        let elapsed = started.elapsed();
        self.activity.cache_misses = self.activity.cache_misses.saturating_add(1);
        self.activity.variant_shape_samples = self.activity.variant_shape_samples.saturating_add(1);
        self.activity.variant_shape_total =
            self.activity.variant_shape_total.saturating_add(elapsed);
        self.activity.variant_shape_max = self.activity.variant_shape_max.max(elapsed);

        let mut glyphs_by_index = HashMap::<usize, Vec<TerminalPaintGlyph>>::new();
        for shaped_run in &shaped.runs {
            for glyph in &shaped_run.glyphs {
                glyphs_by_index
                    .entry(glyph.index)
                    .or_default()
                    .push(TerminalPaintGlyph {
                        font_id: shaped_run.font_id,
                        glyph_id: glyph.id,
                        position: glyph.position,
                        is_emoji: glyph.is_emoji,
                    });
            }
        }

        let mut glyphs: [Option<Arc<TerminalGlyphTemplate>>; TERMINAL_ASCII_GLYPH_TABLE_LEN] =
            std::array::from_fn(|_| None);
        let mut normal_cell_width = None;
        for (index, byte) in indexed_bytes {
            let start_x = shaped.x_for_index(index);
            let end_x = shaped.x_for_index(index.saturating_add(1));
            let advance = end_x - start_x;
            if byte == b'0' && advance > px(1.0) {
                normal_cell_width = Some(advance);
            }
            let Some(source_glyphs) = glyphs_by_index.remove(&index) else {
                continue;
            };
            let positioned = source_glyphs
                .into_iter()
                .map(|glyph| TerminalPaintGlyph {
                    position: point(glyph.position.x - start_x, glyph.position.y),
                    ..glyph
                })
                .collect::<Vec<_>>();
            if !positioned.is_empty() {
                glyphs[usize::from(byte)] = Some(Arc::new(TerminalGlyphTemplate {
                    glyphs: positioned.into(),
                    ascent: shaped.ascent,
                    descent: shaped.descent,
                }));
            }
        }
        let cell_width = normal_cell_width.unwrap_or_else(|| px((state.font_size * 0.60).max(5.0)));
        let shaped_variant = Arc::new(TerminalGlyphVariant { glyphs, cell_width });
        self.variants[variant_index] = Some(Arc::clone(&shaped_variant));
        Some(shaped_variant)
    }

    fn shape_dynamic_glyph(
        &mut self,
        glyph: &TerminalSceneGlyph,
        state: &TimelineVirtualRenderState,
        window: &mut Window,
    ) -> Option<Arc<TerminalGlyphTemplate>> {
        let glyph_text: &str = glyph.text.as_ref();
        let key = TerminalDynamicGlyphKey {
            text: glyph_text.to_owned(),
            variant: glyph.variant,
        };
        if let Some(cached) = self.dynamic_glyphs.get(&key) {
            self.activity.cache_hits = self.activity.cache_hits.saturating_add(1);
            return cached.clone();
        }

        let variant = TerminalFontVariant::ALL
            .get(usize::from(glyph.variant))
            .copied()?;
        let mut run_font = font(state.font_family.clone());
        if variant.bold {
            run_font = run_font.bold();
        }
        if variant.italic {
            run_font = run_font.italic();
        }
        let text_len = glyph_text.len();
        let shaped_text: SharedString = format!("{glyph_text} ").into();
        let run = TextRun {
            len: shaped_text.len(),
            font: run_font,
            color: Palette::terminal_foreground().into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let started = Instant::now();
        let shaped =
            window
                .text_system()
                .shape_line(shaped_text, px(state.font_size), &[run], None);
        let elapsed = started.elapsed();
        self.activity.cache_misses = self.activity.cache_misses.saturating_add(1);
        self.activity.dynamic_shape_samples = self.activity.dynamic_shape_samples.saturating_add(1);
        self.activity.dynamic_shape_total =
            self.activity.dynamic_shape_total.saturating_add(elapsed);
        self.activity.dynamic_shape_max = self.activity.dynamic_shape_max.max(elapsed);

        let start_x = shaped.x_for_index(0);
        let positioned = shaped
            .runs
            .iter()
            .flat_map(|run| {
                run.glyphs
                    .iter()
                    .filter(move |candidate| candidate.index < text_len)
                    .map(move |candidate| TerminalPaintGlyph {
                        font_id: run.font_id,
                        glyph_id: candidate.id,
                        position: point(candidate.position.x - start_x, candidate.position.y),
                        is_emoji: candidate.is_emoji,
                    })
            })
            .collect::<Vec<_>>();
        let prepared = (!positioned.is_empty()).then(|| {
            Arc::new(TerminalGlyphTemplate {
                glyphs: positioned.into(),
                ascent: shaped.ascent,
                descent: shaped.descent,
            })
        });
        self.dynamic_glyphs.insert(key.clone(), prepared.clone());
        self.dynamic_glyph_order.push_back(key);
        while self.dynamic_glyph_order.len() > TERMINAL_DYNAMIC_GLYPH_CACHE_LIMIT {
            if let Some(evicted) = self.dynamic_glyph_order.pop_front()
                && self.dynamic_glyphs.remove(&evicted).is_some()
            {
                self.activity.cache_evictions = self.activity.cache_evictions.saturating_add(1);
            }
        }
        prepared
    }

    fn prepare_chunk(
        &mut self,
        source: &Arc<TerminalSceneSource>,
        state: &TimelineVirtualRenderState,
        window: &mut Window,
    ) -> Option<Arc<TerminalScenePaintChunk>> {
        self.reset_for_typography(state.glyph_typography_signature);
        let normal_variant = self.shape_variant(TerminalFontVariant::NORMAL, state, window)?;
        let cell_width = normal_variant.cell_width;
        let mut prepared_variants: [Option<Arc<TerminalGlyphVariant>>;
            TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT] = std::array::from_fn(|_| None);
        prepared_variants[TerminalFontVariant::NORMAL.atlas_index()] = Some(normal_variant);

        let mut prepared_glyphs = Vec::with_capacity(source.glyphs.len());
        for glyph in source.glyphs.iter() {
            let glyph_text: &str = glyph.text.as_ref();
            let template = if glyph_text.len() == 1 && glyph_text.is_ascii() {
                let variant_index = usize::from(glyph.variant);
                let variant = TerminalFontVariant::ALL.get(variant_index).copied()?;
                let prepared_variant = if let Some(cached) = prepared_variants
                    .get(variant_index)
                    .and_then(|cached| cached.clone())
                {
                    cached
                } else {
                    let shaped = self.shape_variant(variant, state, window)?;
                    *prepared_variants.get_mut(variant_index)? = Some(Arc::clone(&shaped));
                    shaped
                };
                let byte = glyph_text.as_bytes()[0];
                prepared_variant.glyphs.get(usize::from(byte))?.clone()
            } else {
                self.shape_dynamic_glyph(glyph, state, window)
            }?;
            prepared_glyphs.push(template);
        }
        self.activity.terminal_cell_rows = self
            .activity
            .terminal_cell_rows
            .saturating_add(u64::from(source.visual_row_count));
        self.activity.terminal_cell_glyphs = self
            .activity
            .terminal_cell_glyphs
            .saturating_add(u64::try_from(source.cells.len()).unwrap_or(u64::MAX));
        self.activity.terminal_chunk_preparations =
            self.activity.terminal_chunk_preparations.saturating_add(1);
        self.activity.terminal_chunk_rows = self
            .activity
            .terminal_chunk_rows
            .saturating_add(u64::from(source.visual_row_count));
        let foreground_colors = source
            .foreground_colors
            .iter()
            .copied()
            .map(terminal_fast_foreground)
            .collect::<Vec<_>>()
            .into();
        let background_colors = source
            .background_colors
            .iter()
            .copied()
            .map(terminal_fast_background)
            .collect::<Vec<_>>()
            .into();
        Some(Arc::new(TerminalScenePaintChunk {
            source: Arc::clone(source),
            cell_width,
            glyphs: prepared_glyphs.into(),
            foreground_colors,
            background_colors,
        }))
    }

    fn take_activity(&mut self) -> TimelineGlyphActivity {
        std::mem::take(&mut self.activity)
    }
}

#[derive(Clone, Debug)]
struct TimelineScrollbarHandle {
    list: ListState,
}

impl TimelineScrollbarHandle {
    fn new(list: &ListState) -> Self {
        Self { list: list.clone() }
    }
}

impl ScrollbarHandle for TimelineScrollbarHandle {
    fn offset(&self) -> Point<Pixels> {
        let offset = self.list.scroll_px_offset_for_scrollbar();
        let max_offset = self.list.max_offset_for_scrollbar();
        point(
            clamp_pixels(offset.x, -max_offset.width, px(0.0)),
            clamp_pixels(offset.y, -max_offset.height, px(0.0)),
        )
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.list.set_offset_from_scrollbar(offset);
    }

    fn content_size(&self) -> gpui::Size<Pixels> {
        self.list.viewport_bounds().size + self.list.max_offset_for_scrollbar()
    }

    fn start_drag(&self) {
        self.list.scrollbar_drag_started();
    }

    fn end_drag(&self) {
        self.list.scrollbar_drag_ended();
    }
}

#[derive(Debug, Default)]
struct TimelineViewportPipeline {
    item_cache: HashMap<usize, Arc<TimelineVirtualItem>>,
    source_chunk_cache: HashMap<usize, Result<Arc<TerminalSceneSource>, TerminalSceneRejectReason>>,
    paint_chunk_cache: HashMap<usize, Arc<TerminalScenePaintChunk>>,
    glyph_atlas: TerminalGlyphAtlas,
    resident_window: Option<std::ops::Range<usize>>,
    known_item_count: usize,
    cache_maintenance_passes: u64,
    reported_cache_maintenance_passes: u64,
    current_requested_start: Option<usize>,
    current_requested_end: usize,
    last_materialized: Option<std::ops::Range<usize>>,
    last_visible: Option<std::ops::Range<usize>>,
    // `ListState::bounds_for_item` intentionally returns no real item bounds while a
    // bottom-aligned list is represented by GPUI's item-count sentinel. Record the actual
    // bounds emitted by each materialized list item during prepaint instead. This is a
    // frame-local interaction surface, not a second scroll-position model.
    painted_item_bounds: Vec<(usize, gpui::Bounds<Pixels>)>,
    cache_hits: u64,
    cache_misses: u64,
    cache_evictions: u64,
    reported_cache_misses: u64,
    reported_cache_evictions: u64,
}

impl TimelineViewportPipeline {
    fn record_request(&mut self, index: usize) {
        self.current_requested_start = Some(
            self.current_requested_start
                .map_or(index, |start| start.min(index)),
        );
        self.current_requested_end = self.current_requested_end.max(index.saturating_add(1));
    }

    fn current_requested_range(&self) -> Option<std::ops::Range<usize>> {
        self.current_requested_start
            .map(|start| start..self.current_requested_end.max(start))
    }

    fn last_materialized_range(&self) -> Option<std::ops::Range<usize>> {
        self.last_materialized.clone()
    }

    fn begin_frame(&mut self, item_count: usize) {
        self.last_materialized = self
            .current_requested_range()
            .map(|range| range.start.min(item_count)..range.end.min(item_count));
        self.current_requested_start = None;
        self.current_requested_end = 0;
        // Prepaint repopulates this with the actual bounds for the new frame. Clearing here
        // prevents stale offscreen geometry from winning hit tests after a scroll or resize.
        self.painted_item_bounds.clear();

        if item_count < self.known_item_count {
            self.retain_valid_items(item_count);
        }
        self.known_item_count = item_count;

        if let Some(materialized) = self.last_materialized.clone()
            && !self.materialized_inside_guard(&materialized, item_count)
        {
            self.recenter_resident_window(&materialized, item_count);
        }
    }

    fn item(
        &mut self,
        index: usize,
        model: &TimelineVirtualModel,
    ) -> Option<Arc<TimelineVirtualItem>> {
        self.record_request(index);
        if let Some(item) = self.item_cache.get(&index).cloned() {
            self.cache_hits = self.cache_hits.saturating_add(1);
            return Some(item);
        }
        let item = Arc::new(model.item(index)?);
        self.cache_misses = self.cache_misses.saturating_add(1);
        self.item_cache.insert(index, Arc::clone(&item));

        // A GPUI list normally requests only a few dozen rows between frame boundaries.
        // Keep a hard safety bound for programmatic jumps or unusual layout passes so a
        // single frame can never repopulate the complete transcript cache.
        if self.item_cache.len() > TIMELINE_VIEWPORT_CACHE_LIMIT {
            let requested = self
                .current_requested_range()
                .unwrap_or(index..index.saturating_add(1));
            self.recenter_resident_window(&requested, model.item_count);
        }
        Some(item)
    }

    fn terminal_output_chunk_presentation(
        &mut self,
        index: usize,
        item: &TimelineVirtualItem,
        state: &TimelineVirtualRenderState,
        window: &mut Window,
    ) -> Option<TimelineOutputChunkPresentation> {
        let TimelineVirtualItem::BlockOutputChunk {
            block,
            line_offset,
            line_count,
        } = item
        else {
            return None;
        };

        // Normal scrolling stays on the visual display path. The expensive semantic tree is
        // materialized only for an explicit interaction with one block.
        if !timeline_direct_output_chunk_allowed(block, state) {
            self.glyph_atlas.activity.terminal_chunk_fallbacks = self
                .glyph_atlas
                .activity
                .terminal_chunk_fallbacks
                .saturating_add(1);
            self.glyph_atlas
                .activity
                .terminal_chunk_interaction_fallbacks = self
                .glyph_atlas
                .activity
                .terminal_chunk_interaction_fallbacks
                .saturating_add(1);
            return Some(TimelineOutputChunkPresentation::Rich);
        }
        if let Some(prepared) = self.paint_chunk_cache.get(&index).cloned() {
            self.glyph_atlas.activity.terminal_chunk_cache_hits = self
                .glyph_atlas
                .activity
                .terminal_chunk_cache_hits
                .saturating_add(1);
            self.glyph_atlas.activity.terminal_chunk_direct_frames = self
                .glyph_atlas
                .activity
                .terminal_chunk_direct_frames
                .saturating_add(1);
            return Some(TimelineOutputChunkPresentation::Direct(prepared));
        }
        self.glyph_atlas.activity.terminal_chunk_cache_misses = self
            .glyph_atlas
            .activity
            .terminal_chunk_cache_misses
            .saturating_add(1);

        let source_result = if let Some(cached) = self.source_chunk_cache.get(&index) {
            cached.clone()
        } else {
            let started = Instant::now();
            let prepared =
                terminal_scene_source(&block.output, *line_offset, *line_count, state.wrap_columns);
            state.render_phase_telemetry.record_source_build(
                started.elapsed(),
                prepared.as_ref().ok().map(|source| source.as_ref()),
            );
            self.source_chunk_cache.insert(index, prepared.clone());
            prepared
        };
        let source = match source_result {
            Ok(source) => source,
            Err(reason) => {
                self.record_terminal_scene_reject(reason);
                return Some(TimelineOutputChunkPresentation::DisplayFallback);
            }
        };
        let Some(prepared) = self.glyph_atlas.prepare_chunk(&source, state, window) else {
            self.source_chunk_cache
                .insert(index, Err(TerminalSceneRejectReason::MissingGlyph));
            self.record_terminal_scene_reject(TerminalSceneRejectReason::MissingGlyph);
            return Some(TimelineOutputChunkPresentation::DisplayFallback);
        };
        self.paint_chunk_cache.insert(index, Arc::clone(&prepared));
        self.glyph_atlas.activity.terminal_chunk_direct_frames = self
            .glyph_atlas
            .activity
            .terminal_chunk_direct_frames
            .saturating_add(1);
        Some(TimelineOutputChunkPresentation::Direct(prepared))
    }

    fn record_terminal_scene_reject(&mut self, reason: TerminalSceneRejectReason) {
        let activity = &mut self.glyph_atlas.activity;
        activity.terminal_chunk_fallbacks = activity.terminal_chunk_fallbacks.saturating_add(1);
        activity.terminal_chunk_source_fallbacks =
            activity.terminal_chunk_source_fallbacks.saturating_add(1);
        activity.terminal_chunk_display_fallbacks =
            activity.terminal_chunk_display_fallbacks.saturating_add(1);
        match reason {
            TerminalSceneRejectReason::MissingLine => {
                activity.terminal_source_reject_missing_line = activity
                    .terminal_source_reject_missing_line
                    .saturating_add(1);
            }
            TerminalSceneRejectReason::UnsupportedControl => {
                activity.terminal_source_reject_control =
                    activity.terminal_source_reject_control.saturating_add(1);
            }
            TerminalSceneRejectReason::Capacity => {
                activity.terminal_source_reject_capacity =
                    activity.terminal_source_reject_capacity.saturating_add(1);
            }
            TerminalSceneRejectReason::MissingGlyph => {
                activity.terminal_source_reject_glyph =
                    activity.terminal_source_reject_glyph.saturating_add(1);
            }
        }
    }

    fn materialized_inside_guard(
        &self,
        materialized: &std::ops::Range<usize>,
        item_count: usize,
    ) -> bool {
        let Some(window) = self.resident_window.as_ref() else {
            return false;
        };
        let inner_start = if window.start == 0 {
            0
        } else {
            window.start.saturating_add(TIMELINE_VIEWPORT_CACHE_GUARD)
        };
        let inner_end = if window.end >= item_count {
            item_count
        } else {
            window.end.saturating_sub(TIMELINE_VIEWPORT_CACHE_GUARD)
        };
        materialized.start >= inner_start && materialized.end <= inner_end
    }

    fn resident_window_for(
        materialized: &std::ops::Range<usize>,
        item_count: usize,
    ) -> std::ops::Range<usize> {
        if item_count <= TIMELINE_VIEWPORT_CACHE_LIMIT {
            return 0..item_count;
        }

        let desired_start = materialized
            .start
            .saturating_sub(TIMELINE_VIEWPORT_CACHE_MARGIN);
        let desired_end = materialized
            .end
            .saturating_add(TIMELINE_VIEWPORT_CACHE_MARGIN)
            .min(item_count);
        let desired_len = desired_end.saturating_sub(desired_start);
        if desired_len >= TIMELINE_VIEWPORT_CACHE_LIMIT {
            let center = materialized.start.saturating_add(materialized.end) / 2;
            let mut start = center.saturating_sub(TIMELINE_VIEWPORT_CACHE_LIMIT / 2);
            start = start.min(item_count.saturating_sub(TIMELINE_VIEWPORT_CACHE_LIMIT));
            return start..start.saturating_add(TIMELINE_VIEWPORT_CACHE_LIMIT);
        }

        let spare = TIMELINE_VIEWPORT_CACHE_LIMIT.saturating_sub(desired_len);
        let mut start = desired_start.saturating_sub(spare / 2);
        start = start.min(item_count.saturating_sub(TIMELINE_VIEWPORT_CACHE_LIMIT));
        start..start.saturating_add(TIMELINE_VIEWPORT_CACHE_LIMIT)
    }

    fn recenter_resident_window(
        &mut self,
        materialized: &std::ops::Range<usize>,
        item_count: usize,
    ) {
        let next_window = Self::resident_window_for(materialized, item_count);
        let window_changed = self.resident_window.as_ref() != Some(&next_window);
        let cache_over_limit = self.item_cache.len() > TIMELINE_VIEWPORT_CACHE_LIMIT
            || self.source_chunk_cache.len() > TIMELINE_VIEWPORT_CACHE_LIMIT
            || self.paint_chunk_cache.len() > TIMELINE_VIEWPORT_CACHE_LIMIT;
        if !window_changed && !cache_over_limit {
            return;
        }
        self.cache_maintenance_passes = self.cache_maintenance_passes.saturating_add(1);
        let before = self.item_cache.len();
        self.item_cache
            .retain(|index, _| next_window.contains(index));
        self.cache_evictions = self.cache_evictions.saturating_add(
            u64::try_from(before.saturating_sub(self.item_cache.len())).unwrap_or(u64::MAX),
        );
        self.source_chunk_cache
            .retain(|index, _| next_window.contains(index));
        self.paint_chunk_cache
            .retain(|index, _| next_window.contains(index));
        self.resident_window = Some(next_window);
    }

    fn retain_valid_items(&mut self, item_count: usize) {
        self.cache_maintenance_passes = self.cache_maintenance_passes.saturating_add(1);
        let before = self.item_cache.len();
        self.item_cache.retain(|index, _| *index < item_count);
        self.cache_evictions = self.cache_evictions.saturating_add(
            u64::try_from(before.saturating_sub(self.item_cache.len())).unwrap_or(u64::MAX),
        );
        self.source_chunk_cache
            .retain(|index, _| *index < item_count);
        self.paint_chunk_cache
            .retain(|index, _| *index < item_count);
        self.resident_window = self.resident_window.take().and_then(|window| {
            let start = window.start.min(item_count);
            let end = window.end.min(item_count);
            (start < end).then_some(start..end)
        });
    }

    fn invalidate_from(&mut self, start: usize) {
        self.cache_maintenance_passes = self.cache_maintenance_passes.saturating_add(1);
        let before = self.item_cache.len();
        self.item_cache.retain(|index, _| *index < start);
        self.cache_evictions = self.cache_evictions.saturating_add(
            u64::try_from(before.saturating_sub(self.item_cache.len())).unwrap_or(u64::MAX),
        );
        self.source_chunk_cache.retain(|index, _| *index < start);
        self.paint_chunk_cache.retain(|index, _| *index < start);
        self.resident_window = self.resident_window.take().and_then(|window| {
            (window.start < start).then_some(window.start..window.end.min(start))
        });
        self.last_materialized = self
            .last_materialized
            .take()
            .and_then(|range| (range.start < start).then_some(range.start..range.end.min(start)));
        self.last_visible = self
            .last_visible
            .take()
            .and_then(|range| (range.start < start).then_some(range.start..range.end.min(start)));
        self.painted_item_bounds.retain(|(index, _)| *index < start);
    }

    fn clear(&mut self) {
        self.item_cache.clear();
        self.source_chunk_cache.clear();
        self.paint_chunk_cache.clear();
        // Glyph IDs are typography-scoped, not transcript-scoped. Keep the atlas warm when the
        // model is rebuilt; `prepare_chunk` invalidates it only when the typography signature changes.
        self.resident_window = None;
        self.known_item_count = 0;
        self.current_requested_start = None;
        self.current_requested_end = 0;
        self.last_materialized = None;
        self.last_visible = None;
        self.painted_item_bounds.clear();
    }

    fn capture_visible_range(&mut self, list: &ListState) {
        let Some(materialized) = self.last_materialized.clone() else {
            return;
        };
        let viewport = list.viewport_bounds();
        let viewport_top = viewport.origin.y;
        let viewport_bottom = viewport.origin.y + viewport.size.height;
        let mut start = None;
        let mut end = 0usize;
        for index in materialized {
            let Some(bounds) = list.bounds_for_item(index) else {
                continue;
            };
            let item_bottom = bounds.origin.y + bounds.size.height;
            if bounds.origin.y < viewport_bottom && item_bottom > viewport_top {
                start = Some(start.map_or(index, |value: usize| value.min(index)));
                end = end.max(index.saturating_add(1));
            }
        }
        // At GPUI's native exact-bottom sentinel `bounds_for_item` is unavailable by design.
        // Keep the previous visibility metric in that one representation; pointer interaction
        // never relies on this metric and instead uses `painted_item_bounds` below.
        if let Some(start) = start {
            self.last_visible = Some(start..end);
        }
    }

    fn record_painted_item_bounds(&mut self, index: usize, bounds: gpui::Bounds<Pixels>) {
        if index >= self.known_item_count {
            return;
        }
        if let Some((_, cached)) = self
            .painted_item_bounds
            .iter_mut()
            .find(|(cached_index, _)| *cached_index == index)
        {
            *cached = bounds;
        } else {
            self.painted_item_bounds.push((index, bounds));
        }
    }

    fn visible_item_at_position(
        &self,
        position: Point<Pixels>,
    ) -> Option<(usize, gpui::Bounds<Pixels>)> {
        self.painted_item_bounds
            .iter()
            .find(|(_, bounds)| bounds.contains(&position))
            .copied()
    }

    fn visible_reaches_tail(&self, item_count: usize) -> bool {
        item_count == 0
            || self
                .last_visible
                .as_ref()
                .is_some_and(|range| range.end >= item_count)
    }

    fn last_visible_range(&self) -> Option<std::ops::Range<usize>> {
        self.last_visible.clone()
    }

    fn materialized_item_count(&self) -> usize {
        self.last_materialized
            .as_ref()
            .map_or(0, |range| range.len())
    }

    fn visible_item_count(&self) -> usize {
        self.last_visible.as_ref().map_or(0, |range| range.len())
    }

    fn cache_item_count(&self) -> usize {
        self.item_cache.len()
    }

    fn glyph_cache_item_count(&self) -> usize {
        self.glyph_atlas.glyph_count()
    }

    fn source_chunk_cache_item_count(&self) -> usize {
        self.source_chunk_cache.len()
    }

    fn paint_chunk_cache_item_count(&self) -> usize {
        self.paint_chunk_cache.len()
    }

    fn cache_hits(&self) -> u64 {
        self.cache_hits
    }

    fn cache_misses(&self) -> u64 {
        self.cache_misses
    }

    #[cfg(test)]
    fn cache_maintenance_passes(&self) -> u64 {
        self.cache_maintenance_passes
    }

    fn take_cache_activity(&mut self) -> (u64, u64, u64) {
        let preparations = self.cache_misses.saturating_sub(self.reported_cache_misses);
        let evictions = self
            .cache_evictions
            .saturating_sub(self.reported_cache_evictions);
        let maintenance_passes = self
            .cache_maintenance_passes
            .saturating_sub(self.reported_cache_maintenance_passes);
        self.reported_cache_misses = self.cache_misses;
        self.reported_cache_evictions = self.cache_evictions;
        self.reported_cache_maintenance_passes = self.cache_maintenance_passes;
        (preparations, evictions, maintenance_passes)
    }

    fn take_glyph_activity(&mut self) -> TimelineGlyphActivity {
        self.glyph_atlas.take_activity()
    }

    fn requested_or_materialized_range(&self) -> Option<std::ops::Range<usize>> {
        self.current_requested_range()
            .or_else(|| self.last_materialized_range())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct SnapshotSemanticRefresh {
    clipboard: bool,
    history: bool,
    workspace_bootstrap: bool,
    shell_catalog: bool,
    git: bool,
}

impl SnapshotSemanticRefresh {
    const fn any(self) -> bool {
        self.clipboard || self.history || self.workspace_bootstrap || self.shell_catalog || self.git
    }
}

fn snapshot_semantic_refreshes(
    lifecycle_changed: bool,
    block_lifecycle_changed: bool,
    cwd_changed: bool,
    catalog_generation_changed: bool,
    clipboard_request_changed: bool,
) -> SnapshotSemanticRefresh {
    SnapshotSemanticRefresh {
        clipboard: clipboard_request_changed,
        history: block_lifecycle_changed,
        workspace_bootstrap: lifecycle_changed,
        shell_catalog: catalog_generation_changed,
        git: block_lifecycle_changed || cwd_changed,
    }
}

fn snapshot_repaint_required(
    was_near_tail: bool,
    pending_scroll_to_tail: bool,
    lifecycle_changed: bool,
    semantic_refresh: bool,
    presentation_changed: bool,
    selection_active: bool,
    search_active: bool,
) -> bool {
    lifecycle_changed
        || semantic_refresh
        || pending_scroll_to_tail
        || selection_active
        || search_active
        || (was_near_tail && presentation_changed)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum BackgroundCompletionAttention {
    #[default]
    Idle,
    Running(BlockId),
    Unread {
        block_id: BlockId,
        failed: bool,
    },
    Acknowledged(BlockId),
}

impl BackgroundCompletionAttention {
    fn observe(
        &mut self,
        tab_active: bool,
        lifecycle: Option<(BlockId, BlockStatus, Option<i32>)>,
    ) {
        let Some((block_id, status, exit_code)) = lifecycle else {
            return;
        };
        let running = matches!(
            status,
            BlockStatus::Submitted | BlockStatus::Running | BlockStatus::RunningUnconfirmed
        );
        let completed = matches!(
            status,
            BlockStatus::Completed
                | BlockStatus::Cancelled
                | BlockStatus::Interrupted
                | BlockStatus::FailedToSubmit
        );
        if running {
            *self = Self::Running(block_id);
            return;
        }
        if !completed {
            return;
        }
        let failed = match status {
            BlockStatus::Completed => exit_code.is_some_and(|code| code != 0),
            BlockStatus::Cancelled | BlockStatus::Interrupted | BlockStatus::FailedToSubmit => true,
            BlockStatus::Submitted | BlockStatus::Running | BlockStatus::RunningUnconfirmed => {
                false
            }
        };
        if tab_active {
            *self = Self::Acknowledged(block_id);
            return;
        }
        match *self {
            Self::Unread {
                block_id: unread_id,
                ..
            } if unread_id == block_id => {
                *self = Self::Unread { block_id, failed };
            }
            Self::Acknowledged(acknowledged_id) if acknowledged_id == block_id => {}
            Self::Running(running_id) if running_id == block_id => {
                *self = Self::Unread { block_id, failed };
            }
            Self::Idle | Self::Running(_) | Self::Acknowledged(_) | Self::Unread { .. } => {
                *self = Self::Unread { block_id, failed };
            }
        }
    }

    fn acknowledge(&mut self) {
        if let Self::Unread { block_id, .. } = *self {
            *self = Self::Acknowledged(block_id);
        }
    }

    fn failed(self) -> Option<bool> {
        match self {
            Self::Unread { failed, .. } => Some(failed),
            Self::Idle | Self::Running(_) | Self::Acknowledged(_) => None,
        }
    }
}

fn exact_timeline_tail_offset(item_count: usize) -> Option<ListOffset> {
    (item_count > 0).then_some(ListOffset {
        // For a bottom-aligned GPUI ListState, item_count is the framework's native exact-tail
        // sentinel. It is intentionally not clamped to the final real item index.
        item_ix: item_count,
        offset_in_item: px(0.0),
    })
}

fn timeline_overdraw_pixels(font_size: f32, line_height: f32) -> Pixels {
    // GPUI uses overdraw to materialize items before they enter the viewport. Output is
    // virtualized in 24-row chunks, so a two-row overdraw starts source preparation too late
    // during fast trackpad motion. Keep one complete chunk warm on each side; canvas clipping
    // still prevents offscreen glyph paint work.
    let row_height = (font_size * line_height).max(1.0);
    px((row_height * TIMELINE_OUTPUT_CHUNK_LINES as f32).clamp(192.0, 640.0))
}

#[derive(Clone, Copy, Debug, Default)]
struct TimelineOutputMerge {
    changed_from: Option<usize>,
}

fn terminal_grapheme_cell_width(grapheme: &str) -> usize {
    // A terminal grapheme occupies at most two grid cells even when its UTF-8 representation
    // contains several Unicode scalars (emoji modifiers, variation selectors, ZWJ sequences,
    // flags, and so on). Keep width independent from scalar/byte count; this mirrors the
    // authoritative terminal-grid invariant and is deliberately cheaper than font shaping.
    UnicodeWidthStr::width(grapheme).clamp(1, 2)
}

fn styled_line_display_width(line: &StyledLine) -> usize {
    let mut column = 0usize;
    for run in &line.runs {
        for grapheme in run.text.graphemes(true) {
            if grapheme == "\t" {
                column = column.saturating_add(4 - (column % 4));
            } else {
                column = column.saturating_add(terminal_grapheme_cell_width(grapheme));
            }
        }
    }
    column
}

fn live_line_rewrite_is_destructive(previous: &StyledLine, next: &StyledLine) -> bool {
    let previous_width = styled_line_display_width(previous);
    previous_width > 0 && styled_line_display_width(next) < previous_width
}

fn merge_timeline_output(
    cached: &mut TimelineVirtualBlock,
    snapshot: &BlockRecord,
    max_live_lines: usize,
) -> TimelineOutputMerge {
    let old_len = cached.output.len();
    if !snapshot.is_running() {
        cached.pending_live_rewrites.clear();
        let unchanged = matches!(&cached.output, TimelineOutputStorage::Shared(lines)
            if Arc::ptr_eq(lines, &snapshot.output))
            && cached.output_start_line == snapshot.output_start_line
            && old_len == snapshot.output.len();
        if unchanged {
            cached.live_gap_before = 0;
            return TimelineOutputMerge { changed_from: None };
        }
        cached.output = TimelineOutputStorage::Shared(Arc::clone(&snapshot.output));
        cached.output_start_line = snapshot.output_start_line;
        cached.live_gap_before = 0;
        return TimelineOutputMerge {
            changed_from: Some(0),
        };
    }

    let incoming_start = snapshot.output_start_line;
    let incoming_len = snapshot.output.len();
    let incoming_end = incoming_start.saturating_add(incoming_len);
    let mut changed_from = None;
    let mut pending_live_rewrites = std::mem::take(&mut cached.pending_live_rewrites);

    match &mut cached.output {
        TimelineOutputStorage::Shared(_) => {
            cached.output =
                TimelineOutputStorage::Live(Arc::new(snapshot.output.iter().cloned().collect()));
            cached.output_start_line = incoming_start;
            cached.live_gap_before = incoming_start;
            pending_live_rewrites.clear();
            changed_from = Some(0);
        }
        TimelineOutputStorage::Live(lines) => {
            let lines = Arc::make_mut(lines);
            let cached_start = cached.output_start_line;
            let cached_end = cached_start.saturating_add(lines.len());
            if incoming_len == 0 {
                // Lifecycle-only snapshots must not erase already accumulated live output and do
                // not age a quarantined destructive rewrite. The next output-bearing snapshot or
                // completion is the meaningful presentation boundary.
            } else if incoming_start > cached_end || incoming_end < cached_start {
                lines.clear();
                lines.extend(snapshot.output.iter().cloned());
                cached.output_start_line = incoming_start;
                cached.live_gap_before = incoming_start;
                pending_live_rewrites.clear();
                changed_from = Some(0);
            } else if incoming_start < cached_start {
                lines.clear();
                lines.extend(snapshot.output.iter().cloned());
                cached.output_start_line = incoming_start;
                cached.live_gap_before = incoming_start;
                pending_live_rewrites.clear();
                changed_from = Some(0);
            } else {
                // If a shrink-only rewrite survived one later output-bearing snapshot without a
                // redraw of the same row, treat it as stable and publish it now. This gives
                // clear+redraw pairs one snapshot to coalesce while still allowing a genuinely
                // shorter live line to become visible with bounded latency.
                let mut retained_pending = Vec::with_capacity(pending_live_rewrites.len());
                for pending in pending_live_rewrites.drain(..) {
                    if pending.absolute_line >= incoming_start
                        && pending.absolute_line < incoming_end
                    {
                        retained_pending.push(pending);
                        continue;
                    }
                    if let Some(cached_index) = pending
                        .absolute_line
                        .checked_sub(cached_start)
                        .filter(|index| *index < lines.len())
                        && lines.get(cached_index) != Some(&pending.line)
                    {
                        lines[cached_index] = pending.line;
                        changed_from = Some(
                            changed_from.map_or(cached_index, |value| value.min(cached_index)),
                        );
                    }
                }
                pending_live_rewrites = retained_pending;

                let cached_offset = incoming_start.saturating_sub(cached_start);
                let overlap = incoming_len.min(lines.len().saturating_sub(cached_offset));
                for incoming_index in 0..overlap {
                    let cached_index = cached_offset.saturating_add(incoming_index);
                    let absolute_line = incoming_start.saturating_add(incoming_index);
                    let Some(incoming_line) = snapshot.output.get(incoming_index) else {
                        continue;
                    };

                    if let Some(pending_index) = pending_live_rewrites
                        .iter()
                        .position(|pending| pending.absolute_line == absolute_line)
                    {
                        let pending_matches =
                            pending_live_rewrites[pending_index].line.eq(incoming_line);
                        let still_shrinking = lines.get(cached_index).is_some_and(|displayed| {
                            live_line_rewrite_is_destructive(displayed, incoming_line)
                        });
                        if still_shrinking && !pending_matches {
                            // Clear/redraw can span more than two PTY publications. Keep replacing
                            // the quarantined intermediate with the newest still-shorter version
                            // instead of briefly painting a partial redraw at another width.
                            pending_live_rewrites[pending_index].line = incoming_line.clone();
                            continue;
                        }

                        // Repeating the same shorter row makes it stable; a non-shrinking row is
                        // the redraw barrier. Either case ends quarantine and publishes the newest
                        // content directly, never the earlier erase/partial rewrite.
                        pending_live_rewrites.swap_remove(pending_index);
                        if lines.get(cached_index) != Some(incoming_line) {
                            lines[cached_index] = incoming_line.clone();
                            changed_from = Some(
                                changed_from.map_or(cached_index, |value| value.min(cached_index)),
                            );
                        }
                        continue;
                    }

                    let Some(previous_line) = lines.get(cached_index) else {
                        continue;
                    };
                    if previous_line == incoming_line {
                        continue;
                    }
                    if live_line_rewrite_is_destructive(previous_line, incoming_line) {
                        pending_live_rewrites.push(PendingLiveLineRewrite {
                            absolute_line,
                            line: incoming_line.clone(),
                        });
                        continue;
                    }

                    lines[cached_index] = incoming_line.clone();
                    changed_from =
                        Some(changed_from.map_or(cached_index, |value| value.min(cached_index)));
                }
                if incoming_end > cached_end {
                    let append_from = cached_end.saturating_sub(incoming_start).min(incoming_len);
                    let old_live_len = lines.len();
                    lines.extend(snapshot.output.iter().skip(append_from).cloned());
                    changed_from =
                        Some(changed_from.map_or(old_live_len, |value| value.min(old_live_len)));
                }
            }

            // Keep the materialized row extent monotonic while a block is live. Rich/tqdm-style
            // renderers commonly clear their live region and redraw it in a following PTY chunk.
            // Publishing the intermediate erase as a shorter transcript used to splice rows out
            // of the virtual list, which made Warp-style bottom anchoring visibly jump between
            // the cleared and redrawn frames. The authoritative terminal grid may clear cells,
            // but it does not delete scrollback merely because the live region is temporarily
            // blank. Preserve the high-water row geometry until the block completes; the final
            // non-running snapshot above replaces this live cache with the exact retained output.
            // Shrink-only line rewrites are additionally quarantined for one output-bearing
            // snapshot above, preventing erase/redraw transport boundaries from flashing a row at
            // two widths on alternating frames.

            if lines.len() > max_live_lines {
                let remove = lines.len().saturating_sub(max_live_lines);
                for _ in 0..remove {
                    let _ = lines.pop_front();
                }
                cached.output_start_line = cached.output_start_line.saturating_add(remove);
                cached.live_gap_before = cached.output_start_line;
                pending_live_rewrites.retain(|pending| {
                    pending.absolute_line >= cached.output_start_line
                        && pending.absolute_line
                            < cached.output_start_line.saturating_add(lines.len())
                });
                changed_from = Some(0);
            }
        }
    }

    cached.pending_live_rewrites = pending_live_rewrites;
    TimelineOutputMerge { changed_from }
}

fn virtual_output_total_lines(block: &BlockRecord) -> usize {
    let advertised = block.effective_output_total_lines();
    let materialized_end = block.output_end_line();
    if !block.is_running()
        && !block.flags.output_truncated_after
        && advertised == materialized_end.saturating_add(1)
    {
        // Some TUI programs finish immediately after rewriting the final row, leaving a
        // transient advertised total exactly one line ahead of the completed shared output.
        // Normalize only that known cursor-row race; larger gaps remain visible diagnostics.
        materialized_end
    } else {
        advertised
    }
}

#[derive(Clone, Debug)]
struct TimelineVirtualRenderState {
    pane: Entity<PaneView>,
    font_family: SharedString,
    font_size: f32,
    line_height: f32,
    glyph_typography_signature: u64,
    wrap_columns: usize,
    search_queries: HashMap<BlockId, String>,
    filter_case_sensitive: HashSet<BlockId>,
    filter_regex: HashSet<BlockId>,
    active_search_block: Option<BlockId>,
    show_syntax_selector: bool,
    syntax_modes: HashMap<BlockId, BlockSyntaxMode>,
    styled_blocks: HashSet<BlockId>,
    focused_block: Option<BlockId>,
    selected_block_ids: HashSet<BlockId>,
    selection_range: Option<std::ops::Range<usize>>,
    transcript: Option<Arc<TimelineTranscript>>,
    active_block: Option<BlockId>,
    warp_running: bool,
    rich_output_block: Option<BlockId>,
    hovered_output_target: Option<OutputTargetKey>,
    pane_kind: PaneKind,
    block_search: Entity<InputState>,
    startup_line_count: usize,
    render_phase_telemetry: Arc<TimelineRenderPhaseTelemetry>,
}

#[derive(Clone, Debug)]
struct PanePerformanceMetrics {
    interval_started: Instant,
    render_samples: u64,
    render_total: Duration,
    render_max: Duration,
    model_sync_samples: u64,
    model_sync_total: Duration,
    model_sync_max: Duration,
    snapshot_updates: u64,
    snapshot_repaints: u64,
    snapshot_unchanged_presentation_updates: u64,
    snapshot_semantic_refreshes: u64,
    snapshot_output_only_updates: u64,
    last_item_count: usize,
    materialized_items: usize,
    visible_items: usize,
    viewport_cache_items: usize,
    viewport_overdraw_px: f32,
    viewport_cache_hits: u64,
    viewport_cache_misses: u64,
    viewport_cache_preparations: u64,
    viewport_cache_evictions: u64,
    viewport_cache_maintenance_passes: u64,
    glyph_cache_items: usize,
    terminal_source_cache_items: usize,
    terminal_chunk_cache_items: usize,
    glyph_cache_hits: u64,
    glyph_cache_misses: u64,
    glyph_cache_evictions: u64,
    glyph_variant_shape_samples: u64,
    glyph_variant_shape_total: Duration,
    glyph_variant_shape_max: Duration,
    dynamic_glyph_shape_samples: u64,
    dynamic_glyph_shape_total: Duration,
    dynamic_glyph_shape_max: Duration,
    terminal_source_reject_missing_line: u64,
    terminal_source_reject_control: u64,
    terminal_source_reject_capacity: u64,
    terminal_source_reject_glyph: u64,
    source_build_samples: u64,
    source_build_total_ns: u64,
    source_build_max_ns: u64,
    source_build_rows: u64,
    source_build_cells: u64,
    display_fallback_build_samples: u64,
    display_fallback_build_total_ns: u64,
    display_fallback_build_max_ns: u64,
    display_fallback_lines: u64,
    display_fallback_runs: u64,
    rich_build_samples: u64,
    rich_build_total_ns: u64,
    rich_build_max_ns: u64,
    direct_paint_samples: u64,
    direct_paint_total_ns: u64,
    direct_paint_max_ns: u64,
    direct_paint_rows: u64,
    direct_paint_glyphs: u64,
    direct_paint_background_spans: u64,
    direct_paint_decoration_spans: u64,
    terminal_cell_rows: u64,
    terminal_cell_glyphs: u64,
    terminal_chunk_preparations: u64,
    terminal_chunk_rows: u64,
    terminal_chunk_cache_hits: u64,
    terminal_chunk_cache_misses: u64,
    terminal_chunk_fallbacks: u64,
    terminal_chunk_interaction_fallbacks: u64,
    terminal_chunk_source_fallbacks: u64,
    terminal_chunk_display_fallbacks: u64,
    terminal_chunk_direct_frames: u64,
    terminal_chunk_layers: u64,
}

impl Default for PanePerformanceMetrics {
    fn default() -> Self {
        Self {
            interval_started: Instant::now(),
            render_samples: 0,
            render_total: Duration::ZERO,
            render_max: Duration::ZERO,
            model_sync_samples: 0,
            model_sync_total: Duration::ZERO,
            model_sync_max: Duration::ZERO,
            snapshot_updates: 0,
            snapshot_repaints: 0,
            snapshot_unchanged_presentation_updates: 0,
            snapshot_semantic_refreshes: 0,
            snapshot_output_only_updates: 0,
            last_item_count: 0,
            materialized_items: 0,
            visible_items: 0,
            viewport_cache_items: 0,
            viewport_overdraw_px: 0.0,
            viewport_cache_hits: 0,
            viewport_cache_misses: 0,
            viewport_cache_preparations: 0,
            viewport_cache_evictions: 0,
            viewport_cache_maintenance_passes: 0,
            glyph_cache_items: 0,
            terminal_source_cache_items: 0,
            terminal_chunk_cache_items: 0,
            glyph_cache_hits: 0,
            glyph_cache_misses: 0,
            glyph_cache_evictions: 0,
            glyph_variant_shape_samples: 0,
            glyph_variant_shape_total: Duration::ZERO,
            glyph_variant_shape_max: Duration::ZERO,
            dynamic_glyph_shape_samples: 0,
            dynamic_glyph_shape_total: Duration::ZERO,
            dynamic_glyph_shape_max: Duration::ZERO,
            terminal_source_reject_missing_line: 0,
            terminal_source_reject_control: 0,
            terminal_source_reject_capacity: 0,
            terminal_source_reject_glyph: 0,
            source_build_samples: 0,
            source_build_total_ns: 0,
            source_build_max_ns: 0,
            source_build_rows: 0,
            source_build_cells: 0,
            display_fallback_build_samples: 0,
            display_fallback_build_total_ns: 0,
            display_fallback_build_max_ns: 0,
            display_fallback_lines: 0,
            display_fallback_runs: 0,
            rich_build_samples: 0,
            rich_build_total_ns: 0,
            rich_build_max_ns: 0,
            direct_paint_samples: 0,
            direct_paint_total_ns: 0,
            direct_paint_max_ns: 0,
            direct_paint_rows: 0,
            direct_paint_glyphs: 0,
            direct_paint_background_spans: 0,
            direct_paint_decoration_spans: 0,
            terminal_cell_rows: 0,
            terminal_cell_glyphs: 0,
            terminal_chunk_preparations: 0,
            terminal_chunk_rows: 0,
            terminal_chunk_cache_hits: 0,
            terminal_chunk_cache_misses: 0,
            terminal_chunk_fallbacks: 0,
            terminal_chunk_interaction_fallbacks: 0,
            terminal_chunk_source_fallbacks: 0,
            terminal_chunk_display_fallbacks: 0,
            terminal_chunk_direct_frames: 0,
            terminal_chunk_layers: 0,
        }
    }
}

impl PanePerformanceMetrics {
    fn record_render(&mut self, elapsed: Duration) {
        self.render_samples = self.render_samples.saturating_add(1);
        self.render_total = self.render_total.saturating_add(elapsed);
        self.render_max = self.render_max.max(elapsed);
    }

    fn record_model_sync(&mut self, elapsed: Duration, item_count: usize) {
        self.model_sync_samples = self.model_sync_samples.saturating_add(1);
        self.model_sync_total = self.model_sync_total.saturating_add(elapsed);
        self.model_sync_max = self.model_sync_max.max(elapsed);
        self.last_item_count = item_count;
    }

    fn record_viewport(
        &mut self,
        materialized_items: usize,
        visible_items: usize,
        viewport_cache_items: usize,
        viewport_overdraw_px: f32,
        viewport_cache_hits: u64,
        viewport_cache_misses: u64,
        viewport_cache_preparations: u64,
        viewport_cache_evictions: u64,
        viewport_cache_maintenance_passes: u64,
    ) {
        self.materialized_items = materialized_items;
        self.visible_items = visible_items;
        self.viewport_cache_items = viewport_cache_items;
        self.viewport_overdraw_px = viewport_overdraw_px;
        self.viewport_cache_hits = viewport_cache_hits;
        self.viewport_cache_misses = viewport_cache_misses;
        self.viewport_cache_preparations = self
            .viewport_cache_preparations
            .saturating_add(viewport_cache_preparations);
        self.viewport_cache_evictions = self
            .viewport_cache_evictions
            .saturating_add(viewport_cache_evictions);
        self.viewport_cache_maintenance_passes = self
            .viewport_cache_maintenance_passes
            .saturating_add(viewport_cache_maintenance_passes);
    }

    fn record_snapshot_update(
        &mut self,
        repaint: bool,
        semantic_refresh: bool,
        presentation_changed: bool,
    ) {
        self.snapshot_updates = self.snapshot_updates.saturating_add(1);
        if repaint {
            self.snapshot_repaints = self.snapshot_repaints.saturating_add(1);
        } else if !presentation_changed && !semantic_refresh {
            self.snapshot_unchanged_presentation_updates = self
                .snapshot_unchanged_presentation_updates
                .saturating_add(1);
        }
        if semantic_refresh {
            self.snapshot_semantic_refreshes = self.snapshot_semantic_refreshes.saturating_add(1);
        } else {
            self.snapshot_output_only_updates = self.snapshot_output_only_updates.saturating_add(1);
        }
    }

    fn record_glyph_activity(
        &mut self,
        glyph_cache_items: usize,
        terminal_source_cache_items: usize,
        terminal_chunk_cache_items: usize,
        activity: TimelineGlyphActivity,
    ) {
        self.glyph_cache_items = glyph_cache_items;
        self.terminal_source_cache_items = terminal_source_cache_items;
        self.terminal_chunk_cache_items = terminal_chunk_cache_items;
        self.glyph_cache_hits = self.glyph_cache_hits.saturating_add(activity.cache_hits);
        self.glyph_cache_misses = self
            .glyph_cache_misses
            .saturating_add(activity.cache_misses);
        self.glyph_cache_evictions = self
            .glyph_cache_evictions
            .saturating_add(activity.cache_evictions);
        self.glyph_variant_shape_samples = self
            .glyph_variant_shape_samples
            .saturating_add(activity.variant_shape_samples);
        self.glyph_variant_shape_total = self
            .glyph_variant_shape_total
            .saturating_add(activity.variant_shape_total);
        self.glyph_variant_shape_max = self.glyph_variant_shape_max.max(activity.variant_shape_max);
        self.dynamic_glyph_shape_samples = self
            .dynamic_glyph_shape_samples
            .saturating_add(activity.dynamic_shape_samples);
        self.dynamic_glyph_shape_total = self
            .dynamic_glyph_shape_total
            .saturating_add(activity.dynamic_shape_total);
        self.dynamic_glyph_shape_max = self.dynamic_glyph_shape_max.max(activity.dynamic_shape_max);
        self.terminal_source_reject_missing_line = self
            .terminal_source_reject_missing_line
            .saturating_add(activity.terminal_source_reject_missing_line);
        self.terminal_source_reject_control = self
            .terminal_source_reject_control
            .saturating_add(activity.terminal_source_reject_control);
        self.terminal_source_reject_capacity = self
            .terminal_source_reject_capacity
            .saturating_add(activity.terminal_source_reject_capacity);
        self.terminal_source_reject_glyph = self
            .terminal_source_reject_glyph
            .saturating_add(activity.terminal_source_reject_glyph);
        self.terminal_cell_rows = self
            .terminal_cell_rows
            .saturating_add(activity.terminal_cell_rows);
        self.terminal_cell_glyphs = self
            .terminal_cell_glyphs
            .saturating_add(activity.terminal_cell_glyphs);
        self.terminal_chunk_preparations = self
            .terminal_chunk_preparations
            .saturating_add(activity.terminal_chunk_preparations);
        self.terminal_chunk_rows = self
            .terminal_chunk_rows
            .saturating_add(activity.terminal_chunk_rows);
        self.terminal_chunk_cache_hits = self
            .terminal_chunk_cache_hits
            .saturating_add(activity.terminal_chunk_cache_hits);
        self.terminal_chunk_cache_misses = self
            .terminal_chunk_cache_misses
            .saturating_add(activity.terminal_chunk_cache_misses);
        self.terminal_chunk_fallbacks = self
            .terminal_chunk_fallbacks
            .saturating_add(activity.terminal_chunk_fallbacks);
        self.terminal_chunk_interaction_fallbacks = self
            .terminal_chunk_interaction_fallbacks
            .saturating_add(activity.terminal_chunk_interaction_fallbacks);
        self.terminal_chunk_source_fallbacks = self
            .terminal_chunk_source_fallbacks
            .saturating_add(activity.terminal_chunk_source_fallbacks);
        self.terminal_chunk_display_fallbacks = self
            .terminal_chunk_display_fallbacks
            .saturating_add(activity.terminal_chunk_display_fallbacks);
        self.terminal_chunk_direct_frames = self
            .terminal_chunk_direct_frames
            .saturating_add(activity.terminal_chunk_direct_frames);
        self.terminal_chunk_layers = self
            .terminal_chunk_layers
            .saturating_add(activity.terminal_chunk_layers);
    }

    fn record_render_phase(&mut self, snapshot: TimelineRenderPhaseSnapshot) {
        self.source_build_samples = self
            .source_build_samples
            .saturating_add(snapshot.source_build_samples);
        self.source_build_total_ns = self
            .source_build_total_ns
            .saturating_add(snapshot.source_build_total_ns);
        self.source_build_max_ns = self.source_build_max_ns.max(snapshot.source_build_max_ns);
        self.source_build_rows = self
            .source_build_rows
            .saturating_add(snapshot.source_build_rows);
        self.source_build_cells = self
            .source_build_cells
            .saturating_add(snapshot.source_build_cells);
        self.display_fallback_build_samples = self
            .display_fallback_build_samples
            .saturating_add(snapshot.display_fallback_build_samples);
        self.display_fallback_build_total_ns = self
            .display_fallback_build_total_ns
            .saturating_add(snapshot.display_fallback_build_total_ns);
        self.display_fallback_build_max_ns = self
            .display_fallback_build_max_ns
            .max(snapshot.display_fallback_build_max_ns);
        self.display_fallback_lines = self
            .display_fallback_lines
            .saturating_add(snapshot.display_fallback_lines);
        self.display_fallback_runs = self
            .display_fallback_runs
            .saturating_add(snapshot.display_fallback_runs);
        self.rich_build_samples = self
            .rich_build_samples
            .saturating_add(snapshot.rich_build_samples);
        self.rich_build_total_ns = self
            .rich_build_total_ns
            .saturating_add(snapshot.rich_build_total_ns);
        self.rich_build_max_ns = self.rich_build_max_ns.max(snapshot.rich_build_max_ns);
        self.direct_paint_samples = self
            .direct_paint_samples
            .saturating_add(snapshot.direct_paint_samples);
        self.direct_paint_total_ns = self
            .direct_paint_total_ns
            .saturating_add(snapshot.direct_paint_total_ns);
        self.direct_paint_max_ns = self.direct_paint_max_ns.max(snapshot.direct_paint_max_ns);
        self.direct_paint_rows = self
            .direct_paint_rows
            .saturating_add(snapshot.direct_paint_rows);
        self.direct_paint_glyphs = self
            .direct_paint_glyphs
            .saturating_add(snapshot.direct_paint_glyphs);
        self.direct_paint_background_spans = self
            .direct_paint_background_spans
            .saturating_add(snapshot.direct_paint_background_spans);
        self.direct_paint_decoration_spans = self
            .direct_paint_decoration_spans
            .saturating_add(snapshot.direct_paint_decoration_spans);
    }

    fn report_if_due(&mut self, session_id: SessionId, dimensions: Option<TerminalDimensions>) {
        let interval = self.interval_started.elapsed();
        if interval < Duration::from_secs(5) {
            return;
        }
        let render_average_ms = duration_average_ms(self.render_total, self.render_samples);
        let model_average_ms = duration_average_ms(self.model_sync_total, self.model_sync_samples);
        let glyph_variant_shape_average_ms = duration_average_ms(
            self.glyph_variant_shape_total,
            self.glyph_variant_shape_samples,
        );
        let render_max_ms = self.render_max.as_secs_f64() * 1_000.0;
        let model_max_ms = self.model_sync_max.as_secs_f64() * 1_000.0;
        let glyph_variant_shape_max_ms = self.glyph_variant_shape_max.as_secs_f64() * 1_000.0;
        let dynamic_glyph_shape_average_ms = duration_average_ms(
            self.dynamic_glyph_shape_total,
            self.dynamic_glyph_shape_samples,
        );
        let dynamic_glyph_shape_max_ms = self.dynamic_glyph_shape_max.as_secs_f64() * 1_000.0;
        let source_build_average_ms =
            nanoseconds_average_ms(self.source_build_total_ns, self.source_build_samples);
        let source_build_max_ms = nanoseconds_ms(self.source_build_max_ns);
        let display_fallback_build_average_ms = nanoseconds_average_ms(
            self.display_fallback_build_total_ns,
            self.display_fallback_build_samples,
        );
        let display_fallback_build_max_ms = nanoseconds_ms(self.display_fallback_build_max_ns);
        let rich_build_average_ms =
            nanoseconds_average_ms(self.rich_build_total_ns, self.rich_build_samples);
        let rich_build_max_ms = nanoseconds_ms(self.rich_build_max_ns);
        let direct_paint_average_ms =
            nanoseconds_average_ms(self.direct_paint_total_ns, self.direct_paint_samples);
        let direct_paint_max_ms = nanoseconds_ms(self.direct_paint_max_ns);
        let direct_denominator = self
            .terminal_chunk_direct_frames
            .saturating_add(self.terminal_chunk_fallbacks);
        let terminal_direct_frame_ratio_pct = if direct_denominator == 0 {
            0.0
        } else {
            self.terminal_chunk_direct_frames as f64 * 100.0 / direct_denominator as f64
        };
        let slow = render_average_ms >= 8.0
            || render_max_ms >= 16.0
            || model_max_ms >= 8.0
            || glyph_variant_shape_max_ms >= 8.0
            || dynamic_glyph_shape_max_ms >= 8.0
            || source_build_max_ms >= 8.0
            || display_fallback_build_max_ms >= 8.0
            || rich_build_max_ms >= 8.0
            || direct_paint_max_ms >= 8.0;
        let terminal_chunk_activity = self.terminal_chunk_cache_misses > 0
            || self.terminal_chunk_fallbacks > 0
            || self.glyph_variant_shape_samples > 0
            || self.dynamic_glyph_shape_samples > 0
            || self.source_build_samples > 0
            || self.direct_paint_samples > 0;
        if slow || terminal_chunk_activity {
            tracing::info!(
                %session_id,
                interval_ms = interval.as_millis(),
                virtual_items = self.last_item_count,
                materialized_items = self.materialized_items,
                visible_items = self.visible_items,
                viewport_cache_items = self.viewport_cache_items,
                viewport_overdraw_px = self.viewport_overdraw_px,
                viewport_cache_hits = self.viewport_cache_hits,
                viewport_cache_misses = self.viewport_cache_misses,
                viewport_cache_preparations = self.viewport_cache_preparations,
                viewport_cache_evictions = self.viewport_cache_evictions,
                viewport_cache_maintenance_passes = self.viewport_cache_maintenance_passes,
                glyph_cache_items = self.glyph_cache_items,
                terminal_source_cache_items = self.terminal_source_cache_items,
                terminal_chunk_cache_items = self.terminal_chunk_cache_items,
                glyph_cache_hits = self.glyph_cache_hits,
                glyph_cache_misses = self.glyph_cache_misses,
                glyph_cache_evictions = self.glyph_cache_evictions,
                glyph_variant_shape_samples = self.glyph_variant_shape_samples,
                glyph_variant_shape_average_ms,
                glyph_variant_shape_max_ms,
                dynamic_glyph_shape_samples = self.dynamic_glyph_shape_samples,
                dynamic_glyph_shape_average_ms,
                dynamic_glyph_shape_max_ms,
                terminal_source_reject_missing_line = self.terminal_source_reject_missing_line,
                terminal_source_reject_control = self.terminal_source_reject_control,
                terminal_source_reject_capacity = self.terminal_source_reject_capacity,
                terminal_source_reject_glyph = self.terminal_source_reject_glyph,
                source_build_samples = self.source_build_samples,
                source_build_average_ms,
                source_build_max_ms,
                source_build_rows = self.source_build_rows,
                source_build_cells = self.source_build_cells,
                display_fallback_build_samples = self.display_fallback_build_samples,
                display_fallback_build_average_ms,
                display_fallback_build_max_ms,
                display_fallback_lines = self.display_fallback_lines,
                display_fallback_runs = self.display_fallback_runs,
                rich_build_samples = self.rich_build_samples,
                rich_build_average_ms,
                rich_build_max_ms,
                direct_paint_samples = self.direct_paint_samples,
                direct_paint_average_ms,
                direct_paint_max_ms,
                direct_paint_rows = self.direct_paint_rows,
                direct_paint_glyphs = self.direct_paint_glyphs,
                direct_paint_background_spans = self.direct_paint_background_spans,
                direct_paint_decoration_spans = self.direct_paint_decoration_spans,
                terminal_cell_rows = self.terminal_cell_rows,
                terminal_cell_glyphs = self.terminal_cell_glyphs,
                terminal_chunk_lines = TIMELINE_OUTPUT_CHUNK_LINES,
                terminal_chunk_preparations = self.terminal_chunk_preparations,
                terminal_chunk_rows = self.terminal_chunk_rows,
                terminal_chunk_cache_hits = self.terminal_chunk_cache_hits,
                terminal_chunk_cache_misses = self.terminal_chunk_cache_misses,
                terminal_chunk_fallbacks = self.terminal_chunk_fallbacks,
                terminal_chunk_interaction_fallbacks = self.terminal_chunk_interaction_fallbacks,
                terminal_chunk_source_fallbacks = self.terminal_chunk_source_fallbacks,
                terminal_chunk_display_fallbacks = self.terminal_chunk_display_fallbacks,
                terminal_chunk_direct_frames = self.terminal_chunk_direct_frames,
                terminal_chunk_layers = self.terminal_chunk_layers,
                terminal_direct_frame_ratio_pct,
                render_samples = self.render_samples,
                render_average_ms,
                render_max_ms,
                model_sync_samples = self.model_sync_samples,
                model_average_ms,
                model_max_ms,
                snapshot_updates = self.snapshot_updates,
                snapshot_repaints = self.snapshot_repaints,
                snapshot_unchanged_presentation_updates = self.snapshot_unchanged_presentation_updates,
                snapshot_semantic_refreshes = self.snapshot_semantic_refreshes,
                snapshot_output_only_updates = self.snapshot_output_only_updates,
                pty_cols = dimensions.map_or(0, |value| value.cols),
                pty_rows = dimensions.map_or(0, |value| value.rows),
                "pane performance sample"
            );
        } else {
            tracing::debug!(
                %session_id,
                interval_ms = interval.as_millis(),
                virtual_items = self.last_item_count,
                materialized_items = self.materialized_items,
                visible_items = self.visible_items,
                viewport_cache_items = self.viewport_cache_items,
                viewport_overdraw_px = self.viewport_overdraw_px,
                viewport_cache_hits = self.viewport_cache_hits,
                viewport_cache_misses = self.viewport_cache_misses,
                viewport_cache_preparations = self.viewport_cache_preparations,
                viewport_cache_evictions = self.viewport_cache_evictions,
                viewport_cache_maintenance_passes = self.viewport_cache_maintenance_passes,
                glyph_cache_items = self.glyph_cache_items,
                terminal_source_cache_items = self.terminal_source_cache_items,
                terminal_chunk_cache_items = self.terminal_chunk_cache_items,
                glyph_cache_hits = self.glyph_cache_hits,
                glyph_cache_misses = self.glyph_cache_misses,
                glyph_cache_evictions = self.glyph_cache_evictions,
                glyph_variant_shape_samples = self.glyph_variant_shape_samples,
                glyph_variant_shape_average_ms,
                glyph_variant_shape_max_ms,
                dynamic_glyph_shape_samples = self.dynamic_glyph_shape_samples,
                dynamic_glyph_shape_average_ms,
                dynamic_glyph_shape_max_ms,
                terminal_source_reject_missing_line = self.terminal_source_reject_missing_line,
                terminal_source_reject_control = self.terminal_source_reject_control,
                terminal_source_reject_capacity = self.terminal_source_reject_capacity,
                terminal_source_reject_glyph = self.terminal_source_reject_glyph,
                source_build_samples = self.source_build_samples,
                source_build_average_ms,
                source_build_max_ms,
                source_build_rows = self.source_build_rows,
                source_build_cells = self.source_build_cells,
                display_fallback_build_samples = self.display_fallback_build_samples,
                display_fallback_build_average_ms,
                display_fallback_build_max_ms,
                display_fallback_lines = self.display_fallback_lines,
                display_fallback_runs = self.display_fallback_runs,
                rich_build_samples = self.rich_build_samples,
                rich_build_average_ms,
                rich_build_max_ms,
                direct_paint_samples = self.direct_paint_samples,
                direct_paint_average_ms,
                direct_paint_max_ms,
                direct_paint_rows = self.direct_paint_rows,
                direct_paint_glyphs = self.direct_paint_glyphs,
                direct_paint_background_spans = self.direct_paint_background_spans,
                direct_paint_decoration_spans = self.direct_paint_decoration_spans,
                terminal_cell_rows = self.terminal_cell_rows,
                terminal_cell_glyphs = self.terminal_cell_glyphs,
                terminal_chunk_lines = TIMELINE_OUTPUT_CHUNK_LINES,
                terminal_chunk_preparations = self.terminal_chunk_preparations,
                terminal_chunk_rows = self.terminal_chunk_rows,
                terminal_chunk_cache_hits = self.terminal_chunk_cache_hits,
                terminal_chunk_cache_misses = self.terminal_chunk_cache_misses,
                terminal_chunk_fallbacks = self.terminal_chunk_fallbacks,
                terminal_chunk_interaction_fallbacks = self.terminal_chunk_interaction_fallbacks,
                terminal_chunk_source_fallbacks = self.terminal_chunk_source_fallbacks,
                terminal_chunk_display_fallbacks = self.terminal_chunk_display_fallbacks,
                terminal_chunk_direct_frames = self.terminal_chunk_direct_frames,
                terminal_chunk_layers = self.terminal_chunk_layers,
                terminal_direct_frame_ratio_pct,
                render_samples = self.render_samples,
                render_average_ms,
                render_max_ms,
                model_sync_samples = self.model_sync_samples,
                model_average_ms,
                model_max_ms,
                snapshot_updates = self.snapshot_updates,
                snapshot_repaints = self.snapshot_repaints,
                snapshot_unchanged_presentation_updates = self.snapshot_unchanged_presentation_updates,
                snapshot_semantic_refreshes = self.snapshot_semantic_refreshes,
                snapshot_output_only_updates = self.snapshot_output_only_updates,
                "pane performance sample"
            );
        }
        *self = Self::default();
    }
}

fn duration_average_ms(total: Duration, samples: u64) -> f64 {
    if samples == 0 {
        0.0
    } else {
        total.as_secs_f64() * 1_000.0 / samples as f64
    }
}

fn nanoseconds_average_ms(total_ns: u64, samples: u64) -> f64 {
    if samples == 0 {
        0.0
    } else {
        total_ns as f64 / samples as f64 / 1_000_000.0
    }
}

fn nanoseconds_ms(value_ns: u64) -> f64 {
    value_ns as f64 / 1_000_000.0
}

#[derive(Clone, Debug)]
enum GitReviewRenderRow {
    HunkHeader(Arc<str>),
    Line {
        hunk_index: usize,
        line_index: usize,
    },
    SplitLine {
        hunk_index: usize,
        left_line_index: Option<usize>,
        right_line_index: Option<usize>,
    },
    TruncationNotice {
        shown: usize,
        total: usize,
    },
}

struct WorkspaceSearchReviewState {
    return_overlay: OverlayModel,
    root: PathBuf,
    query: String,
    entries: Arc<[WorkspaceSearchMatch]>,
    all_matches: Arc<[WorkspaceSearchMatch]>,
    selected_index: usize,
    files_visible: bool,
    preview_generation: u64,
    preview_loading: bool,
    preview: Option<Arc<WorkspaceSearchPreview>>,
    preview_error: Option<String>,
    file_scroll: ScrollHandle,
    content_scroll: ScrollHandle,
}

#[derive(Clone, Debug)]
struct WorkspaceSearchPreview {
    relative_path: PathBuf,
    is_directory: bool,
    matched_by_path: bool,
    hunks: Vec<WorkspaceSearchPreviewHunk>,
    warning: Option<String>,
}

#[derive(Clone, Debug)]
struct WorkspaceSearchPreviewHunk {
    start_line: u32,
    end_line: u32,
    lines: Vec<WorkspaceSearchPreviewLine>,
}

#[derive(Clone, Debug)]
struct WorkspaceSearchPreviewLine {
    line_number: u32,
    text: String,
    match_ranges: Vec<ByteRange>,
}

#[derive(Clone, Debug)]
struct GitReviewSelectedFile {
    path: PathBuf,
    status: GitFileStatus,
    binary: bool,
}

#[derive(Clone, Debug)]
struct GitReviewFileEntry {
    path: String,
    status: GitFileStatus,
    additions: usize,
    deletions: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct BlockMenuState {
    block_id: BlockId,
    anchor: Point<Pixels>,
    output_target: Option<OutputTargetMenu>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OutputTargetMenu {
    candidate: OutputTargetCandidate,
    context: OutputActivationContext,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TimelineSelection {
    anchor: usize,
    focus: usize,
    dragging: bool,
    select_all: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TranscriptLineKind {
    Command,
    Output,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TranscriptLine {
    text: String,
    start: usize,
    end: usize,
    kind: TranscriptLineKind,
    styled: Option<StyledLine>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OutputTargetKey {
    block_id: BlockId,
    line_start: usize,
    target_start: usize,
    target_end: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OutputActivationContext {
    cwd: Option<PathBuf>,
    remote_host: Option<nexus_ssh::SshHostId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TranscriptBlock {
    block_id: BlockId,
    start: usize,
    end: usize,
    command_line_count: usize,
    lines: Vec<TranscriptLine>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct TimelineTranscript {
    text: String,
    blocks: Vec<TranscriptBlock>,
}

impl TimelineTranscript {
    fn block(&self, block_id: BlockId) -> Option<&TranscriptBlock> {
        self.blocks.iter().find(|block| block.block_id == block_id)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SessionBootstrapPhase {
    Dormant,
    Spawning,
    Attaching,
    WaitingForPrompt,
    ClassicFallbackReady,
    Ready,
    Failed,
}

impl SessionBootstrapPhase {
    const fn is_pending(self) -> bool {
        matches!(
            self,
            Self::Spawning | Self::Attaching | Self::WaitingForPrompt
        )
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Dormant => "Archived session",
            Self::Spawning | Self::Attaching => "Connecting to terminal",
            Self::WaitingForPrompt => "Starting shell",
            Self::ClassicFallbackReady => "Warming up terminal",
            Self::Ready => "Ready",
            Self::Failed => "Session failed",
        }
    }
}

#[derive(Clone, Debug)]
struct WorkspaceBootstrapRuntime {
    steps: Vec<WorkspaceStartupStep>,
    next_step: usize,
    active_step: Option<usize>,
    active_block: Option<BlockId>,
    submitted_at: Option<Instant>,
    completed_blocks: HashSet<BlockId>,
    completed: bool,
    failed: Option<String>,
}

impl WorkspaceBootstrapRuntime {
    fn new(steps: Vec<WorkspaceStartupStep>) -> Option<Self> {
        if steps.is_empty() {
            return None;
        }
        Some(Self {
            steps,
            next_step: 0,
            active_step: None,
            active_block: None,
            submitted_at: None,
            completed_blocks: HashSet::new(),
            completed: false,
            failed: None,
        })
    }

    fn is_running(&self) -> bool {
        !self.completed && self.failed.is_none()
    }
}

#[derive(Clone, Debug)]
struct PathValidationCache {
    tokens: Vec<PathToken>,
    decorations: Vec<PathDecoration>,
    validated_at: Instant,
}

impl PathValidationCache {
    fn reusable_for(&self, tokens: &[PathToken]) -> bool {
        self.tokens == tokens
            && self.validated_at.elapsed() <= PATH_VALIDATION_CACHE_TTL
            && self.decorations.iter().all(|decoration| {
                !matches!(
                    decoration.state,
                    PathValidationState::TimedOut | PathValidationState::Unknown
                )
            })
    }
}

pub struct PaneView {
    config: AppConfig,
    services: Arc<AppServices>,
    snapshot: ProjectionSnapshot,
    session_id: SessionId,
    tab_lineage_id: TabLineageId,
    session_start_cwd: PathBuf,
    session: Option<SessionHandle>,
    terminal: Option<Entity<TerminalView>>,
    terminal_render_active: Option<Arc<AtomicBool>>,
    pty_resize: Option<ResizeHandle>,
    pty_dimensions_state: Arc<Mutex<Option<TerminalDimensions>>>,
    last_pty_dimensions: Option<TerminalDimensions>,
    composer: Entity<InputState>,
    composer_enhanced: bool,
    composer_focused: bool,
    foreground_input_focus: FocusHandle,
    overlay_query: Entity<InputState>,
    block_search: Entity<InputState>,
    controller: ErgonomicsController,
    overlay: Option<OverlayModel>,
    collapsed: HashSet<BlockId>,
    hidden_blocks: HashSet<BlockId>,
    /// Completed blocks are selectable by default. IDs in this set opt back into
    /// the richer styled renderer when exact ANSI colors are preferred.
    styled_blocks: HashSet<BlockId>,
    block_syntax_modes: HashMap<BlockId, BlockSyntaxMode>,
    history_recorded: HashSet<BlockId>,
    history_completed: HashSet<BlockId>,
    block_search_queries: HashMap<BlockId, String>,
    block_filter_case_sensitive: HashSet<BlockId>,
    block_filter_regex: HashSet<BlockId>,
    active_search_block: Option<BlockId>,
    path_decorations: Vec<PathDecoration>,
    path_validation_cache: Option<PathValidationCache>,
    semantic_snapshot: SemanticDecorationSnapshot,
    command_decorations: Vec<CommandDecoration>,
    force_classic: bool,
    inline_capture_expanded: bool,
    status_message: Option<String>,
    restored_context: Option<RestoredSessionContext>,
    restored_blocks: Vec<BlockRecord>,
    workspace_search_draft: String,
    workspace_search_cancellation: Option<CancellationToken>,
    workspace_search_matches: Vec<WorkspaceSearchMatch>,
    mini_app_panel: Option<MiniAppPanelState>,
    mini_app_launch_args: Entity<InputState>,
    mini_app_blocks: Vec<BlockRecord>,
    target_open_generation: u64,
    last_git_cwd: Option<PathBuf>,
    last_git_refresh_at: Option<Instant>,
    git_request_pending: bool,
    git_review_open: bool,
    git_review_loading: bool,
    git_review_generation: u64,
    git_review_mode: GitDiffMode,
    git_review_layout: GitReviewLayout,
    git_review_files_visible: bool,
    git_review_snapshot: Option<Arc<GitReviewSnapshot>>,
    git_review_error: Option<String>,
    git_review_selected_file: usize,
    git_review_file_scroll: ScrollHandle,
    git_review_unified_scroll: ScrollHandle,
    git_review_horizontal_scroll: ScrollHandle,
    git_review_diff_scroll: UniformListScrollHandle,
    git_review_render_rows: Arc<[GitReviewRenderRow]>,
    workspace_search_review: Option<WorkspaceSearchReviewState>,
    last_catalog_generation: u64,
    last_git_completed_block: Option<BlockId>,
    tab_active: bool,
    focused_block: Option<BlockId>,
    selected_blocks: HashSet<BlockId>,
    block_selection_anchor: Option<BlockId>,
    pending_block_click: Option<BlockId>,
    pending_timeline_pointer_origin: Option<Point<Pixels>>,
    timeline_scroll: ScrollHandle,
    timeline_list: ListState,
    timeline_virtual_model: Rc<RefCell<TimelineVirtualModel>>,
    timeline_viewport_pipeline: Rc<RefCell<TimelineViewportPipeline>>,
    performance_metrics: PanePerformanceMetrics,
    render_phase_telemetry: Arc<TimelineRenderPhaseTelemetry>,
    pending_scroll_to_tail: bool,
    pending_submission_scroll_to_tail: bool,
    pending_block_footer_reveal: Option<BlockId>,
    pending_block_footer_reveal_passes: u8,
    hovered_timeline_block: Option<BlockId>,
    hovered_scroll_to_bottom_block: Option<BlockId>,
    rich_output_block: Option<BlockId>,
    background_completion_attention: BackgroundCompletionAttention,
    timeline_selection: Option<TimelineSelection>,
    open_block_menu: Option<BlockMenuState>,
    hovered_output_target: Option<OutputTargetKey>,
    clipboard_confirmation: Option<ClipboardRequest>,
    pending_history_delete: Option<(HistoryEntryId, Instant)>,
    last_editor_text: String,
    paste_suppressed_until: Option<Instant>,
    history_incognito: bool,
    prompt_history_navigation: PromptHistoryNavigation,
    external_prompt_history: Vec<String>,
    programmatic_history_change: bool,
    fallback_suggestion_hidden_generation: Option<u64>,
    next_command_last_triggered_block: Option<BlockId>,
    intent_tip_state: IntentTipState,
    // Escape dismisses the current/pending command tip until the composer text actually
    // changes. Focus churn and semantic refreshes must not resurrect the same suggestion.
    intent_tip_dismissed_until_edit: bool,
    intent_tip_cancellation: Option<CancellationToken>,
    intent_tip_task: Option<Task<()>>,
    online_cactus_state: OnlineCactusState,
    online_cactus_control: Option<AiTurnControl>,
    online_cactus_task: Option<Task<()>>,
    session_bootstrap_phase: SessionBootstrapPhase,
    session_bootstrap_started_at: Instant,
    session_runtime_attached_at: Option<Instant>,
    first_snapshot_received_at: Option<Instant>,
    user_command_submitted: bool,
    workspace_context: Option<WorkspacePaneContext>,
    workspace_bootstrap: Option<WorkspaceBootstrapRuntime>,
    _subscriptions: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

impl std::fmt::Debug for PaneView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaneView")
            .field("session_id", &self.session_id)
            .field("status", &self.snapshot.status)
            .field("interaction_mode", &self.snapshot.interaction_mode)
            .field("block_count", &self.snapshot.blocks.len())
            .field("has_session", &self.session.is_some())
            .field("has_terminal", &self.terminal.is_some())
            .field("bootstrap_phase", &self.session_bootstrap_phase)
            .field("overlay_open", &self.overlay.is_some())
            .field("force_classic", &self.force_classic)
            .field("inline_capture_expanded", &self.inline_capture_expanded)
            .finish_non_exhaustive()
    }
}

impl PaneView {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
    ) -> Self {
        Self::new_with_command(
            window, cx, config, services, None, None, None, None, None, true,
        )
    }

    pub fn new_local_at_cwd(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
        cwd: PathBuf,
    ) -> Self {
        let command = ShellProfile::local_workspace(
            &config.shell,
            cwd,
            std::iter::empty::<(std::ffi::OsString, std::ffi::OsString)>(),
            std::iter::empty::<std::ffi::OsString>(),
        )
        .ok();
        Self::new_with_command(
            window, cx, config, services, command, None, None, None, None, true,
        )
    }

    pub fn new_ssh(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
        command: SessionCommand,
    ) -> Self {
        Self::new_with_command(
            window,
            cx,
            config,
            services,
            Some(command),
            None,
            None,
            None,
            None,
            true,
        )
    }

    pub fn new_workspace(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
        plan: WorkspaceSessionPlan,
    ) -> Self {
        Self::new_with_command(
            window,
            cx,
            config,
            services,
            Some(plan.command),
            Some(plan.context),
            None,
            None,
            None,
            true,
        )
    }

    pub fn new_restored_local(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
        cwd: PathBuf,
        tab_lineage_id: TabLineageId,
        restored_context: RestoredSessionContext,
    ) -> Self {
        let command = ShellProfile::local_workspace(
            &config.shell,
            cwd,
            std::iter::empty::<(std::ffi::OsString, std::ffi::OsString)>(),
            std::iter::empty::<std::ffi::OsString>(),
        )
        .ok();
        Self::new_with_command(
            window,
            cx,
            config,
            services,
            command,
            None,
            Some(tab_lineage_id),
            Some(restored_context),
            None,
            true,
        )
    }

    pub fn new_restored_ssh(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
        command: SessionCommand,
        tab_lineage_id: TabLineageId,
        restored_context: RestoredSessionContext,
    ) -> Self {
        Self::new_with_command(
            window,
            cx,
            config,
            services,
            Some(command),
            None,
            Some(tab_lineage_id),
            Some(restored_context),
            None,
            true,
        )
    }

    pub fn new_restored_workspace(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
        plan: WorkspaceSessionPlan,
        tab_lineage_id: TabLineageId,
        restored_context: RestoredSessionContext,
    ) -> Self {
        Self::new_with_command(
            window,
            cx,
            config,
            services,
            Some(plan.command),
            Some(plan.context),
            Some(tab_lineage_id),
            Some(restored_context),
            None,
            true,
        )
    }

    pub fn new_archived(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
        snapshot: ProjectionSnapshot,
        draft: String,
        tab_lineage_id: TabLineageId,
        restored_context: RestoredSessionContext,
    ) -> Self {
        Self::new_with_command(
            window,
            cx,
            config,
            services,
            None,
            None,
            Some(tab_lineage_id),
            Some(restored_context),
            Some((snapshot, draft)),
            false,
        )
    }

    fn new_with_command(
        window: &mut Window,
        cx: &mut Context<Self>,
        config: AppConfig,
        services: Arc<AppServices>,
        session_command: Option<SessionCommand>,
        workspace_context: Option<WorkspacePaneContext>,
        tab_lineage_id: Option<TabLineageId>,
        restored_context: Option<RestoredSessionContext>,
        archived_state: Option<(ProjectionSnapshot, String)>,
        spawn_session: bool,
    ) -> Self {
        if let Some(context) = workspace_context.as_ref()
            && let Some(path) = context.path_environment.clone()
        {
            services
                .completion
                .refresh_environment_path_cache(context.environment_digest.as_str(), path);
        }
        let session_bootstrap_started_at = Instant::now();
        let session_start_cwd = session_command
            .as_ref()
            .map(|command| command.cwd.clone())
            .or_else(|| {
                archived_state
                    .as_ref()
                    .and_then(|(snapshot, _)| snapshot.cwd.clone())
            })
            .or_else(|| config.shell.initial_cwd.clone())
            .or_else(|| std::env::var_os("NEXUS_INITIAL_CWD").map(PathBuf::from))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));
        let composer = cx.new(|cx| {
            // Keep one native InputState for the lifetime of the pane. AutoGrow measures
            // gpui-component's wrapped visual rows, while Nexus derives AutoGrow's max_rows
            // from half the viewport; cursor/selection/IME/undo/scroll stay editor-owned.
            InputState::new(window, cx)
                .auto_grow(
                    1,
                    composer_auto_grow_max_rows(
                        config.terminal.font_size,
                        config.terminal.line_height,
                        window.viewport_size().height.as_f32(),
                    ),
                )
                .soft_wrap(true)
        });
        let foreground_input_focus = cx.focus_handle();
        let overlay_query = cx.new(|cx| InputState::new(window, cx).placeholder("Filter results"));
        let block_search = cx.new(|cx| InputState::new(window, cx).placeholder("Filter output"));
        let mini_app_launch_args = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Additional arguments (quotes supported)")
                .clean_on_escape()
        });
        let initial_session = SessionId::new();
        let workspace_bootstrap = workspace_context
            .as_ref()
            .and_then(|context| WorkspaceBootstrapRuntime::new(context.startup.clone()));
        let archived_draft = archived_state
            .as_ref()
            .map(|(_, draft)| draft.clone())
            .unwrap_or_default();
        let initial_snapshot = archived_state.as_ref().map_or_else(
            || ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
            |(snapshot, _)| snapshot.clone(),
        );
        let archived_block_ids = initial_snapshot
            .blocks
            .iter()
            .map(|block| block.id)
            .collect::<HashSet<_>>();
        let mut background_completion_attention = BackgroundCompletionAttention::default();
        background_completion_attention.observe(
            true,
            initial_snapshot
                .blocks
                .last()
                .map(|block| (block.id, block.status, block.exit_code)),
        );
        let mut view = Self {
            snapshot: initial_snapshot,
            session_id: initial_session,
            tab_lineage_id: tab_lineage_id.unwrap_or_default(),
            session_start_cwd,
            config: config.clone(),
            services,
            session: None,
            terminal: None,
            terminal_render_active: None,
            pty_resize: None,
            pty_dimensions_state: Arc::new(Mutex::new(None)),
            last_pty_dimensions: None,
            composer: composer.clone(),
            composer_enhanced: false,
            composer_focused: true,
            foreground_input_focus,
            overlay_query: overlay_query.clone(),
            block_search: block_search.clone(),
            controller: ErgonomicsController::new(initial_session),
            overlay: None,
            collapsed: HashSet::new(),
            hidden_blocks: HashSet::new(),
            styled_blocks: HashSet::new(),
            block_syntax_modes: HashMap::new(),
            history_recorded: archived_block_ids.clone(),
            history_completed: archived_block_ids,
            block_search_queries: HashMap::new(),
            block_filter_case_sensitive: HashSet::new(),
            block_filter_regex: HashSet::new(),
            active_search_block: None,
            path_decorations: Vec::new(),
            path_validation_cache: None,
            semantic_snapshot: SemanticDecorationSnapshot {
                generation: 0,
                text: Arc::from(""),
                spans: Vec::new(),
            },
            command_decorations: Vec::new(),
            force_classic: false,
            inline_capture_expanded: false,
            status_message: None,
            restored_context,
            restored_blocks: Vec::new(),
            workspace_search_draft: String::new(),
            workspace_search_cancellation: None,
            workspace_search_matches: Vec::new(),
            mini_app_panel: None,
            mini_app_launch_args: mini_app_launch_args.clone(),
            mini_app_blocks: Vec::new(),
            target_open_generation: 0,
            last_git_cwd: None,
            last_git_refresh_at: None,
            git_request_pending: false,
            git_review_open: false,
            git_review_loading: false,
            git_review_generation: 0,
            git_review_mode: GitDiffMode::AllLocal,
            git_review_layout: GitReviewLayout::Unified,
            git_review_files_visible: true,
            git_review_snapshot: None,
            git_review_error: None,
            git_review_selected_file: 0,
            git_review_file_scroll: ScrollHandle::new(),
            git_review_unified_scroll: ScrollHandle::new(),
            git_review_horizontal_scroll: ScrollHandle::new(),
            git_review_diff_scroll: UniformListScrollHandle::new(),
            git_review_render_rows: Arc::from(Vec::<GitReviewRenderRow>::new()),
            workspace_search_review: None,
            last_catalog_generation: 0,
            last_git_completed_block: None,
            tab_active: true,
            focused_block: None,
            selected_blocks: HashSet::new(),
            block_selection_anchor: None,
            pending_block_click: None,
            pending_timeline_pointer_origin: None,
            timeline_scroll: ScrollHandle::new(),
            timeline_list: ListState::new(
                0,
                ListAlignment::Bottom,
                timeline_overdraw_pixels(config.terminal.font_size, config.terminal.line_height),
            ),
            timeline_virtual_model: Rc::new(RefCell::new(TimelineVirtualModel::default())),
            timeline_viewport_pipeline: Rc::new(RefCell::new(TimelineViewportPipeline::default())),
            performance_metrics: PanePerformanceMetrics::default(),
            render_phase_telemetry: Arc::new(TimelineRenderPhaseTelemetry::default()),
            pending_scroll_to_tail: true,
            pending_submission_scroll_to_tail: false,
            pending_block_footer_reveal: None,
            pending_block_footer_reveal_passes: 0,
            hovered_timeline_block: None,
            hovered_scroll_to_bottom_block: None,
            rich_output_block: None,
            background_completion_attention,
            timeline_selection: None,
            open_block_menu: None,
            hovered_output_target: None,
            clipboard_confirmation: None,
            pending_history_delete: None,
            last_editor_text: String::new(),
            paste_suppressed_until: None,
            history_incognito: false,
            prompt_history_navigation: PromptHistoryNavigation::default(),
            external_prompt_history: Vec::new(),
            programmatic_history_change: false,
            fallback_suggestion_hidden_generation: None,
            next_command_last_triggered_block: None,
            intent_tip_state: IntentTipState::Idle,
            intent_tip_dismissed_until_edit: false,
            intent_tip_cancellation: None,
            intent_tip_task: None,
            online_cactus_state: OnlineCactusState::Idle,
            online_cactus_control: None,
            online_cactus_task: None,
            session_bootstrap_phase: if spawn_session {
                SessionBootstrapPhase::Spawning
            } else {
                SessionBootstrapPhase::Dormant
            },
            session_bootstrap_started_at,
            session_runtime_attached_at: None,
            first_snapshot_received_at: None,
            user_command_submitted: false,
            workspace_context,
            workspace_bootstrap,
            _subscriptions: Vec::new(),
            _tasks: Vec::new(),
        };

        let resize_subscription = cx.observe_window_bounds(window, |_this, window, cx| {
            // The list viewport is finalized during layout, after the platform bounds event.
            // Wait through one complete frame before reading it so an idle shell receives the
            // same stable geometry as a busy shell without falling back to whole-window width.
            cx.on_next_frame(window, |_this, window, cx| {
                cx.on_next_frame(window, |this, window, cx| {
                    this.sync_composer_auto_grow_limit(window, cx);
                    this.sync_pty_dimensions(window, cx);
                });
            });
        });
        view._subscriptions.push(resize_subscription);

        if !archived_draft.is_empty() {
            composer.update(cx, |input, cx| {
                set_input_value(input, &archived_draft, window, cx);
            });
            view.last_editor_text = archived_draft;
        }

        // PTY creation and shell startup may take seconds (slow rc files, SSH setup,
        // security prompts). Keep all of that work off the GPUI constructor path so a
        // newly opened tab paints its native composer immediately. Persisted tabs stay
        // dormant until the user explicitly activates them.
        if spawn_session {
            view.snapshot.interaction_mode = InteractionMode::NativePrompt;
            view.status_message = Some("Connecting to terminal…".to_owned());
            tracing::info!(
                managed_command = session_command.is_some(),
                "terminal bootstrap requested"
            );
            let (spawn_tx, spawn_rx) = flume::bounded(1);
            let spawn_config = config.clone();
            let spawn_thread = std::thread::Builder::new()
                .name("nexus-session-bootstrap".to_owned())
                .spawn(move || {
                    let worker_started_at = Instant::now();
                    let result = match session_command {
                        Some(command) => SessionManager::spawn_command(&spawn_config, command),
                        None => SessionManager::spawn(&spawn_config),
                    }
                    .map_err(|error| error.to_string());
                    tracing::info!(
                        elapsed_ms = worker_started_at.elapsed().as_millis(),
                        success = result.is_ok(),
                        "terminal bootstrap worker completed"
                    );
                    let _ = spawn_tx.send(result);
                });
            match spawn_thread {
                Ok(_) => {
                    let bootstrap_task = cx.spawn_in(window, async move |this, cx| {
                        let result = spawn_rx.recv_async().await;
                        let _ = this.update_in(cx, |this, window, cx| {
                            match result {
                                Ok(Ok(io)) => this.attach_session_io(io, window, cx),
                                Ok(Err(error)) => {
                                    this.status_message = Some(error);
                                    this.snapshot.status = SessionStatus::Failed;
                                    this.session_bootstrap_phase = SessionBootstrapPhase::Failed;
                                }
                                Err(_) => {
                                    this.status_message = Some(
                                        "Session bootstrap channel closed unexpectedly".to_owned(),
                                    );
                                    this.snapshot.status = SessionStatus::Failed;
                                    this.session_bootstrap_phase = SessionBootstrapPhase::Failed;
                                }
                            }
                            cx.notify();
                        });
                    });
                    view._tasks.push(bootstrap_task);
                }
                Err(error) => {
                    view.status_message =
                        Some(format!("failed to start session bootstrap: {error}"));
                    view.snapshot.status = SessionStatus::Failed;
                    view.session_bootstrap_phase = SessionBootstrapPhase::Failed;
                }
            }
        } else {
            view.snapshot.active_block = None;
            view.snapshot.status = SessionStatus::Exited;
            view.snapshot.interaction_mode = InteractionMode::NativePrompt;
            view.status_message = Some("Restored history".to_owned());
        }

        Self::subscribe_composer(&composer, window, cx);

        cx.subscribe_in(
            &overlay_query,
            window,
            |this, state, event, window, cx| match event {
                InputEvent::Change => {
                    let query = state.read(cx).value().to_string();
                    this.overlay_query_changed(query, window, cx);
                }
                InputEvent::PressEnter { secondary: false } => {
                    this.accept_picker(&PickerAccept, window, cx);
                }
                InputEvent::Blur
                | InputEvent::Focus
                | InputEvent::PressEnter { secondary: true } => {}
            },
        )
        .detach();

        cx.subscribe_in(
            &block_search,
            window,
            |this, state, event, window, cx| match event {
                InputEvent::Change => {
                    if let Some(block_id) = this.active_search_block {
                        let query = state.read(cx).value().to_string();
                        if query.trim().is_empty() {
                            this.block_search_queries.remove(&block_id);
                        } else {
                            this.block_search_queries.insert(block_id, query);
                        }
                        this.timeline_selection = None;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { secondary: false } => {
                    this.active_search_block = None;
                    this.restore_prompt_focus_after_timeline_interaction(window, cx);
                    cx.notify();
                }
                InputEvent::Blur
                | InputEvent::Focus
                | InputEvent::PressEnter { secondary: true } => {}
            },
        )
        .detach();

        if view.workspace_bootstrap.is_some() {
            let timeout_task = cx.spawn_in(window, async move |this, cx| {
                loop {
                    Timer::after(Duration::from_millis(250)).await;
                    let keep_running = this
                        .update_in(cx, |this, _, cx| {
                            this.reconcile_workspace_bootstrap(cx);
                            this.workspace_bootstrap
                                .as_ref()
                                .is_some_and(WorkspaceBootstrapRuntime::is_running)
                        })
                        .unwrap_or(false);
                    if !keep_running {
                        break;
                    }
                }
            });
            view._tasks.push(timeout_task);
        }
        view.prefetch_shell_history(window, cx);
        view
    }

    fn subscribe_composer(
        composer: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(
            composer,
            window,
            |this, state, event, window, cx| match event {
                InputEvent::Change => {
                    // Keep the host geometry and gpui-component AutoGrow state symmetric on both
                    // growth and shrink. Upstream normally updates AutoGrow during text replacement,
                    // but an explicit reconciliation here also covers programmatic/IME paths and
                    // makes clearing a wrapped draft deterministically collapse back to one row.
                    state.update(cx, |input, cx| input.nexus_reconcile_auto_grow_rows(cx));
                    let new_text = state.read(cx).value().to_string();
                    this.invalidate_intent_tip(IntentTipSuppressReason::Stale);
                    let previous_text = this.last_editor_text.clone();
                    this.timeline_selection = None;
                    this.focused_block = None;
                    this.open_block_menu = None;
                    let active_composer_overlay = this
                        .overlay
                        .as_ref()
                        .map(|overlay| overlay.picker.kind)
                        .filter(|kind| {
                            matches!(
                                kind,
                                OverlayKind::History
                                    | OverlayKind::WorkspaceSearch
                                    | OverlayKind::Commands
                                    | OverlayKind::Skills
                            )
                        });
                    if active_composer_overlay.is_some()
                        && is_overlay_enter_artifact(&previous_text, &new_text)
                    {
                        // Some GPUI/IME paths deliver the InputState change before the
                        // PressEnter event. Keep the existing ranked selection intact;
                        // PressEnter repairs the transient LF and accepts that selection.
                        return;
                    }
                    // This InputEvent::Change is the sole re-arm boundary after Escape. Merely
                    // focusing the composer or refreshing diagnostics for the same text must not
                    // allow the dismissed tip to reappear.
                    this.intent_tip_dismissed_until_edit = false;
                    let programmatic_change = this.programmatic_history_change;
                    if programmatic_change {
                        this.programmatic_history_change = false;
                    } else {
                        this.reset_prompt_history_navigation();
                    }
                    let delta = new_text.len().abs_diff(this.last_editor_text.len());
                    if delta >= 32 || (delta > 1 && new_text.contains('\n')) {
                        this.paste_suppressed_until =
                            Some(Instant::now() + Duration::from_millis(180));
                    }
                    this.last_editor_text.clone_from(&new_text);
                    // InputState::set_value emits Change synchronously while a programmatic
                    // history replacement is still restoring its frozen caret. Do not classify,
                    // refresh overlays or schedule tips from that intermediate cursor. The caller
                    // publishes exactly once after set_input_value_with_cursor completes.
                    if programmatic_change {
                        cx.notify();
                        return;
                    }

                    this.update_editor_snapshot(window, cx);
                    match active_composer_overlay {
                        Some(OverlayKind::History) => {
                            this.refresh_history(new_text, window, cx);
                        }
                        Some(OverlayKind::WorkspaceSearch) => {
                            this.refresh_workspace_search(new_text, window, cx);
                        }
                        Some(OverlayKind::Commands) => {
                            if internal_command_query(&new_text).is_some() {
                                this.refresh_internal_commands(&new_text, cx);
                            } else if new_text.starts_with("/skill ") {
                                this.overlay.take();
                                this.open_skills_from_composer(window, cx);
                            } else {
                                this.close_overlay(false, window, cx);
                            }
                        }
                        Some(OverlayKind::Skills) => {
                            if new_text == "/skill" {
                                this.close_overlay(false, window, cx);
                            } else if new_text.starts_with("/skill ") {
                                this.refresh_skills(&new_text, cx);
                            } else {
                                this.close_overlay(false, window, cx);
                            }
                        }
                        _ => {
                            if new_text.starts_with("/skill ")
                                && !previous_text.starts_with("/skill ")
                            {
                                this.open_skills_from_composer(window, cx);
                            } else if internal_command_query(&new_text).is_some()
                                && internal_command_query(&previous_text).is_none()
                            {
                                this.open_internal_commands(window, cx);
                            }
                        }
                    }
                    this.schedule_intent_tip(IntentTipInvocation::Automatic, window, cx);
                    cx.notify();
                }
                InputEvent::Focus => {
                    this.composer_focused = true;
                    // Programmatic focus restoration after interacting with terminal output must
                    // not destroy an active transcript selection. Clicking the composer surface
                    // itself still clears selection explicitly.
                    this.focused_block = None;
                    this.open_block_menu = None;
                    this.request_git_refresh(window, cx);
                    // Automatic Cactus tips are input-driven. Merely refocusing a draft must not
                    // resurrect or recompute a suggestion; explicit RequestIntentTip remains available.
                    cx.notify();
                }
                InputEvent::PressEnter { secondary: false } => {
                    // The composer capture handler normally consumes plain Enter before the
                    // multi-line InputState sees it. Keep this recovery path for IME/platform
                    // dispatches that reach InputState directly: remove only the newline that
                    // InputState just inserted, then preserve the terminal contract that Enter
                    // submits while Shift+Enter edits a multi-line draft.
                    let (value, cursor) = {
                        let input = state.read(cx);
                        (input.value().to_string(), input.cursor_position())
                    };
                    let repaired = remove_inserted_newline_before_cursor(&value, cursor);
                    if this.overlay.is_some() {
                        this.programmatic_history_change = true;
                    }
                    state.update(cx, |input, cx| {
                        set_input_value(input, &repaired, window, cx);
                    });
                    this.last_editor_text = repaired;
                    this.update_editor_snapshot(window, cx);
                    if this.overlay.is_some() {
                        this.accept_picker(&PickerAccept, window, cx);
                    } else {
                        this.submit_prompt(&SubmitPrompt, window, cx);
                    }
                }
                InputEvent::PressEnter { secondary: true } => {
                    // Secondary Enter is the framework fallback for Shift+Enter. The
                    // capture handler normally consumes the physical key event first;
                    // this path covers IME and platform dispatches that bypass it.
                    this.insert_composer_newline(window, cx);
                }
                InputEvent::Blur => {
                    this.composer_focused = false;
                    this.invalidate_intent_tip(IntentTipSuppressReason::Overlay);
                }
            },
        )
        .detach();
    }

    fn enhance_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.composer_enhanced {
            return;
        }

        // Semantic foreground now paints through the maintained custom-range seam in the same
        // InputState renderer, so switching the live editor into CodeEditor mode is unnecessary.
        // Keep AutoGrow as the sole editor for the entire pane lifetime: it derives rows from the
        // native TextWrapper (including soft wraps), preserves IME/selection/undo state, and avoids
        // CodeEditor's deliberate bottom scroll margin.
        self.composer_enhanced = true;
        self.update_editor_snapshot(window, cx);
        if !self.composer.read(cx).value().trim().is_empty() {
            self.schedule_intent_tip(IntentTipInvocation::Automatic, window, cx);
        }
        self.route_focus(self.effective_mode(), window, cx);
    }

    fn sync_pty_dimensions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.effective_mode();
        let capture_visible = self.tab_active
            && (matches!(
                mode,
                InteractionMode::ClassicTerminalFallback | InteractionMode::AlternateScreenCapture
            ) || inline_capture_visible_for(
                mode,
                self.inline_capture_expanded,
                &self.snapshot.pane_kind,
            ));
        if let Some(render_active) = self.terminal_render_active.as_ref() {
            render_active.store(capture_visible, Ordering::Release);
        }
        // TerminalView's capture callback runs inside its own entity render, so it cannot mutate
        // PaneView directly. Pull the latest issued PTY winsize into the pane before deciding which
        // surface owns geometry. This is also what makes capture -> block transitions resize back
        // even when the new block dimensions equal the block dimensions from before the capture.
        if let Some(dimensions) = *self.pty_dimensions_state.lock() {
            self.last_pty_dimensions = Some(dimensions);
        }
        if capture_visible {
            // TerminalView owns the geometry for real grid/capture surfaces. Sending a second,
            // independently estimated resize from the block view causes resize oscillation.
            return;
        }
        let Some(resize) = self.pty_resize.as_ref() else {
            return;
        };

        let viewport = self.timeline_list.viewport_bounds().size;
        if viewport.width <= px(1.0) || viewport.height <= px(1.0) {
            // Wait for GPUI to measure the actual timeline viewport. The session's startup
            // dimensions remain in force for this first frame; using the whole window here
            // would include title/composer/sidebar chrome and create a visible resize oscillation.
            return;
        }
        // Header/output use px_2 + px_3 on each side: 20 px per edge, 40 px total.
        let horizontal_inset = px(40.0);
        let vertical_inset = px(8.0);
        let usable_width = if viewport.width > horizontal_inset {
            viewport.width - horizontal_inset
        } else {
            px(160.0)
        };
        let usable_height = if viewport.height > vertical_inset {
            viewport.height - vertical_inset
        } else {
            px(80.0)
        };
        let measured_cell_width = single_line_text_width(
            "M",
            self.config
                .terminal
                .resolved_font_family()
                .to_owned()
                .into(),
            self.config.terminal.font_size,
            window,
        );
        let cell_width = if measured_cell_width > px(1.0) {
            measured_cell_width
        } else {
            px((self.config.terminal.font_size * 0.60).max(5.0))
        };
        let cell_height =
            px((self.config.terminal.font_size * self.config.terminal.line_height).max(8.0));
        let dimensions = TerminalDimensions {
            cols: ((usable_width / cell_width).floor() as usize).clamp(20, u16::MAX as usize)
                as u16,
            rows: ((usable_height / cell_height).floor() as usize).clamp(4, u16::MAX as usize)
                as u16,
            pixel_width: ((usable_width / px(1.0)).round() as usize).clamp(1, u16::MAX as usize)
                as u16,
            pixel_height: ((usable_height / px(1.0)).round() as usize).clamp(1, u16::MAX as usize)
                as u16,
        };
        let tracked_pty_dimensions = *self.pty_dimensions_state.lock();
        if tracked_pty_dimensions != Some(dimensions) {
            tracing::debug!(
                cols = dimensions.cols,
                rows = dimensions.rows,
                pixel_width = dimensions.pixel_width,
                pixel_height = dimensions.pixel_height,
                "resizing PTY from measured timeline viewport"
            );
            resize.resize(dimensions);
            *self.pty_dimensions_state.lock() = Some(dimensions);
        }
        self.last_pty_dimensions = Some(dimensions);

        // TerminalView remains the lossless terminal-state mirror while semantic blocks own the
        // visible surface. Keep that hidden grid on the exact block-mode PTY rows/columns. If the
        // mirror is left stale, a later alternate-screen takeover can measure a capture canvas
        // that happens to match the stale grid; gpui-terminal then sees no internal size change
        // and suppresses its PTY resize callback, leaving Vim/tmux with the old winsize.
        // TerminalView::resize() changes only its mirror grid and does not invoke the PTY callback,
        // so block mode keeps one resize owner. Once capture is visible, the early return above
        // makes TerminalView's measured canvas the sole PTY geometry owner again.
        if let Some(terminal) = self.terminal.clone() {
            let (terminal_cols, terminal_rows) = terminal.read(cx).dimensions();
            if terminal_grid_needs_sync(terminal_cols, terminal_rows, dimensions) {
                terminal.update(cx, |terminal, _| {
                    terminal.resize(usize::from(dimensions.cols), usize::from(dimensions.rows));
                });
                tracing::debug!(
                    cols = dimensions.cols,
                    rows = dimensions.rows,
                    "synchronized hidden TerminalView grid with block-mode PTY geometry"
                );
            }
        }
    }

    fn attach_session_io(&mut self, io: SessionIo, window: &mut Window, cx: &mut Context<Self>) {
        let SessionIo {
            session_id,
            pane_id,
            bootstrap_elapsed,
            reader,
            terminal_render_active,
            writer,
            snapshots,
            events,
            handle,
            resize,
        } = io;
        self.session_id = session_id;
        self.controller = ErgonomicsController::new(session_id);
        self.snapshot = ProjectionSnapshot::empty(pane_id);
        self.snapshot.interaction_mode = InteractionMode::NativePrompt;
        if !self.restored_blocks.is_empty() {
            self.snapshot.blocks.clone_from(&self.restored_blocks);
            self.snapshot.cwd = Some(self.session_start_cwd.clone());
        }
        self.session = Some(handle.clone());
        self.terminal_render_active = Some(terminal_render_active);
        self.pty_resize = Some(resize.clone());
        *self.pty_dimensions_state.lock() = None;
        self.last_pty_dimensions = None;
        let attached_at = Instant::now();
        let ui_elapsed = self.session_bootstrap_started_at.elapsed();
        self.session_bootstrap_phase = SessionBootstrapPhase::Attaching;
        self.session_runtime_attached_at = Some(attached_at);
        tracing::info!(
            %session_id,
            backend_ms = bootstrap_elapsed.as_millis(),
            ui_elapsed_ms = ui_elapsed.as_millis(),
            overhead_ms = ui_elapsed.saturating_sub(bootstrap_elapsed).as_millis(),
            "attached terminal runtime to pane"
        );

        // Keep the first-paint textarea active while the terminal widget attaches.
        // Tree-sitter enhancement is deferred until a verified native prompt arrives,
        // so neither PTY attachment nor the initial shell handshake can stall tab UX.

        let terminal_config = GpuiTerminalConfig {
            font_family: self
                .config
                .terminal
                .resolved_font_family()
                .to_owned()
                .into(),
            font_size: px(self.config.terminal.font_size),
            cols: 120,
            rows: 36,
            scrollback: self.config.terminal.effective_scrollback_lines(),
            line_height_multiplier: self.config.terminal.line_height,
            padding: Edges {
                top: px(8.0),
                right: px(12.0),
                bottom: px(8.0),
                left: px(12.0),
            },
            colors: terminal_palette(),
        };
        let interrupt_session = handle.clone();
        let terminal_resize = resize.clone();
        let terminal_dimensions_state = self.pty_dimensions_state.clone();
        let terminal = cx.new(|cx| {
            TerminalView::new(
                writer,
                Box::new(IpSemanticColorReader::new(reader)),
                terminal_config,
                cx,
            )
            .with_resize_callback(move |cols, rows| {
                let dimensions = TerminalDimensions {
                    cols: cols.min(u16::MAX as usize) as u16,
                    rows: rows.min(u16::MAX as usize) as u16,
                    pixel_width: 0,
                    pixel_height: 0,
                };
                terminal_resize.resize(dimensions);
                *terminal_dimensions_state.lock() = Some(dimensions);
            })
            .with_key_handler(move |event| {
                if event.keystroke.modifiers.control
                    && (event.keystroke.key == "c" || event.keystroke.key == "C")
                {
                    let _ = interrupt_session.interrupt();
                    return true;
                }
                false
            })
            .with_exit_callback(|_, _| {})
        });
        self.terminal = Some(terminal);

        let snapshot_task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(snapshot) = snapshots.recv_async().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        let old_mode = this.effective_mode();
                        let old_foreground_input_active =
                            this.foreground_input_active_for_mode(old_mode);
                        let old_session_status = this.snapshot.status;
                        let old_active_block = this.snapshot.active_block;
                        let old_block_count = this.snapshot.blocks.len();
                        let old_last_block_state = this
                            .snapshot
                            .blocks
                            .last()
                            .map(|block| (block.id, block.status, block.exit_code));
                        let old_catalog_generation =
                            this.snapshot.shell_integration.catalog_generation;
                        let old_clipboard_request_id =
                            this.snapshot.clipboard_request.as_ref().map(|request| request.id);
                        let old_cwd = this.snapshot.cwd.clone();
                        let old_cwd_is_remote = this.snapshot.cwd_is_remote;
                        let was_near_tail = this.pending_scroll_to_tail || this.timeline_at_tail();
                        let old_tail = this.snapshot.blocks.last().map(|block| {
                            (block.id, block.effective_output_total_lines())
                        });
                        let mut snapshot = snapshot;
                        if snapshot.visual_epoch != this.snapshot.visual_epoch {
                            for block in &mut this.restored_blocks {
                                block.flags.removed_from_timeline = true;
                            }
                            for block in &mut this.mini_app_blocks {
                                block.flags.removed_from_timeline = true;
                            }
                        }
                        if !this.restored_blocks.is_empty() || !this.mini_app_blocks.is_empty() {
                            let mut blocks = Vec::with_capacity(
                                this
                                    .restored_blocks
                                    .len()
                                    .saturating_add(snapshot.blocks.len())
                                    .saturating_add(this.mini_app_blocks.len()),
                            );
                            blocks.extend(this.restored_blocks.iter().cloned());
                            blocks.extend(snapshot.blocks);
                            blocks.extend(this.mini_app_blocks.iter().cloned());
                            blocks.sort_by(|left, right| left.created_at.cmp(&right.created_at));
                            blocks.dedup_by_key(|block| block.id);
                            snapshot.blocks = blocks;
                        }
                        this.snapshot = snapshot;
                        // Running-output snapshots are ordered deltas. Merge every publication
                        // into the persistent virtual model before deciding whether GPUI needs a
                        // frame. This is the same lossless/coalesced split used by mature terminal
                        // renderers: transport updates are never dropped, but an erase/partial
                        // redraw that iteration 68 deliberately quarantines must not repaint an
                        // unchanged presentation.
                        let presentation_changed = this.sync_timeline_virtual_model();
                        if this.first_snapshot_received_at.is_none() {
                            this.first_snapshot_received_at = Some(Instant::now());
                            tracing::info!(
                                %this.session_id,
                                elapsed_ms = this.session_bootstrap_started_at.elapsed().as_millis(),
                                attached_ms = this
                                    .session_runtime_attached_at
                                    .map_or(0, |attached| attached.elapsed().as_millis()),
                                "received first terminal snapshot"
                            );
                        }
                        let next_bootstrap_phase = bootstrap_phase_for_snapshot(
                            &this.snapshot.pane_kind,
                            this.snapshot.status,
                            this.snapshot.interaction_mode,
                        );
                        let previous_bootstrap_phase = this.session_bootstrap_phase;
                        this.session_bootstrap_phase = stabilized_bootstrap_phase(
                            previous_bootstrap_phase,
                            next_bootstrap_phase,
                            this.user_command_submitted,
                        );
                        if this.session_bootstrap_phase != previous_bootstrap_phase {
                            tracing::info!(
                                %this.session_id,
                                previous = ?previous_bootstrap_phase,
                                next = ?this.session_bootstrap_phase,
                                elapsed_ms = this.session_bootstrap_started_at.elapsed().as_millis(),
                                status = ?this.snapshot.status,
                                interaction_mode = ?this.snapshot.interaction_mode,
                                "terminal bootstrap phase changed"
                            );
                        }
                        if matches!(
                            this.snapshot.interaction_mode,
                            InteractionMode::NativePrompt
                        ) && matches!(this.session_bootstrap_phase, SessionBootstrapPhase::Ready)
                        {
                            // The lightweight editor has already been visible throughout startup.
                            // Add syntax highlighting only after the trusted prompt is ready.
                            this.enhance_composer(window, cx);
                        }
                        let new_tail = this.snapshot.blocks.last().map(|block| {
                            (block.id, block.effective_output_total_lines())
                        });
                        if this.pending_scroll_to_tail || (was_near_tail && old_tail != new_tail) {
                            // The concrete final-child request is issued from render_timeline,
                            // after the materialized child list for this snapshot is known.
                            // Keeping this as state avoids using geometry from the previous frame.
                            this.pending_scroll_to_tail = true;
                        }
                        if matches!(this.snapshot.status, SessionStatus::Ready)
                            && this.status_message.as_deref().is_some_and(|message| {
                                message == "Connecting to terminal…"
                                    || message == "Warming up terminal…"
                                    || message == "PTY connected · starting shell…"
                            })
                        {
                            this.status_message = None;
                        }
                        let new_mode = this.effective_mode();
                        let new_foreground_input_active =
                            this.foreground_input_active_for_mode(new_mode);
                        let mode_changed = old_mode != new_mode;
                        let foreground_owner_changed =
                            old_foreground_input_active != new_foreground_input_active;
                        if mode_changed {
                            this.close_overlay(false, window, cx);
                            this.controller.transition(ErgonomicsMode::from_interaction(
                                new_mode,
                                !this.composer.read(cx).value().is_empty(),
                            ));
                        }
                        if foreground_owner_changed {
                            if new_foreground_input_active {
                                this.prepare_running_command_surface(window, cx);
                            } else {
                                this.inline_capture_expanded = false;
                            }
                        }
                        if mode_changed || foreground_owner_changed {
                            this.route_focus(new_mode, window, cx);
                        }
                        let new_last_block_state = this
                            .snapshot
                            .blocks
                            .last()
                            .map(|block| (block.id, block.status, block.exit_code));
                        this.background_completion_attention
                            .observe(this.tab_active, new_last_block_state);
                        let block_structure_changed =
                            old_block_count != this.snapshot.blocks.len();
                        let last_block_state_changed =
                            old_last_block_state != new_last_block_state;
                        let block_lifecycle_changed =
                            old_session_status != this.snapshot.status
                                || old_active_block != this.snapshot.active_block
                                || block_structure_changed
                                || last_block_state_changed;
                        let lifecycle_changed = block_lifecycle_changed
                            || previous_bootstrap_phase != this.session_bootstrap_phase
                            || mode_changed
                            || foreground_owner_changed;
                        let semantic_refresh = snapshot_semantic_refreshes(
                            lifecycle_changed,
                            block_lifecycle_changed,
                            old_cwd.as_ref() != this.snapshot.cwd.as_ref()
                                || old_cwd_is_remote != this.snapshot.cwd_is_remote,
                            old_catalog_generation
                                != this.snapshot.shell_integration.catalog_generation,
                            old_clipboard_request_id
                                != this.snapshot.clipboard_request.as_ref().map(|request| request.id),
                        );
                        // PTY output bytes change the virtual transcript, not shell history,
                        // workspace startup, completion catalogs or Git state. Keep these semantic
                        // services off the high-frequency running-output path; each remains driven
                        // by the lifecycle or metadata transition that can actually affect it.
                        if semantic_refresh.clipboard {
                            this.handle_clipboard_request(cx);
                        }
                        if semantic_refresh.history {
                            this.reconcile_history();
                            this.maybe_trigger_next_command_prediction(window, cx);
                        }
                        if semantic_refresh.workspace_bootstrap {
                            this.reconcile_workspace_bootstrap(cx);
                        }
                        if semantic_refresh.shell_catalog {
                            this.refresh_shell_catalog(window, cx);
                        }
                        if semantic_refresh.git {
                            this.request_git_refresh(window, cx);
                        }
                        // When the viewport is above the live tail, incoming progress updates are
                        // merged into the lossless virtual model but do not repaint an occluded
                        // bottom row. Scrolling itself will render the latest model, while command
                        // lifecycle changes still wake the pane immediately.
                        let repaint = snapshot_repaint_required(
                            was_near_tail,
                            this.pending_scroll_to_tail,
                            lifecycle_changed,
                            semantic_refresh.any(),
                            presentation_changed,
                            this.timeline_selection.is_some(),
                            this.active_search_block.is_some(),
                        );
                        this.performance_metrics.record_snapshot_update(
                            repaint,
                            semantic_refresh.any(),
                            presentation_changed,
                        );
                        if repaint {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self._tasks.push(snapshot_task);

        let event_task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv_async().await {
                if this
                    .update_in(cx, |this, _window, cx| {
                        this.handle_session_event(event);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self._tasks.push(event_task);
        self.session_bootstrap_phase = SessionBootstrapPhase::WaitingForPrompt;
        self.status_message = Some("PTY connected · starting shell…".to_owned());
        self.update_editor_snapshot(window, cx);
        self.route_focus(self.effective_mode(), window, cx);
        handle.request_snapshot();
    }

    fn reconcile_workspace_bootstrap(&mut self, cx: &mut Context<Self>) {
        let interaction_mode = self.effective_mode();
        let can_submit = matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready)
            && matches!(interaction_mode, InteractionMode::NativePrompt);
        let Some(runtime) = self.workspace_bootstrap.as_mut() else {
            return;
        };
        if !runtime.is_running() {
            return;
        }
        if matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Failed) {
            runtime.failed =
                Some("Workspace startup was not run because the shell session failed".to_owned());
            self.status_message.clone_from(&runtime.failed);
            cx.notify();
            return;
        }
        if matches!(
            self.session_bootstrap_phase,
            SessionBootstrapPhase::ClassicFallbackReady
        ) || (matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready)
            && matches!(interaction_mode, InteractionMode::ClassicTerminalFallback))
        {
            runtime.failed = Some(
                "Workspace startup is pending because verified shell integration is unavailable; run the steps manually or enable integration"
                    .to_owned(),
            );
            self.status_message.clone_from(&runtime.failed);
            cx.notify();
            return;
        }

        if let Some(active_index) = runtime.active_step {
            if runtime.active_block.is_none() {
                runtime.active_block = self
                    .snapshot
                    .blocks
                    .iter()
                    .rev()
                    .find(|block| {
                        block.source == CommandSource::WorkspaceBootstrap
                            && !runtime.completed_blocks.contains(&block.id)
                    })
                    .map(|block| block.id);
            }
            if let Some(block_id) = runtime.active_block
                && let Some(block) = self
                    .snapshot
                    .blocks
                    .iter()
                    .find(|block| block.id == block_id)
            {
                if block.is_running() {
                    if let Some(submitted_at) = runtime.submitted_at
                        && let Some(step) = runtime.steps.get(active_index)
                        && submitted_at.elapsed() >= step.timeout
                    {
                        if let Some(session) = &self.session {
                            let _ = session.interrupt();
                        }
                        runtime.failed = Some(format!(
                            "Workspace startup step '{}' timed out after {} seconds",
                            step.label,
                            step.timeout.as_secs()
                        ));
                        self.status_message.clone_from(&runtime.failed);
                    }
                    return;
                }

                runtime.completed_blocks.insert(block_id);
                let step = runtime.steps.get(active_index).cloned();
                runtime.active_step = None;
                runtime.active_block = None;
                runtime.submitted_at = None;
                let succeeded = block.exit_code.unwrap_or(1) == 0;
                if !succeeded {
                    let Some(step) = step else {
                        runtime.failed =
                            Some("Workspace startup state became inconsistent".to_owned());
                        self.status_message.clone_from(&runtime.failed);
                        return;
                    };
                    match step.failure {
                        StartupFailurePolicy::Continue => {
                            self.status_message = Some(format!(
                                "Workspace startup step '{}' failed; continuing by policy",
                                step.label
                            ));
                        }
                        StartupFailurePolicy::Stop | StartupFailurePolicy::Ask => {
                            runtime.failed = Some(format!(
                                "Workspace startup stopped after '{}' (exit {})",
                                step.label,
                                block.exit_code.unwrap_or(-1)
                            ));
                            self.status_message.clone_from(&runtime.failed);
                            return;
                        }
                    }
                }
                runtime.next_step = active_index.saturating_add(1);
            }
        }

        if runtime.active_step.is_some() {
            return;
        }
        if runtime.next_step >= runtime.steps.len() {
            runtime.completed = true;
            self.status_message = Some("Workspace is ready".to_owned());
            cx.notify();
            return;
        }
        if !can_submit {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        let index = runtime.next_step;
        let Some(step) = runtime.steps.get(index) else {
            runtime.failed = Some("Workspace startup plan is invalid".to_owned());
            self.status_message.clone_from(&runtime.failed);
            return;
        };
        match session.queue_submit_with_source(&step.command, CommandSource::WorkspaceBootstrap) {
            Ok(()) => {
                runtime.active_step = Some(index);
                runtime.submitted_at = Some(Instant::now());
                self.status_message = Some(format!("Workspace startup: {}", step.label));
                self.pending_scroll_to_tail = true;
            }
            Err(error) => {
                runtime.failed = Some(format!(
                    "Could not submit workspace startup step '{}': {error}",
                    step.label
                ));
                self.status_message.clone_from(&runtime.failed);
            }
        }
        cx.notify();
    }

    #[must_use]
    pub const fn session_id(&self) -> SessionId {
        self.session_id
    }

    #[must_use]
    pub const fn tab_lineage_id(&self) -> TabLineageId {
        self.tab_lineage_id
    }

    #[must_use]
    pub fn pane_kind(&self) -> PaneKind {
        self.snapshot.pane_kind.clone()
    }

    #[must_use]
    pub fn alternate_screen_capture_active(&self) -> bool {
        matches!(
            self.effective_mode(),
            InteractionMode::AlternateScreenCapture
        )
    }

    #[must_use]
    pub fn current_cwd(&self) -> PathBuf {
        self.effective_cwd().to_path_buf()
    }

    #[must_use]
    pub fn completed_command_count(&self) -> usize {
        self.snapshot
            .blocks
            .iter()
            .filter(|block| !block.is_running())
            .count()
    }

    #[must_use]
    pub fn context_snapshot(&self) -> ActiveContextSnapshot {
        let last_completed = self
            .snapshot
            .blocks
            .iter()
            .rev()
            .find(|block| !block.is_running());
        ActiveContextSnapshot {
            session_id: Some(self.session_id),
            tab_lineage_id: Some(self.tab_lineage_id),
            workspace_id: self
                .workspace_context
                .as_ref()
                .map(|context| context.workspace_id.to_string()),
            workspace_name: self
                .workspace_context
                .as_ref()
                .map(|context| context.workspace_name.clone()),
            workspace_root: self
                .workspace_context
                .as_ref()
                .map(|context| context.workspace_root.clone())
                .or_else(|| self.controller.git_context.repository_root.clone()),
            cwd: Some(self.effective_cwd().to_path_buf()),
            pane_kind: Some(self.snapshot.pane_kind.clone()),
            shell_family: Some(self.shell_family().as_str().to_owned()),
            terminal_mode: Some(format!("{:?}", self.effective_mode()).to_lowercase()),
            last_command: None,
            last_exit_code: last_completed.and_then(|block| block.exit_code),
            last_failure_summary: None,
            generation: self.snapshot.generation,
        }
    }

    #[must_use]
    pub fn project_workspace_id(&self) -> Option<nexus_project_workspace::ProjectWorkspaceId> {
        self.workspace_context
            .as_ref()
            .map(|context| context.workspace_id)
    }

    #[must_use]
    pub fn project_workspace_root(&self) -> Option<&Path> {
        self.workspace_context
            .as_ref()
            .map(|context| context.workspace_root.as_path())
    }

    #[must_use]
    pub fn title(&self) -> String {
        if let Some(context) = &self.workspace_context {
            return context.workspace_name.clone();
        }
        self.snapshot
            .title
            .clone()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                self.effective_cwd()
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| "shell".to_owned())
    }

    #[must_use]
    pub fn tab_directory_name(&self) -> String {
        self.effective_cwd()
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|value| !value.trim().is_empty())
            .map_or_else(|| self.title(), ToOwned::to_owned)
    }

    #[must_use]
    pub fn active_command_name(&self) -> Option<String> {
        self.snapshot
            .blocks
            .iter()
            .rev()
            .find(|block| block.is_running())
            .and_then(|block| command_display_name(&block.command))
    }

    #[must_use]
    pub fn status(&self) -> SessionStatus {
        self.snapshot.status
    }

    #[must_use]
    pub fn is_dormant(&self) -> bool {
        matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Dormant)
    }

    #[must_use]
    pub fn snapshot_generation(&self) -> u64 {
        self.snapshot.generation
    }

    /// A stable, low-cost revision for session-topology persistence.
    ///
    /// Live PTY snapshots advance for every repaint. Persisting on that counter
    /// would clone and write the full archive while a command is streaming. This
    /// revision changes only when user-visible restorable state changes.
    #[must_use]
    pub fn persistence_generation(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.effective_cwd().hash(&mut hasher);
        self.snapshot.title.hash(&mut hasher);
        std::mem::discriminant(&self.snapshot.status).hash(&mut hasher);
        for block in self.snapshot.blocks.iter().rev().take(500) {
            block.id.hash(&mut hasher);
            block.command.hash(&mut hasher);
            std::mem::discriminant(&block.status).hash(&mut hasher);
            block.exit_code.hash(&mut hasher);
            block.duration_ms.hash(&mut hasher);
            if !block.is_running() {
                block
                    .plain_output_cache
                    .as_ref()
                    .map_or(block.output.len(), String::len)
                    .hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    #[must_use]
    pub fn draft_text(&self, cx: &gpui::App) -> String {
        self.composer.read(cx).value().to_string()
    }

    #[must_use]
    pub fn persisted_snapshot(
        &self,
        max_blocks: usize,
        max_output_bytes: usize,
    ) -> ProjectionSnapshot {
        let mut snapshot = self.snapshot.clone();
        if snapshot.active_block.is_some() {
            let model = self.timeline_virtual_model.borrow();
            let accumulated = model
                .blocks
                .iter()
                .map(|block| {
                    (
                        block.record.id,
                        (
                            block.output.to_arc(),
                            block.output_start_line,
                            block.output_total_lines,
                        ),
                    )
                })
                .collect::<HashMap<_, _>>();
            drop(model);
            for block in &mut snapshot.blocks {
                if let Some((output, output_start_line, output_total_lines)) =
                    accumulated.get(&block.id)
                {
                    block.output = Arc::clone(output);
                    block.output_start_line = *output_start_line;
                    block.output_total_lines = *output_total_lines;
                    block.plain_output_cache = None;
                }
            }
        }
        snapshot.active_block = None;
        snapshot.status = SessionStatus::Exited;
        snapshot.interaction_mode = InteractionMode::NativePrompt;
        if snapshot.blocks.len() > max_blocks {
            let keep_from = snapshot.blocks.len().saturating_sub(max_blocks);
            snapshot.blocks.drain(..keep_from);
        }
        let mut remaining = max_output_bytes;
        for block in snapshot.blocks.iter_mut().rev() {
            if block.is_running() {
                block.status = BlockStatus::Interrupted;
                block.flags.interrupted = true;
                block.flags.metadata_unreliable = true;
                block
                    .diagnostics
                    .push("The application closed before this command completed".to_owned());
            }
            let bytes = block
                .plain_output_cache
                .as_ref()
                .map_or_else(|| block.plain_output().len(), |value| value.len());
            if bytes <= remaining {
                remaining = remaining.saturating_sub(bytes);
            } else {
                block.output = Arc::new(Vec::new());
                block.output_start_line = block.output_total_lines;
                block.plain_output_cache = None;
                block.flags.output_truncated_before = true;
                remaining = 0;
            }
        }
        snapshot
    }

    pub fn seed_restored_snapshot(
        &mut self,
        snapshot: ProjectionSnapshot,
        draft: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.restored_blocks.clone_from(&snapshot.blocks);
        if self.snapshot.blocks.is_empty() {
            self.snapshot.blocks.clone_from(&snapshot.blocks);
            self.snapshot
                .startup_lines
                .clone_from(&snapshot.startup_lines);
            self.snapshot.cwd = snapshot
                .cwd
                .clone()
                .or_else(|| Some(self.session_start_cwd.clone()));
            self.snapshot.cwd_is_remote = snapshot.cwd_is_remote;
            self.snapshot
                .shell_integration
                .clone_from(&snapshot.shell_integration);
        }
        self.history_recorded
            .extend(self.restored_blocks.iter().map(|block| block.id));
        self.history_completed
            .extend(self.restored_blocks.iter().map(|block| block.id));
        if !draft.is_empty() {
            self.composer.update(cx, |input, cx| {
                set_input_value(input, &draft, window, cx);
            });
            self.last_editor_text = draft;
            self.update_editor_snapshot(window, cx);
        }
    }

    #[must_use]
    pub fn has_running_job(&self) -> bool {
        self.snapshot.blocks.iter().any(BlockRecord::is_running)
    }

    /// Mascot activity represents a real command, not the lifetime of an SSH client.
    /// Classic SSH has no trustworthy block lifecycle, while Enhanced SSH does.
    #[must_use]
    pub fn mascot_active_job(&self) -> bool {
        match &self.snapshot.pane_kind {
            PaneKind::LocalShell => self.has_running_job(),
            PaneKind::Ssh {
                remote_mode: RemoteInteractionMode::Enhanced,
                ..
            } => self.snapshot.shell_integration.detected && self.has_running_job(),
            PaneKind::Ssh {
                remote_mode: RemoteInteractionMode::Classic,
                ..
            } => false,
        }
    }

    #[must_use]
    pub fn requires_close_confirmation(&self) -> bool {
        self.has_running_job()
            || matches!(
                self.effective_mode(),
                InteractionMode::InlinePassthrough | InteractionMode::AlternateScreenCapture
            )
            || (matches!(&self.snapshot.pane_kind, PaneKind::Ssh { .. })
                && !matches!(
                    self.snapshot.status,
                    SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed
                ))
    }

    pub fn terminate_session(&mut self) {
        if let Some(session) = self.session.take() {
            let _ = session.terminate();
        }
    }

    #[must_use]
    pub fn has_draft(&self, cx: &gpui::App) -> bool {
        !self.composer.read(cx).value().is_empty()
    }

    #[must_use]
    pub fn last_exit_failed(&self) -> bool {
        self.snapshot
            .blocks
            .iter()
            .rev()
            .find(|block| matches!(block.status, BlockStatus::Completed))
            .and_then(|block| block.exit_code)
            .is_some_and(|code| code != 0)
    }

    #[must_use]
    pub fn recent_exit_failed(&self, max_age: Duration) -> Option<bool> {
        let block = self
            .snapshot
            .blocks
            .iter()
            .rev()
            .find(|block| matches!(block.status, BlockStatus::Completed))?;
        let completed_at = block.completed_at?;
        let age_ms = (time::OffsetDateTime::now_utc() - completed_at).whole_milliseconds();
        if age_ms < 0 || age_ms > max_age.as_millis() as i128 {
            return None;
        }
        block.exit_code.map(|code| code != 0)
    }

    #[must_use]
    pub fn git_branch(&self) -> Option<&str> {
        self.controller.git_context.display_branch()
    }

    fn effective_cwd(&self) -> &Path {
        self.snapshot
            .cwd
            .as_deref()
            .unwrap_or(self.session_start_cwd.as_path())
    }

    fn history_session_template_id(&self) -> Option<String> {
        match &self.snapshot.pane_kind {
            PaneKind::Ssh { host_id, .. } => Some(format!("ssh:{host_id}")),
            PaneKind::LocalShell => self
                .workspace_context
                .as_ref()
                .map(|context| context.session_template_id.clone()),
        }
    }

    #[must_use]
    pub fn current_git_root(&self) -> Option<PathBuf> {
        self.controller.git_context.repository_root.clone()
    }

    #[must_use]
    pub fn ai_context_snapshot(&self, include_latest_block: bool) -> AiContextSnapshot {
        let remote = matches!(self.snapshot.pane_kind, PaneKind::Ssh { .. });
        if remote {
            return AiContextSnapshot {
                remote: true,
                ..AiContextSnapshot::default()
            };
        }
        let last_block = if include_latest_block {
            self.snapshot
                .blocks
                .iter()
                .rev()
                .find(|block| !block.is_running())
        } else {
            None
        };
        AiContextSnapshot {
            workspace_root: self
                .workspace_context
                .as_ref()
                .map(|context| context.workspace_root.clone())
                .or_else(|| self.controller.git_context.repository_root.clone()),
            current_directory: Some(self.effective_cwd().to_path_buf()),
            git_branch: self
                .controller
                .git_context
                .display_branch()
                .map(ToOwned::to_owned),
            git_summary: self.controller.git_context.is_repository().then(|| {
                git_context_summary(
                    &self.controller.git_context,
                    self.config.ergonomics.git.show_ahead_behind,
                )
            }),
            last_command: last_block.map(|block| block.command.clone()),
            last_output: last_block.map(BlockRecord::plain_output),
            last_exit_code: last_block.and_then(|block| block.exit_code),
            remote: false,
        }
    }

    pub fn focus_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_active = true;
        self.background_completion_attention.acknowledge();
        self.route_focus(self.effective_mode(), window, cx);
    }

    pub fn set_tab_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if active {
            self.background_completion_attention.acknowledge();
        }
        if self.tab_active == active {
            return;
        }
        self.tab_active = active;
        if !active {
            if let Some(render_active) = self.terminal_render_active.as_ref() {
                render_active.store(false, Ordering::Release);
            }
        }
        cx.notify();
    }

    #[must_use]
    pub fn background_completion_failed(&self) -> Option<bool> {
        self.background_completion_attention.failed()
    }

    /// Clear the transient whole-block focus highlight when the user moves on to
    /// another control. Text selection is intentionally left intact: block focus
    /// and transcript selection are separate interaction modes.
    pub fn clear_focused_block(&mut self, cx: &mut Context<Self>) {
        if self.focused_block.take().is_some() {
            cx.notify();
        }
    }

    pub fn clear_visual_history(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            if let Err(error) = session.clear_visual_history() {
                self.status_message = Some(error.to_string());
            }
        }
        self.hidden_blocks.clear();
        self.selected_blocks.clear();
        self.block_selection_anchor = None;
        self.focused_block = None;
        self.pending_block_click = None;
        self.pending_timeline_pointer_origin = None;
        self.timeline_selection = None;
        cx.notify();
    }

    pub fn navigate_block(&mut self, previous: bool, cx: &mut Context<Self>) {
        let blocks = self
            .snapshot
            .blocks
            .iter()
            .filter(|block| {
                !block.flags.removed_from_timeline && !self.hidden_blocks.contains(&block.id)
            })
            .map(|block| block.id)
            .collect::<Vec<_>>();
        if blocks.is_empty() {
            self.focused_block = None;
            return;
        }
        let current = self
            .focused_block
            .and_then(|id| blocks.iter().position(|candidate| *candidate == id));
        let index = match (current, previous) {
            (Some(index), true) => index.saturating_sub(1),
            (Some(index), false) => (index + 1).min(blocks.len() - 1),
            (None, true) => blocks.len() - 1,
            (None, false) => 0,
        };
        self.focused_block = Some(blocks[index]);
        self.status_message = Some(format!(
            "Focused block {} of {}. Use the block actions or search control.",
            index + 1,
            blocks.len()
        ));
        cx.notify();
    }

    pub fn apply_config(&mut self, config: AppConfig, window: &mut Window, cx: &mut Context<Self>) {
        let ergonomics_was_enabled = self.config.ergonomics.enabled;
        let running_presentation_changed = self.config.terminal.running_command_presentation
            != config.terminal.running_command_presentation;
        self.config = config;
        // Font size/line-height changes alter how many native visual rows fit below the
        // half-window product cap even when the platform window itself was not resized.
        self.sync_composer_auto_grow_limit(window, cx);
        if ergonomics_was_enabled && !self.config.ergonomics.enabled {
            self.close_overlay(false, window, cx);
            self.controller.cancel_all();
            self.controller.suggestion = None;
            self.path_decorations.clear();
            self.path_validation_cache = None;
        }
        if running_presentation_changed && self.foreground_input_active() {
            self.prepare_running_command_surface(window, cx);
        }
        self.update_editor_snapshot(window, cx);
        cx.notify();
    }

    fn shell_family(&self) -> ShellFamily {
        self.config
            .shell
            .executable
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map_or(ShellFamily::Zsh, ShellFamily::from_executable_name)
    }

    fn intent_tip_shell_family(&self) -> ShellFamily {
        if matches!(
            &self.snapshot.pane_kind,
            PaneKind::Ssh {
                remote_mode: RemoteInteractionMode::Enhanced,
                ..
            }
        ) {
            return self
                .snapshot
                .shell_integration
                .shell
                .as_deref()
                .map_or(ShellFamily::Unknown, ShellFamily::from_executable_name);
        }
        self.shell_family()
    }

    fn insert_dropped_local_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.paths().is_empty()
            || !matches!(self.snapshot.pane_kind, PaneKind::LocalShell)
            || !matches!(self.effective_mode(), InteractionMode::NativePrompt)
        {
            return;
        }
        let Some(quoter) = quoter_for(self.shell_family()) else {
            self.status_message = Some("Cannot quote dropped paths for this shell".to_owned());
            cx.notify();
            return;
        };
        let mut quoted_paths = Vec::new();
        for path in paths.paths() {
            let context = QuoteContext {
                append_separator: path.is_dir(),
                ..QuoteContext::default()
            };
            match quoter.quote_path(path.as_os_str(), context) {
                Ok(value) => quoted_paths.push(value),
                Err(error) => {
                    self.status_message = Some(format!("Cannot insert dropped path: {error}"));
                    cx.notify();
                    return;
                }
            }
        }
        let insertion = quoted_paths.join(" ");
        self.composer.update(cx, |input, cx| {
            let value = input.value().to_string();
            let cursor = input_cursor_byte(input);
            let leading = cursor > 0
                && !value[..cursor]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace);
            let trailing = cursor < value.len()
                && !value[cursor..]
                    .chars()
                    .next()
                    .is_some_and(char::is_whitespace);
            let mut replacement = String::new();
            if leading {
                replacement.push(' ');
            }
            replacement.push_str(&insertion);
            if trailing {
                replacement.push(' ');
            }
            if let Some(updated) = apply_range(&value, ByteRange::new(cursor, cursor), &replacement)
            {
                let new_cursor = cursor.saturating_add(replacement.len());
                set_input_value(input, &updated, window, cx);
                input.set_cursor_position(
                    byte_offset_to_input_position(&updated, new_cursor.min(updated.len())),
                    window,
                    cx,
                );
            }
        });
        self.status_message = Some(format!("Inserted {} dropped path(s)", paths.paths().len()));
        self.update_editor_snapshot(window, cx);
        cx.notify();
    }

    fn effective_mode(&self) -> InteractionMode {
        if self.force_classic {
            InteractionMode::ClassicTerminalFallback
        } else if matches!(self.snapshot.pane_kind, PaneKind::LocalShell)
            && !self.user_command_submitted
            && (self.session_bootstrap_phase.is_pending()
                || matches!(
                    self.session_bootstrap_phase,
                    SessionBootstrapPhase::ClassicFallbackReady
                ))
        {
            // Projection starts before the shell integration handshake has enough
            // information to classify the session. Keep the native prompt visible
            // during that bounded startup window. Startup scripts and prompt frameworks
            // may transiently toggle inline or alternate-screen modes before the first
            // real prompt; those transitions must not blank the pane. Once the user has
            // submitted a command, the terminal mode becomes authoritative immediately.
            InteractionMode::NativePrompt
        } else {
            self.snapshot.interaction_mode
        }
    }

    fn composer_draft_editable(&self) -> bool {
        matches!(self.effective_mode(), InteractionMode::NativePrompt)
            && (matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready)
                && self.session.is_some()
                || matches!(&self.snapshot.pane_kind, PaneKind::LocalShell)
                    && self.session_bootstrap_phase.is_pending())
    }

    fn set_force_classic(
        &mut self,
        force_classic: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.force_classic = force_classic;
        self.close_overlay(false, window, cx);
        let mode = self.effective_mode();
        self.controller.transition(ErgonomicsMode::from_interaction(
            mode,
            !self.composer.read(cx).value().is_empty(),
        ));
        self.route_focus(mode, window, cx);
        cx.notify();
    }

    fn route_focus(&self, mode: InteractionMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.foreground_input_active_for_mode(mode) {
            // A submitted/running block owns stdin even during the brief interval where
            // shell integration has not yet switched the projected mode away from
            // NativePrompt. Check foreground ownership before the mode-only prompt branch.
            self.foreground_input_focus.focus(window);
        } else if matches!(mode, InteractionMode::NativePrompt) {
            self.composer
                .update(cx, |input, cx| input.focus(window, cx));
        } else {
            self.focus_terminal(window, cx);
        }
    }

    fn foreground_input_active_for_mode(&self, mode: InteractionMode) -> bool {
        let native_foreground_supported = matches!(
            &self.snapshot.pane_kind,
            PaneKind::LocalShell
                | PaneKind::Ssh {
                    remote_mode: RemoteInteractionMode::Enhanced,
                    ..
                }
        );
        if self.inline_capture_expanded
            || !native_foreground_supported
            || matches!(
                mode,
                InteractionMode::AlternateScreenCapture | InteractionMode::ClassicTerminalFallback
            )
        {
            return false;
        }

        let active_block_running = self
            .snapshot
            .active_block
            .and_then(|id| self.snapshot.blocks.iter().find(|block| block.id == id))
            .is_some_and(BlockRecord::is_running);
        matches!(mode, InteractionMode::InlinePassthrough) || active_block_running
    }

    fn foreground_input_active(&self) -> bool {
        self.foreground_input_active_for_mode(self.effective_mode())
    }

    fn prompt_mode_label(&self) -> String {
        match &self.snapshot.pane_kind {
            PaneKind::Ssh {
                remote_mode: RemoteInteractionMode::Enhanced,
                ..
            } if self.snapshot.shell_integration.detected => self
                .snapshot
                .shell_integration
                .remote_platform
                .as_deref()
                .map_or_else(
                    || "Remote prompt".to_owned(),
                    |platform| format!("{} remote prompt", remote_platform_label(platform)),
                ),
            _ => mode_label(self.effective_mode()).to_owned(),
        }
    }

    fn startup_card_title(&self) -> String {
        match &self.snapshot.pane_kind {
            PaneKind::Ssh { .. } => self
                .snapshot
                .shell_integration
                .remote_platform
                .as_deref()
                .map_or_else(
                    || "Remote server welcome".to_owned(),
                    |platform| format!("{} server welcome", remote_platform_label(platform)),
                ),
            PaneKind::LocalShell => "Shell startup".to_owned(),
        }
    }

    fn warp_running_layout_active(&self) -> bool {
        self.foreground_input_active()
            && matches!(
                self.config.terminal.running_command_presentation,
                RunningCommandPresentation::WarpLike
            )
            && self
                .snapshot
                .active_block
                .and_then(|id| self.snapshot.blocks.iter().find(|block| block.id == id))
                .is_some_and(BlockRecord::is_running)
    }

    fn focus_terminal(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(terminal) = &self.terminal {
            terminal.read(cx).focus_handle().focus(window);
        }
    }

    fn collapse_inline_capture(&mut self, cx: &mut Context<Self>) {
        self.inline_capture_expanded = false;
        self.pending_scroll_to_tail = true;
        cx.notify();
    }

    fn interrupt_running_command(
        &mut self,
        _: &InterruptRunningCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let running = matches!(
            self.snapshot.interaction_mode,
            InteractionMode::InlinePassthrough
        ) || self
            .snapshot
            .active_block
            .and_then(|id| self.snapshot.blocks.iter().find(|block| block.id == id))
            .is_some_and(BlockRecord::is_running);
        if !running {
            return;
        }
        if let Some(session) = &self.session
            && let Err(error) = session.interrupt()
        {
            self.status_message = Some(error.to_string());
        }
        cx.notify();
    }

    fn prepare_running_command_surface(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        self.inline_capture_expanded = false;

        // The foreground process owns keyboard input. Keep this handoff entirely
        // event-driven: a long-lived command must not install an animation or a
        // periodic status timer that wakes the whole pane while output is idle.
        self.composer_focused = false;
        self.foreground_input_focus.focus(window);
    }

    fn submit(
        &mut self,
        command: String,
        source: CommandSource,
        state: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if command.trim().is_empty() {
            if !matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready) {
                return;
            }
            if let Some(session) = &self.session {
                match session.queue_empty_prompt(source) {
                    Ok(()) => {
                        state.update(cx, |input, cx| set_input_value(input, "", window, cx));
                        self.reset_prompt_history_navigation();
                        self.status_message = None;
                        self.pending_scroll_to_tail = true;
                        self.pending_submission_scroll_to_tail = true;
                    }
                    Err(error) => self.status_message = Some(error.to_string()),
                }
                cx.notify();
            }
            return;
        }
        if !matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready) {
            self.status_message = Some(
                "Shell startup is still running; the draft is preserved and remains editable"
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        if self
            .workspace_bootstrap
            .as_ref()
            .is_some_and(WorkspaceBootstrapRuntime::is_running)
        {
            self.status_message = Some(
                "Workspace bootstrap is running; cancel or wait before submitting commands"
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        if let Some(session) = &self.session {
            let feedback_command = command.clone();
            let submission =
                if self.history_incognito && source != CommandSource::WorkspaceBootstrap {
                    session.queue_submit_private_with_source(&command, source)
                } else {
                    session.queue_submit_with_source(&command, source)
                };
            match submission {
                Ok(()) => {
                    self.invalidate_intent_tip(IntentTipSuppressReason::Stale);
                    self.user_command_submitted = true;
                    if !self.history_incognito
                        && self
                            .services
                            .history
                            .command_is_safe_for_context(&feedback_command)
                    {
                        self.controller.note_submitted_command(&feedback_command);
                    } else {
                        self.controller.clear_next_command_feedback();
                    }
                    self.controller
                        .invalidate_next_command(NextCommandSuppressReason::Stale);
                    state.update(cx, |input, cx| set_input_value(input, "", window, cx));
                    self.controller.transition(ErgonomicsMode::Submitting);
                    self.path_decorations.clear();
                    self.path_validation_cache = None;
                    self.command_decorations.clear();
                    self.controller.hide_suggestion();
                    // set_input_value emits InputEvent::Change synchronously; that change owns
                    // the empty-draft snapshot and semantic clear. Repeating both calls here was
                    // visible in semantic trace as a same-generation duplicate publication.
                    self.reset_prompt_history_navigation();
                    self.close_overlay(false, window, cx);
                    self.timeline_selection = None;
                    self.inline_capture_expanded = false;
                    self.pending_scroll_to_tail = true;
                    self.pending_submission_scroll_to_tail = true;
                    self.status_message = None;
                }
                Err(error) => self.status_message = Some(error.to_string()),
            }
        } else {
            self.status_message =
                Some("Shell is still starting; the draft was preserved".to_owned());
        }
        cx.notify();
    }

    fn invalidate_intent_tip(&mut self, reason: IntentTipSuppressReason) {
        if let Some(cancellation) = self.intent_tip_cancellation.take() {
            cancellation.cancel();
        }
        drop(self.intent_tip_task.take());
        if let Some(control) = self.online_cactus_control.take() {
            control.cancel();
        }
        drop(self.online_cactus_task.take());
        self.online_cactus_state = OnlineCactusState::Idle;
        if !matches!(self.intent_tip_state, IntentTipState::Idle) {
            tracing::debug!(
                target: "nexus::intent_tip",
                ?reason,
                generation = self.controller.editor_generation,
                "Cactus command tip invalidated"
            );
        }
        self.intent_tip_state = IntentTipState::Suppressed(reason);
    }

    fn current_online_cactus_command(&self) -> Option<&str> {
        match &self.online_cactus_state {
            OnlineCactusState::Ready {
                generation,
                command,
            } if *generation == self.controller.editor_generation
                && self.composer_focused
                && self.overlay.is_none()
                && self.resolved_suggestion().is_none() =>
            {
                Some(command.as_str())
            }
            _ => None,
        }
    }

    fn online_cactus_visible(&self) -> bool {
        match &self.online_cactus_state {
            OnlineCactusState::InFlight { generation }
            | OnlineCactusState::Failed { generation }
            | OnlineCactusState::Ready { generation, .. } => {
                *generation == self.controller.editor_generation
                    && self.composer_focused
                    && self.overlay.is_none()
                    && self.resolved_suggestion().is_none()
            }
            OnlineCactusState::Idle => false,
        }
    }

    fn current_intent_tip(&self) -> Option<&nexus_local_intent::CommandTip> {
        match &self.intent_tip_state {
            IntentTipState::Ready(tip)
                if self.config.ergonomics.autosuggestions.intent_tip.enabled
                    && self
                        .config
                        .ergonomics
                        .autosuggestions
                        .intent_tip
                        .provider
                        .trim()
                        == "cactus-needle"
                    && self.composer_focused
                    && tip.generation == self.controller.editor_generation
                    && self.overlay.is_none()
                    && self.resolved_suggestion().is_none() =>
            {
                Some(tip)
            }
            _ => None,
        }
    }

    fn known_shell_command_for_intent_tip(&self) -> bool {
        let first_token_is_known = self.command_decorations.first().is_some_and(|decoration| {
            matches!(
                decoration.state,
                CommandValidityState::KnownExecutable
                    | CommandValidityState::KnownBuiltin
                    | CommandValidityState::KnownAlias
                    | CommandValidityState::KnownFunction
                    | CommandValidityState::ExistingExecutablePath
            )
        });
        if !first_token_is_known {
            return false;
        }

        let text = self.controller.editor_snapshot.text.trim();
        let mut words = text.split_ascii_whitespace();
        let _ = words.next();
        let Some(second) = words.next() else {
            return true;
        };
        if self.services.completion.is_known_static_invocation(text)
            || shell_operand_is_structural(second)
        {
            return true;
        }

        // A known executable may also be used as a noun/product name in a natural-language
        // request (`docker processes`). Let only a high-margin learned action decision cross that
        // boundary. This is language-data driven and keeps ordinary shell commands authoritative.
        let actions = ActionRouter::global().rank(text, 2);
        let Some(primary) = actions.first() else {
            return true;
        };
        let margin = primary.probability - actions.get(1).map_or(0.0, |score| score.probability);
        primary.action_id == "other"
            || primary.probability < STRONG_ACTION_PROBABILITY
            || margin < STRONG_ACTION_MARGIN
    }

    fn schedule_intent_tip(
        &mut self,
        invocation: IntentTipInvocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(cancellation) = self.intent_tip_cancellation.take() {
            cancellation.cancel();
        }
        drop(self.intent_tip_task.take());
        let config = self.config.ergonomics.autosuggestions.intent_tip.clone();
        let provider_enabled = config.enabled && config.provider.trim() == "cactus-needle";
        if !matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready) {
            // The startup composer is deliberately draft-only. Do not compete with the user's
            // shell startup for CPU/model resources; the unchanged draft is reconsidered when
            // the verified prompt transitions the pane to Ready.
            self.intent_tip_state =
                IntentTipState::Suppressed(IntentTipSuppressReason::NotNativePrompt);
            return;
        }
        if self.intent_tip_dismissed_until_edit && !invocation.is_explicit() {
            self.intent_tip_state = IntentTipState::Suppressed(IntentTipSuppressReason::Dismissed);
            return;
        }
        if invocation.is_explicit() {
            self.intent_tip_dismissed_until_edit = false;
        }
        let snapshot = self.controller.editor_snapshot.clone();
        let projection = &self.snapshot;
        let remote_platform = projection
            .shell_integration
            .remote_platform
            .as_deref()
            .and_then(TargetPlatform::from_remote_platform);
        let remote_supported = matches!(
            &projection.pane_kind,
            PaneKind::Ssh {
                remote_mode: RemoteInteractionMode::Enhanced,
                ..
            }
        ) && projection.shell_integration.detected
            && projection.shell_integration.session_matches
            && projection.shell_integration.trust == IntegrationTrust::NexusVerified
            && remote_platform.is_some();
        let eligibility = evaluate_eligibility(&EligibilityInput {
            enabled: provider_enabled,
            private: self.history_incognito,
            remote: snapshot.remote_context,
            remote_supported,
            interaction_mode: snapshot.interaction_mode,
            text: &snapshot.text,
            max_input_bytes: config.max_input_bytes,
            selection: snapshot.selection.is_some(),
            ime_active: snapshot.ime_active,
            paste_active: snapshot.paste_active,
            password_like: snapshot.password_like,
            overlay_active: !self.composer_focused
                || self.overlay.is_some()
                || self.active_search_block.is_some()
                || self.mini_app_panel.is_some()
                || self.git_review_open
                || self.workspace_search_review.is_some(),
            ghost_available: !invocation.is_explicit() && self.resolved_suggestion().is_some(),
            known_command: !invocation.is_explicit() && self.known_shell_command_for_intent_tip(),
        });
        if let EligibilityDecision::Suppressed(reason) = eligibility {
            self.intent_tip_state = IntentTipState::Suppressed(reason);
            return;
        }
        let platform = if snapshot.remote_context {
            let Some(platform) = remote_platform else {
                self.intent_tip_state = IntentTipState::Suppressed(IntentTipSuppressReason::Remote);
                return;
            };
            platform
        } else {
            let Some(platform) = TargetPlatform::current() else {
                self.intent_tip_state =
                    IntentTipState::Suppressed(IntentTipSuppressReason::ModelUnavailable);
                return;
            };
            platform
        };
        let dependencies = self.services.intent_tips.dependencies();
        // This is cache-only. It never scans PATH or touches the filesystem on the input path.
        let environment_digest = self
            .workspace_context
            .as_ref()
            .map(|context| context.environment_digest.as_str());
        // The local PATH cache is authoritative only for local panes. Enhanced SSH already gives
        // us a verified remote OS/shell, but until Nexus has a bounded remote executable catalog
        // we must not use the Mac/Windows host PATH to reject valid Debian/Linux commands.
        let (command_availability_known, available_commands) = if snapshot.remote_context {
            (false, HashSet::new())
        } else {
            (
                self.services
                    .completion
                    .command_availability_known_for_environment(environment_digest),
                self.services.completion.available_commands_for_environment(
                    dependencies.as_slice(),
                    snapshot.shell_family,
                    environment_digest,
                ),
            )
        };
        let effective_slow_deadline_ms = if invocation.is_explicit() {
            // Ctrl+Y is an explicit user action. Let a cold local Needle model finish before
            // paying network latency/cost; automatic tips keep the configured strict deadline.
            config.slow_deadline_ms.max(2_000)
        } else {
            config.slow_deadline_ms
        };
        let fallback_available_commands = command_availability_known.then(|| {
            let mut commands = available_commands.iter().cloned().collect::<Vec<_>>();
            commands.sort_unstable();
            commands.dedup();
            commands.truncate(96);
            Arc::new(commands)
        });
        let request = IntentTipRequest {
            generation: snapshot.generation,
            text: Arc::clone(&snapshot.text),
            invocation,
            remote_context: snapshot.remote_context,
            platform,
            shell: self.intent_tip_shell_family(),
            cwd: snapshot
                .cwd
                .clone()
                .unwrap_or_else(|| Arc::new(self.effective_cwd().to_path_buf())),
            repository_context: if snapshot.remote_context {
                RepositoryContext::Unknown
            } else if snapshot.git_root.is_some() {
                RepositoryContext::InsideRepository
            } else {
                RepositoryContext::OutsideRepository
            },
            available_commands: Arc::new(available_commands),
            command_availability_known,
            max_candidate_tools: config.max_candidate_tools,
            min_confidence: if invocation.is_explicit() {
                config.min_confidence.min(0.60)
            } else {
                config.min_confidence
            },
            process_control_min_confidence: config.process_control_min_confidence,
            slow_deadline_ms: effective_slow_deadline_ms,
            max_tip_bytes: config.max_tip_bytes,
            circuit_breaker_failures: config.circuit_breaker_failures,
            circuit_breaker_cooldown_secs: config.circuit_breaker_cooldown_secs,
        };
        let cancellation = CancellationToken::new();
        self.intent_tip_cancellation = Some(cancellation.clone());
        self.intent_tip_state = IntentTipState::Debouncing {
            generation: request.generation,
        };
        let service = self.services.intent_tips.clone();
        tracing::debug!(
            target: "nexus::intent_tip",
            generation = request.generation,
            debounce_ms = if invocation.is_explicit() { 0 } else { config.debounce_ms },
            input_bytes = request.text.len(),
            invocation = ?invocation,
            remote = request.remote_context,
            target_platform = request.platform.as_str(),
            local_slow_deadline_ms = request.slow_deadline_ms,
            command_availability_known = request.command_availability_known,
            available_commands = request.available_commands.len(),
            "eligible natural-language draft scheduled for Cactus/Needle command tip"
        );
        let generation = request.generation;
        let expected_text = Arc::clone(&request.text);
        let fallback_platform = request.platform.as_str().to_owned();
        let fallback_shell = request.shell.as_str().to_owned();
        let fallback_cwd = request.cwd.display().to_string();
        let fallback_available_commands_for_task = fallback_available_commands;
        let fallback_allowed_for_invocation = invocation.is_explicit();
        let task = cx.spawn_in(window, async move |this, cx| {
            let debounce_ms = if invocation.is_explicit() { 0 } else { config.debounce_ms };
            Timer::after(Duration::from_millis(debounce_ms)).await;
            if cancellation.is_cancelled() {
                return;
            }
            let proceed = this
                .update_in(cx, |this, _, cx| {
                    if cancellation.is_cancelled()
                        || this.controller.editor_generation != generation
                        || this.controller.editor_snapshot.text.as_ref() != expected_text.as_ref()
                        || this.history_incognito
                        || (!invocation.is_explicit() && this.intent_tip_dismissed_until_edit)
                        || this.overlay.is_some()
                        || (!invocation.is_explicit() && this.resolved_suggestion().is_some())
                    {
                        return false;
                    }
                    this.intent_tip_state = IntentTipState::InFlight { generation };
                    tracing::info!(
                        target: "nexus::intent_tip",
                        generation,
                        "debounce completed; enqueueing local Cactus/Needle inference"
                    );
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !proceed || cancellation.is_cancelled() {
                return;
            }
            let receiver = match service.request(request) {
                Ok(receiver) => receiver,
                Err(error) => {
                    tracing::warn!(target: "nexus::intent_tip", %error, "local command-tip worker rejected request");
                    let _ = this.update_in(cx, |this, window, cx| {
                        if this.controller.editor_generation == generation {
                            this.intent_tip_state = IntentTipState::Suppressed(
                                IntentTipSuppressReason::ModelUnavailable,
                            );
                            if fallback_allowed_for_invocation {
                                this.schedule_online_cactus_fallback(
                                    generation,
                                    Arc::clone(&expected_text),
                                    fallback_platform.clone(),
                                    fallback_shell.clone(),
                                    fallback_cwd.clone(),
                                    "local-worker-rejected".to_owned(),
                                    fallback_available_commands_for_task.clone(),
                                    window,
                                    cx,
                                );
                            }
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            let Ok(result) = receiver.recv_async().await else {
                if cancellation.is_cancelled() {
                    return;
                }
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.controller.editor_generation == generation
                        && this.controller.editor_snapshot.text.as_ref() == expected_text.as_ref()
                        && !this.intent_tip_dismissed_until_edit
                    {
                        this.intent_tip_state = IntentTipState::Suppressed(
                            IntentTipSuppressReason::ModelUnavailable,
                        );
                        if fallback_allowed_for_invocation {
                            this.schedule_online_cactus_fallback(
                                generation,
                                Arc::clone(&expected_text),
                                fallback_platform.clone(),
                                fallback_shell.clone(),
                                fallback_cwd.clone(),
                                "local-worker-channel-closed".to_owned(),
                                fallback_available_commands_for_task.clone(),
                                window,
                                cx,
                            );
                        }
                        cx.notify();
                    }
                });
                return;
            };
            if cancellation.is_cancelled() {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                if cancellation.is_cancelled()
                    || this.controller.editor_generation != generation
                    || this.controller.editor_snapshot.text.as_ref() != expected_text.as_ref()
                    || this.intent_tip_dismissed_until_edit
                {
                    tracing::debug!(
                        target: "nexus::intent_tip",
                        generation,
                        "dropping stale Cactus/Needle result"
                    );
                    return;
                }
                let fallback_trigger = match &result {
                    IntentTipResult::Suggestion(_) => None,
                    IntentTipResult::NoMatch(reason) => {
                        Some(format!("local-no-match:{reason:?}"))
                    }
                    IntentTipResult::Unavailable => Some("local-unavailable".to_owned()),
                };
                let should_fallback = fallback_allowed_for_invocation && fallback_trigger.is_some();
                if fallback_allowed_for_invocation {
                    match &result {
                        IntentTipResult::Suggestion(tip) => tracing::info!(
                            target: "nexus::intent_tip",
                            generation,
                            command_bytes = tip.command.len(),
                            "explicit local Cactus request produced a validated command"
                        ),
                        IntentTipResult::NoMatch(reason) => tracing::info!(
                            target: "nexus::intent_tip",
                            generation,
                            reason = ?reason,
                            "explicit local Cactus request produced no usable command"
                        ),
                        IntentTipResult::Unavailable => tracing::info!(
                            target: "nexus::intent_tip",
                            generation,
                            "explicit local Cactus request was unavailable"
                        ),
                    }
                }
                this.intent_tip_state = match result {
                    IntentTipResult::Suggestion(tip) => IntentTipState::Ready(tip),
                    IntentTipResult::NoMatch(reason) => IntentTipState::Suppressed(reason),
                    IntentTipResult::Unavailable => IntentTipState::Suppressed(
                        IntentTipSuppressReason::ModelUnavailable,
                    ),
                };
                if should_fallback {
                    this.schedule_online_cactus_fallback(
                        generation,
                        Arc::clone(&expected_text),
                        fallback_platform.clone(),
                        fallback_shell.clone(),
                        fallback_cwd.clone(),
                        fallback_trigger.unwrap_or_else(|| "local-no-match".to_owned()),
                        fallback_available_commands_for_task.clone(),
                        window,
                        cx,
                    );
                }
                cx.notify();
            });
        });
        self.intent_tip_task = Some(task);
    }

    fn schedule_online_cactus_fallback(
        &mut self,
        generation: u64,
        expected_text: Arc<str>,
        platform: String,
        shell: String,
        cwd: String,
        fallback_trigger: String,
        available_commands: Option<Arc<Vec<String>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tip_config = &self.config.ergonomics.autosuggestions.intent_tip;
        if !tip_config.online_fallback_enabled {
            tracing::info!(
                target: "nexus::intent_tip",
                generation,
                "explicit local Cactus no-match will not use online fallback because it is disabled"
            );
            return;
        }
        let Some(mut runtime) = self.config.ai.selected_cactus_fallback_runtime() else {
            tracing::warn!(
                target: "nexus::intent_tip",
                generation,
                "Cactus online fallback is enabled but no complete fallback provider is selected"
            );
            self.online_cactus_state = OnlineCactusState::Failed { generation };
            cx.notify();
            return;
        };
        let provider_profile = runtime.profile_id.clone();
        let provider_model = runtime.model.clone();
        let provider_endpoint = runtime.endpoint.clone();
        runtime.enabled = true;
        if let Some(control) = self.online_cactus_control.take() {
            control.cancel();
        }
        drop(self.online_cactus_task.take());
        let request = AiTurnRequest::command_suggestion(
            runtime,
            expected_text.as_ref(),
            &platform,
            &shell,
            &cwd,
            available_commands.as_deref().map(Vec::as_slice),
        );
        let turn_id = request.turn_id;
        let output_format = request.output_format;
        tracing::info!(
            target: "nexus::intent_tip",
            generation,
            %turn_id,
            provider_profile = %provider_profile,
            model = %provider_model,
            endpoint = %provider_endpoint,
            platform = %platform,
            shell = %shell,
            cwd = %cwd,
            fallback_trigger = %fallback_trigger,
            request_bytes = expected_text.len(),
            output_format = ?output_format,
            max_output_tokens = request.config.max_output_tokens,
            command_availability_known = available_commands.is_some(),
            available_commands = available_commands.as_deref().map_or(0, Vec::len),
            instruction_version = "cactus-online-v4",
            response_contract = "single-line-command-json",
            "prepared Cactus online fallback request"
        );
        tracing::debug!(
            target: "nexus::ai_payload",
            generation,
            %turn_id,
            user_request = %expected_text,
            platform = %platform,
            shell = %shell,
            cwd = %cwd,
            command_availability_known = available_commands.is_some(),
            available_commands = ?available_commands.as_deref().map(Vec::as_slice),
            "Cactus online fallback input before structured provider request"
        );
        let handle = match self.services.ai.start_turn(request) {
            Ok(handle) => handle,
            Err(error) => {
                tracing::warn!(
                    target: "nexus::intent_tip",
                    %error,
                    "Cactus online fallback could not start"
                );
                self.online_cactus_state = OnlineCactusState::Failed { generation };
                cx.notify();
                return;
            }
        };
        self.online_cactus_state = OnlineCactusState::InFlight { generation };
        self.online_cactus_control = Some(handle.control.clone());
        tracing::info!(
            target: "nexus::intent_tip",
            generation,
            %turn_id,
            provider_profile = %provider_profile,
            platform = %platform,
            shell = %shell,
            fallback_trigger = %fallback_trigger,
            "local Cactus had no confident answer; explicit request dispatched to configured online fallback"
        );
        cx.notify();
        let events = handle.events;
        let task = cx.spawn_in(window, async move |this, cx| {
            let mut response = String::new();
            let mut terminal_event = false;
            while let Ok(event) = events.recv_async().await {
                match event {
                    AiEvent::TextDelta { delta, .. } => {
                        if response.len().saturating_add(delta.len()) <= 8 * 1024 {
                            response.push_str(&delta);
                            tracing::debug!(
                                target: "nexus::intent_tip",
                                generation,
                                %turn_id,
                                delta_bytes = delta.len(),
                                accumulated_response_bytes = response.len(),
                                "Cactus online fallback received assistant content chunk"
                            );
                        } else {
                            tracing::warn!(
                                target: "nexus::intent_tip",
                                generation,
                                %turn_id,
                                delta_bytes = delta.len(),
                                accumulated_response_bytes = response.len(),
                                response_limit_bytes = 8 * 1024,
                                "Cactus online fallback assistant content exceeded the bounded response buffer"
                            );
                        }
                    }
                    AiEvent::Completed { .. } => {
                        terminal_event = true;
                        let parsed = parse_command_suggestion_json_result(&response);
                        let command = parsed.as_ref().ok().cloned();
                        tracing::info!(
                            target: "nexus::intent_tip",
                            generation,
                            %turn_id,
                            response_bytes = response.len(),
                            parsed_command = command.is_some(),
                            "Cactus online fallback provider completed"
                        );
                        tracing::debug!(
                            target: "nexus::ai_payload",
                            generation,
                            %turn_id,
                            response = %response,
                            "Cactus online fallback raw structured response"
                        );
                        if let Err(error) = &parsed {
                            tracing::warn!(
                                target: "nexus::intent_tip",
                                generation,
                                %turn_id,
                                response_bytes = response.len(),
                                parse_error = %error,
                                "Cactus online fallback response did not match the one-command JSON contract"
                            );
                        }
                        let _ = this.update_in(cx, |this, _, cx| {
                            if this.controller.editor_generation != generation
                                || this.controller.editor_snapshot.text.as_ref()
                                    != expected_text.as_ref()
                                || this.intent_tip_dismissed_until_edit
                            {
                                return;
                            }
                            this.online_cactus_control = None;
                            this.online_cactus_state = command.map_or(
                                OnlineCactusState::Failed { generation },
                                |command| OnlineCactusState::Ready { generation, command },
                            );
                            cx.notify();
                        });
                        break;
                    }
                    AiEvent::Failed { message, .. } => {
                        terminal_event = true;
                        tracing::warn!(
                            target: "nexus::intent_tip",
                            %message,
                            "Cactus online fallback failed"
                        );
                        let _ = this.update_in(cx, |this, _, cx| {
                            if this.controller.editor_generation == generation
                                && this.controller.editor_snapshot.text.as_ref()
                                    == expected_text.as_ref()
                            {
                                this.online_cactus_control = None;
                                this.online_cactus_state = OnlineCactusState::Failed { generation };
                                cx.notify();
                            }
                        });
                        break;
                    }
                    AiEvent::Canceled { .. } => {
                        terminal_event = true;
                        tracing::info!(
                            target: "nexus::intent_tip",
                            generation,
                            %turn_id,
                            "Cactus online fallback was canceled"
                        );
                        let _ = this.update_in(cx, |this, _, cx| {
                            if matches!(
                                &this.online_cactus_state,
                                OnlineCactusState::InFlight {
                                    generation: active_generation
                                } if *active_generation == generation
                            ) {
                                this.online_cactus_control = None;
                                this.online_cactus_state = OnlineCactusState::Idle;
                                cx.notify();
                            }
                        });
                        break;
                    }
                    AiEvent::Started { .. } => tracing::info!(
                        target: "nexus::intent_tip",
                        generation,
                        %turn_id,
                        "Cactus online fallback worker started provider request"
                    ),
                    AiEvent::Usage {
                        input_tokens,
                        output_tokens,
                        ..
                    } => tracing::info!(
                        target: "nexus::intent_tip",
                        generation,
                        %turn_id,
                        ?input_tokens,
                        ?output_tokens,
                        "Cactus online fallback token usage"
                    ),
                }
            }
            if !terminal_event {
                tracing::warn!(
                    target: "nexus::intent_tip",
                    generation,
                    %turn_id,
                    response_bytes = response.len(),
                    "Cactus online fallback event channel closed without a terminal event"
                );
                let _ = this.update_in(cx, |this, _, cx| {
                    if this.controller.editor_generation == generation
                        && this.controller.editor_snapshot.text.as_ref() == expected_text.as_ref()
                        && matches!(
                            &this.online_cactus_state,
                            OnlineCactusState::InFlight {
                                generation: active_generation
                            } if *active_generation == generation
                        )
                    {
                        this.online_cactus_control = None;
                        this.online_cactus_state = OnlineCactusState::Failed { generation };
                        cx.notify();
                    }
                });
            }
        });
        self.online_cactus_task = Some(task);
    }

    fn accept_intent_tip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (command, source) = if let Some(tip) = self.current_intent_tip().cloned() {
            tracing::info!(
                target: "nexus::intent_tip",
                action = %tip.action_id,
                confidence = tip.confidence,
                inference_ms = tip.inference_ms,
                command_bytes = tip.command.len(),
                "local Cactus/Needle command tip accepted into composer draft; command is not submitted"
            );
            (tip.command.to_string(), "local")
        } else if let Some(command) = self.current_online_cactus_command() {
            (command.to_owned(), "online-fallback")
        } else {
            return false;
        };
        tracing::info!(
            target: "nexus::intent_tip",
            source,
            command_bytes = command.len(),
            "Cactus command suggestion accepted into draft; command is not submitted"
        );
        self.invalidate_intent_tip(IntentTipSuppressReason::Stale);
        self.composer
            .update(cx, |input, cx| set_input_value(input, &command, window, cx));
        // set_input_value emits InputEvent::Change synchronously; do not classify the same
        // accepted command a second time from this action handler.
        true
    }

    fn update_editor_snapshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, cursor, selection, ime_active) = self.composer.update(cx, |input, cx| {
            let text = input.value().to_string();
            let cursor = input_cursor_byte(input);
            let selection =
                <InputState as EntityInputHandler>::selected_text_range(input, false, window, cx)
                    .and_then(|selection| {
                        utf16_range_to_byte_range(&text, selection.range.start, selection.range.end)
                    })
                    .filter(|range| !range.is_empty());
            let ime_active =
                <InputState as EntityInputHandler>::marked_text_range(input, window, cx).is_some();
            (text, cursor, selection, ime_active)
        });
        let editor_is_empty = text.trim().is_empty();
        let uses_shell_diagnostics = self.composer_uses_shell_diagnostics(&text);
        let paste_active = self
            .paste_suppressed_until
            .is_some_and(|deadline| Instant::now() < deadline);
        if !paste_active {
            self.paste_suppressed_until = None;
        }
        self.last_editor_text.clone_from(&text);
        let password_like = likely_sensitive_draft(&text);
        let snapshot = EditorSnapshot {
            session_id: self.session_id,
            generation: self.controller.editor_generation,
            text: Arc::from(text),
            cursor_byte: cursor,
            selection,
            cwd: Some(Arc::new(self.effective_cwd().to_path_buf())),
            git_root: self
                .controller
                .git_context
                .repository_root
                .clone()
                .map(Arc::new),
            shell_family: self.shell_family(),
            prompt_confirmed: self.snapshot.shell_integration_detected(),
            interaction_mode: self.effective_mode(),
            ime_active,
            paste_active,
            password_like,
            remote_context: self.snapshot.cwd_is_remote,
        };
        let prompt_ready = matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready);
        self.controller.update_snapshot_with_suggestion_policy(
            snapshot,
            &self.services.history,
            self.config.ergonomics.autosuggestions.max_buffer_bytes,
            self.config.ergonomics.autosuggestions.max_suggestion_bytes,
            !self.history_incognito && prompt_ready,
            self.config
                .ergonomics
                .autosuggestions
                .contextual_next_command
                && prompt_ready,
        );
        if tracing::enabled!(target: "nexus::composer_semantics", tracing::Level::DEBUG) {
            let editor = &self.controller.editor_snapshot;
            tracing::debug!(
                target: "nexus::composer_semantics",
                generation = self.controller.editor_generation,
                text_bytes = editor.text.len(),
                text_preview = %semantic_debug_preview(&editor.text, editor.password_like),
                cursor_byte = editor.cursor_byte,
                selection_start = editor.selection.as_ref().map(|range| range.start),
                selection_end = editor.selection.as_ref().map(|range| range.end),
                ime_active = editor.ime_active,
                paste_active = editor.paste_active,
                password_like = editor.password_like,
                shell_diagnostics = uses_shell_diagnostics,
                "composer input snapshot captured for semantic classification"
            );
        }
        self.validate_current_contextual_suggestion();
        if !prompt_ready {
            // Local PTY/process attachment is intentionally decoupled from shell readiness.
            // While zsh/bash startup files are still running, keep draft editing cheap and
            // deterministic: no filesystem path probes, no shell-catalog paint, no history
            // ghost and no model work. enhance_composer() republishes the unchanged draft once
            // a verified prompt arrives, at which point the normal semantic pipeline resumes.
            self.path_decorations.clear();
            self.path_validation_cache = None;
            self.command_decorations.clear();
            self.semantic_snapshot = SemanticDecorationSnapshot {
                generation: self.controller.editor_generation,
                text: self.controller.editor_snapshot.text.clone(),
                spans: Vec::new(),
            };
            self.refresh_editor_semantics(window, cx);
            return;
        }
        if editor_is_empty {
            self.path_decorations.clear();
            self.path_validation_cache = None;
            self.command_decorations.clear();
            self.semantic_snapshot = SemanticDecorationSnapshot {
                generation: self.controller.editor_generation,
                text: self.controller.editor_snapshot.text.clone(),
                spans: Vec::new(),
            };
            self.refresh_editor_semantics(window, cx);
            return;
        }
        if !uses_shell_diagnostics {
            self.path_decorations.clear();
            self.path_validation_cache = None;
            self.command_decorations.clear();
            self.semantic_snapshot = SemanticDecorationSnapshot {
                generation: self.controller.editor_generation,
                text: self.controller.editor_snapshot.text.clone(),
                spans: Vec::new(),
            };
            self.controller.hide_suggestion();
            self.refresh_editor_semantics(window, cx);
            return;
        }
        let environment_digest = self
            .workspace_context
            .as_ref()
            .map(|context| context.environment_digest.as_str());
        self.command_decorations = self
            .services
            .completion
            .command_decorations_for_environment(
                &self.controller.editor_snapshot,
                environment_digest,
            );
        self.semantic_snapshot = self.services.completion.semantic_decorations_from_commands(
            &self.controller.editor_snapshot,
            &self.command_decorations,
        );
        // Path truth is generation-safe, but an unchanged lexical path may reuse a very recent
        // validation result. request_path_validation owns clearing/remapping so an unrelated edit
        // after an already validated path does not force a second filesystem round-trip/frame.
        self.request_path_validation(window, cx);
    }

    fn request_path_validation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.config.ergonomics.path_highlighting.enabled {
            self.path_decorations.clear();
            self.path_validation_cache = None;
            self.trace_semantic_classification("path-disabled");
            self.refresh_editor_semantics(window, cx);
            return;
        }

        let tokens = nexus_ergonomics::likely_path_decorations(&self.controller.editor_snapshot);
        if tokens.is_empty() {
            self.path_decorations.clear();
            self.path_validation_cache = None;
            self.trace_semantic_classification("sync-command");
            self.refresh_editor_semantics(window, cx);
            return;
        }

        // The exact same path token is common while the user keeps typing arguments after it.
        // Reuse only fresh deterministic results; PathToken equality includes byte range, raw text,
        // expansion and cwd-derived path, so stale offsets/cwd cannot cross generations.
        if let Some(cache) = self
            .path_validation_cache
            .as_ref()
            .filter(|cache| cache.reusable_for(&tokens))
        {
            self.path_decorations.clone_from(&cache.decorations);
            self.trace_semantic_classification("path-cache");
            self.refresh_editor_semantics(window, cx);
            return;
        }

        // Command/subcommand semantics are synchronous and must repaint on the current keystroke
        // even when a changed path token needs asynchronous validation. The previous generation's
        // path ranges are cleared before that first publication, so stale byte offsets cannot leak.
        self.path_decorations.clear();
        self.trace_semantic_classification("sync-command");
        self.refresh_editor_semantics(window, cx);

        let cancellation = CancellationToken::new();
        self.controller
            .register_cancellation("path", cancellation.clone());
        let cache_tokens = tokens.clone();
        let request = PathValidationRequest {
            session_id: self.session_id,
            generation: self.controller.editor_generation,
            tokens,
            timeout: Duration::from_millis(
                self.config
                    .ergonomics
                    .path_highlighting
                    .network_mount_timeout_ms,
            ),
            cancellation,
        };
        let Ok(receiver) = self.services.paths.validate(request) else {
            return;
        };
        let generation = self.controller.editor_generation;
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(batch) = receiver.recv_async().await {
                let _ = this.update_in(cx, |this, window, cx| {
                    if batch.session_id == this.session_id
                        && batch.generation == generation
                        && generation == this.controller.editor_generation
                    {
                        this.path_decorations = batch.decorations;
                        this.path_validation_cache = Some(PathValidationCache {
                            tokens: cache_tokens,
                            decorations: this.path_decorations.clone(),
                            validated_at: Instant::now(),
                        });
                        this.trace_semantic_classification("path-result");
                        // set_custom_highlights is idempotent and notifies only when presentation
                        // actually changed. Missing ordinary paths therefore cost no extra frame.
                        this.refresh_editor_semantics(window, cx);
                    }
                });
            }
        });
        self._tasks.push(task);
    }

    fn prefetch_shell_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session_template_id) = self.history_session_template_id()
            && let PaneKind::Ssh { host_id, .. } = &self.snapshot.pane_kind
        {
            let receiver = self.services.history.search(HistorySearchRequest {
                request_generation: 0,
                query: String::new(),
                cwd: None,
                git_root: None,
                project_workspace_id: None,
                session_template_id: Some(session_template_id),
                session_id: None,
                tab_lineage_id: None,
                remote_context: Some(true),
                failures_only: false,
                user_commands_only: true,
                limit: 500,
            });
            let remote_receivers = uuid::Uuid::parse_str(host_id)
                .ok()
                .map(SshHostId)
                .map(|host_id| {
                    [
                        (".bash_history", ShellHistorySource::Bash),
                        (".zsh_history", ShellHistorySource::Zsh),
                    ]
                    .into_iter()
                    .filter_map(|(path, source)| {
                        self.services
                            .ssh
                            .read_small_file(host_id, RemotePath::new(path).ok()?, 1024 * 1024)
                            .ok()
                            .map(|receiver| (source, path, receiver))
                    })
                    .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let task = cx.spawn_in(window, async move |this, cx| {
                let mut commands = Vec::new();
                if let Ok(Ok(result)) = receiver.recv_async().await {
                    commands.extend(
                        result
                            .entries
                            .into_iter()
                            .map(|entry| history_draft_command(&entry.command)),
                    );
                }
                for (source, path, receiver) in remote_receivers {
                    if let Ok(Ok(bytes)) = receiver.recv_async().await {
                        commands.extend(
                            parse_shell_history_bytes(source, Path::new(path), &bytes)
                                .into_iter()
                                .rev()
                                .map(|entry| history_draft_command(&entry.command))
                                .take(500),
                        );
                    }
                }
                let _ = this.update_in(cx, |this, _, cx| {
                    let mut seen = HashSet::new();
                    this.external_prompt_history = commands
                        .into_iter()
                        .filter(|command| !command.is_empty())
                        .filter(|command| seen.insert(command.clone()))
                        .take(500)
                        .collect();
                    cx.notify();
                });
            });
            self._tasks.push(task);
            return;
        }

        let Ok(receiver) = self.services.shell_history.search(ShellHistoryRequest {
            generation: 0,
            query: String::new(),
            limit: 500,
        }) else {
            return;
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(result)) = receiver.recv_async().await {
                let _ = this.update_in(cx, |this, _, cx| {
                    let mut seen = HashSet::new();
                    this.external_prompt_history = result
                        .entries
                        .into_iter()
                        .map(|entry| history_draft_command(&entry.command))
                        .filter(|command| !command.is_empty())
                        .filter(|command| seen.insert(command.clone()))
                        .collect();
                    cx.notify();
                });
            }
        });
        self._tasks.push(task);
    }

    fn refresh_shell_catalog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot.shell_integration.catalog_generation == self.last_catalog_generation {
            return;
        }
        self.last_catalog_generation = self.snapshot.shell_integration.catalog_generation;
        let alias_count = self.snapshot.shell_catalog.aliases.len();
        let function_count = self.snapshot.shell_catalog.functions.len();
        let builtin_count = self.snapshot.shell_catalog.builtins.len();
        let environment_count = self.snapshot.shell_catalog.environment_names.len();
        let catalog = IntelligenceShellCatalog::from_lists(
            self.shell_family(),
            self.snapshot.shell_integration.version.clone(),
            self.snapshot.shell_catalog.aliases.clone(),
            self.snapshot.shell_catalog.functions.clone(),
            self.snapshot.shell_catalog.builtins.clone(),
            Vec::<String>::new(),
            self.snapshot.shell_catalog.environment_names.clone(),
        );
        tracing::debug!(
            target: "nexus::composer_semantics",
            catalog_generation = self.snapshot.shell_integration.catalog_generation,
            alias_count,
            function_count,
            builtin_count,
            environment_count,
            "composer shell catalog refreshed"
        );
        let catalog_changed = self.services.completion.update_shell_catalog(catalog);
        tracing::debug!(
            target: "nexus::composer_semantics",
            catalog_generation = self.snapshot.shell_integration.catalog_generation,
            catalog_changed,
            "completion shell catalog update applied"
        );

        // The shell catalog arrives asynchronously after the prompt is already usable.
        // Re-resolve the current *unchanged* draft immediately so aliases/functions/builtins
        // never remain neutral until the user types another character. This is presentation-only:
        // editor generation, draft contents, ghost suggestions and Cactus state stay unchanged.
        self.recompute_command_semantics(window, cx);
    }

    fn recompute_command_semantics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().to_string();
        if text.trim().is_empty() || !self.composer_uses_shell_diagnostics(&text) {
            // Catalog arrival cannot change semantic paint when there is no shell-diagnostic
            // draft. Updating the completion catalog is sufficient; avoid publishing identical
            // empty/custom highlight sets during startup.
            return;
        }
        let environment_digest = self
            .workspace_context
            .as_ref()
            .map(|context| context.environment_digest.as_str());
        let mut semantic_editor = self.controller.editor_snapshot.clone();
        semantic_editor.text = Arc::from(text);
        semantic_editor.prompt_confirmed = self.snapshot.shell_integration_detected();
        semantic_editor.remote_context = self.snapshot.cwd_is_remote;
        semantic_editor.shell_family = self.shell_family();
        self.command_decorations = self
            .services
            .completion
            .command_decorations_for_environment(&semantic_editor, environment_digest);
        self.semantic_snapshot = self
            .services
            .completion
            .semantic_decorations_from_commands(&semantic_editor, &self.command_decorations);
        self.trace_semantic_classification("shell-catalog");
        self.refresh_editor_semantics(window, cx);
    }

    fn request_git_refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.config.ergonomics.git.enabled || self.snapshot.cwd_is_remote {
            self.controller.git_context = GitContext::default();
            self.last_git_cwd = None;
            self.last_git_completed_block = None;
            self.last_git_refresh_at = None;
            self.git_request_pending = false;
            return;
        }
        let cwd = self.effective_cwd().to_path_buf();
        let completed_block = self
            .snapshot
            .blocks
            .iter()
            .rev()
            .find(|block| !block.is_running())
            .map(|block| block.id);
        let cwd_unchanged = self.last_git_cwd.as_ref() == Some(&cwd);
        let completion_unchanged = self.last_git_completed_block == completed_block;
        let cached_context_fresh = self
            .last_git_refresh_at
            .is_some_and(|refreshed| refreshed.elapsed() < Duration::from_millis(1_500));
        if self.git_request_pending
            || (cwd_unchanged && completion_unchanged && cached_context_fresh)
        {
            return;
        }
        if !cwd_unchanged {
            self.controller.git_context = GitContext::default();
        }
        let generation = self.snapshot.generation;
        let request = GitRequest {
            request_id: RequestId::new(),
            session_id: self.session_id,
            generation,
            cwd: cwd.clone(),
            timeout: Duration::from_millis(self.config.ergonomics.git.timeout_ms),
            include_ahead_behind: self.config.ergonomics.git.show_ahead_behind,
        };
        let Ok(receiver) = self.services.git.request(request) else {
            return;
        };
        self.git_request_pending = true;
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(result) = receiver.recv_async().await {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.git_request_pending = false;
                    match result {
                        Ok(response)
                            if response.session_id == this.session_id
                                && response.generation <= this.snapshot.generation
                                && this.effective_cwd() == cwd.as_path() =>
                        {
                            this.controller.git_context = response.context;
                            this.last_git_cwd = Some(cwd.clone());
                            this.last_git_completed_block = completed_block;
                            this.last_git_refresh_at = Some(Instant::now());
                        }
                        Ok(_) => {
                            this.request_git_refresh(window, cx);
                        }
                        Err(error) => {
                            // Keep the successful refresh key unchanged so focus or the next
                            // session snapshot can retry a transient timeout/busy failure.
                            this.last_git_refresh_at = None;
                            tracing::debug!(%error, "Git context unavailable");
                        }
                    }
                    cx.notify();
                });
            } else {
                let _ = this.update_in(cx, |this, _, cx| {
                    this.git_request_pending = false;
                    this.last_git_refresh_at = None;
                    cx.notify();
                });
            }
        });
        self._tasks.push(task);
    }

    fn open_git_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.config.git_review.enabled {
            self.status_message = Some("Git Review is disabled in settings".to_owned());
            cx.notify();
            return;
        }
        if self.snapshot.cwd_is_remote {
            self.status_message =
                Some("Git Review currently supports local repositories only".to_owned());
            cx.notify();
            return;
        }
        let Some(root) = self.controller.git_context.repository_root.clone() else {
            self.status_message = Some("No Git repository is detected for this tab".to_owned());
            cx.notify();
            return;
        };
        self.git_review_open = true;
        self.git_review_error = None;
        self.status_message = Some("Opening Git Review…".to_owned());
        self.request_git_review(root, self.git_review_mode, window, cx);
    }

    fn request_git_review(
        &mut self,
        repository_root: PathBuf,
        mode: GitDiffMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_review_generation = self.git_review_generation.saturating_add(1);
        let generation = self.git_review_generation;
        self.git_review_loading = true;
        self.git_review_error = None;
        self.git_review_mode = mode;
        let mebibyte = 1024usize * 1024;
        let limits = GitReviewLimits {
            soft_limit_lines: self.config.git_review.soft_limit_lines,
            hard_limit_lines: self.config.git_review.hard_limit_lines,
            soft_limit_bytes: self
                .config
                .git_review
                .soft_limit_mib
                .saturating_mul(mebibyte),
            hard_limit_bytes: self
                .config
                .git_review
                .hard_limit_mib
                .saturating_mul(mebibyte),
            max_untracked_file_bytes: self
                .config
                .git_review
                .max_untracked_file_kib
                .saturating_mul(1024),
            word_diff: self.config.git_review.word_diff,
        };
        let request = GitReviewRequest {
            request_id: RequestId::new(),
            generation,
            repository_root,
            mode,
            timeout: Duration::from_millis(
                self.config
                    .ergonomics
                    .git
                    .timeout_ms
                    .saturating_mul(4)
                    .max(1_000),
            ),
            limits,
        };
        let Ok(receiver) = self.services.git_review.request(request) else {
            self.git_review_loading = false;
            self.git_review_error = Some("Git Review service is busy".to_owned());
            cx.notify();
            return;
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.git_review_generation != generation {
                    return;
                }
                this.git_review_loading = false;
                match result {
                    Ok(Ok(response)) if response.generation == generation => {
                        this.git_review_selected_file = this
                            .git_review_selected_file
                            .min(response.snapshot.files.len().saturating_sub(1));
                        this.git_review_snapshot = Some(Arc::new(response.snapshot));
                        this.git_review_error = None;
                        this.git_review_file_scroll
                            .set_offset(gpui::point(px(0.0), px(0.0)));
                        this.rebuild_git_review_rows();
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) => {
                        this.git_review_error = Some(error.to_string());
                    }
                    Err(_) => {
                        this.git_review_error =
                            Some("Git Review worker stopped unexpectedly".to_owned());
                    }
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
        cx.notify();
    }

    fn switch_git_review_mode(
        &mut self,
        mode: GitDiffMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.git_review_mode == mode && self.git_review_snapshot.is_some() {
            return;
        }
        if let Some(root) = self.controller.git_context.repository_root.clone() {
            self.git_review_selected_file = 0;
            self.request_git_review(root, mode, window, cx);
        }
    }

    fn rebuild_git_review_rows(&mut self) {
        self.git_review_render_rows = self
            .git_review_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.files.get(self.git_review_selected_file))
            .map_or_else(
                || Arc::from(Vec::<GitReviewRenderRow>::new()),
                |file| git_review_render_rows(file, self.git_review_layout),
            );
        self.git_review_unified_scroll = ScrollHandle::new();
        self.git_review_horizontal_scroll = ScrollHandle::new();
        self.git_review_diff_scroll = UniformListScrollHandle::new();
    }

    fn switch_git_review_layout(&mut self, layout: GitReviewLayout, cx: &mut Context<Self>) {
        if self.git_review_layout != layout {
            self.git_review_layout = layout;
            self.rebuild_git_review_rows();
            cx.notify();
        }
    }

    fn toggle_git_review_files(&mut self, cx: &mut Context<Self>) {
        self.git_review_files_visible = !self.git_review_files_visible;
        cx.notify();
    }

    fn close_git_review(&mut self, cx: &mut Context<Self>) {
        self.git_review_open = false;
        self.git_review_error = None;
        cx.notify();
    }

    fn refresh_editor_semantics(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().to_string();
        if text.trim().is_empty() || !self.composer_uses_shell_diagnostics(&text) {
            self.path_decorations.clear();
            self.command_decorations.clear();
            self.semantic_snapshot = SemanticDecorationSnapshot {
                generation: self.controller.editor_generation,
                text: Arc::from(text.clone()),
                spans: Vec::new(),
            };
        }

        // Diagnostics stay independent from semantic foreground. The patched pinned InputState
        // consumes style ranges without touching editor text or interaction state.
        let spans = semantic_input_spans(
            &text,
            self.controller.editor_generation,
            &self.semantic_snapshot,
            &self.command_decorations,
            &self.path_decorations,
        );
        let highlights = semantic_input_highlights(&spans);
        let sensitive =
            self.controller.editor_snapshot.password_like || likely_sensitive_draft(&text);

        tracing::debug!(
            target: "nexus::composer_semantics",
            generation = self.controller.editor_generation,
            text_bytes = text.len(),
            span_count = spans.len(),
            highlight_count = highlights.len(),
            text_preview = %semantic_debug_preview(&text, sensitive),
            renderer = "gpui-custom-byte-ranges",
            "publishing composer semantic ranges to InputState renderer"
        );
        for span in &spans {
            tracing::debug!(
                target: "nexus::composer_semantics",
                generation = self.controller.editor_generation,
                range_start = span.range.start,
                range_end = span.range.end,
                kind = ?span.kind,
                color_role = semantic_color_role(span.kind),
                token = %semantic_debug_range(&text, span.range, sensitive),
                "composer semantic render range"
            );
        }

        self.composer.update(cx, |input, cx| {
            if let Some(set) = input.diagnostics_mut() {
                set.clear();
            }
            input.set_custom_highlights(highlights, cx);
        });
    }

    fn trace_semantic_classification(&self, stage: &'static str) {
        if !tracing::enabled!(target: "nexus::composer_semantics", tracing::Level::DEBUG) {
            return;
        }
        let text = self.controller.editor_snapshot.text.as_ref();
        let sensitive =
            self.controller.editor_snapshot.password_like || likely_sensitive_draft(text);
        tracing::debug!(
            target: "nexus::composer_semantics",
            stage = stage,
            generation = self.controller.editor_generation,
            text_bytes = text.len(),
            text_preview = %semantic_debug_preview(text, sensitive),
            command_count = self.command_decorations.len(),
            semantic_span_count = self.semantic_snapshot.spans.len(),
            path_count = self.path_decorations.len(),
            "composer semantic classification snapshot"
        );
        for decoration in &self.command_decorations {
            tracing::debug!(
                target: "nexus::composer_semantics",
                stage = stage,
                generation = self.controller.editor_generation,
                range_start = decoration.range.start,
                range_end = decoration.range.end,
                state = ?decoration.state,
                detail = ?decoration.detail,
                token = %semantic_debug_range(text, decoration.range, sensitive),
                "command classification"
            );
        }
        for span in &self.semantic_snapshot.spans {
            tracing::debug!(
                target: "nexus::composer_semantics",
                stage = stage,
                generation = self.controller.editor_generation,
                range_start = span.range.start,
                range_end = span.range.end,
                kind = ?span.kind,
                color_role = semantic_color_role(span.kind),
                token = %semantic_debug_range(text, span.range, sensitive),
                "semantic foreground classification"
            );
        }
        for decoration in &self.path_decorations {
            tracing::debug!(
                target: "nexus::composer_semantics",
                stage = stage,
                generation = self.controller.editor_generation,
                range_start = decoration.range.start,
                range_end = decoration.range.end,
                state = ?decoration.state,
                token = %semantic_debug_range(text, decoration.range, sensitive),
                "path classification"
            );
        }
    }

    fn composer_uses_shell_diagnostics(&self, text: &str) -> bool {
        shell_diagnostics_enabled(
            self.overlay.as_ref().map(|overlay| overlay.picker.kind),
            text,
        )
    }

    fn reconcile_history(&mut self) {
        if !self.config.ergonomics.history.enabled || !self.config.ergonomics.history.record {
            return;
        }
        for block in &self.snapshot.blocks {
            let startup_history_allowed = self
                .workspace_context
                .as_ref()
                .is_some_and(|context| context.include_startup_history);
            if block.source == CommandSource::WorkspaceBootstrap && !startup_history_allowed {
                self.history_recorded.insert(block.id);
                self.history_completed.insert(block.id);
                continue;
            }
            if block.flags.private_submission {
                // Privacy is attached at submission time, not read from the current toggle.
                // Never call HistoryService::record/complete for a private block.
                self.history_recorded.insert(block.id);
                self.history_completed.insert(block.id);
                continue;
            }
            if self
                .workspace_context
                .as_ref()
                .is_some_and(|context| !context.history_record)
            {
                continue;
            }
            if self.history_recorded.insert(block.id) {
                let draft = HistoryRecordDraft {
                    command: block.command.clone(),
                    shell_family: self.shell_family().as_str().to_owned(),
                    profile_id: None,
                    session_id: block.session_id,
                    tab_lineage_id: self.tab_lineage_id,
                    block_id: block.id,
                    source: block.source,
                    cwd: block.cwd_before.clone(),
                    git_root: self.controller.git_context.repository_root.clone(),
                    git_branch: self
                        .controller
                        .git_context
                        .display_branch()
                        .map(ToOwned::to_owned),
                    project_workspace_id: self
                        .workspace_context
                        .as_ref()
                        .map(|context| context.workspace_id.to_string()),
                    session_template_id: self.history_session_template_id(),
                    workspace_generation: self
                        .workspace_context
                        .as_ref()
                        .map(|context| context.workspace_generation),
                    remote_context: self.snapshot.cwd_is_remote || block.flags.remote_context,
                    started_at: block.started_at.unwrap_or(block.created_at),
                    incognito: false,
                };
                let _ = self.services.history.record(draft);
            }
            if !block.is_running() && self.history_completed.insert(block.id) {
                let _ = self.services.history.complete(
                    block.id,
                    HistoryCompletion {
                        duration_ms: block.duration_ms,
                        exit_code: block.exit_code,
                        signal: block.signal,
                        cwd_after: block.cwd_after.clone(),
                    },
                );
            }
        }
    }

    fn maybe_trigger_next_command_prediction(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.config.ergonomics.autosuggestions.enabled
            || !self
                .config
                .ergonomics
                .autosuggestions
                .contextual_next_command
            || !self.config.ergonomics.history.enabled
        {
            self.controller
                .suppress_next_command(NextCommandSuppressReason::Disabled);
            return;
        }
        let Some(block) = self
            .snapshot
            .blocks
            .iter()
            .rev()
            .find(|block| !block.is_running() && block.completed_at.is_some())
            .cloned()
        else {
            return;
        };
        if self.next_command_last_triggered_block == Some(block.id) {
            return;
        }
        if block.session_id != self.session_id || !self.user_command_submitted {
            return;
        }
        if !next_command_user_block_source(block.source) {
            self.next_command_last_triggered_block = Some(block.id);
            self.controller
                .suppress_next_command(NextCommandSuppressReason::NonUserBlock);
            tracing::debug!(
                target: "nexus::next_command",
                block_id = %block.id,
                source = ?block.source,
                "next command prediction suppressed for non-user block"
            );
            return;
        }
        if self.history_incognito || block.flags.private_submission {
            self.next_command_last_triggered_block = Some(block.id);
            self.controller
                .suppress_next_command(NextCommandSuppressReason::PrivateMode);
            tracing::debug!(
                target: "nexus::next_command",
                block_id = %block.id,
                "next command prediction suppressed by private mode"
            );
            return;
        }
        if !self
            .services
            .history
            .command_is_safe_for_context(&block.command)
        {
            self.next_command_last_triggered_block = Some(block.id);
            self.controller
                .suppress_next_command(NextCommandSuppressReason::SensitiveCommand);
            tracing::debug!(
                target: "nexus::next_command",
                block_id = %block.id,
                "next command prediction suppressed for sensitive command"
            );
            return;
        }
        if !matches!(self.effective_mode(), InteractionMode::NativePrompt)
            || self.snapshot.active_block.is_some()
            || !self.snapshot.shell_integration_detected()
        {
            self.controller
                .suppress_next_command(NextCommandSuppressReason::PromptUnavailable);
            return;
        }
        self.next_command_last_triggered_block = Some(block.id);

        // Synchronize the editor snapshot only on the semantic completion edge. This is not
        // part of the PTY-output hot path, and it guarantees that the async result is tied to
        // the exact empty NativePrompt generation that requested it.
        self.update_editor_snapshot(window, cx);
        let editor = &self.controller.editor_snapshot;
        if !editor.text.is_empty()
            || editor.selection.is_some()
            || editor.ime_active
            || editor.paste_active
            || editor.password_like
        {
            self.controller
                .suppress_next_command(NextCommandSuppressReason::DraftBusy);
            return;
        }

        let generation = self.controller.begin_next_command_prediction(block.id);
        let request = HistoryTransitionRequest {
            request_generation: generation,
            completed_command: block.command.clone(),
            shell_family: self.shell_family().as_str().to_owned(),
            session_id: block.session_id,
            tab_lineage_id: self.tab_lineage_id,
            cwd: block.cwd_before.clone(),
            git_root: self.controller.git_context.repository_root.clone(),
            git_branch: self
                .controller
                .git_context
                .display_branch()
                .map(ToOwned::to_owned),
            project_workspace_id: self
                .workspace_context
                .as_ref()
                .map(|context| context.workspace_id.to_string()),
            session_template_id: self.history_session_template_id(),
            exit_code: block.exit_code,
            remote_context: self.snapshot.cwd_is_remote || block.flags.remote_context,
            max_examples: MAX_CONTEXTUAL_HISTORY_EXAMPLES,
        };
        let receiver = self.services.history.contextual_transitions(request);
        let requested_at = Instant::now();
        tracing::debug!(
            target: "nexus::next_command",
            generation,
            block_id = %block.id,
            remote = self.snapshot.cwd_is_remote,
            "next command contextual history query started"
        );
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let elapsed_ms = u64::try_from(requested_at.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = this.update_in(cx, |this, _window, cx| match result {
                Ok(Ok(result)) => {
                    if !this
                        .controller
                        .next_command_result_is_current(generation, block.id)
                    {
                        tracing::debug!(
                            target: "nexus::next_command",
                            generation,
                            block_id = %block.id,
                            elapsed_ms,
                            "stale next command history result dropped"
                        );
                        return;
                    }
                    tracing::debug!(
                        target: "nexus::next_command",
                        generation,
                        block_id = %block.id,
                        examples = result.transitions.len(),
                        exact_examples = result.exact_invocation_examples,
                        persistent_examples = result.persistent_cache_examples,
                        elapsed_ms,
                        "next command contextual history query completed"
                    );
                    let remote_preview_result = result.clone();
                    this.controller.apply_contextual_history_result(
                        block.id,
                        result,
                        this.config.ergonomics.autosuggestions.max_suggestion_bytes,
                    );
                    let candidate = this.validate_current_contextual_suggestion();
                    if let Some(candidate) = candidate {
                        tracing::info!(
                            target: "nexus::next_command",
                            generation,
                            block_id = %block.id,
                            source = ?candidate.source,
                            observations = candidate.observations,
                            confidence = candidate.confidence,
                            elapsed_ms,
                            "local contextual next command suggestion presented"
                        );
                    } else {
                        tracing::info!(
                            target: "nexus::next_command",
                            generation,
                            block_id = %block.id,
                            history_examples = remote_preview_result.transitions.len(),
                            elapsed_ms,
                            "local next command confidence insufficient; hypothetical server request prepared"
                        );
                        this.log_next_command_remote_preview(
                            generation,
                            block.id,
                            &remote_preview_result,
                        );
                    }
                    cx.notify();
                }
                Ok(Err(error)) => {
                    if this.controller.next_command_result_is_current(generation, block.id) {
                        this.controller
                            .invalidate_next_command(NextCommandSuppressReason::Stale);
                    }
                    tracing::warn!(
                        target: "nexus::next_command",
                        generation,
                        block_id = %block.id,
                        elapsed_ms,
                        %error,
                        "next command history query failed"
                    );
                }
                Err(error) => {
                    if this.controller.next_command_result_is_current(generation, block.id) {
                        this.controller
                            .invalidate_next_command(NextCommandSuppressReason::Stale);
                    }
                    tracing::debug!(
                        target: "nexus::next_command",
                        generation,
                        block_id = %block.id,
                        elapsed_ms,
                        %error,
                        "next command history response channel closed"
                    );
                }
            });
        });
        self._tasks.push(task);
    }

    fn validate_current_contextual_suggestion(&mut self) -> Option<NextCommandCandidate> {
        let mut excluded = HashSet::<String>::new();
        for _ in 0..MAX_RANKED_CONTEXTUAL_CANDIDATES {
            let Some(suggestion) = self.controller.suggestion.clone() else {
                return None;
            };
            if !matches!(
                suggestion.source,
                CompletionSource::ContextualHistory | CompletionSource::ContextualPrefix
            ) {
                return None;
            }
            if self.next_command_candidate_is_valid(&suggestion.full_text) {
                return self.controller.active_next_command_candidate();
            }
            tracing::debug!(
                target: "nexus::next_command",
                source = ?suggestion.source,
                "contextual next command candidate rejected by local command validity caches"
            );
            excluded.insert(suggestion.full_text.to_string());
            self.controller.reselect_contextual_candidate_excluding(
                &excluded,
                self.config.ergonomics.autosuggestions.max_suggestion_bytes,
            );
        }
        None
    }

    fn next_command_candidate_is_valid(&self, command: &str) -> bool {
        let mut snapshot = self.controller.editor_snapshot.clone();
        snapshot.text = Arc::from(command);
        snapshot.cursor_byte = command.len();
        snapshot.selection = None;
        snapshot.ime_active = false;
        snapshot.paste_active = false;
        snapshot.password_like = false;
        let decorations = self
            .services
            .completion
            .command_decorations_for_environment(
                &snapshot,
                self.workspace_context
                    .as_ref()
                    .map(|context| context.environment_digest.as_str()),
            );
        !decorations.iter().any(|decoration| {
            matches!(
                decoration.state,
                CommandValidityState::Missing
                    | CommandValidityState::KnownPrefix
                    | CommandValidityState::NotExecutablePath
                    | CommandValidityState::PermissionDenied
            )
        })
    }

    fn log_next_command_remote_preview(
        &self,
        generation: u64,
        completed_block_id: BlockId,
        history_result: &HistoryTransitionResult,
    ) {
        if self.history_incognito {
            return;
        }
        let Some(preview) =
            self.build_next_command_remote_preview(generation, completed_block_id, history_result)
        else {
            return;
        };
        tracing::debug!(
            target: "nexus::next_command",
            generation,
            preview = ?preview,
            "HYPOTHETICAL ONLY: this bounded/redacted payload would be eligible for a future server next-command request; no network request was made"
        );
    }

    fn build_next_command_remote_preview(
        &self,
        generation: u64,
        completed_block_id: BlockId,
        history_result: &HistoryTransitionResult,
    ) -> Option<NextCommandRemotePreview> {
        let block = self
            .snapshot
            .blocks
            .iter()
            .find(|block| block.id == completed_block_id)?;
        if block.flags.private_submission
            || !self
                .services
                .history
                .command_is_safe_for_context(&block.command)
        {
            return None;
        }
        let per_block_budget = (self.config.ai.max_context_bytes / 12).clamp(
            NEXT_COMMAND_MIN_BLOCK_CONTEXT_BYTES,
            NEXT_COMMAND_MAX_BLOCK_CONTEXT_BYTES,
        );
        let history_command_budget = (self.config.ai.max_context_bytes
            / MAX_CONTEXTUAL_HISTORY_EXAMPLES.saturating_mul(8).max(1))
        .clamp(256, 4 * 1024);
        let current_excerpt = next_command_output_excerpt(block, per_block_budget);
        let current_command =
            sanitize_context_fragment(&block.command, history_command_budget).text;
        let block_index = self
            .snapshot
            .blocks
            .iter()
            .position(|candidate| candidate.id == block.id)
            .unwrap_or_default();
        let block_context = NextCommandCompletedBlockContext {
            block_id: block.id,
            block_index,
            session_id: block.session_id,
            command: current_command,
            output_excerpt: current_excerpt.text,
            output_truncated: current_excerpt.truncated,
            exit_code: block.exit_code,
            cwd: block.cwd_before.clone(),
            shell: self.shell_family().as_str().to_owned(),
            git_branch: self
                .controller
                .git_context
                .display_branch()
                .map(ToOwned::to_owned),
            started_at: block.started_at.unwrap_or(block.created_at),
            completed_at: block.completed_at.unwrap_or(block.created_at),
            os: std::env::consts::OS.to_owned(),
            host_context: (!self.snapshot.cwd_is_remote && !block.flags.remote_context)
                .then(|| self.history_session_template_id())
                .flatten(),
            remote: self.snapshot.cwd_is_remote || block.flags.remote_context,
        };
        let recent_blocks = self
            .snapshot
            .blocks
            .iter()
            .rev()
            .filter(|candidate| {
                !candidate.is_running()
                    && candidate.completed_at.is_some()
                    && candidate.session_id == block.session_id
                    && (self.snapshot.cwd_is_remote || candidate.flags.remote_context)
                        == (self.snapshot.cwd_is_remote || block.flags.remote_context)
                    && !candidate.flags.private_submission
                    && next_command_user_block_source(candidate.source)
                    && self
                        .services
                        .history
                        .command_is_safe_for_context(&candidate.command)
            })
            .take(MAX_RECENT_BLOCK_CONTEXT)
            .map(|candidate| {
                let excerpt = next_command_output_excerpt(candidate, per_block_budget);
                NextCommandRecentBlock {
                    command: sanitize_context_fragment(&candidate.command, history_command_budget)
                        .text,
                    output_excerpt: excerpt.text,
                    output_truncated: excerpt.truncated,
                    exit_code: candidate.exit_code,
                    cwd: candidate.cwd_before.clone(),
                    git_branch: (candidate.id == block.id)
                        .then(|| {
                            self.controller
                                .git_context
                                .display_branch()
                                .map(ToOwned::to_owned)
                        })
                        .flatten(),
                    duration_ms: candidate.duration_ms,
                }
            })
            .collect::<Vec<_>>();
        let mut recent_blocks = recent_blocks;
        recent_blocks.reverse();
        let history_context = next_command_remote_history_context(
            history_result,
            history_command_budget,
            self.snapshot.cwd_is_remote || block.flags.remote_context,
        );
        let previous_feedback = self
            .controller
            .last_next_command_feedback()
            .map(|mut feedback| {
                feedback.predicted_command = Arc::from(
                    sanitize_context_fragment(&feedback.predicted_command, history_command_budget)
                        .text,
                );
                feedback.actual_command = feedback.actual_command.map(|command| {
                    Arc::from(sanitize_context_fragment(&command, history_command_budget).text)
                });
                feedback
            });
        Some(NextCommandRemotePreview {
            generation,
            session_id: self.session_id,
            tab_lineage_id: self.tab_lineage_id,
            prefix: sanitize_context_fragment(
                self.controller.editor_snapshot.text.as_ref(),
                history_command_budget,
            )
            .text,
            recent_blocks,
            rejected_suggestions: Vec::new(),
            history_context,
            system_context: NextCommandSystemContext {
                os: std::env::consts::OS.to_owned(),
                distribution: self.snapshot.shell_integration.remote_platform.clone(),
                shell_name: self.shell_family().as_str().to_owned(),
                shell_version: None,
                remote: self.snapshot.cwd_is_remote,
            },
            block_context,
            previous_feedback,
        })
    }

    fn handle_clipboard_request(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.snapshot.clipboard_request.clone() else {
            return;
        };
        match self.config.security.osc52 {
            Osc52Policy::Deny => {
                if let Some(session) = &self.session {
                    session.acknowledge_clipboard_request(request.id);
                }
                self.status_message =
                    Some("Blocked an OSC 52 clipboard write by policy.".to_owned());
            }
            Osc52Policy::Allow => {
                cx.write_to_clipboard(ClipboardItem::new_string(request.text));
                if let Some(session) = &self.session {
                    session.acknowledge_clipboard_request(request.id);
                }
                self.status_message =
                    Some("Copied terminal-provided text to the clipboard.".to_owned());
            }
            Osc52Policy::Ask => {
                if self
                    .clipboard_confirmation
                    .as_ref()
                    .is_none_or(|pending| pending.id != request.id)
                {
                    self.clipboard_confirmation = Some(request);
                }
            }
        }
    }

    fn resolve_clipboard_request(&mut self, allow: bool, cx: &mut Context<Self>) {
        let Some(request) = self.clipboard_confirmation.take() else {
            return;
        };
        if allow {
            cx.write_to_clipboard(ClipboardItem::new_string(request.text));
            self.status_message =
                Some("Copied terminal-provided text to the clipboard.".to_owned());
        } else {
            self.status_message = Some("Declined the OSC 52 clipboard request.".to_owned());
        }
        if let Some(session) = &self.session {
            session.acknowledge_clipboard_request(request.id);
        }
        cx.notify();
    }

    fn render_clipboard_confirmation(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let request = self
            .clipboard_confirmation
            .as_ref()
            .expect("clipboard request checked by caller");
        let preview = request.text.chars().take(240).collect::<String>();
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0000_0099))
            .child(
                div()
                    .w(px(460.0))
                    .rounded_lg()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_raised())
                    .p_5()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(Palette::foreground())
                            .child("Allow terminal clipboard write?"),
                    )
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(10.5))
                            .text_color(Palette::muted())
                            .child(format!(
                                "The foreground program requested OSC 52 selection {}.",
                                request.selection
                            )),
                    )
                    .child(
                        div()
                            .mt_3()
                            .max_h(px(120.0))
                            .overflow_y_scrollbar()
                            .rounded_md()
                            .bg(Palette::background())
                            .p_3()
                            .font_family(self.config.terminal.resolved_font_family().to_owned())
                            .text_size(px(10.5))
                            .text_color(Palette::muted())
                            .child(preview),
                    )
                    .child(
                        div()
                            .mt_4()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(action_button(
                                "deny-osc52",
                                "Deny",
                                cx.listener(|this, _, _, cx| {
                                    this.resolve_clipboard_request(false, cx);
                                }),
                            ))
                            .child(action_button(
                                "allow-osc52",
                                "Allow once",
                                cx.listener(|this, _, _, cx| {
                                    this.resolve_clipboard_request(true, cx);
                                }),
                            )),
                    ),
            )
    }

    fn handle_session_event(&mut self, event: SessionEvent) {
        match event {
            SessionEvent::ChildExited(code) => {
                if self.session_bootstrap_phase.is_pending() {
                    self.session_bootstrap_phase = SessionBootstrapPhase::Failed;
                }
                self.snapshot.status = SessionStatus::Exited;
                self.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
                self.status_message = Some(match code {
                    Some(code) => format!("Shell exited with code {code}"),
                    None => "Shell exited".to_owned(),
                });
            }
            SessionEvent::ReaderClosed => {
                if self.session_bootstrap_phase.is_pending() {
                    self.session_bootstrap_phase = SessionBootstrapPhase::Failed;
                }
                if !matches!(
                    self.snapshot.status,
                    SessionStatus::Exited | SessionStatus::Failed
                ) {
                    self.snapshot.status = SessionStatus::Disconnected;
                    self.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
                }
                self.status_message = Some("PTY output stream closed".to_owned());
            }
            SessionEvent::Warning(message) => {
                self.status_message = Some(message);
            }
            SessionEvent::Fatal(message) | SessionEvent::PaneCrashed(message) => {
                self.snapshot.status = SessionStatus::Failed;
                self.snapshot.interaction_mode = InteractionMode::ClassicTerminalFallback;
                self.session_bootstrap_phase = SessionBootstrapPhase::Failed;
                self.force_classic = true;
                self.status_message = Some(message);
            }
        }
    }

    fn open_history(&mut self, _: &OpenHistory, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.picker.kind == OverlayKind::History)
        {
            self.close_overlay(true, window, cx);
            return;
        }
        if !self.can_open_prompt_overlay() || !self.config.ergonomics.history.enabled {
            return;
        }
        self.open_block_menu = None;
        let draft = self.composer.read(cx).value().to_string();
        self.overlay = Some(OverlayModel {
            picker: PickerState::new(
                OverlayKind::History,
                draft.clone(),
                input_cursor_byte(&self.composer.read(cx)),
            ),
            request_generation: self.controller.overlay_generation.saturating_add(1),
            cwd_filter: false,
            repository_filter: false,
            workspace_search_mode: None,
            workspace_search_root: None,
            directory_navigation_root: None,
            opening_target: false,
        });
        self.controller.transition(ErgonomicsMode::HistoryOpen);
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
        self.refresh_history(draft, window, cx);
    }

    fn open_files(&mut self, _: &OpenFiles, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_open_prompt_overlay() || !self.config.ergonomics.file_picker.enabled {
            return;
        }
        self.open_block_menu = None;
        let input = self.composer.read(cx);
        let draft = input.value().to_string();
        let cursor = input_cursor_byte(&input);
        let cwd = self.effective_cwd();
        let token = token_at_cursor(
            &draft,
            cursor,
            Some(cwd),
            self.config.ergonomics.path_highlighting.safe_env_expansion,
        )
        .unwrap_or_else(|| nexus_intelligence::PathToken {
            range: ByteRange::new(cursor, cursor),
            raw: String::new(),
            expanded: Some(cwd.to_path_buf()),
            explicit_directory: Some(cwd.to_path_buf()),
            probable: true,
        });
        let root = token
            .explicit_directory
            .clone()
            .or_else(|| Some(self.effective_cwd().to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let request_generation = self.controller.overlay_generation.saturating_add(1);
        self.overlay = Some(OverlayModel {
            picker: PickerState::new(OverlayKind::Files, draft.clone(), cursor),
            request_generation,
            cwd_filter: false,
            repository_filter: false,
            workspace_search_mode: None,
            workspace_search_root: None,
            directory_navigation_root: None,
            opening_target: false,
        });
        self.controller.transition(ErgonomicsMode::FilePickerOpen);
        self.overlay_query.update(cx, |input, cx| {
            set_input_value(input, "", window, cx);
            input.focus(window, cx);
        });
        let cancellation = CancellationToken::new();
        self.controller
            .register_cancellation("files", cancellation.clone());
        let request = FileScanRequest {
            request_id: RequestId::new(),
            session_id: self.session_id,
            generation: request_generation,
            root,
            replacement: token.range,
            typed_prefix: file_name_query(&token.raw),
            remote_context: self.snapshot.cwd_is_remote,
            options: FileScanOptions {
                respect_gitignore: self.config.ergonomics.file_picker.respect_gitignore,
                show_hidden: self.config.ergonomics.file_picker.show_hidden,
                follow_symlinks: self.config.ergonomics.file_picker.follow_symlinks,
                max_candidates: self.config.ergonomics.file_picker.max_candidates,
                max_depth: self.config.ergonomics.file_picker.max_depth,
                ..FileScanOptions::default()
            },
            cancellation,
        };
        let replacement = token.range;
        let token_raw = token.raw;
        match self.services.filesystem.request(request) {
            Ok(receiver) => {
                if let Some(overlay) = self.overlay.as_mut() {
                    overlay.picker.loading = true;
                }
                let task = cx.spawn_in(window, async move |this, cx| {
                    while let Ok(batch) = receiver.recv_async().await {
                        let finished = batch.complete;
                        if this
                            .update_in(cx, |this, _, cx| {
                                this.apply_file_batch(batch, replacement, &token_raw);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                        if finished {
                            break;
                        }
                    }
                });
                self._tasks.push(task);
            }
            Err(error) => self.status_message = Some(error.to_string()),
        }
        cx.notify();
    }

    fn open_cwd_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_open_prompt_overlay() || !self.config.ergonomics.file_picker.enabled {
            return;
        }
        let root = self.effective_cwd().to_path_buf();
        if !root.is_dir() {
            self.status_message = Some(format!(
                "Current directory is unavailable: {}",
                root.display()
            ));
            cx.notify();
            return;
        }
        let draft = self.composer.read(cx).value().to_string();
        let cursor = input_cursor_byte(&self.composer.read(cx));
        let request_generation = self.controller.overlay_generation.saturating_add(1);
        let mut picker = PickerState::new(OverlayKind::Files, draft, cursor);
        if let Some(parent) = root.parent() {
            picker.append_items([directory_navigation_item(
                parent.to_path_buf(),
                "..",
                "parent",
            )]);
        }
        self.overlay = Some(OverlayModel {
            picker,
            request_generation,
            cwd_filter: false,
            repository_filter: false,
            workspace_search_mode: None,
            workspace_search_root: None,
            directory_navigation_root: Some(root.clone()),
            opening_target: false,
        });
        self.controller.transition(ErgonomicsMode::FilePickerOpen);
        self.overlay_query.update(cx, |input, cx| {
            set_input_value(input, "", window, cx);
            input.focus(window, cx);
        });
        let cancellation = CancellationToken::new();
        self.controller
            .register_cancellation("cwd-browser", cancellation.clone());
        let request = FileScanRequest {
            request_id: RequestId::new(),
            session_id: self.session_id,
            generation: request_generation,
            root,
            replacement: ByteRange::new(cursor, cursor),
            typed_prefix: String::new(),
            remote_context: false,
            options: FileScanOptions {
                respect_gitignore: false,
                show_hidden: self.config.ergonomics.file_picker.show_hidden,
                follow_symlinks: false,
                max_candidates: 512,
                max_depth: 1,
                deadline: Duration::from_millis(750),
                ..FileScanOptions::default()
            },
            cancellation,
        };
        match self.services.filesystem.request(request) {
            Ok(receiver) => {
                if let Some(overlay) = self.overlay.as_mut() {
                    overlay.picker.loading = true;
                }
                let task = cx.spawn_in(window, async move |this, cx| {
                    while let Ok(batch) = receiver.recv_async().await {
                        let finished = batch.complete;
                        if this
                            .update_in(cx, |this, _, cx| {
                                this.apply_file_batch(batch, ByteRange::new(cursor, cursor), "");
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                        if finished {
                            break;
                        }
                    }
                });
                self._tasks.push(task);
            }
            Err(error) => self.status_message = Some(error.to_string()),
        }
        cx.notify();
    }

    fn open_internal_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_open_prompt_overlay() {
            return;
        }
        let input = self.composer.read(cx);
        let draft = input.value().to_string();
        let cursor = input_cursor_byte(&input);
        if internal_command_query(&draft).is_none() {
            return;
        }
        let mut picker = PickerState::new(OverlayKind::Commands, draft.clone(), cursor);
        picker.replace_items(
            INTERNAL_COMMANDS
                .into_iter()
                .map(internal_command_item)
                .collect(),
        );
        picker.set_query(internal_command_query(&draft).unwrap_or_default());
        self.overlay = Some(OverlayModel {
            picker,
            request_generation: self.controller.overlay_generation.saturating_add(1),
            cwd_filter: false,
            repository_filter: false,
            workspace_search_mode: None,
            workspace_search_root: None,
            directory_navigation_root: None,
            opening_target: false,
        });
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn refresh_internal_commands(&mut self, draft: &str, cx: &mut Context<Self>) {
        if let Some(overlay) = self.overlay.as_mut()
            && overlay.picker.kind == OverlayKind::Commands
        {
            overlay
                .picker
                .set_query(internal_command_query(draft).unwrap_or_default());
            cx.notify();
        }
    }

    fn open_skills_from_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_open_prompt_overlay() || self.overlay.is_some() {
            return;
        }
        let draft = self.composer.read(cx).value().to_string();
        if !draft.starts_with("/skill ") {
            return;
        }
        let cwd = self.effective_cwd().to_path_buf();
        self.services.skills.refresh_for_workspace(Some(&cwd));
        let request_generation = self.controller.overlay_generation.saturating_add(1);
        let cursor = input_cursor_byte(&self.composer.read(cx));
        let mut picker = PickerState::new(OverlayKind::Skills, draft.clone(), cursor);
        picker.replace_items(
            self.services
                .skills
                .summaries()
                .into_iter()
                .map(skill_item)
                .collect(),
        );
        picker.set_query(skill_query(&draft));
        self.overlay = Some(OverlayModel {
            picker,
            request_generation,
            cwd_filter: false,
            repository_filter: false,
            workspace_search_mode: None,
            workspace_search_root: Some(cwd),
            directory_navigation_root: None,
            opening_target: false,
        });
        self.controller.transition(ErgonomicsMode::CompletionOpen);
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn refresh_skills(&mut self, draft: &str, cx: &mut Context<Self>) {
        if let Some(overlay) = self.overlay.as_mut()
            && overlay.picker.kind == OverlayKind::Skills
        {
            overlay.picker.set_query(skill_query(draft));
            cx.notify();
        }
    }

    fn dispatch_skill_command(
        &mut self,
        command: nexus_skills::SkillCliCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cwd = self.effective_cwd().to_path_buf();
        let service = self.services.skills.clone();
        self.composer
            .update(cx, |input, cx| set_input_value(input, "", window, cx));
        self.last_editor_text.clear();
        self.close_overlay(false, window, cx);
        self.mini_app_panel = Some(MiniAppPanelState::Preparing {
            id: "skill-command".to_owned(),
            name: "Skills".to_owned(),
        });
        self.status_message = Some("Processing skill command…".to_owned());
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("host-skill-command".to_owned())
            .spawn(move || {
                let _ = sender.send(service.execute_cli(command, cwd));
            });
        if let Err(error) = spawn {
            self.mini_app_panel = Some(MiniAppPanelState::Failed {
                name: "Skills".to_owned(),
                message: format!("Could not start skill command worker: {error}"),
            });
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Ok(SkillCommandOutcome::Browse)) => {
                        this.mini_app_panel = None;
                        this.composer.update(cx, |input, cx| {
                            set_input_value(input, "/skill ", window, cx);
                            input.focus(window, cx);
                        });
                        "/skill ".clone_into(&mut this.last_editor_text);
                        this.open_skills_from_composer(window, cx);
                    }
                    Ok(Ok(SkillCommandOutcome::Prepared(prepared))) => {
                        this.run_prepared_skill(prepared, window, cx);
                    }
                    Ok(Ok(SkillCommandOutcome::Notice(notice))) => {
                        this.show_skill_notice(notice);
                    }
                    Ok(Err(error)) => {
                        this.status_message = Some(brief_status(&error.to_string()));
                        this.mini_app_panel = Some(MiniAppPanelState::Failed {
                            name: "Skills".to_owned(),
                            message: error.to_string(),
                        });
                    }
                    Err(_) => {
                        let message = "Skill command worker stopped unexpectedly".to_owned();
                        this.status_message = Some(message.clone());
                        this.mini_app_panel = Some(MiniAppPanelState::Failed {
                            name: "Skills".to_owned(),
                            message,
                        });
                    }
                }
                this.update_editor_snapshot(window, cx);
                cx.notify();
            });
        });
        self._tasks.push(task);
        cx.notify();
    }

    fn show_skill_notice(&mut self, notice: SkillCommandNotice) {
        self.status_message = Some(brief_status(&notice.message));
        self.mini_app_panel = Some(MiniAppPanelState::Notice {
            title: notice.title,
            message: notice.message,
            level: notice.level,
        });
    }

    fn open_skill_gui(
        &mut self,
        summary: SkillSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.overlay.take();
        self.controller.cancel_all();
        self.mini_app_launch_args.update(cx, |input, cx| {
            set_input_value(input, "", window, cx);
        });
        self.mini_app_panel = Some(MiniAppPanelState::Launch(MiniAppLaunchState {
            summary,
            paths: Vec::new(),
            arguments: Vec::new(),
            argument_editor_open: false,
        }));
        cx.notify();
    }

    fn run_skill_gui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MiniAppPanelState::Launch(launch)) = self.mini_app_panel.take() else {
            return;
        };
        let arguments =
            match skill_gui_arguments(&launch.summary, &launch.paths, launch.arguments.clone()) {
                Ok(arguments) => arguments,
                Err(message) => {
                    self.status_message = Some(brief_status(&message));
                    self.mini_app_panel = Some(MiniAppPanelState::Launch(launch));
                    cx.notify();
                    return;
                }
            };
        if arguments.len() < launch.summary.minimum_argument_count {
            self.status_message = Some(format!(
                "{} requires at least {} arguments",
                launch.summary.name, launch.summary.minimum_argument_count
            ));
            self.mini_app_panel = Some(MiniAppPanelState::Launch(launch));
            cx.notify();
            return;
        }
        self.prepare_skill_with_arguments(launch.summary, arguments, window, cx);
    }

    fn toggle_skill_gui_argument_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MiniAppPanelState::Launch(launch)) = self.mini_app_panel.as_mut() else {
            return;
        };
        launch.argument_editor_open = !launch.argument_editor_open;
        if launch.argument_editor_open {
            self.mini_app_launch_args
                .update(cx, |input, cx| input.focus(window, cx));
        } else {
            self.mini_app_launch_args.update(cx, |input, cx| {
                set_input_value(input, "", window, cx);
            });
        }
        cx.notify();
    }

    fn add_skill_gui_argument(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.mini_app_launch_args.read(cx).value().trim().to_owned();
        if value.is_empty() {
            self.status_message = Some("Enter an argument before adding it".to_owned());
            cx.notify();
            return;
        }
        let parsed = parse_skill_cli(&format!("/skill placeholder {value}"));
        let arguments = match parsed {
            Ok(Some(nexus_skills::SkillCliCommand::Run { arguments, .. }))
                if !arguments.is_empty() =>
            {
                arguments
            }
            Ok(_) => {
                self.status_message = Some("No argument was parsed".to_owned());
                cx.notify();
                return;
            }
            Err(error) => {
                self.status_message = Some(brief_status(&error.to_string()));
                cx.notify();
                return;
            }
        };
        let Some(MiniAppPanelState::Launch(launch)) = self.mini_app_panel.as_mut() else {
            return;
        };
        launch.arguments.extend(arguments);
        launch.argument_editor_open = false;
        self.mini_app_launch_args.update(cx, |input, cx| {
            set_input_value(input, "", window, cx);
        });
        self.status_message = None;
        cx.notify();
    }

    fn remove_skill_gui_argument(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(MiniAppPanelState::Launch(launch)) = self.mini_app_panel.as_mut() else {
            return;
        };
        if index < launch.arguments.len() {
            launch.arguments.remove(index);
            cx.notify();
        }
    }

    fn add_paths_to_skill_gui(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let mut rejected = 0usize;
        {
            let Some(MiniAppPanelState::Launch(launch)) = self.mini_app_panel.as_mut() else {
                return;
            };
            for path in paths {
                let accepted = if path.is_dir() {
                    launch.summary.ui.accepts_directories
                } else if path.is_file() {
                    launch.summary.ui.accepts_files
                } else {
                    false
                };
                if !accepted {
                    rejected = rejected.saturating_add(1);
                    continue;
                }
                if !launch.paths.iter().any(|existing| existing == path) {
                    if !launch.summary.ui.allow_multiple {
                        launch.paths.clear();
                    }
                    launch.paths.push(path.clone());
                    if !launch.summary.ui.allow_multiple {
                        break;
                    }
                }
            }
        }
        if rejected > 0 {
            self.status_message = Some(format!(
                "Ignored {rejected} path(s) that are not accepted by this mini-app form"
            ));
        }
        cx.notify();
    }

    fn pick_skill_gui_paths(
        &mut self,
        directories: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("host-skill-file-picker".to_owned())
            .spawn(move || {
                let _ = sender.send(choose_local_skill_paths(directories));
            });
        if let Err(error) = spawn {
            self.status_message = Some(format!("Could not open file picker: {error}"));
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _, cx| match result {
                Ok(Ok(paths)) => this.add_paths_to_skill_gui(&paths, cx),
                Ok(Err(error)) => {
                    this.status_message = Some(brief_status(&error));
                    cx.notify();
                }
                Err(_) => {
                    this.status_message = Some("File picker stopped unexpectedly".to_owned());
                    cx.notify();
                }
            });
        });
        self._tasks.push(task);
    }

    fn remove_skill_gui_path(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(MiniAppPanelState::Launch(launch)) = self.mini_app_panel.as_mut() else {
            return;
        };
        if index < launch.paths.len() {
            launch.paths.remove(index);
            cx.notify();
        }
    }

    fn prepare_skill_with_arguments(
        &mut self,
        summary: SkillSummary,
        arguments: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = summary.id.clone();
        let name = summary.name.clone();
        let cwd = self.effective_cwd().to_path_buf();
        self.mini_app_panel = Some(MiniAppPanelState::Preparing {
            id: id.clone(),
            name: name.clone(),
        });
        self.status_message = Some(format!("Inspecting {name}…"));
        let service = self.services.skills.clone();
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("host-skill-prepare".to_owned())
            .spawn(move || {
                let result = service
                    .prepare_with_arguments(&id, cwd, arguments)
                    .map(Arc::new);
                let _ = sender.send(result);
            });
        if let Err(error) = spawn {
            self.mini_app_panel = Some(MiniAppPanelState::Failed {
                name,
                message: format!("Could not start mini-app validation: {error}"),
            });
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Ok(prepared)) => this.run_prepared_skill(prepared, window, cx),
                    Ok(Err(error)) => {
                        this.status_message = Some(brief_status(&error.to_string()));
                        this.mini_app_panel = Some(MiniAppPanelState::Failed {
                            name: "Mini-app".to_owned(),
                            message: error.to_string(),
                        });
                    }
                    Err(_) => {
                        let message = "Mini-app validation worker stopped unexpectedly".to_owned();
                        this.status_message = Some(message.clone());
                        this.mini_app_panel = Some(MiniAppPanelState::Failed {
                            name: "Mini-app".to_owned(),
                            message,
                        });
                    }
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
        cx.notify();
    }

    fn approve_pending_skill(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(MiniAppPanelState::Permission { name, prompt }) = self.mini_app_panel.take()
        else {
            return;
        };
        if prompt.allow_once() {
            self.status_message = Some(format!("Continuing {name}…"));
            self.mini_app_panel = Some(MiniAppPanelState::Running { name });
        } else {
            self.status_message = Some("Permission request expired".to_owned());
            self.mini_app_panel = Some(MiniAppPanelState::Failed {
                name,
                message: "Permission request expired before it could be approved".to_owned(),
            });
        }
        cx.notify();
    }

    fn deny_pending_skill(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(MiniAppPanelState::Permission { name, prompt }) = self.mini_app_panel.take()
        else {
            return;
        };
        let _ = prompt.deny();
        self.status_message = Some(format!("Denied permission for {name}"));
        self.mini_app_panel = Some(MiniAppPanelState::Failed {
            name,
            message: "The requested operation was denied. No higher privilege was granted."
                .to_owned(),
        });
        cx.notify();
    }

    fn run_prepared_skill(
        &mut self,
        prepared: Arc<PreparedSkillAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = prepared.package.manifest.name.clone();
        self.mini_app_panel = Some(MiniAppPanelState::Running { name: name.clone() });
        self.status_message = Some(format!("Running {name}…"));
        let receiver = match prepared.start() {
            Ok(receiver) => receiver,
            Err(error) => {
                self.mini_app_panel = Some(MiniAppPanelState::Failed {
                    name,
                    message: format!("Could not start mini-app runtime: {error}"),
                });
                cx.notify();
                return;
            }
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = receiver.recv_async().await {
                let terminal = matches!(
                    &event,
                    MiniAppRuntimeEvent::Completed(_) | MiniAppRuntimeEvent::Failed { .. }
                );
                let _ = this.update_in(cx, |this, _, cx| {
                    match event {
                        MiniAppRuntimeEvent::PermissionRequested(prompt) => {
                            let name = prompt.request.package_name.clone();
                            this.status_message = Some(format!(
                                "{name} is waiting for permission: {}",
                                prompt.request.operation
                            ));
                            this.mini_app_panel =
                                Some(MiniAppPanelState::Permission { name, prompt });
                        }
                        MiniAppRuntimeEvent::Completed(result) => {
                            this.status_message = Some(format!(
                                "{} completed in {} ms",
                                result.package_name,
                                result.duration.as_millis()
                            ));
                            if this.config.skills.emit_completion_block {
                                this.append_mini_app_result_block(result.as_ref());
                            }
                            this.mini_app_panel = Some(MiniAppPanelState::Completed { result });
                        }
                        MiniAppRuntimeEvent::Failed {
                            package_name,
                            message,
                        } => {
                            this.status_message =
                                Some(format!("{package_name} failed · see the mini-app panel"));
                            this.mini_app_panel = Some(MiniAppPanelState::Failed {
                                name: package_name,
                                message,
                            });
                        }
                    }
                    cx.notify();
                });
                if terminal {
                    break;
                }
            }
        });
        self._tasks.push(task);
        cx.notify();
    }

    fn append_mini_app_result_block(&mut self, result: &MiniAppRunResult) {
        let mut command = format!("/skill {}", result.package_id);
        if !result.arguments.is_empty() {
            command.push(' ');
            command.push_str(&result.arguments.join(" "));
        }
        let cwd = Some(self.effective_cwd().to_path_buf());
        let mut block = BlockRecord::submitted(
            self.session_id,
            self.snapshot.pane_id,
            command,
            CommandSource::Api,
            cwd.clone(),
            self.snapshot.visual_epoch,
        );
        block.mark_running(true);
        let mut lines = result
            .warnings
            .iter()
            .map(|line| format!("Warning: {line}"))
            .chain(result.headings.iter().cloned())
            .chain(result.markdown.iter().cloned())
            .chain(result.stdout.iter().cloned())
            .chain(result.logs.iter().cloned())
            .take(self.config.blocks.max_materialized_lines_per_block.max(1))
            .collect::<Vec<_>>();
        if lines.is_empty() {
            lines.push(format!(
                "{} completed without textual output.",
                result.package_name
            ));
        }
        block.output = Arc::new(
            lines
                .iter()
                .map(|line| StyledLine {
                    runs: vec![StyledRun {
                        text: line.clone(),
                        style: TextStyle::default(),
                        hyperlink: None,
                    }],
                    wrapped: false,
                })
                .collect(),
        );
        block.output_start_line = 0;
        block.output_total_lines = block.output.len();
        block.plain_output_cache = Some(lines.join("\n"));
        let exit_code = if result.processes.iter().all(|process| process.success) {
            Some(0)
        } else {
            Some(1)
        };
        block.complete(exit_code, cwd);
        block.duration_ms = u64::try_from(result.duration.as_millis()).ok();
        block
            .diagnostics
            .push("Synthetic mini-app completion block".to_owned());
        self.mini_app_blocks.push(block.clone());
        self.snapshot.blocks.push(block);
        self.snapshot
            .blocks
            .sort_by(|left, right| left.created_at.cmp(&right.created_at));
        self.pending_scroll_to_tail = true;
    }

    fn dismiss_mini_app_panel(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(MiniAppPanelState::Permission { prompt, .. }) = self.mini_app_panel.as_ref() {
            let _ = prompt.deny();
        }
        self.mini_app_panel = None;
        cx.notify();
    }

    fn open_workspace_search(
        &mut self,
        _: &OpenWorkspaceSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_workspace_search_mode(WorkspaceSearchMode::Combined, window, cx);
    }

    fn open_quick_open(&mut self, _: &OpenQuickOpen, window: &mut Window, cx: &mut Context<Self>) {
        self.open_workspace_search_mode(WorkspaceSearchMode::Path, window, cx);
    }

    fn open_workspace_search_mode(
        &mut self,
        mode: WorkspaceSearchMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_open_prompt_overlay()
            || !self.config.omnibox.enabled
            || !self.config.workspace_search.enabled
        {
            return;
        }
        if matches!(self.snapshot.pane_kind, PaneKind::Ssh { .. }) || self.snapshot.cwd_is_remote {
            self.status_message = Some(
                "Workspace file search is disabled in SSH sessions until remote search is available."
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        if self.overlay.as_ref().is_some_and(|overlay| {
            overlay.picker.kind == OverlayKind::WorkspaceSearch
                && overlay.workspace_search_mode == Some(mode)
        }) {
            self.close_overlay(true, window, cx);
            return;
        }
        self.open_block_menu = None;
        if let Some(token) = self.workspace_search_cancellation.take() {
            token.cancel();
        }
        let input = self.composer.read(cx);
        let shell_draft = input.value().to_string();
        let cursor = input_cursor_byte(&input);
        let search_draft = if self.config.omnibox.preserve_mode_drafts {
            self.workspace_search_draft.clone()
        } else {
            String::new()
        };
        let request_generation = self.controller.overlay_generation.saturating_add(1);
        let workspace_search_root = self
            .workspace_context
            .as_ref()
            .map(|context| context.workspace_root.clone())
            .or_else(|| self.controller.git_context.repository_root.clone())
            .unwrap_or_else(|| self.effective_cwd().to_path_buf());
        self.overlay = Some(OverlayModel {
            picker: PickerState::new(OverlayKind::WorkspaceSearch, shell_draft, cursor),
            request_generation,
            cwd_filter: false,
            repository_filter: false,
            workspace_search_mode: Some(mode),
            workspace_search_root: Some(workspace_search_root),
            directory_navigation_root: None,
            opening_target: false,
        });
        self.controller.transition(ErgonomicsMode::FilePickerOpen);
        self.programmatic_history_change = true;
        self.composer.update(cx, |input, cx| {
            set_input_value(input, &search_draft, window, cx);
            input.focus(window, cx);
        });
        self.last_editor_text.clone_from(&search_draft);
        self.refresh_workspace_search(search_draft, window, cx);
        cx.notify();
    }

    fn refresh_workspace_search(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((mode, root)) = self
            .overlay
            .as_ref()
            .filter(|overlay| overlay.picker.kind == OverlayKind::WorkspaceSearch)
            .and_then(|overlay| {
                Some((
                    overlay.workspace_search_mode?,
                    overlay.workspace_search_root.clone()?,
                ))
            })
        else {
            return;
        };
        self.workspace_search_draft.clone_from(&query);
        self.workspace_search_matches.clear();
        if let Some(token) = self.workspace_search_cancellation.take() {
            token.cancel();
        }
        let cancellation = CancellationToken::new();
        self.workspace_search_cancellation = Some(cancellation.clone());
        let workspace_id = self
            .workspace_context
            .as_ref()
            .map(|context| context.workspace_id.to_string());
        let config = self.config.workspace_search.clone();
        let generation = if let Some(overlay) = self.overlay.as_mut() {
            overlay.request_generation = overlay.request_generation.saturating_add(1);
            overlay.picker.loading = !query.trim().is_empty();
            overlay.picker.truncated = false;
            overlay.picker.progress = None;
            overlay.picker.set_query("");
            overlay.picker.replace_items(Vec::new());
            overlay.request_generation
        } else {
            return;
        };
        if query.trim().is_empty() {
            cx.notify();
            return;
        }
        let service = self.services.workspace_search.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            Timer::after(Duration::from_millis(config.debounce_ms)).await;
            if cancellation.is_cancelled() {
                return;
            }
            let mut request = WorkspaceSearchRequest::interactive(root, query);
            request.workspace_id = workspace_id;
            request.workspace_generation = generation;
            request.mode = mode;
            request.max_results = config.max_results;
            request.max_preview_bytes = config.max_preview_kib.saturating_mul(1024);
            request.max_file_bytes = (config.max_file_mib as u64).saturating_mul(1024 * 1024);
            request.timeout = Duration::from_millis(config.timeout_ms);
            request.respect_gitignore = config.respect_gitignore;
            request.include_hidden = config.include_hidden;
            request.cancellation.clone_from(&cancellation);
            let receiver = match service.search(request) {
                Ok(receiver) => receiver,
                Err(error) => {
                    let _ = this.update_in(cx, |this, _, cx| {
                        if let Some(overlay) = this.overlay.as_mut()
                            && overlay.picker.kind == OverlayKind::WorkspaceSearch
                            && overlay.request_generation == generation
                        {
                            overlay.picker.loading = false;
                            overlay.opening_target = false;
                            this.status_message = Some(error.to_string());
                        }
                        cx.notify();
                    });
                    return;
                }
            };
            while let Ok(batch) = receiver.recv_async().await {
                let final_batch = batch.final_state.is_some();
                if this
                    .update_in(cx, |this, _, cx| {
                        this.apply_workspace_search_batch(batch);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                if final_batch {
                    break;
                }
            }
        });
        self._tasks.push(task);
        cx.notify();
    }

    fn apply_workspace_search_batch(
        &mut self,
        batch: nexus_workspace_search::WorkspaceSearchBatch,
    ) {
        let Some(overlay) = self.overlay.as_mut() else {
            return;
        };
        if overlay.picker.kind != OverlayKind::WorkspaceSearch
            || overlay.request_generation != batch.workspace_generation
        {
            return;
        }
        self.workspace_search_matches
            .extend(batch.matches.iter().cloned());
        overlay
            .picker
            .append_items(batch.matches.into_iter().map(workspace_search_item));
        overlay.picker.truncated |= batch.truncated;
        overlay.picker.progress = Some((
            batch.total_matches,
            self.config.workspace_search.max_results,
        ));
        if let Some(state) = batch.final_state {
            overlay.picker.loading = false;
            match state {
                WorkspaceSearchCompletionState::Completed
                | WorkspaceSearchCompletionState::Canceled => {}
                WorkspaceSearchCompletionState::TimedOut => {
                    self.status_message =
                        Some("Workspace search timed out; partial results are shown".to_owned());
                }
                WorkspaceSearchCompletionState::Failed => {
                    self.status_message = batch
                        .error
                        .or_else(|| Some("Workspace search failed".to_owned()));
                }
            }
        }
    }

    fn open_workspace_search_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut overlay) = self.overlay.take() else {
            return;
        };
        if overlay.picker.kind != OverlayKind::WorkspaceSearch {
            self.overlay = Some(overlay);
            return;
        }
        let Some(root) = overlay.workspace_search_root.clone() else {
            self.status_message = Some("Workspace search root is unavailable".to_owned());
            self.overlay = Some(overlay);
            cx.notify();
            return;
        };
        let entries = overlay
            .picker
            .ranked
            .iter()
            .filter_map(|row| match &row.item.payload {
                OverlayPayload::WorkspaceSearch(found) => Some(found.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        if entries.is_empty() {
            self.overlay = Some(overlay);
            return;
        }
        let selected_index = overlay
            .picker
            .selected_index()
            .unwrap_or(0)
            .min(entries.len().saturating_sub(1));
        overlay.picker.loading = false;
        overlay.opening_target = false;
        if let Some(token) = self.workspace_search_cancellation.take() {
            token.cancel();
        }
        let query = self.composer.read(cx).value().to_string();
        self.workspace_search_review = Some(WorkspaceSearchReviewState {
            return_overlay: overlay,
            root,
            query,
            entries: Arc::from(entries),
            all_matches: Arc::from(self.workspace_search_matches.clone()),
            selected_index,
            files_visible: true,
            preview_generation: 0,
            preview_loading: false,
            preview: None,
            preview_error: None,
            file_scroll: ScrollHandle::new(),
            content_scroll: ScrollHandle::new(),
        });
        self.request_workspace_search_preview(selected_index, window, cx);
        cx.notify();
    }

    fn request_workspace_search_preview(
        &mut self,
        selected_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self.workspace_search_review.as_mut() else {
            return;
        };
        if review.entries.is_empty() {
            return;
        }
        review.selected_index = selected_index.min(review.entries.len().saturating_sub(1));
        review.preview_generation = review.preview_generation.saturating_add(1);
        if !self.config.workspace_search.show_preview {
            review.preview_loading = false;
            review.preview = None;
            review.preview_error = None;
            review.content_scroll = ScrollHandle::new();
            cx.notify();
            return;
        }
        review.preview_loading = true;
        review.preview = None;
        review.preview_error = None;
        review.content_scroll = ScrollHandle::new();
        let generation = review.preview_generation;
        let root = review.root.clone();
        let query = review.query.clone();
        let selected_path = review.entries[review.selected_index].relative_path.clone();
        let matches = review
            .all_matches
            .iter()
            .filter(|entry| entry.relative_path == selected_path)
            .cloned()
            .collect::<Vec<_>>();
        let max_file_bytes =
            (self.config.workspace_search.max_file_mib as u64).saturating_mul(1024 * 1024);
        let (sender, receiver) = flume::bounded(1);
        let spawn = std::thread::Builder::new()
            .name("nexus-search-preview".to_owned())
            .spawn(move || {
                let result = build_workspace_search_preview(
                    &root,
                    &selected_path,
                    &query,
                    &matches,
                    3,
                    max_file_bytes,
                );
                let _ = sender.send(result);
            });
        if let Err(error) = spawn {
            review.preview_loading = false;
            review.preview_error = Some(format!("Could not start search preview: {error}"));
            cx.notify();
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _, cx| {
                let Some(review) = this.workspace_search_review.as_mut() else {
                    return;
                };
                if review.preview_generation != generation {
                    return;
                }
                review.preview_loading = false;
                match result {
                    Ok(Ok(preview)) => {
                        review.preview = Some(Arc::new(preview));
                    }
                    Ok(Err(error)) => review.preview_error = Some(error),
                    Err(_) => {
                        review.preview_error =
                            Some("Search preview worker stopped unexpectedly".to_owned())
                    }
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    fn close_workspace_search_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut review) = self.workspace_search_review.take() else {
            return;
        };
        if let Some(selected) = review.entries.get(review.selected_index) {
            review.return_overlay.picker.selected_id =
                Some(workspace_search_path_key(&selected.relative_path));
        }
        self.workspace_search_draft.clone_from(&review.query);
        self.overlay = Some(review.return_overlay);
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn open_workspace_search_review_target(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.workspace_search_review.as_ref() else {
            return;
        };
        let Some(found) = review.entries.get(review.selected_index) else {
            return;
        };
        let target = review.root.join(&found.relative_path);
        let location = TargetLocation {
            line: found.line,
            column: found.column,
        };
        self.status_message = Some(
            if target.is_dir() {
                open_local_target_with_system_checked(&target)
            } else {
                open_target_local(&target, location)
            }
            .map_or_else(
                |error| error,
                |()| format!("Opening {}", found.relative_path.display()),
            ),
        );
        cx.notify();
    }

    fn reveal_workspace_search_review_target(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.workspace_search_review.as_ref() else {
            return;
        };
        let Some(found) = review.entries.get(review.selected_index) else {
            return;
        };
        let target = review.root.join(&found.relative_path);
        self.status_message = Some(reveal_local_target(&target).map_or_else(
            |error| error,
            |()| format!("Revealing {}", found.relative_path.display()),
        ));
        cx.notify();
    }

    fn toggle_workspace_search_review_files(&mut self, cx: &mut Context<Self>) {
        if let Some(review) = self.workspace_search_review.as_mut() {
            review.files_visible = !review.files_visible;
            cx.notify();
        }
    }

    fn open_completion(&mut self, _: &OpenCompletion, window: &mut Window, cx: &mut Context<Self>) {
        self.open_completion_with_trigger(CompletionTrigger::Explicit, window, cx);
    }

    fn open_completion_with_trigger(
        &mut self,
        trigger: CompletionTrigger,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_open_completion_overlay() || !self.config.ergonomics.completion.enabled {
            return;
        }
        self.open_block_menu = None;
        let input = self.composer.read(cx);
        let draft = input.value().to_string();
        let cursor = input_cursor_byte(&input);
        let cwd = self.effective_cwd().to_path_buf();
        let request_generation = self.controller.overlay_generation.saturating_add(1);
        self.overlay = Some(OverlayModel {
            picker: PickerState::new(OverlayKind::Completion, draft.clone(), cursor),
            request_generation,
            cwd_filter: false,
            repository_filter: false,
            workspace_search_mode: None,
            workspace_search_root: None,
            directory_navigation_root: None,
            opening_target: false,
        });
        self.controller.transition(ErgonomicsMode::CompletionOpen);
        self.overlay_query.update(cx, |input, cx| {
            set_input_value(input, "", window, cx);
            input.focus(window, cx);
        });
        let cancellation = CancellationToken::new();
        self.controller
            .register_cancellation("completion", cancellation.clone());
        let request = CompletionRequest {
            request_id: RequestId::new(),
            generation: request_generation,
            session_id: self.session_id,
            shell_family: self.shell_family(),
            buffer: Arc::from(draft),
            cursor_byte: cursor,
            cwd: Arc::new(cwd),
            git_root: self
                .controller
                .git_context
                .repository_root
                .clone()
                .map(Arc::new),
            trigger,
            deadline: Instant::now() + Duration::from_millis(250),
            remote_context: self.snapshot.cwd_is_remote,
            remote_platform: self
                .snapshot
                .shell_integration
                .remote_platform
                .clone()
                .map(Arc::from),
            cancellation,
        };
        match self.services.completion.request(request) {
            Ok(receiver) => {
                if let Some(overlay) = self.overlay.as_mut() {
                    overlay.picker.loading = true;
                }
                let task = cx.spawn_in(window, async move |this, cx| {
                    while let Ok(batch) = receiver.recv_async().await {
                        let complete = batch.complete;
                        if this
                            .update_in(cx, |this, window, cx| {
                                let fallback_to_files = this.apply_completion_batch(batch);
                                if fallback_to_files {
                                    if this.snapshot.cwd_is_remote {
                                        this.status_message = Some(
                                            "No remote completion candidates are available in this context"
                                                .to_owned(),
                                        );
                                        this.close_overlay(true, window, cx);
                                    } else {
                                        this.overlay.take();
                                        this.controller.cancel_all();
                                        clear_input(&this.overlay_query, window, cx);
                                        this.open_files(&OpenFiles, window, cx);
                                    }
                                }
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                        if complete {
                            break;
                        }
                    }
                });
                self._tasks.push(task);
            }
            Err(error) => self.status_message = Some(error.to_string()),
        }
        cx.notify();
    }

    fn can_open_completion_overlay(&self) -> bool {
        matches!(self.effective_mode(), InteractionMode::NativePrompt)
            && self.config.ergonomics.enabled
    }

    fn can_open_prompt_overlay(&self) -> bool {
        matches!(self.effective_mode(), InteractionMode::NativePrompt)
            && self.config.ergonomics.enabled
            && !self.snapshot.cwd_is_remote
    }

    fn refresh_history(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        let effective_cwd = self.effective_cwd().to_path_buf();
        let Some(overlay) = self.overlay.as_mut() else {
            return;
        };
        overlay.request_generation = overlay.request_generation.saturating_add(1);
        overlay.picker.loading = true;
        overlay.picker.set_query("");
        let generation = overlay.request_generation;
        let request = HistorySearchRequest {
            request_generation: generation,
            query: query.clone(),
            cwd: overlay.cwd_filter.then(|| effective_cwd.clone()),
            git_root: overlay
                .repository_filter
                .then(|| self.controller.git_context.repository_root.clone())
                .flatten(),
            project_workspace_id: self
                .workspace_context
                .as_ref()
                .map(|context| context.workspace_id.to_string()),
            session_template_id: self.history_session_template_id(),
            session_id: None,
            tab_lineage_id: None,
            remote_context: Some(self.snapshot.cwd_is_remote),
            failures_only: false,
            user_commands_only: true,
            limit: 420,
        };
        let native_receiver = self.services.history.search(request);
        let shell_receiver = (!self.snapshot.cwd_is_remote).then(|| {
            self.services.shell_history.search(ShellHistoryRequest {
                generation,
                query,
                limit: 80,
            })
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Ok(result) = native_receiver.recv_async().await {
                let _ = this.update_in(cx, |this, _, cx| {
                    if let Some(overlay) = this.overlay.as_mut()
                        && overlay.picker.kind == OverlayKind::History
                    {
                        match result {
                            Ok(result)
                                if result.request_generation == overlay.request_generation =>
                            {
                                overlay.picker.replace_items(
                                    result.entries.into_iter().map(history_item).collect(),
                                );
                            }
                            Ok(_) => {}
                            Err(error) => {
                                this.status_message = Some(error.to_string());
                            }
                        }
                    }
                    cx.notify();
                });
            }

            match shell_receiver {
                Some(Ok(receiver)) => {
                    if let Ok(result) = receiver.recv_async().await {
                        let _ = this.update_in(cx, |this, _, cx| {
                            if let Some(overlay) = this.overlay.as_mut()
                                && overlay.picker.kind == OverlayKind::History
                            {
                                match result {
                                    Ok(result)
                                        if result.generation == overlay.request_generation =>
                                    {
                                        overlay.picker.append_items(
                                            result.entries.into_iter().map(shell_history_item),
                                        );
                                        overlay.picker.truncated |= result.truncated;
                                        overlay.picker.loading = false;
                                    }
                                    Ok(_) => {}
                                    Err(error) => {
                                        overlay.picker.loading = false;
                                        this.status_message = Some(error.to_string());
                                    }
                                }
                            }
                            cx.notify();
                        });
                    }
                }
                Some(Err(error)) => {
                    let _ = this.update_in(cx, |this, _, cx| {
                        if let Some(overlay) = this.overlay.as_mut()
                            && overlay.picker.kind == OverlayKind::History
                            && overlay.request_generation == generation
                        {
                            overlay.picker.loading = false;
                        }
                        this.status_message = Some(error.to_string());
                        cx.notify();
                    });
                }
                None => {
                    let _ = this.update_in(cx, |this, _, cx| {
                        if let Some(overlay) = this.overlay.as_mut()
                            && overlay.picker.kind == OverlayKind::History
                            && overlay.request_generation == generation
                        {
                            overlay.picker.loading = false;
                        }
                        cx.notify();
                    });
                }
            }
        });
        self._tasks.push(task);
    }

    fn apply_file_batch(&mut self, batch: FileScanBatch, replacement: ByteRange, token_raw: &str) {
        let Some(overlay) = self.overlay.as_mut() else {
            return;
        };
        if overlay.picker.kind != OverlayKind::Files
            || batch.generation != overlay.request_generation
            || batch.session_id != self.session_id
        {
            return;
        }
        let directory_navigation = overlay.directory_navigation_root.is_some();
        let items = batch
            .candidates
            .into_iter()
            .filter(|candidate| !directory_navigation || candidate.is_directory)
            .map(|candidate| {
                if directory_navigation {
                    let label = candidate
                        .absolute_path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("folder")
                        .to_owned();
                    directory_navigation_item(candidate.absolute_path, &label, "folder")
                } else {
                    file_item(candidate, replacement, token_raw)
                }
            })
            .collect::<Vec<_>>();
        overlay.picker.append_items(items);
        overlay.picker.loading = !batch.complete;
        overlay.picker.truncated = batch.truncated || batch.timed_out;
        overlay.picker.progress = Some((
            batch.scanned,
            self.config.ergonomics.file_picker.max_candidates,
        ));
    }

    fn apply_completion_batch(&mut self, batch: CompletionBatch) -> bool {
        let Some(overlay) = self.overlay.as_mut() else {
            return false;
        };
        if overlay.picker.kind != OverlayKind::Completion
            || batch.generation != overlay.request_generation
        {
            return false;
        }
        let complete = batch.complete;
        overlay
            .picker
            .append_items(batch.candidates.into_iter().map(completion_item));
        overlay.picker.loading = !complete;
        complete && overlay.picker.ranked.is_empty()
    }

    fn overlay_query_changed(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = self.overlay.as_ref().map(|overlay| overlay.picker.kind) else {
            return;
        };
        match kind {
            OverlayKind::History => self.refresh_history(query, window, cx),
            OverlayKind::WorkspaceSearch => self.refresh_workspace_search(query, window, cx),
            OverlayKind::Commands => self.refresh_internal_commands(&query, cx),
            OverlayKind::Skills => self.refresh_skills(&query, cx),
            OverlayKind::Completion | OverlayKind::Files => {
                if let Some(overlay) = self.overlay.as_mut() {
                    overlay.picker.set_query(query);
                    cx.notify();
                }
            }
        }
    }

    fn accept_suggestion(
        &mut self,
        _: &AcceptSuggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay.is_some() {
            self.accept_picker(&PickerAccept, window, cx);
            return;
        }
        if self.accept_intent_tip(window, cx) {
            return;
        }
        self.open_completion_with_trigger(CompletionTrigger::Tab, window, cx);
    }

    fn accept_suggestion_word(
        &mut self,
        _: &AcceptSuggestionWord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.accept_prompt_history_preview();
        let buffer = self.composer.read(cx).value().to_string();
        if let Some(value) = self
            .resolved_suggestion()
            .and_then(|suggestion| suggestion.accept_next_word(&buffer))
        {
            self.composer
                .update(cx, |input, cx| set_input_value(input, &value, window, cx));
            // InputEvent::Change owns the single semantic publication for suggestion acceptance.
        } else {
            window.dispatch_action(Box::new(MoveToNextWord), cx);
        }
    }

    fn accept_suggestion_right(
        &mut self,
        _: &AcceptSuggestionRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.accept_prompt_history_preview() {
            cx.notify();
            return;
        }
        let (buffer, cursor_at_end) = {
            let composer = self.composer.read(cx);
            let buffer = composer.value().to_string();
            let cursor_at_end = input_cursor_byte(&composer) == buffer.len();
            (buffer, cursor_at_end)
        };
        let resolved = cursor_at_end.then(|| self.resolved_suggestion()).flatten();
        if let Some(suggestion) = resolved
            && let Some(value) = suggestion.accept_all(&buffer)
        {
            self.controller
                .note_next_command_suggestion_accepted(&suggestion);
            if matches!(
                suggestion.source,
                CompletionSource::ContextualHistory | CompletionSource::ContextualPrefix
            ) {
                tracing::debug!(
                    target: "nexus::next_command",
                    source = ?suggestion.source,
                    "contextual next command suggestion accepted into draft"
                );
            }
            self.composer
                .update(cx, |input, cx| set_input_value(input, &value, window, cx));
            // InputEvent::Change owns the single semantic publication for suggestion acceptance.
        } else {
            // Dispatch the input action directly. Propagating this custom action
            // would only search for another AcceptSuggestionRight handler and
            // would swallow normal cursor navigation.
            window.dispatch_action(Box::new(MoveRight), cx);
        }
    }

    fn request_intent_tip(
        &mut self,
        _: &RequestIntentTip,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_editor_snapshot(window, cx);
        if matches!(
            &self.online_cactus_state,
            OnlineCactusState::InFlight { generation }
                if *generation == self.controller.editor_generation
        ) {
            tracing::debug!(
                target: "nexus::intent_tip",
                generation = self.controller.editor_generation,
                "duplicate explicit Cactus request ignored while the same online fallback is in flight"
            );
            return;
        }
        // An explicit Cactus request is stronger user intent than a passive history/next-command
        // ghost. Hide the passive suggestion for this editor generation so the request progress
        // and result are never visually masked by an existing inline ghost. Editing the draft
        // advances the generation and naturally makes passive suggestions eligible again.
        self.fallback_suggestion_hidden_generation = Some(self.controller.editor_generation);
        self.controller.hide_suggestion();
        self.schedule_intent_tip(IntentTipInvocation::Explicit, window, cx);
        cx.notify();
    }

    fn cancel_overlay(&mut self, _: &CancelOverlay, window: &mut Window, cx: &mut Context<Self>) {
        // Escape always dismisses the top-most transient surface first. The skills picker can
        // coexist with a previous mini-app result panel, so closing the panel before the overlay
        // would make Escape appear broken while selecting a skill.
        if self.overlay.is_some() {
            self.close_overlay(true, window, cx);
            return;
        }
        if self.active_search_block.take().is_some() {
            self.restore_prompt_focus_after_timeline_interaction(window, cx);
            cx.notify();
            return;
        }
        if self.mini_app_panel.is_some() {
            self.dismiss_mini_app_panel(window, cx);
            return;
        }
        if self.open_block_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.timeline_selection.take().is_some() {
            cx.notify();
            return;
        }
        if self.current_intent_tip().is_some()
            || self.online_cactus_visible()
            || matches!(
                self.intent_tip_state,
                IntentTipState::Debouncing { .. } | IntentTipState::InFlight { .. }
            )
        {
            self.intent_tip_dismissed_until_edit = true;
            self.invalidate_intent_tip(IntentTipSuppressReason::Dismissed);
            tracing::debug!(
                target: "nexus::intent_tip",
                generation = self.controller.editor_generation,
                "local command tip dismissed by Escape until composer input changes"
            );
            cx.notify();
            return;
        }
        if window.is_fullscreen() {
            // Native macOS fullscreen can hide the system titlebar until AppKit reveals it.
            // Escape therefore remains a deterministic, framework-level exit route even when
            // the traffic lights are temporarily unavailable.
            tracing::info!("leaving native fullscreen through Escape; AppKit owns menu-bar reveal");
            window.toggle_fullscreen();
            cx.notify();
        } else {
            self.fallback_suggestion_hidden_generation = Some(self.controller.editor_generation);
            self.controller.hide_suggestion();
            cx.notify();
        }
    }

    fn submit_prompt(&mut self, _: &SubmitPrompt, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            self.accept_picker(&PickerAccept, window, cx);
            return;
        }
        let command = self.composer.read(cx).value().to_string();
        match parse_skill_cli(&command) {
            Ok(Some(skill_command)) => {
                self.dispatch_skill_command(skill_command, window, cx);
                return;
            }
            Ok(None)
                if is_internal_command_draft(&command) && !known_internal_command(&command) =>
            {
                let name = command.split_whitespace().next().unwrap_or("/");
                let message =
                    format!("Unknown internal command {name}. Type / to see available commands.");
                self.status_message = Some(message.clone());
                self.mini_app_panel = Some(MiniAppPanelState::Failed {
                    name: "Internal command".to_owned(),
                    message,
                });
                cx.notify();
                return;
            }
            Ok(None) => {}
            Err(error) => {
                let message = error.to_string();
                self.status_message = Some(brief_status(&message));
                self.mini_app_panel = Some(MiniAppPanelState::Failed {
                    name: "Skills".to_owned(),
                    message,
                });
                cx.notify();
                return;
            }
        }
        let composer = self.composer.clone();
        self.submit(command, CommandSource::Typed, &composer, window, cx);
    }

    fn insert_composer_newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |input, cx| input.insert("\n", window, cx));
        // InputEvent::Change owns AutoGrow reconciliation, history reset and semantic refresh.
        // Keeping that single publication path avoids a duplicate classification per Shift+Enter.
        self.status_message = None;
        cx.notify();
    }

    fn clear_prompt_input(
        &mut self,
        _: &ClearPromptInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Ctrl+C doubles as the conventional prompt-clear shortcut only when there is nothing
        // explicit to copy. This keeps PC keyboards consistent with Cmd+C semantics while
        // preserving the existing empty-selection shell UX.
        if self.copy_preferred_content(window, cx) {
            return;
        }
        if self.overlay.is_some() {
            self.close_overlay(true, window, cx);
            return;
        }
        self.composer
            .update(cx, |input, cx| set_input_value(input, "", window, cx));
        // InputEvent::Change is the single snapshot/semantic publication owner for text edits.
        // Avoid a second synchronous update here: it used to create duplicate empty generations
        // and duplicate renderer work after clearing a wrapped draft.
        self.controller.hide_suggestion();
        self.status_message = Some("Draft cleared".to_owned());
        cx.notify();
    }

    fn previous_command(
        &mut self,
        _: &PreviousCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay.is_some() {
            self.picker_previous(&PickerPrevious, window, cx);
            return;
        }
        if self.prompt_history_navigation.is_browsing() {
            self.navigate_prompt_history(true, window, cx);
            return;
        }

        let (cursor_visual_row, has_selection) = {
            let input = self.composer.read(cx);
            (input.nexus_cursor_visual_row(), input.nexus_has_selection())
        };
        if cursor_visual_row == 0 && !has_selection {
            self.navigate_prompt_history(true, window, cx);
        } else {
            window.dispatch_action(Box::new(MoveUp), cx);
        }
    }

    fn next_command(&mut self, _: &NextCommand, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            self.picker_next(&PickerNext, window, cx);
            return;
        }
        if self.prompt_history_navigation.is_browsing() {
            self.navigate_prompt_history(false, window, cx);
            return;
        }

        // A fresh draft has no "newer" history entry. Keep Down editor-owned until an Up
        // transition has explicitly entered history browsing. At the bottom visual row this is a
        // harmless no-op; on any earlier visual row InputState moves the caret/scroll normally.
        window.dispatch_action(Box::new(MoveDown), cx);
    }

    fn navigate_prompt_history(
        &mut self,
        older: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay.is_some() || !matches!(self.effective_mode(), InteractionMode::NativePrompt)
        {
            return;
        }

        if !self.prompt_history_navigation.is_browsing() {
            if !older {
                return;
            }
            let (current, cursor_byte) = {
                let input = self.composer.read(cx);
                (input.value().to_string(), input_cursor_byte(&input))
            };
            let values = prompt_history_matches(
                self.snapshot
                    .blocks
                    .iter()
                    .rev()
                    .filter(|block| !block.flags.private_submission)
                    .map(|block| history_draft_command(&block.command))
                    .chain(self.external_prompt_history.iter().cloned()),
                &current,
            );
            // Up/Down is intentionally strict to this live session. Wider workspace, host,
            // lineage, and global history remains available through the explicit Ctrl+R surface.
            if values.is_empty() {
                return;
            }
            let value = values[0].clone();
            self.prompt_history_navigation = PromptHistoryNavigation::Browsing {
                values,
                index: 0,
                draft: current,
                draft_cursor_byte: cursor_byte,
            };
            self.apply_prompt_history_value(&value, value.len(), window, cx);
            return;
        }

        let transition = self.prompt_history_navigation.step(older);
        match transition {
            PromptHistoryStep::Preview(value) => {
                let cursor = value.len();
                self.apply_prompt_history_value(&value, cursor, window, cx);
            }
            PromptHistoryStep::RestoreDraft { value, cursor_byte } => {
                self.apply_prompt_history_value(&value, cursor_byte, window, cx);
            }
            PromptHistoryStep::Noop => {}
        }
    }

    fn apply_prompt_history_value(
        &mut self,
        value: &str,
        cursor_byte: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.programmatic_history_change = true;
        self.composer.update(cx, |input, cx| {
            set_input_value_with_cursor(input, value, cursor_byte, window, cx);
        });
        // set_value emits InputEvent::Change synchronously, but the subscriber intentionally
        // skips semantic publication for this marked programmatic transition. Publish once here,
        // after set_input_value_with_cursor has restored the exact UTF-8 caret for the preview or
        // frozen draft. This keeps history state, wrapping and semantic byte ranges on one buffer.
        self.update_editor_snapshot(window, cx);
    }

    /// Commit the currently displayed history preview as the new editable draft without changing
    /// its text. This is the shell-like Right Arrow acceptance boundary: a subsequent Up starts a
    /// new prefix search from the accepted command rather than continuing the old frozen prefix.
    fn accept_prompt_history_preview(&mut self) -> bool {
        if !self.prompt_history_navigation.is_browsing() {
            return false;
        }
        self.prompt_history_navigation = PromptHistoryNavigation::Editing;
        true
    }

    /// Leave history browsing while keeping the preview text editable. Horizontal caret movement
    /// and mouse placement call this before InputState performs the actual cursor change.
    fn edit_prompt_history_preview(&mut self) -> bool {
        self.accept_prompt_history_preview()
    }

    fn cancel_prompt_history_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((draft, cursor_byte)) = self.prompt_history_navigation.cancel_and_restore() else {
            return false;
        };
        self.apply_prompt_history_value(&draft, cursor_byte, window, cx);
        true
    }

    fn reset_prompt_history_navigation(&mut self) {
        self.prompt_history_navigation = PromptHistoryNavigation::Editing;
    }

    fn close_overlay(&mut self, restore: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay) = self.overlay.take() {
            if overlay.picker.kind == OverlayKind::WorkspaceSearch {
                self.target_open_generation = self.target_open_generation.saturating_add(1);
                self.workspace_search_draft = self.composer.read(cx).value().to_string();
                if let Some(token) = self.workspace_search_cancellation.take() {
                    token.cancel();
                }
            }
            if restore {
                let draft = overlay.picker.original_draft;
                self.programmatic_history_change = true;
                self.composer
                    .update(cx, |input, cx| set_input_value(input, &draft, window, cx));
                self.last_editor_text = draft;
            }
        }
        self.controller.cancel_all();
        self.controller.transition(ErgonomicsMode::from_interaction(
            self.effective_mode(),
            !self.composer.read(cx).value().is_empty(),
        ));
        if matches!(self.effective_mode(), InteractionMode::NativePrompt) {
            self.composer
                .update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn picker_next(&mut self, _: &PickerNext, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay) = self.overlay.as_mut() {
            // History is rendered newest-at-bottom, so visually moving down means moving
            // toward the smaller ranked index. Other pickers retain conventional ordering.
            if overlay.picker.kind == OverlayKind::History {
                overlay.picker.select_previous();
            } else {
                overlay.picker.select_next();
            }
            cx.notify();
        }
    }

    fn picker_previous(&mut self, _: &PickerPrevious, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay) = self.overlay.as_mut() {
            // Up from the newest bottom row moves to an older history entry.
            if overlay.picker.kind == OverlayKind::History {
                overlay.picker.select_next();
            } else {
                overlay.picker.select_previous();
            }
            cx.notify();
        }
    }

    fn picker_previous_page(
        &mut self,
        _: &PickerPreviousPage,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(overlay) = self.overlay.as_mut() {
            for _ in 0..5 {
                if overlay.picker.kind == OverlayKind::History {
                    overlay.picker.select_next();
                } else {
                    overlay.picker.select_previous();
                }
            }
            cx.notify();
        }
    }

    fn accept_picker(&mut self, _: &PickerAccept, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self
            .overlay
            .as_ref()
            .and_then(|overlay| overlay.picker.selected().cloned())
        else {
            return;
        };

        if let OverlayPayload::WorkspaceSearch(_) = item.payload.clone() {
            self.open_workspace_search_review(window, cx);
            return;
        }

        if let OverlayPayload::InternalCommand(command) = item.payload.clone() {
            self.overlay.take();
            self.controller.cancel_all();
            self.programmatic_history_change = true;
            self.composer.update(cx, |input, cx| {
                set_input_value(input, command.insertion, window, cx);
            });
            command.insertion.clone_into(&mut self.last_editor_text);
            self.reset_prompt_history_navigation();
            self.update_editor_snapshot(window, cx);
            if command.name == "/skill" {
                self.open_skills_from_composer(window, cx);
            } else {
                self.composer
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            self.status_message = Some(format!("Selected internal command {}", command.name));
            cx.notify();
            return;
        }

        if let OverlayPayload::DirectoryNavigation(path) = item.payload.clone() {
            self.overlay.take();
            self.controller.cancel_all();
            clear_input(&self.overlay_query, window, cx);
            let command =
                directory_change_command(self.shell_family(), self.effective_cwd(), &path);
            self.composer
                .update(cx, |input, cx| set_input_value(input, &command, window, cx));
            self.last_editor_text = command;
            self.update_editor_snapshot(window, cx);
            self.submit_prompt(&SubmitPrompt, window, cx);
            return;
        }

        if let OverlayPayload::Skill(summary) = item.payload.clone() {
            let value = if summary.maximum_argument_count == Some(0) {
                format!("/skill {}", summary.trigger)
            } else {
                format!("/skill {} ", summary.trigger)
            };
            self.overlay.take();
            self.controller.cancel_all();
            self.programmatic_history_change = true;
            self.composer
                .update(cx, |input, cx| set_input_value(input, &value, window, cx));
            self.last_editor_text = value;
            self.reset_prompt_history_navigation();
            self.composer
                .update(cx, |input, cx| input.focus(window, cx));
            self.update_editor_snapshot(window, cx);
            self.status_message = Some(format!(
                "Selected {} · add arguments or press Enter to run",
                summary.name
            ));
            cx.notify();
            return;
        }

        let Some(mut overlay) = self.overlay.take() else {
            return;
        };
        let original = overlay.picker.original_draft.clone();
        let replacement = match item.payload {
            OverlayPayload::History(entry) => Some(history_draft_command(&entry.command)),
            OverlayPayload::ShellHistory(entry) => Some(history_draft_command(&entry.command)),
            OverlayPayload::Completion(candidate) => candidate.apply(&original),
            OverlayPayload::File {
                candidate,
                replacement,
                token_raw,
            } => {
                let token = strip_matching_quotes(&token_raw);
                let prefix = typed_directory_prefix(token);
                let insertion = format!("{}{}", prefix, candidate.relative_path.to_string_lossy());
                let context = QuoteContext {
                    append_separator: candidate.is_directory,
                    ..QuoteContext::default()
                };
                quoter_for(self.shell_family())
                    .and_then(|quoter| {
                        quoter
                            .quote_path(std::ffi::OsStr::new(&insertion), context)
                            .ok()
                    })
                    .and_then(|quoted| apply_range(&original, replacement, &quoted))
            }
            OverlayPayload::WorkspaceSearch(_)
            | OverlayPayload::InternalCommand(_)
            | OverlayPayload::Skill(_)
            | OverlayPayload::DirectoryNavigation(_) => None,
        };
        let Some(value) = replacement else {
            self.overlay = Some(overlay);
            return;
        };

        overlay.opening_target = false;
        self.controller.cancel_all();
        self.overlay_query.update(cx, |input, cx| {
            set_input_value(input, "", window, cx);
        });
        self.reset_prompt_history_navigation();
        self.composer
            .update(cx, |input, cx| set_input_value(input, &value, window, cx));
        self.last_editor_text = value;
        self.controller.transition(ErgonomicsMode::from_interaction(
            self.effective_mode(),
            true,
        ));
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
        self.update_editor_snapshot(window, cx);
        cx.notify();
    }

    fn active_overlay_query(&self, cx: &Context<Self>) -> String {
        match self.overlay.as_ref().map(|overlay| overlay.picker.kind) {
            Some(
                OverlayKind::History
                | OverlayKind::WorkspaceSearch
                | OverlayKind::Commands
                | OverlayKind::Skills,
            ) => self.composer.read(cx).value().to_string(),
            Some(OverlayKind::Completion | OverlayKind::Files) | None => {
                self.overlay_query.read(cx).value().to_string()
            }
        }
    }

    fn delete_history_entry(
        &mut self,
        _: &DeleteHistoryEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self
            .overlay
            .as_ref()
            .and_then(|overlay| overlay.picker.selected())
            .and_then(|item| match &item.payload {
                OverlayPayload::History(entry) => Some(entry.id),
                _ => None,
            });
        let Some(id) = id else {
            return;
        };
        let confirmed = self
            .pending_history_delete
            .is_some_and(|(pending, deadline)| pending == id && Instant::now() <= deadline);
        if !confirmed {
            self.pending_history_delete = Some((id, Instant::now() + Duration::from_secs(4)));
            self.status_message = Some(
                "Press Shift+Delete again within four seconds to remove this history record."
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        self.pending_history_delete = None;
        if let Err(error) = self.services.history.delete(id) {
            self.status_message = Some(error.to_string());
        }
        let query = self.active_overlay_query(cx);
        self.refresh_history(query, window, cx);
    }

    fn toggle_cwd_filter(
        &mut self,
        _: &ToggleCwdFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = if let Some(overlay) = self.overlay.as_mut()
            && overlay.picker.kind == OverlayKind::History
        {
            overlay.cwd_filter = !overlay.cwd_filter;
            true
        } else {
            false
        };
        if changed {
            let query = self.active_overlay_query(cx);
            self.refresh_history(query, window, cx);
        }
    }

    fn toggle_repository_filter(
        &mut self,
        _: &ToggleRepositoryFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = if let Some(overlay) = self.overlay.as_mut()
            && overlay.picker.kind == OverlayKind::History
        {
            overlay.repository_filter = !overlay.repository_filter;
            true
        } else {
            false
        };
        if changed {
            let query = self.active_overlay_query(cx);
            self.refresh_history(query, window, cx);
        }
    }

    fn restore_prompt_focus_after_timeline_interaction(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.effective_mode(), InteractionMode::NativePrompt)
            || self.overlay.is_some()
            || self.active_search_block.is_some()
            || self.mini_app_panel.is_some()
        {
            return;
        }
        self.composer_focused = true;
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
    }

    fn selectable_timeline_blocks(&self) -> Vec<&BlockRecord> {
        self.snapshot
            .blocks
            .iter()
            .filter(|block| {
                !self.hidden_blocks.contains(&block.id) && !block.flags.removed_from_timeline
            })
            .collect()
    }

    fn timeline_transcript(&self) -> TimelineTranscript {
        let model = self.timeline_virtual_model.borrow();
        if model.item_count > 0 {
            let blocks = model.transcript_blocks();
            return build_timeline_transcript(blocks.iter());
        }
        build_timeline_transcript(self.selectable_timeline_blocks().into_iter())
    }

    fn begin_timeline_pointer_interaction(&mut self, block_id: BlockId, position: Point<Pixels>) {
        // A plain click must stay on the display-first path. Before iteration 66 we created a
        // TimelineSelection immediately on mouse-down, which forced the entire transcript into
        // the rich renderer until mouse-up. Besides being O(total retained output), that caused
        // the exact visual "pressed" jump the user observed (semantic IP decoration appearing,
        // chrome spacing changing, then disappearing again). Defer text-selection activation
        // until the pointer actually moves far enough to be a drag.
        if self.timeline_selection.take().is_some() {
            tracing::info!(
                from = "rich-selection",
                to = "display-first",
                reason = "new plain pointer interaction",
                "timeline visual render mode changed"
            );
        }
        self.pending_block_click = Some(block_id);
        self.pending_timeline_pointer_origin = Some(position);
    }

    fn extend_timeline_selection_from_pointer(&mut self, position: Point<Pixels>) -> bool {
        if let Some((dragging, current_focus)) = self
            .timeline_selection
            .as_ref()
            .map(|selection| (selection.dragging, selection.focus))
        {
            if !dragging {
                return false;
            }
            let Some(offset) = self.timeline_text_offset_at_position(position) else {
                return false;
            };
            if current_focus == offset {
                return false;
            }
            if let Some(selection) = self.timeline_selection.as_mut() {
                selection.focus = offset;
                selection.select_all = false;
            }
            return true;
        }

        let (Some(block_id), Some(origin)) = (
            self.pending_block_click,
            self.pending_timeline_pointer_origin,
        ) else {
            return false;
        };

        // Do not pay transcript construction cost for a click or tiny pointer jitter. A short
        // threshold also makes block selection predictable on high-DPI trackpads.
        if !timeline_text_drag_exceeded(origin, position) {
            return false;
        }

        let Some(anchor) = self.timeline_text_offset_at_position(origin) else {
            return false;
        };
        let Some(focus) = self.timeline_text_offset_at_position(position) else {
            return false;
        };
        if anchor == focus {
            return false;
        }

        self.timeline_selection = Some(TimelineSelection {
            anchor,
            focus,
            dragging: true,
            select_all: false,
        });
        self.pending_block_click = None;
        self.pending_timeline_pointer_origin = None;
        self.selected_blocks.clear();
        self.block_selection_anchor = None;
        self.focused_block = None;
        tracing::info!(
            %block_id,
            from = "display-first",
            to = "rich-selection",
            reason = "pointer drag exceeded selection threshold",
            "timeline visual render mode changed"
        );
        true
    }

    fn finish_timeline_selection(&mut self) -> bool {
        self.pending_timeline_pointer_origin = None;
        if let Some(selection) = self.timeline_selection.as_mut() {
            selection.dragging = false;
            self.pending_block_click = None;
            return true;
        }

        let Some(block_id) = self.pending_block_click.take() else {
            return false;
        };
        self.timeline_selection = None;
        self.select_single_block(block_id);
        true
    }

    fn visible_timeline_block_ids(&self) -> Vec<BlockId> {
        self.snapshot
            .blocks
            .iter()
            .filter(|block| {
                !block.flags.removed_from_timeline && !self.hidden_blocks.contains(&block.id)
            })
            .map(|block| block.id)
            .collect()
    }

    fn select_single_block(&mut self, block_id: BlockId) {
        self.selected_blocks.clear();
        self.selected_blocks.insert(block_id);
        self.block_selection_anchor = Some(block_id);
        self.focused_block = Some(block_id);
    }

    fn select_block_with_modifiers(&mut self, block_id: BlockId, platform: bool, shift: bool) {
        self.timeline_selection = None;
        self.pending_block_click = None;
        self.pending_timeline_pointer_origin = None;

        if shift {
            let blocks = self.visible_timeline_block_ids();
            let anchor = self
                .block_selection_anchor
                .filter(|anchor| blocks.contains(anchor))
                .unwrap_or(block_id);
            let anchor_index = blocks.iter().position(|id| *id == anchor);
            let block_index = blocks.iter().position(|id| *id == block_id);
            if let (Some(anchor_index), Some(block_index)) = (anchor_index, block_index) {
                let start = anchor_index.min(block_index);
                let end = anchor_index.max(block_index);
                if !platform {
                    self.selected_blocks.clear();
                }
                self.selected_blocks
                    .extend(blocks[start..=end].iter().copied());
                self.block_selection_anchor = Some(anchor);
                self.focused_block = Some(block_id);
                return;
            }
        }

        if platform {
            if !self.selected_blocks.remove(&block_id) {
                self.selected_blocks.insert(block_id);
            }
            self.block_selection_anchor = Some(block_id);
            self.focused_block = self.selected_blocks.contains(&block_id).then_some(block_id);
        } else {
            self.select_single_block(block_id);
        }
    }

    fn prepare_block_context_selection(&mut self, block_id: BlockId) {
        if !self.selected_blocks.contains(&block_id) {
            self.select_single_block(block_id);
        } else {
            self.focused_block = Some(block_id);
        }
    }

    fn timeline_selection_range(&self) -> Option<std::ops::Range<usize>> {
        let transcript = self.timeline_transcript();
        timeline_selection_range_for(&transcript.text, self.timeline_selection)
    }

    fn select_all_timeline_text(&mut self, cx: &mut Context<Self>) -> bool {
        let transcript = self.timeline_transcript();
        if transcript.text.is_empty() {
            return false;
        }
        self.selected_blocks.clear();
        self.block_selection_anchor = None;
        self.focused_block = None;
        self.pending_block_click = None;
        self.pending_timeline_pointer_origin = None;
        self.timeline_selection = Some(TimelineSelection {
            anchor: 0,
            focus: transcript.text.len(),
            dragging: false,
            select_all: true,
        });
        self.open_block_menu = None;
        self.status_message = Some(format!(
            "Selected terminal text from {} blocks",
            transcript.blocks.len()
        ));
        cx.notify();
        true
    }

    fn copy_timeline_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let transcript = self.timeline_transcript();
        let Some(selection) =
            timeline_selection_range_for(&transcript.text, self.timeline_selection)
        else {
            return false;
        };
        let Some(text) = transcript
            .text
            .get(selection.clone())
            .map(ToOwned::to_owned)
        else {
            return false;
        };
        let selected_count = selected_timeline_block_ids_for(&transcript, &selection).len();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.status_message = Some(format!("Copied terminal text from {selected_count} blocks"));
        cx.notify();
        true
    }

    fn composer_selected_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        self.composer.update(cx, |input, cx| {
            let text = input.value().to_string();
            let range =
                <InputState as EntityInputHandler>::selected_text_range(input, false, window, cx)
                    .and_then(|selection| {
                        utf16_range_to_byte_range(&text, selection.range.start, selection.range.end)
                    })
                    .filter(|range| !range.is_empty())?;
            text.get(range.start..range.end).map(ToOwned::to_owned)
        })
    }

    fn copy_selected_blocks(&mut self, commands_only: bool, cx: &mut Context<Self>) -> bool {
        let Some(context_block_id) = self
            .snapshot
            .blocks
            .iter()
            .find(|block| self.selected_blocks.contains(&block.id))
            .map(|block| block.id)
        else {
            return false;
        };
        self.copy_block_actions(context_block_id, commands_only, cx)
    }

    /// Keyboard copy priority mirrors the visible ownership model:
    /// focused input selection > explicit transcript text selection > selected blocks.
    /// Keeping this in one helper prevents Cmd/Ctrl+C behavior from diverging between the
    /// native composer, the timeline key context and foreground-process mode.
    fn copy_preferred_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(text) = self.composer_selected_text(window, cx) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.status_message = Some("Copied input selection".to_owned());
            cx.notify();
            return true;
        }
        if self.timeline_selection.is_some() && self.copy_timeline_selection(cx) {
            return true;
        }
        self.copy_selected_blocks(false, cx)
    }

    fn select_all_terminal_text(
        &mut self,
        _: &SelectAllTerminalText,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composer_focused {
            return;
        }
        self.select_all_timeline_text(cx);
    }

    fn copy_terminal_selection(
        &mut self,
        _: &CopyTerminalSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_preferred_content(window, cx);
    }

    fn materialized_timeline_blocks(&self) -> Vec<&BlockRecord> {
        let blocks = self.selectable_timeline_blocks();
        let omitted = blocks
            .len()
            .saturating_sub(self.effective_materialized_block_limit());
        blocks[omitted..].to_vec()
    }

    fn materialized_timeline_block_ids(&self) -> Vec<BlockId> {
        self.materialized_timeline_blocks()
            .into_iter()
            .map(|block| block.id)
            .collect()
    }

    fn should_render_startup_lines(&self) -> bool {
        matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready)
            && !matches!(&self.snapshot.pane_kind, PaneKind::LocalShell)
            && !self.snapshot.startup_lines.is_empty()
    }

    fn timeline_block_child_start_index(&self) -> usize {
        let omitted_notice = usize::from(
            self.selectable_timeline_blocks().len() > self.effective_materialized_block_limit(),
        );
        let startup_card = usize::from(self.should_render_startup_lines());
        let restored_marker = usize::from(self.restored_context.is_some());
        1 + omitted_notice + restored_marker + startup_card
    }

    fn timeline_block_at_position(
        &self,
        position: Point<Pixels>,
    ) -> Option<(BlockId, gpui::Bounds<Pixels>)> {
        let first_child = self.timeline_block_child_start_index();
        self.materialized_timeline_block_ids()
            .into_iter()
            .enumerate()
            .find_map(|(offset, block_id)| {
                self.timeline_scroll
                    .bounds_for_item(first_child + offset)
                    .filter(|bounds| bounds.contains(&position))
                    .map(|bounds| (block_id, bounds))
            })
    }

    fn timeline_virtual_item_at_position(
        &self,
        position: Point<Pixels>,
    ) -> Option<(usize, gpui::Bounds<Pixels>)> {
        let item_count = self.timeline_virtual_model.borrow().item_count;
        if item_count == 0 {
            return None;
        }
        let find_in_range = |range: std::ops::Range<usize>| {
            let start = range.start.min(item_count);
            let end = range.end.max(start).min(item_count);
            (start..end).find_map(|index| {
                self.timeline_list
                    .bounds_for_item(index)
                    .filter(|bounds| bounds.contains(&position))
                    .map(|bounds| (index, bounds))
            })
        };

        if let Some(range) = self
            .timeline_viewport_pipeline
            .borrow()
            .requested_or_materialized_range()
            && let Some(found) = find_in_range(range)
        {
            return Some(found);
        }

        let logical_item = self.timeline_list.logical_scroll_top().item_ix;
        if let Some(found) = find_in_range(timeline_fallback_item_range(item_count, logical_item)) {
            return Some(found);
        }

        // At the exact bottom GPUI represents the logical top as the item-count sentinel and
        // `bounds_for_item` no longer exposes any real row. The list still materializes those
        // rows, so use the bounds recorded from their actual prepaint pass for interaction.
        self.timeline_viewport_pipeline
            .borrow()
            .visible_item_at_position(position)
    }

    fn timeline_text_offset_at_position(&self, position: Point<Pixels>) -> Option<usize> {
        if std::env::var_os("NEXUS_LEGACY_TIMELINE").is_some() {
            return self.legacy_timeline_text_offset_at_position(position);
        }

        let model = self.timeline_virtual_model.borrow();
        if model.item_count == 0 {
            return None;
        }
        let (item_index, bounds) = self.timeline_virtual_item_at_position(position)?;
        let item = model.item(item_index)?;
        let blocks = model.transcript_blocks();
        let transcript = build_timeline_transcript(blocks.iter());
        let dragging = self
            .timeline_selection
            .is_some_and(|selection| selection.dragging);

        match item {
            TimelineVirtualItem::Restored(_)
            | TimelineVirtualItem::StartupHeader(_)
            | TimelineVirtualItem::StartupLine { .. } => None,
            TimelineVirtualItem::BlockHeader(block) => {
                let transcript_block = transcript.block(block.record.id)?;
                let command_lines = transcript_block
                    .lines
                    .iter()
                    .take(transcript_block.command_line_count)
                    .collect::<Vec<_>>();
                if command_lines.is_empty() {
                    return Some(transcript_block.start);
                }
                let line_height = px((self.config.terminal.font_size
                    * self.config.terminal.line_height)
                    .max(1.0));
                let command_top = bounds.origin.y + px(TIMELINE_BLOCK_HEADER_HEIGHT + 18.0);
                if position.y < command_top {
                    return dragging.then_some(command_lines[0].start);
                }
                let visual_index =
                    ((position.y - command_top) / line_height).floor().max(0.0) as usize;
                let line =
                    command_lines.get(visual_index.min(command_lines.len().saturating_sub(1)))?;
                let body_left = bounds.origin.x + px(TIMELINE_BLOCK_TEXT_INSET);
                let cell_width = px((self.config.terminal.font_size * 0.60).max(1.0));
                let raw_column = ((position.x - body_left) / cell_width).floor();
                let column = raw_column.max(0.0) as usize;
                Some(line.start + byte_offset_for_terminal_column(&line.text, column))
            }
            TimelineVirtualItem::BlockOutputChunk {
                block,
                line_offset,
                line_count,
                ..
            } => {
                let transcript_block = transcript.block(block.record.id)?;
                let line_height = px((self.config.terminal.font_size
                    * self.config.terminal.line_height)
                    .max(1.0));
                let relative_y = (position.y - bounds.origin.y).max(px(0.0));
                let mut row_cursor = 0usize;
                let mut selected_line = None;
                for offset in 0..line_count {
                    let transcript_line = transcript_block.lines.get(
                        transcript_block
                            .command_line_count
                            .saturating_add(line_offset)
                            .saturating_add(offset),
                    )?;
                    let ranges =
                        terminal_hard_wrap_ranges(&transcript_line.text, model.wrap_columns);
                    let visual_rows = ranges.len().max(1);
                    let start_y = line_height * row_cursor as f32;
                    let end_y = start_y + line_height * visual_rows as f32;
                    if relative_y < end_y || offset.saturating_add(1) == line_count {
                        let within =
                            ((relative_y - start_y) / line_height).floor().max(0.0) as usize;
                        let range = ranges
                            .get(within.min(ranges.len().saturating_sub(1)))?
                            .clone();
                        selected_line = Some((transcript_line, range));
                        break;
                    }
                    row_cursor = row_cursor.saturating_add(visual_rows);
                }
                let (transcript_line, range) = selected_line?;
                let row_text = transcript_line.text.get(range.clone())?;
                let body_left = bounds.origin.x + px(TIMELINE_BLOCK_TEXT_INSET);
                let cell_width = px((self.config.terminal.font_size * 0.60).max(1.0));
                let raw_column = ((position.x - body_left) / cell_width).floor();
                let column = raw_column.max(0.0) as usize;
                Some(
                    transcript_line.start
                        + range.start
                        + byte_offset_for_terminal_column(row_text, column),
                )
            }
            TimelineVirtualItem::BlockFooter(block) => {
                let transcript_block = transcript.block(block.record.id)?;
                Some(transcript_block.end)
            }
        }
    }

    fn legacy_timeline_text_offset_at_position(&self, position: Point<Pixels>) -> Option<usize> {
        let (block_id, bounds) = self.timeline_block_at_position(position)?;
        let block = self
            .materialized_timeline_blocks()
            .into_iter()
            .find(|block| block.id == block_id)?;
        let transcript = self.timeline_transcript();
        let transcript_block = transcript.block(block_id)?;
        let dragging = self
            .timeline_selection
            .is_some_and(|selection| selection.dragging);
        if self.collapsed.contains(&block_id) {
            return dragging.then_some(transcript_block.start);
        }
        let visible_start = block
            .output
            .len()
            .saturating_sub(self.effective_materialized_line_limit(&block));
        let filter_query = self
            .block_search_queries
            .get(&block_id)
            .map(|query| query.trim())
            .filter(|query| !query.is_empty());
        let filter_case_sensitive = self.block_filter_case_sensitive.contains(&block_id);
        let filter_regex = self.block_filter_regex.contains(&block_id);
        let filter_matcher = filter_query
            .map(|query| BlockFilterMatcher::new(query, filter_case_sensitive, filter_regex));
        let visible_lines = transcript_block
            .lines
            .iter()
            .take(transcript_block.command_line_count)
            .chain(
                transcript_block
                    .lines
                    .iter()
                    .skip(transcript_block.command_line_count + visible_start)
                    .filter(|line| {
                        filter_matcher
                            .as_ref()
                            .is_none_or(|matcher| matcher.matches(&line.text))
                    }),
            )
            .collect::<Vec<_>>();
        if visible_lines.is_empty() {
            return Some(transcript_block.start);
        }

        let diagnostics_height = if block.diagnostics.is_empty() {
            0.0
        } else {
            28.0
        };
        let virtualized_notice_height = if visible_start > 0 { 22.0 } else { 0.0 };
        let body_top = bounds.origin.y
            + px(TIMELINE_BLOCK_HEADER_HEIGHT + diagnostics_height + virtualized_notice_height);
        if position.y < body_top {
            return dragging.then_some(visible_lines[0].start);
        }
        let body_bottom =
            body_top + px(TIMELINE_TRANSCRIPT_LINE_HEIGHT * visible_lines.len() as f32);
        if position.y > body_bottom && !dragging {
            return None;
        }
        let raw_line = ((position.y - body_top) / px(TIMELINE_TRANSCRIPT_LINE_HEIGHT)).floor();
        let line_index = raw_line.max(0.0) as usize;
        let line = visible_lines.get(line_index.min(visible_lines.len().saturating_sub(1)))?;
        let body_left = bounds.origin.x + px(TIMELINE_BLOCK_TEXT_INSET);
        let raw_column = ((position.x - body_left) / px(TIMELINE_TRANSCRIPT_CELL_WIDTH)).floor();
        let column = raw_column.max(0.0) as usize;
        let local = byte_offset_for_terminal_column(&line.text, column);
        Some(line.start + local)
    }

    fn block_action_ids(&self, context_block_id: BlockId) -> Vec<BlockId> {
        let use_selection =
            self.selected_blocks.contains(&context_block_id) && !self.selected_blocks.is_empty();
        self.snapshot
            .blocks
            .iter()
            .filter(|block| {
                !block.flags.removed_from_timeline
                    && !self.hidden_blocks.contains(&block.id)
                    && if use_selection {
                        self.selected_blocks.contains(&block.id)
                    } else {
                        block.id == context_block_id
                    }
            })
            .map(|block| block.id)
            .collect()
    }

    fn copy_block_actions(
        &mut self,
        context_block_id: BlockId,
        commands_only: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if !commands_only && self.timeline_selection_range().is_some() {
            return self.copy_timeline_selection(cx);
        }

        let ids = self.block_action_ids(context_block_id);
        if ids.is_empty() {
            return false;
        }
        let selected = ids.iter().copied().collect::<HashSet<_>>();
        let blocks = self
            .snapshot
            .blocks
            .iter()
            .filter(|block| selected.contains(&block.id))
            .collect::<Vec<_>>();
        let text = if commands_only {
            blocks
                .iter()
                .map(|block| block.command.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            blocks
                .iter()
                .map(|block| {
                    let output = block.plain_output();
                    if output.is_empty() {
                        format!("$ {}", block.command)
                    } else {
                        format!("$ {}\n{output}", block.command)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        };
        let block_count = blocks.len();
        drop(blocks);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.status_message = Some(if commands_only {
            format!("Copied commands from {block_count} block(s)")
        } else {
            format!("Copied {block_count} block(s)")
        });
        cx.notify();
        true
    }

    fn rerun(&mut self, command: String, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            let result = if self.history_incognito {
                session.queue_submit_private_with_source(&command, CommandSource::Rerun)
            } else {
                session.queue_submit_with_source(&command, CommandSource::Rerun)
            };
            if let Err(error) = result {
                self.status_message = Some(error.to_string());
            }
        }
        cx.notify();
    }

    fn disconnect_managed_ssh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneKind::Ssh { host_id, .. } = &self.snapshot.pane_kind else {
            return;
        };
        let Ok(host_uuid) = uuid::Uuid::parse_str(host_id) else {
            self.status_message = Some("The managed SSH host identifier is invalid.".to_owned());
            cx.notify();
            return;
        };
        let receiver = match self
            .services
            .ssh
            .disconnect(nexus_ssh::SshHostId(host_uuid))
        {
            Ok(receiver) => receiver,
            Err(error) => {
                self.status_message = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        self.status_message = Some("Disconnecting SSH connection…".to_owned());
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv_async().await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.status_message = Some(match result {
                    Ok(Ok(true)) => "SSH connection disconnected.".to_owned(),
                    Ok(Ok(false)) => "SSH connection was already offline.".to_owned(),
                    Ok(Err(error)) => error.to_string(),
                    Err(_) => "SSH service stopped before disconnect completed.".to_owned(),
                });
                cx.notify();
            });
        });
        self._tasks.push(task);
        cx.notify();
    }

    fn render_capture(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("terminal-capture-surface")
            .key_context("NexusTerminalCapture")
            .w_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(Palette::background())
            .on_click(cx.listener(|this, _, window, cx| {
                this.focus_terminal(window, cx);
            }))
            .when_some(self.terminal.clone(), |this, terminal| this.child(terminal))
    }

    fn render_forced_classic_capture(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .bg(Palette::background())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_muted())
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Palette::muted())
                            .child("Classic terminal · keyboard input is sent directly to the PTY"),
                    )
                    .child(action_button(
                        "return-to-block-mode",
                        "Blocks",
                        cx.listener(|this, _, window, cx| {
                            this.set_force_classic(false, window, cx);
                        }),
                    )),
            )
            .child(self.render_capture(cx))
    }

    fn render_inline_capture(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let block = self
            .snapshot
            .active_block
            .and_then(|id| self.snapshot.blocks.iter().find(|block| block.id == id));
        let command = block.map_or_else(
            || "interactive command".to_owned(),
            |block| block.command.clone(),
        );
        let cwd = block
            .and_then(|block| block.cwd_before.as_ref())
            .or(self.snapshot.cwd.as_ref())
            .map_or_else(|| "~".to_owned(), |path| path.display().to_string());
        let font_family: SharedString = self
            .config
            .terminal
            .resolved_font_family()
            .to_owned()
            .into();
        let is_ssh = matches!(&self.snapshot.pane_kind, PaneKind::Ssh { .. });
        let capture_label = if is_ssh {
            "SSH classic session"
        } else {
            "interactive capture"
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .h_full()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .bg(Palette::background())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_muted())
                    .px_4()
                    .py_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Palette::muted())
                                    .child(format!("{cwd} · {capture_label}")),
                            )
                            .child(
                                div()
                                    .font_family(font_family)
                                    .text_size(px(12.5))
                                    .text_color(Palette::success())
                                    .child(command),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .when(!is_ssh, |this| {
                                this.child(action_button(
                                    "collapse-inline-capture",
                                    "Blocks",
                                    cx.listener(|this, _, _, cx| {
                                        this.collapse_inline_capture(cx);
                                    }),
                                ))
                            })
                            .child(interrupt_action_button(
                                "interrupt-inline-capture",
                                "Interrupt",
                                cx.listener(|this, _, _, cx| {
                                    if let Some(session) = &this.session
                                        && let Err(error) = session.interrupt()
                                    {
                                        this.status_message = Some(error.to_string());
                                    }
                                    cx.notify();
                                }),
                            ))
                            .when(is_ssh, |this| {
                                this.child(action_button(
                                    "disconnect-inline-ssh",
                                    "Disconnect",
                                    cx.listener(|this, _, window, cx| {
                                        this.disconnect_managed_ssh(window, cx);
                                    }),
                                ))
                            }),
                    ),
            )
            .child(self.render_capture(cx))
    }

    fn sync_timeline_virtual_model(&mut self) -> bool {
        let started = Instant::now();
        let source_generation = self.snapshot.generation;
        let structure_signature = self.timeline_structure_signature();
        let typography_signature = self.timeline_typography_signature();
        let wrap_columns = self.terminal_wrap_columns();
        {
            let model = self.timeline_virtual_model.borrow();
            if model.source_generation == source_generation
                && model.structure_signature == structure_signature
                && model.typography_signature == typography_signature
            {
                let item_count = model.item_count;
                drop(model);
                self.performance_metrics
                    .record_model_sync(started.elapsed(), item_count);
                return false;
            }
        }

        let restored_context = self.restored_context.clone();
        let startup_lines = if self.should_render_startup_lines() {
            Arc::new(self.snapshot.startup_lines.clone())
        } else {
            Arc::new(Vec::new())
        };
        let startup_title = self.startup_card_title();
        let visible_blocks = self
            .snapshot
            .blocks
            .iter()
            .filter(|block| {
                !self.hidden_blocks.contains(&block.id) && !block.flags.removed_from_timeline
            })
            .collect::<Vec<_>>();
        let desired_order = visible_blocks
            .iter()
            .map(|block| block.id)
            .collect::<Vec<_>>();
        let max_live_lines = self.config.blocks.max_live_lines.max(1_000);

        let mut model = self.timeline_virtual_model.borrow_mut();
        let old_item_count = model.item_count;
        let old_order = model
            .blocks
            .iter()
            .map(|block| block.record.id)
            .collect::<Vec<_>>();
        let prefix_changed = model.restored_context.as_ref().map(|value| {
            (
                &value.title,
                value.previous_cwd.as_ref(),
                value.command_count,
            )
        }) != restored_context.as_ref().map(|value| {
            (
                &value.title,
                value.previous_cwd.as_ref(),
                value.command_count,
            )
        }) || model.startup_title != startup_title
            || model.startup_lines.as_ref() != startup_lines.as_ref();
        let typography_changed = model.typography_signature != typography_signature;
        let same_order = old_order == desired_order;
        let append_only = !prefix_changed
            && desired_order.len() >= old_order.len()
            && desired_order.get(..old_order.len()) == Some(old_order.as_slice());
        let presentation_changed;

        if prefix_changed || (!same_order && !append_only) {
            presentation_changed = true;
            model.restored_context = restored_context;
            model.startup_title = startup_title;
            model.startup_lines = startup_lines;
            let mut cached_by_id = std::mem::take(&mut model.blocks)
                .into_iter()
                .map(|block| (block.record.id, block))
                .collect::<HashMap<_, _>>();
            model.blocks = visible_blocks
                .into_iter()
                .map(|block| {
                    let collapsed = self.collapsed.contains(&block.id);
                    let presentation_signature =
                        self.block_presentation_signature(block, collapsed);
                    let Some(mut cached) = cached_by_id.remove(&block.id) else {
                        return self.virtual_block_from_snapshot(block, collapsed);
                    };
                    self.refresh_virtual_block_output(&mut cached, block, max_live_lines);
                    cached.collapsed = collapsed;
                    if cached.presentation_signature != presentation_signature {
                        cached.record = Arc::new((*block).clone());
                        cached.presentation_signature = presentation_signature;
                    }
                    cached
                })
                .collect();
            model.typography_signature = typography_signature;
            model.wrap_columns = wrap_columns;
            model.recalculate_item_starts();
            self.timeline_viewport_pipeline.borrow_mut().clear();
            self.timeline_list.reset(model.item_count);
        } else {
            model.restored_context = restored_context;
            model.startup_title = startup_title;
            model.startup_lines = startup_lines;
            let mut changed_from = None::<usize>;

            for (index, block) in visible_blocks.iter().take(old_order.len()).enumerate() {
                let collapsed = self.collapsed.contains(&block.id);
                let presentation_signature = self.block_presentation_signature(block, collapsed);
                let cached = &mut model.blocks[index];
                let old_visible_len = cached.visible_output_len();
                let old_item_start = cached.item_start;
                let merge = self.refresh_virtual_block_output(cached, block, max_live_lines);
                cached.collapsed = collapsed;

                if cached.presentation_signature != presentation_signature {
                    cached.record = Arc::new((**block).clone());
                    cached.presentation_signature = presentation_signature;
                    changed_from = Some(
                        changed_from.map_or(old_item_start, |value| value.min(old_item_start)),
                    );
                }

                let new_visible_len = cached.visible_output_len();
                if old_visible_len != new_visible_len {
                    let changed_line = if old_visible_len == 0 || new_visible_len == 0 {
                        0
                    } else {
                        merge
                            .changed_from
                            .unwrap_or(old_visible_len.min(new_visible_len))
                    };
                    let output_change =
                        output_line_offset_to_item_index(old_item_start, changed_line);
                    changed_from =
                        Some(changed_from.map_or(output_change, |value| value.min(output_change)));
                } else if let Some(offset) = merge.changed_from {
                    let output_change = output_line_offset_to_item_index(
                        old_item_start,
                        offset.min(old_visible_len),
                    );
                    changed_from =
                        Some(changed_from.map_or(output_change, |value| value.min(output_change)));
                }
            }

            if append_only && desired_order.len() > old_order.len() {
                changed_from =
                    Some(changed_from.map_or(old_item_count, |value| value.min(old_item_count)));
                for block in visible_blocks.iter().skip(old_order.len()) {
                    model.blocks.push(
                        self.virtual_block_from_snapshot(block, self.collapsed.contains(&block.id)),
                    );
                }
            }

            model.typography_signature = typography_signature;
            model.wrap_columns = wrap_columns;
            presentation_changed = typography_changed || changed_from.is_some();
            if presentation_changed {
                model.recalculate_item_starts();
            }
            if typography_changed {
                self.timeline_viewport_pipeline.borrow_mut().clear();
                self.timeline_list.reset(model.item_count);
            } else if let Some(start) = changed_from {
                let start = start.min(old_item_count).min(model.item_count);
                self.timeline_viewport_pipeline
                    .borrow_mut()
                    .invalidate_from(start);
                self.timeline_list.splice(
                    start..old_item_count,
                    model.item_count.saturating_sub(start),
                );
            }
        }

        model.source_generation = source_generation;
        model.structure_signature = structure_signature;
        let item_count = model.item_count;
        drop(model);
        self.performance_metrics
            .record_model_sync(started.elapsed(), item_count);
        presentation_changed
    }

    fn refresh_virtual_block_output(
        &self,
        cached: &mut TimelineVirtualBlock,
        block: &BlockRecord,
        max_live_lines: usize,
    ) -> TimelineOutputMerge {
        let query = self
            .block_search_queries
            .get(&block.id)
            .map(|query| query.trim())
            .filter(|query| !query.is_empty());
        let case_sensitive = self.block_filter_case_sensitive.contains(&block.id);
        let regex_enabled = self.block_filter_regex.contains(&block.id);
        cached.filter_source_lines = block.output.len();

        if let Some(query) = query {
            let matcher = BlockFilterMatcher::new(query, case_sensitive, regex_enabled);
            if matcher.is_valid() {
                let filtered = block
                    .output
                    .iter()
                    .filter(|line| matcher.matches(&line.plain_text()))
                    .cloned()
                    .collect::<Vec<_>>();
                cached.output = TimelineOutputStorage::Shared(Arc::new(filtered));
                cached.output_start_line = 0;
                cached.output_total_lines = virtual_output_total_lines(block);
                cached.live_gap_before = 0;
                cached.filter_query = Some(Arc::from(query));
                cached.pending_live_rewrites.clear();
                return TimelineOutputMerge {
                    changed_from: Some(0),
                };
            }
        }

        let was_filtered = cached.filter_query.take().is_some();
        if was_filtered {
            cached.output = if block.is_running() {
                TimelineOutputStorage::Live(Arc::new(block.output.iter().cloned().collect()))
            } else {
                TimelineOutputStorage::Shared(Arc::clone(&block.output))
            };
            cached.output_start_line = block.output_start_line;
            cached.output_total_lines = virtual_output_total_lines(block);
            cached.live_gap_before = if block.is_running() {
                block.output_start_line
            } else {
                0
            };
            cached.pending_live_rewrites.clear();
            return TimelineOutputMerge {
                changed_from: Some(0),
            };
        }

        let merge = merge_timeline_output(cached, block, max_live_lines);
        let snapshot_total = virtual_output_total_lines(block);
        cached.output_total_lines = if block.is_running() {
            cached
                .output_total_lines
                .max(snapshot_total)
                .max(cached.output_start_line.saturating_add(cached.output.len()))
        } else {
            snapshot_total
        };
        merge
    }

    fn virtual_block_from_snapshot(
        &self,
        block: &BlockRecord,
        collapsed: bool,
    ) -> TimelineVirtualBlock {
        let output = if block.is_running() {
            TimelineOutputStorage::Live(Arc::new(block.output.iter().cloned().collect()))
        } else {
            TimelineOutputStorage::Shared(Arc::clone(&block.output))
        };
        let mut virtual_block = TimelineVirtualBlock {
            record: Arc::new(block.clone()),
            output,
            output_start_line: block.output_start_line,
            output_total_lines: virtual_output_total_lines(block),
            item_start: 0,
            collapsed,
            presentation_signature: self.block_presentation_signature(block, collapsed),
            live_gap_before: if block.is_running() {
                block.output_start_line
            } else {
                0
            },
            filter_query: None,
            filter_source_lines: block.output.len(),
            pending_live_rewrites: Vec::new(),
        };
        self.refresh_virtual_block_output(
            &mut virtual_block,
            block,
            self.config.blocks.max_live_lines.max(1_000),
        );
        virtual_block
    }

    fn timeline_structure_signature(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.snapshot.blocks.len().hash(&mut hasher);
        std::mem::discriminant(&self.session_bootstrap_phase).hash(&mut hasher);
        self.should_render_startup_lines().hash(&mut hasher);
        for block in &self.snapshot.blocks {
            if let Some(query) = self
                .block_search_queries
                .get(&block.id)
                .map(|query| query.trim())
                .filter(|query| !query.is_empty())
            {
                block.id.hash(&mut hasher);
                query.hash(&mut hasher);
                self.block_filter_case_sensitive
                    .contains(&block.id)
                    .hash(&mut hasher);
                self.block_filter_regex
                    .contains(&block.id)
                    .hash(&mut hasher);
            }
        }
        if let Some(restored) = self.restored_context.as_ref() {
            restored.title.hash(&mut hasher);
            restored.previous_cwd.hash(&mut hasher);
            restored.command_count.hash(&mut hasher);
        }
        for id in &self.hidden_blocks {
            id.hash(&mut hasher);
        }
        for id in &self.collapsed {
            id.hash(&mut hasher);
        }
        hasher.finish()
    }

    fn timeline_typography_signature(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.config
            .terminal
            .resolved_font_family()
            .hash(&mut hasher);
        self.config.terminal.font_size.to_bits().hash(&mut hasher);
        self.config.terminal.line_height.to_bits().hash(&mut hasher);
        self.terminal_wrap_columns().hash(&mut hasher);
        hasher.finish()
    }

    fn terminal_glyph_typography_signature(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.config
            .terminal
            .resolved_font_family()
            .hash(&mut hasher);
        self.config.terminal.font_size.to_bits().hash(&mut hasher);
        hasher.finish()
    }

    fn block_presentation_signature(&self, block: &BlockRecord, collapsed: bool) -> u64 {
        let mut hasher = DefaultHasher::new();
        block.id.hash(&mut hasher);
        block.command.hash(&mut hasher);
        block.status.hash(&mut hasher);
        block.exit_code.hash(&mut hasher);
        block.duration_ms.hash(&mut hasher);
        block.cwd_before.hash(&mut hasher);
        block.diagnostics.hash(&mut hasher);
        block.flags.metadata_unreliable.hash(&mut hasher);
        block.flags.output_truncated_before.hash(&mut hasher);
        block.flags.output_truncated_after.hash(&mut hasher);
        block.flags.used_alternate_screen.hash(&mut hasher);
        block.flags.desynchronized.hash(&mut hasher);
        collapsed.hash(&mut hasher);
        hasher.finish()
    }

    fn timeline_block_at_virtual_position(&self, position: Point<Pixels>) -> Option<BlockId> {
        let (index, _) = self.timeline_virtual_item_at_position(position)?;
        self.timeline_virtual_model
            .borrow()
            .block_id_for_item(index)
    }

    fn timeline_block_needs_scroll_to_bottom(&self, block_id: BlockId) -> bool {
        let model = self.timeline_virtual_model.borrow();
        let Some(footer_index) = model.footer_index_for_block(block_id) else {
            return false;
        };
        let viewport = self.timeline_list.viewport_bounds();
        if let Some(bounds) = self.timeline_list.bounds_for_item(footer_index) {
            return bounds.origin.y + bounds.size.height
                > viewport.origin.y + viewport.size.height + px(1.0);
        }

        // Materialization includes GPUI overdraw and is not a visibility signal. Using the
        // requested/materialized range here made the floating control disappear as soon as the
        // footer was merely prefetched below the viewport, producing the hover flicker reported
        // on iteration 67. At GPUI's native exact-bottom sentinel the previous visible range is
        // intentionally stale, so reject that sentinel first; otherwise use measured visibility.
        let logical_top = self.timeline_list.logical_scroll_top().item_ix;
        if logical_top >= self.timeline_list.item_count() {
            return false;
        }
        if let Some(visible) = self
            .timeline_viewport_pipeline
            .borrow()
            .last_visible_range()
        {
            return footer_index >= visible.end;
        }
        logical_top < footer_index
    }

    fn scroll_to_timeline_block_bottom(&mut self, block_id: BlockId, cx: &mut Context<Self>) {
        let (footer_index, is_latest_block) = {
            let model = self.timeline_virtual_model.borrow();
            (
                model.footer_index_for_block(block_id),
                model
                    .blocks
                    .last()
                    .is_some_and(|block| block.record.id == block_id),
            )
        };
        let Some(footer_index) = footer_index else {
            self.pending_block_footer_reveal = None;
            self.pending_block_footer_reveal_passes = 0;
            self.hovered_scroll_to_bottom_block = None;
            return;
        };

        self.hovered_scroll_to_bottom_block = None;
        self.pending_block_click = None;
        self.pending_timeline_pointer_origin = None;
        if is_latest_block {
            // The newest block's control is also an explicit request to follow its live tail.
            // Use GPUI's exact-bottom sentinel (the same path as Enter) rather than revealing
            // today's footer geometry. That keeps ListState bottom-pinned when more output rows
            // are appended after the click. Older block controls remain block-scoped below.
            self.pending_block_footer_reveal = None;
            self.pending_block_footer_reveal_passes = 0;
            self.pending_submission_scroll_to_tail = false;
            self.pending_scroll_to_tail = false;
            if let Some(offset) = exact_timeline_tail_offset(self.timeline_list.item_count()) {
                self.timeline_list.scroll_to(offset);
            }
            cx.notify();
            return;
        }

        self.pending_scroll_to_tail = false;

        if self.timeline_list.bounds_for_item(footer_index).is_some() {
            self.pending_block_footer_reveal = None;
            self.pending_block_footer_reveal_passes = 0;
            self.timeline_list.scroll_to_reveal_item(footer_index);
        } else {
            // `ListState::scroll_to_reveal_item` depends on variable-height measurements. A
            // footer beyond the current materialized window may therefore have no useful height
            // context yet. Stage only the final output chunk by logical index, then finish the
            // reveal over a bounded number of frames after GPUI prepaint has measured it.
            let staging_index = footer_index.saturating_sub(1);
            self.timeline_list.scroll_to(ListOffset {
                item_ix: staging_index,
                offset_in_item: px(0.0),
            });
            self.pending_block_footer_reveal = Some(block_id);
            self.pending_block_footer_reveal_passes = 0;
        }
        cx.notify();
    }

    fn finish_pending_block_footer_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(block_id) = self.pending_block_footer_reveal else {
            return;
        };
        let footer_index = self
            .timeline_virtual_model
            .borrow()
            .footer_index_for_block(block_id);
        let Some(footer_index) = footer_index else {
            self.pending_block_footer_reveal = None;
            self.pending_block_footer_reveal_passes = 0;
            return;
        };

        // `scroll_to` staging is applied during the list's layout/prepaint, after this view render.
        // Keep one explicit repaint between staging and reveal so the final variable-height chunk
        // contributes its measured height. This remains bounded and never calls `measure_all`.
        if self.pending_block_footer_reveal_passes == 0 {
            self.pending_block_footer_reveal_passes = 1;
            cx.notify();
            return;
        }

        let footer_measured = self.timeline_list.bounds_for_item(footer_index).is_some();
        self.timeline_list.scroll_to_reveal_item(footer_index);
        if footer_measured || self.pending_block_footer_reveal_passes >= 2 {
            self.pending_block_footer_reveal = None;
            self.pending_block_footer_reveal_passes = 0;
        } else {
            // A very tall final 24-row chunk can leave the footer just outside the first staged
            // prepaint. One further reveal pass consumes the newly measured chunk height without
            // globally measuring the list or introducing another scroll model.
            self.pending_block_footer_reveal_passes += 1;
        }
        cx.notify();
    }

    fn timeline_at_tail(&self) -> bool {
        let item_count = self.timeline_list.item_count();
        if item_count == 0 {
            return true;
        }
        let last_index = item_count.saturating_sub(1);
        let viewport = self.timeline_list.viewport_bounds();
        if let Some(bounds) = self.timeline_list.bounds_for_item(last_index) {
            return bounds.origin.y + bounds.size.height
                <= viewport.origin.y + viewport.size.height + px(1.0);
        }
        if self
            .timeline_viewport_pipeline
            .borrow()
            .visible_reaches_tail(item_count)
        {
            return true;
        }
        self.timeline_list.logical_scroll_top().item_ix >= item_count
    }

    fn render_timeline(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if std::env::var_os("NEXUS_LEGACY_TIMELINE").is_some() {
            return self.render_legacy_timeline(window, cx).into_any_element();
        }
        self.sync_timeline_virtual_model();
        let item_count = self.timeline_virtual_model.borrow().item_count;
        {
            let mut viewport = self.timeline_viewport_pipeline.borrow_mut();
            viewport.begin_frame(item_count);
            viewport.capture_visible_range(&self.timeline_list);
            let (cache_preparations, cache_evictions, cache_maintenance_passes) =
                viewport.take_cache_activity();
            let glyph_activity = viewport.take_glyph_activity();
            self.performance_metrics.record_viewport(
                viewport.materialized_item_count(),
                viewport.visible_item_count(),
                viewport.cache_item_count(),
                timeline_overdraw_pixels(
                    self.config.terminal.font_size,
                    self.config.terminal.line_height,
                ) / px(1.0),
                viewport.cache_hits(),
                viewport.cache_misses(),
                cache_preparations,
                cache_evictions,
                cache_maintenance_passes,
            );
            self.performance_metrics.record_glyph_activity(
                viewport.glyph_cache_item_count(),
                viewport.source_chunk_cache_item_count(),
                viewport.paint_chunk_cache_item_count(),
                glyph_activity,
            );
        }
        self.finish_pending_block_footer_reveal(cx);
        if self.pending_submission_scroll_to_tail
            && let Some(offset) = exact_timeline_tail_offset(item_count)
        {
            // Enter in the native composer is an explicit user navigation action. Jump to
            // GPUI's native exact-bottom sentinel, not merely to a visible portion of the
            // last variable-height item. This is O(1), preserves ListState as the sole scroll
            // model, and lets subsequently appended running output inherit bottom-follow.
            self.timeline_list.scroll_to(offset);
            self.pending_submission_scroll_to_tail = false;
            self.pending_scroll_to_tail = false;
        }
        if self.pending_scroll_to_tail {
            if item_count > 0 && !self.timeline_at_tail() {
                // An explicit jump from older history may reveal the last item. If the list is
                // already bottom-pinned, preserve GPUI's native Bottom sentinel so appended
                // output continues following the tail instead of fighting ListState internals.
                self.timeline_list.scroll_to_reveal_item(item_count - 1);
            }
            self.pending_scroll_to_tail = false;
        }

        let foreground_input_active = self.foreground_input_active();
        let warp_running = self.warp_running_layout_active();
        let cwd = self.effective_cwd().display().to_string();
        let transcript = self
            .timeline_selection
            .is_some()
            .then(|| Arc::new(self.timeline_transcript()));
        let selection_range = transcript.as_ref().and_then(|transcript| {
            timeline_selection_range_for(&transcript.text, self.timeline_selection)
        });
        let selected_block_ids = self.selected_blocks.clone();
        let pane_context = if foreground_input_active {
            "NexusForegroundProcess NexusBusyPrompt"
        } else if selection_range.is_some() {
            "NexusPane NexusTimelineSelection"
        } else {
            "NexusPane"
        };
        let composer_interactive = !foreground_input_active && self.composer_draft_editable();
        let footer: Option<AnyElement> = if warp_running {
            None
        } else {
            Some(
                self.render_composer(cwd, composer_interactive, window, cx)
                    .into_any_element(),
            )
        };
        let render_state = Arc::new(TimelineVirtualRenderState {
            pane: cx.entity(),
            font_family: self
                .config
                .terminal
                .resolved_font_family()
                .to_owned()
                .into(),
            font_size: self.config.terminal.font_size,
            line_height: self.config.terminal.line_height,
            glyph_typography_signature: self.terminal_glyph_typography_signature(),
            wrap_columns: self.terminal_wrap_columns(),
            search_queries: self.block_search_queries.clone(),
            filter_case_sensitive: self.block_filter_case_sensitive.clone(),
            filter_regex: self.block_filter_regex.clone(),
            active_search_block: self.active_search_block,
            show_syntax_selector: self.config.blocks.show_syntax_selector,
            syntax_modes: if self.config.blocks.show_syntax_selector {
                self.block_syntax_modes.clone()
            } else {
                HashMap::new()
            },
            styled_blocks: self.styled_blocks.clone(),
            focused_block: self.focused_block,
            selected_block_ids,
            selection_range: selection_range.clone(),
            transcript,
            active_block: self.snapshot.active_block,
            warp_running,
            rich_output_block: self.rich_output_block,
            hovered_output_target: self.hovered_output_target.clone(),
            pane_kind: self.snapshot.pane_kind.clone(),
            block_search: self.block_search.clone(),
            startup_line_count: self.timeline_virtual_model.borrow().startup_lines.len(),
            render_phase_telemetry: Arc::clone(&self.render_phase_telemetry),
        });
        let model = Rc::clone(&self.timeline_virtual_model);
        let viewport_pipeline = Rc::clone(&self.timeline_viewport_pipeline);
        let list_state = self.timeline_list.clone();
        let timeline_scrollbar_handle = TimelineScrollbarHandle::new(&self.timeline_list);
        let virtual_list = list(list_state, move |index, window, cx: &mut App| {
            let (item, output_presentation) = {
                let model = model.borrow();
                let mut viewport = viewport_pipeline.borrow_mut();
                let item = viewport.item(index, &model);
                let output_presentation = item.as_deref().and_then(|item| {
                    viewport.terminal_output_chunk_presentation(index, item, &render_state, window)
                });
                (item, output_presentation)
            };
            item.map_or_else(
                || div().h(px(1.0)).w_full().into_any_element(),
                |item| {
                    let painted_bounds_pipeline = Rc::clone(&viewport_pipeline);
                    let content = render_timeline_virtual_item(
                        item.as_ref(),
                        output_presentation,
                        &render_state,
                        window,
                        cx,
                    );
                    div()
                        .relative()
                        .w_full()
                        .min_w_0()
                        .child(content)
                        .child(
                            canvas(
                                move |bounds, _, _| {
                                    painted_bounds_pipeline
                                        .borrow_mut()
                                        .record_painted_item_bounds(index, bounds);
                                },
                                |_, (), _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .into_any_element()
                },
            )
        })
        .flex_1()
        .w_full()
        .min_h_0();
        if self
            .hovered_scroll_to_bottom_block
            .is_some_and(|block_id| !self.timeline_block_needs_scroll_to_bottom(block_id))
        {
            // A control can disappear because its target became fully visible (for example after
            // wheel/keyboard scrolling rather than an `on_hover(false)` event). Drop that stale
            // lock explicitly so it cannot resurrect a button for a block the pointer no longer
            // owns on a later frame.
            self.hovered_scroll_to_bottom_block = None;
        }
        let scroll_block_to_bottom = self.hovered_scroll_to_bottom_block.or_else(|| {
            self.hovered_timeline_block
                .filter(|block_id| self.timeline_block_needs_scroll_to_bottom(*block_id))
        });

        div()
            .key_context(pane_context)
            .track_focus(&self.foreground_input_focus)
            .when(!foreground_input_active, |this| {
                this.capture_action(cx.listener(Self::capture_input_select_all))
                    .capture_action(cx.listener(Self::capture_input_copy))
                    .capture_key_down(cx.listener(Self::handle_timeline_key_down))
            })
            .when(foreground_input_active, |this| {
                this.capture_key_down(cx.listener(Self::handle_busy_composer_key_down))
                    .on_action(cx.listener(Self::interrupt_running_command))
                    .on_action(cx.listener(Self::paste_foreground_input))
            })
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left && this.foreground_input_active() {
                    this.foreground_input_focus.focus(window);
                }
                if event.button == MouseButton::Left {
                    let hit_block = this.timeline_block_at_virtual_position(event.position);
                    let menu_closed = this.open_block_menu.take().is_some();
                    let selection_cleared = if hit_block.is_none()
                        && (!this.selected_blocks.is_empty() || this.focused_block.is_some())
                    {
                        this.selected_blocks.clear();
                        this.block_selection_anchor = None;
                        this.focused_block = None;
                        true
                    } else {
                        false
                    };
                    if menu_closed || selection_cleared {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.active_search_block.take().is_some() {
                        // Do not force composer focus here: the outside click may target another
                        // explicit text owner. Ordinary timeline mouse-up restores prompt focus.
                        cx.notify();
                    }
                }),
            )
            .on_action(cx.listener(Self::cancel_overlay))
            .on_action(cx.listener(Self::select_all_terminal_text))
            .on_action(cx.listener(Self::copy_terminal_selection))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, window, cx| {
                if event.button == MouseButton::Left {
                    let selection_changed = this.finish_timeline_selection();
                    this.restore_prompt_focus_after_timeline_interaction(window, cx);
                    if selection_changed {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let selection_changed = this.finish_timeline_selection();
                    this.restore_prompt_focus_after_timeline_interaction(window, cx);
                    if selection_changed {
                        cx.notify();
                    }
                }),
            )
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .bg(Palette::background())
            .child(
                div()
                    .id("block-timeline-virtualized")
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_hidden()
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        let hovered = this.timeline_block_at_virtual_position(event.position);
                        let hover_changed = this.hovered_timeline_block != hovered;
                        this.hovered_timeline_block = hovered;

                        // Keep the display list flat during normal motion. Holding the platform
                        // modifier opts the single hovered block into rich semantic elements so
                        // URL/path hover and activation remain available without taxing scroll.
                        let rich_output_block =
                            event.modifiers.platform.then_some(hovered).flatten();
                        let rich_changed = this.rich_output_block != rich_output_block;
                        if rich_changed {
                            tracing::info!(
                                previous = ?this.rich_output_block,
                                next = ?rich_output_block,
                                reason = "platform modifier semantic hover",
                                "timeline semantic enrichment changed"
                            );
                            this.rich_output_block = rich_output_block;
                            this.hovered_output_target = None;
                        }

                        let selection_changed = event.dragging()
                            && event.pressed_button == Some(MouseButton::Left)
                            && this.extend_timeline_selection_from_pointer(event.position);
                        if hover_changed || rich_changed || selection_changed {
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered {
                            let hover_changed = this.hovered_timeline_block.take().is_some();
                            let previous_rich = this.rich_output_block.take();
                            let rich_changed = previous_rich.is_some();
                            if rich_changed {
                                tracing::info!(
                                    previous = ?previous_rich,
                                    next = ?Option::<BlockId>::None,
                                    reason = "pointer left timeline semantic hover surface",
                                    "timeline semantic enrichment changed"
                                );
                            }
                            let target_changed = this.hovered_output_target.take().is_some();
                            // Do not clear `hovered_scroll_to_bottom_block` here. GPUI may report
                            // the parent timeline as not hovered while the pointer is over its
                            // absolute/occluding scroll control. The control owns that lock and
                            // clears it from its own `on_hover(false)` path, which prevents the
                            // button from destroying the very hover state that keeps it visible.
                            if hover_changed || rich_changed || target_changed {
                                cx.notify();
                            }
                        }
                    }))
                    .child(virtual_list)
                    .child(
                        Scrollbar::vertical(&timeline_scrollbar_handle)
                            .id("timeline-position-scrollbar")
                            .scrollbar_show(ScrollbarShow::Always),
                    )
                    .when_some(scroll_block_to_bottom, |this, block_id| {
                        this.child(
                            div()
                                .id(SharedString::from(format!(
                                    "scroll-block-to-bottom-{block_id}"
                                )))
                                .absolute()
                                .right(px(14.0))
                                .bottom(px(12.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(30.0))
                                .rounded_full()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::surface_raised())
                                .occlude()
                                .text_size(px(18.0))
                                .text_color(Palette::foreground())
                                .cursor_pointer()
                                .hover(|this| this.bg(Palette::surface_muted()))
                                .child("↓")
                                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    let next = hovered.then_some(block_id);
                                    if this.hovered_scroll_to_bottom_block != next {
                                        this.hovered_scroll_to_bottom_block = next;
                                        cx.notify();
                                    }
                                }))
                                .on_mouse_move(cx.listener(|_, _, _, cx| {
                                    // The floating control owns pointer motion while hovered. If
                                    // this bubbles into the timeline, hit-testing sees whichever
                                    // block happens to be underneath the absolute button and can
                                    // remove/recreate the control on every move event.
                                    cx.stop_propagation();
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        // Cancel any deferred block-click before the global
                                        // mouse-up handler can interpret this control click as a
                                        // selection of the block painted underneath it.
                                        this.pending_block_click = None;
                                        this.pending_timeline_pointer_origin = None;
                                        cx.stop_propagation();
                                    }),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.pending_block_click = None;
                                    this.pending_timeline_pointer_origin = None;
                                    cx.stop_propagation();
                                    this.scroll_to_timeline_block_bottom(block_id, cx);
                                })),
                        )
                    }),
            )
            .when_some(footer, |this, footer| this.child(footer))
            .when(self.open_block_menu.is_some(), |this| {
                // Deferred paint keeps pane-local menus above the absolute right panel.
                this.child(
                    deferred(
                        div()
                            .id("block-menu-dismiss-layer")
                            .absolute()
                            .inset_0()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.open_block_menu = None;
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.open_block_menu = None;
                                    cx.notify();
                                }),
                            ),
                    )
                    .with_priority(100),
                )
            })
            .when_some(self.open_block_menu.clone(), |this, menu| {
                this.child(
                    deferred(self.render_block_menu_overlay(menu, window, cx)).with_priority(101),
                )
            })
            .when_some(self.overlay.as_ref(), |this, _| {
                this.child(self.render_overlay(window, cx))
            })
            .when_some(self.mini_app_panel.as_ref(), |this, _| {
                this.child(self.render_mini_app_panel(window, cx))
            })
            .into_any_element()
    }

    fn render_legacy_timeline(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.pending_submission_scroll_to_tail {
            self.timeline_scroll.scroll_to_bottom();
            self.pending_submission_scroll_to_tail = false;
            self.pending_scroll_to_tail = false;
        } else if self.pending_scroll_to_tail {
            self.timeline_scroll.scroll_to_bottom();
            self.pending_scroll_to_tail = false;
        }
        let visible_indices = self
            .snapshot
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| {
                !self.hidden_blocks.contains(&block.id) && !block.flags.removed_from_timeline
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let omitted_blocks = visible_indices
            .len()
            .saturating_sub(self.effective_materialized_block_limit());
        let visible_indices = &visible_indices[omitted_blocks..];
        let startup_lines = if self.should_render_startup_lines() {
            self.snapshot.startup_lines.clone()
        } else {
            Vec::new()
        };
        let startup_card_title = self.startup_card_title();
        let restored_context = self.restored_context.clone();
        let font_family: SharedString = self
            .config
            .terminal
            .resolved_font_family()
            .to_owned()
            .into();
        let cwd = self.effective_cwd().display().to_string();
        // Building a selectable transcript is O(total retained output). Keep it completely
        // off the normal render/input path and materialize it only while a text selection exists.
        let transcript = self
            .timeline_selection
            .is_some()
            .then(|| self.timeline_transcript());
        let selection_range = transcript.as_ref().and_then(|transcript| {
            timeline_selection_range_for(&transcript.text, self.timeline_selection)
        });
        let selected_block_ids = self.selected_blocks.clone();
        let foreground_input_active = self.foreground_input_active();
        let warp_running = self.warp_running_layout_active();
        let pane_context = if foreground_input_active {
            "NexusForegroundProcess NexusBusyPrompt"
        } else if selection_range.is_some() {
            "NexusPane NexusTimelineSelection"
        } else {
            "NexusPane"
        };
        let rendered_blocks: Vec<AnyElement> = visible_indices
            .iter()
            .enumerate()
            .map(|(render_index, snapshot_index)| {
                let block = &self.snapshot.blocks[*snapshot_index];
                self.render_block(
                    render_index,
                    block,
                    selected_block_ids.contains(&block.id),
                    transcript.as_ref(),
                    selection_range.as_ref(),
                    window,
                    cx,
                )
                .into_any_element()
            })
            .collect();
        let composer_interactive = !foreground_input_active && self.composer_draft_editable();
        let footer: Option<AnyElement> = if warp_running {
            None
        } else {
            Some(
                self.render_composer(cwd, composer_interactive, window, cx)
                    .into_any_element(),
            )
        };

        div()
            .key_context(pane_context)
            .track_focus(&self.foreground_input_focus)
            .when(!foreground_input_active, |this| {
                this.capture_action(cx.listener(Self::capture_input_select_all))
                    .capture_action(cx.listener(Self::capture_input_copy))
                    .capture_key_down(cx.listener(Self::handle_timeline_key_down))
            })
            .when(foreground_input_active, |this| {
                this.capture_key_down(cx.listener(Self::handle_busy_composer_key_down))
                    .on_action(cx.listener(Self::interrupt_running_command))
                    .on_action(cx.listener(Self::paste_foreground_input))
            })
            .capture_any_mouse_down(cx.listener(
                |this, event: &MouseDownEvent, window, cx| {
                    if event.button == MouseButton::Left && this.foreground_input_active() {
                        // Clicking output must not strand keyboard focus on an incidental child.
                        // While a foreground process owns stdin, the pane-level terminal input
                        // focus remains authoritative in both pinned and Warp-style layouts.
                        this.foreground_input_focus.focus(window);
                    }
                    if event.button == MouseButton::Left {
                        let hit_block = this
                            .timeline_block_at_position(event.position)
                            .map(|(block_id, _)| block_id);
                        let menu_closed = this.open_block_menu.take().is_some();
                        let selection_cleared = if hit_block.is_none()
                            && (!this.selected_blocks.is_empty() || this.focused_block.is_some())
                        {
                            this.selected_blocks.clear();
                            this.block_selection_anchor = None;
                            this.focused_block = None;
                            true
                        } else {
                            false
                        };
                        if menu_closed || selection_cleared {
                            cx.notify();
                        }
                    }
                },
            ))
            .on_action(cx.listener(Self::cancel_overlay))
            .on_action(cx.listener(Self::select_all_terminal_text))
            .on_action(cx.listener(Self::copy_terminal_selection))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, window, cx| {
                if event.button == MouseButton::Left {
                    let selection_changed = this.finish_timeline_selection();
                    this.restore_prompt_focus_after_timeline_interaction(window, cx);
                    if selection_changed {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let selection_changed = this.finish_timeline_selection();
                    this.restore_prompt_focus_after_timeline_interaction(window, cx);
                    if selection_changed {
                        cx.notify();
                    }
                }),
            )
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .bg(Palette::background())
            .child(
                div()
                    .id("block-timeline")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.timeline_scroll)
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        if event.dragging()
                            && event.pressed_button == Some(MouseButton::Left)
                            && this.extend_timeline_selection_from_pointer(event.position)
                        {
                            cx.notify();
                        }
                    }))
                    // A shrinking flex spacer anchors short timelines to the composer while
                    // collapsing to zero when blocks need the full scrollable viewport.
                    .child(div().flex_1().min_h(px(0.0)))
                    .when(omitted_blocks > 0, |this| {
                        this.child(
                            div()
                                .px_4()
                                .py_2()
                                .text_size(px(10.5))
                                .text_color(Palette::faint())
                                .child(format!(
                                    "{omitted_blocks} older blocks virtualized · use history search to retrieve commands"
                                )),
                        )
                    })
                    .when_some(restored_context, |this, restored| {
                        let previous_cwd = restored
                            .previous_cwd
                            .as_ref()
                            .map_or_else(
                                || "not available".to_owned(),
                                |path| path.display().to_string(),
                            );
                        this.child(
                            div()
                                .w_full()
                                .mt_3()
                                .px_6()
                                .py_1()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(Palette::foreground())
                                        .child(format!(
                                            "Reopened {} as a new session",
                                            restored.title
                                        )),
                                )
                                .child(
                                    div()
                                        .mt_1()
                                        .text_size(px(9.5))
                                        .text_color(Palette::faint())
                                        .child(format!(
                                            "Previous CWD: {previous_cwd} · {} commands · previous process not restored",
                                            restored.command_count
                                        )),
                                ),
                        )
                    })
                    .when(!startup_lines.is_empty(), |this| {
                        this.child(
                            div()
                                .mx_3()
                                .mt_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::surface_muted())
                                .px_3()
                                .pt_2()
                                .pb_3()
                                .child(
                                    div()
                                        .mb_2()
                                        .text_size(px(9.5))
                                        .text_color(Palette::faint())
                                        .child(startup_card_title.clone()),
                                )
                                .children(startup_lines.iter().enumerate().map(|(index, line)| {
                                    render_output_line(
                                        ("startup-line", index),
                                        line,
                                        Palette::muted(),
                                        None,
                                        font_family.clone(),
                                    )
                                })),
                        )
                    })
                    .children(rendered_blocks)
                    .child(
                        div()
                            .id("timeline-tail-anchor")
                            .h(px(1.0))
                            .w_full()
                            .flex_shrink_0(),
                    ),
            )
            .when_some(footer, |this, footer| this.child(footer))
            .when(self.open_block_menu.is_some(), |this| {
                // Deferred paint keeps pane-local menus above the absolute right panel.
                this.child(
                    deferred(
                        div()
                            .id("block-menu-dismiss-layer")
                            .absolute()
                            .inset_0()
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.open_block_menu = None;
                                cx.notify();
                            }))
                            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_block_menu = None;
                                cx.notify();
                            })),
                    )
                    .with_priority(100),
                )
            })
            .when_some(self.open_block_menu.clone(), |this, menu| {
                this.child(
                    deferred(self.render_block_menu_overlay(menu, window, cx))
                        .with_priority(101),
                )
            })
            .when_some(self.overlay.as_ref(), |this, _| {
                this.child(self.render_overlay(window, cx))
            })
            .when_some(self.mini_app_panel.as_ref(), |this, _| {
                this.child(self.render_mini_app_panel(window, cx))
            })
    }

    fn effective_materialized_block_limit(&self) -> usize {
        self.config.blocks.max_materialized_blocks.clamp(10, 24)
    }

    fn effective_materialized_line_limit(&self, block: &BlockRecord) -> usize {
        let configured = self.config.blocks.max_materialized_lines_per_block.max(1);
        let adaptive = if self.composer_focused {
            64
        } else if block.is_running() {
            96
        } else if self.timeline_selection.is_some()
            || self.active_search_block == Some(block.id)
            || self.focused_block == Some(block.id)
        {
            192
        } else {
            128
        };
        configured.min(adaptive)
    }

    fn terminal_wrap_columns(&self) -> usize {
        self.last_pty_dimensions
            .map_or(112, |dimensions| usize::from(dimensions.cols))
            .clamp(20, 4_096)
    }

    fn render_block(
        &self,
        index: usize,
        block: &BlockRecord,
        range_selected: bool,
        transcript: Option<&TimelineTranscript>,
        selection_range: Option<&std::ops::Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = block.id;
        let syntax_mode = self
            .block_syntax_modes
            .get(&id)
            .copied()
            .unwrap_or_default();
        let collapsed = self.collapsed.contains(&id);
        let selectable = !block.is_running() && !self.styled_blocks.contains(&id);
        let command = block.command.clone();
        let exit_failed = block_exit_failed(block.status, block.exit_code);
        let status_color = match block.status {
            BlockStatus::Completed if block.exit_code.unwrap_or_default() == 0 => {
                Palette::success()
            }
            BlockStatus::Completed => Palette::danger(),
            BlockStatus::Running | BlockStatus::RunningUnconfirmed | BlockStatus::Submitted => {
                Palette::accent()
            }
            BlockStatus::Cancelled | BlockStatus::Interrupted | BlockStatus::FailedToSubmit => {
                Palette::warning()
            }
        };
        let status_text = match block.status {
            BlockStatus::Completed => block
                .exit_code
                .map_or_else(|| "done".to_owned(), |code| format!("exit {code}")),
            BlockStatus::Running => "running".to_owned(),
            BlockStatus::RunningUnconfirmed => "running · metadata unconfirmed".to_owned(),
            BlockStatus::Submitted => "submitted".to_owned(),
            BlockStatus::Cancelled => "cancelled".to_owned(),
            BlockStatus::Interrupted => "interrupted".to_owned(),
            BlockStatus::FailedToSubmit => "submit failed".to_owned(),
        };
        let status_text = if block.flags.desynchronized {
            format!("{status_text} · integration desynchronized")
        } else {
            status_text
        };
        let duration = block
            .duration_ms
            .map_or_else(|| "running".to_owned(), format_duration);
        let cwd = block
            .cwd_before
            .as_ref()
            .map_or_else(|| "~".to_owned(), |path| path.display().to_string());
        let output_len = block.output.len();
        let visible_start =
            output_len.saturating_sub(self.effective_materialized_line_limit(block));
        let search_query = self
            .block_search_queries
            .get(&id)
            .cloned()
            .unwrap_or_default();
        let search_open = self.active_search_block == Some(id);
        let filter_query = search_query.trim();
        let filter_requested = !filter_query.is_empty();
        let filter_case_sensitive = self.block_filter_case_sensitive.contains(&id);
        let filter_regex = self.block_filter_regex.contains(&id);
        let filter_matcher =
            BlockFilterMatcher::new(filter_query, filter_case_sensitive, filter_regex);
        let filter_valid = filter_matcher.is_valid();
        let filter_applied = filter_requested && filter_valid;
        let filter_regex_invalid = filter_requested && filter_regex && !filter_valid;
        let filter_match_count = if filter_applied {
            block
                .output
                .iter()
                .filter(|line| filter_matcher.matches(&line.plain_text()))
                .count()
        } else {
            block.output.len()
        };
        let focused = self.focused_block == Some(id);
        let font_family: SharedString = self
            .config
            .terminal
            .resolved_font_family()
            .to_owned()
            .into();
        let transcript_block = transcript.and_then(|transcript| transcript.block(id));
        let warp_running_block = block.is_running()
            && self.warp_running_layout_active()
            && self.snapshot.active_block == Some(id);

        div()
            .id(("block", index))
            .relative()
            .flex()
            .flex_col()
            .mx_3()
            .mt_3()
            .when(warp_running_block, |this| {
                this.min_h(px(WARP_RUNNING_BLOCK_MIN_HEIGHT))
            })
            .rounded_lg()
            .border_1()
            .border_color(if focused || range_selected {
                Palette::accent()
            } else if exit_failed {
                Palette::danger()
            } else {
                Palette::border()
            })
            .bg(if focused || range_selected {
                Palette::block_tint()
            } else if exit_failed {
                Palette::danger_soft()
            } else {
                Palette::surface_muted()
            })
            .when(
                block.flags.used_alternate_screen
                    && !focused
                    && !range_selected
                    && !exit_failed,
                |this| this.bg(Palette::surface_muted()),
            )
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                match event.button {
                    MouseButton::Left => {
                        if event.modifiers.platform
                            && !event.modifiers.shift
                            && this.hovered_output_target.is_some()
                        {
                            return;
                        }
                        if event.modifiers.platform || event.modifiers.shift {
                            cx.stop_propagation();
                            this.select_block_with_modifiers(
                                id,
                                event.modifiers.platform,
                                event.modifiers.shift,
                            );
                            this.open_block_menu = None;
                            cx.notify();
                            return;
                        }
                        this.begin_timeline_pointer_interaction(id, event.position);
                        this.open_block_menu = None;
                        cx.notify();
                    }
                    MouseButton::Right => {
                        // Secondary click preserves a multi-selection when invoked on one of its
                        // blocks; otherwise the clicked block becomes the action selection.
                        cx.stop_propagation();
                        this.prepare_block_context_selection(id);
                        this.open_block_menu = Some(BlockMenuState {
                            block_id: id,
                            anchor: event.position,
                            output_target: None,
                        });
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .w_full()
                    .min_w_0()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .child(
                        div()
                            .id(("focus-block", index))
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_single_block(id);
                                this.open_block_menu = None;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Palette::muted())
                                    .child(format!("{cwd}  ·  {duration}  ·  {status_text}")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .gap_2()
                            .child(div().size(px(6.0)).rounded_full().bg(status_color))
                            .child(
                                div()
                                    .id(("block-filter-toggle", index))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(28.0))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                                        cx.stop_propagation();
                                    }))
                                    .when(filter_applied, |this| this.bg(Palette::accent()))
                                    .when(!filter_applied && search_open, |this| {
                                        this.bg(Palette::surface_raised())
                                    })
                                    .hover(|this| {
                                        this.bg(if filter_applied {
                                            Palette::accent()
                                        } else {
                                            Palette::surface_raised()
                                        })
                                    })
                                    .child(funnel_icon(if filter_applied {
                                        Palette::background()
                                    } else if filter_regex_invalid {
                                        Palette::warning()
                                    } else {
                                        Palette::muted()
                                    }))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        if this.active_search_block == Some(id) {
                                            this.active_search_block = None;
                                            this.restore_prompt_focus_after_timeline_interaction(window, cx);
                                        } else {
                                            this.active_search_block = Some(id);
                                            this.composer_focused = false;
                                            let query = this
                                                .block_search_queries
                                                .get(&id)
                                                .cloned()
                                                .unwrap_or_default();
                                            this.block_search.update(cx, |input, cx| {
                                                set_input_value(input, &query, window, cx);
                                                input.focus(window, cx);
                                            });
                                            this.open_block_menu = None;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .when(self.config.blocks.show_syntax_selector, |this| {
                                this.child(
                                    div()
                                        .id(("block-syntax-mode", index))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px(24.0))
                                        .min_w(px(44.0))
                                        .rounded_md()
                                        .px_2()
                                        .cursor_pointer()
                                        .text_size(px(9.0))
                                        .text_color(if syntax_mode == BlockSyntaxMode::Text {
                                            Palette::faint()
                                        } else {
                                            Palette::accent()
                                        })
                                        .hover(|this| this.bg(Palette::surface_raised()))
                                        .child(syntax_mode.label())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let current = this
                                                .block_syntax_modes
                                                .get(&id)
                                                .copied()
                                                .unwrap_or_default();
                                            let next = current.next();
                                            if next == BlockSyntaxMode::Text {
                                                this.block_syntax_modes.remove(&id);
                                            } else {
                                                this.block_syntax_modes.insert(id, next);
                                            }
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                div()
                                    .id(("block-menu-toggle", index))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(28.0))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_size(px(17.0))
                                    .text_color(Palette::muted())
                                    .hover(|this| {
                                        this.bg(Palette::surface_raised())
                                            .text_color(Palette::foreground())
                                    })
                                    .child("⋮")
                                    .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                                        cx.stop_propagation();
                                    }))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.prepare_block_context_selection(id);
                                        let menu = BlockMenuState {
                                            block_id: id,
                                            anchor: window.mouse_position(),
                                            output_target: None,
                                        };
                                        this.open_block_menu = if this
                                            .open_block_menu
                                            .as_ref()
                                            .is_some_and(|open| open.block_id == id)
                                        {
                                            None
                                        } else {
                                            Some(menu)
                                        };
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .when(!selectable, |this| {
                this.child(
                    div()
                        .mx_4()
                        .mb_2()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .font_family(font_family.clone())
                        .text_size(px(self.config.terminal.font_size))
                        .line_height(px(
                            self.config.terminal.font_size * self.config.terminal.line_height,
                        ))
                        .text_color(Palette::success())
                        .child(command.clone()),
                )
            })
            .when(!block.diagnostics.is_empty(), |this| {
                this.child(
                    div()
                        .mx_4()
                        .mb_2()
                        .rounded_md()
                        .bg(Palette::surface())
                        .px_2()
                        .py_1()
                        .text_size(px(9.5))
                        .text_color(Palette::warning())
                        .child(block.diagnostics.join(" · ")),
                )
            })
            .when(search_open, |this| {
                this.child(
                    div()
                        .id(("block-filter-popover", index))
                        .absolute()
                        .right(px(44.0))
                        .top(px(34.0))
                        .w(px(BLOCK_FILTER_POPOVER_WIDTH))
                        .flex()
                        .items_center()
                        .gap_1()
                        .rounded_md()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface_raised())
                        .shadow_lg()
                        .px(px(3.0))
                        .py(px(1.0))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                        }))
                        .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .px_2()
                                .child(Input::new(&self.block_search)
                                    .appearance(false)
                                    .h(px(BLOCK_FILTER_CONTROL_HEIGHT))
                                    .text_size(px(BLOCK_FILTER_TEXT_SIZE))),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_1()
                                .text_size(px(8.0))
                                .text_color(if filter_regex_invalid {
                                    Palette::warning()
                                } else {
                                    Palette::faint()
                                })
                                .child(if filter_regex_invalid {
                                    "regex!".to_owned()
                                } else {
                                    format!("{filter_match_count}/{}", block.output.len())
                                }),
                        )
                        .child(
                            div()
                                .id(("block-filter-regex", index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .h(px(BLOCK_FILTER_CONTROL_HEIGHT))
                                .min_w(px(22.0))
                                .rounded_md()
                                .cursor_pointer()
                                .text_size(px(8.0))
                                .text_color(if filter_regex {
                                    Palette::accent()
                                } else {
                                    Palette::muted()
                                })
                                .when(filter_regex, |this| this.bg(Palette::surface()))
                                .hover(|this| this.bg(Palette::surface()))
                                .child(".*")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    if !this.block_filter_regex.remove(&id) {
                                        this.block_filter_regex.insert(id);
                                    }
                                    this.block_search
                                        .update(cx, |input, cx| input.focus(window, cx));
                                    this.timeline_selection = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id(("block-filter-case", index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .h(px(BLOCK_FILTER_CONTROL_HEIGHT))
                                .min_w(px(22.0))
                                .rounded_md()
                                .cursor_pointer()
                                .text_size(px(8.0))
                                .text_color(if filter_case_sensitive {
                                    Palette::accent()
                                } else {
                                    Palette::muted()
                                })
                                .when(filter_case_sensitive, |this| this.bg(Palette::surface()))
                                .hover(|this| this.bg(Palette::surface()))
                                .child("Aa")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    if !this.block_filter_case_sensitive.remove(&id) {
                                        this.block_filter_case_sensitive.insert(id);
                                    }
                                    this.block_search
                                        .update(cx, |input, cx| input.focus(window, cx));
                                    this.timeline_selection = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id(("block-filter-clear", index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(BLOCK_FILTER_CONTROL_HEIGHT))
                                .rounded_md()
                                .cursor_pointer()
                                .text_size(px(10.0))
                                .text_color(Palette::muted())
                                .hover(|this| this.bg(Palette::surface()))
                                .child("×")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.block_search_queries.remove(&id);
                                    this.block_filter_case_sensitive.remove(&id);
                                    this.block_filter_regex.remove(&id);
                                    this.block_search.update(cx, |input, cx| {
                                        set_input_value(input, "", window, cx);
                                        input.focus(window, cx);
                                    });
                                    this.timeline_selection = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(!collapsed && selectable && transcript_block.is_some(), |this| {
                let mut visible_lines = Vec::new();
                if let Some(transcript_block) = transcript_block {
                    for line in transcript_block.lines.iter().take(transcript_block.command_line_count) {
                        visible_lines.push((line, None));
                    }
                    for (output_index, line) in transcript_block
                        .lines
                        .iter()
                        .skip(transcript_block.command_line_count + visible_start)
                        .enumerate()
                    {
                        if !filter_applied || filter_matcher.matches(&line.text)
                        {
                            visible_lines.push((
                                line,
                                block.output.get(visible_start + output_index),
                            ));
                        }
                    }
                }
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .px_4()
                        .pb_4()
                        .when(visible_start > 0, |this| {
                            this.child(
                                div()
                                    .pb_1()
                                    .text_size(px(10.0))
                                    .text_color(Palette::faint())
                                    .child(format!(
                                        "{visible_start} older lines retained but not materialized"
                                    )),
                            )
                        })
                        .children(visible_lines.into_iter().enumerate().map(
                            |(line_index, (line, styled))| {
                                self.render_interactive_transcript_line(
                                    ("transcript-line", index * 100_000 + line_index),
                                    block,
                                    line,
                                    styled,
                                    selection_range,
                                    font_family.clone(),
                                    false,
                                    !block.flags.output_truncated_before
                                        && block.output.len() <= 64,
                                    cx,
                                )
                            },
                        )),
                )
            })
            .when(!collapsed && selectable && transcript_block.is_none(), |this| {
                let semantic_enrichment = !block.flags.output_truncated_before
                    && block.output.len() <= 64;
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .px_4()
                        .pb_4()
                        .children(block.command.split('\n').enumerate().map(|(line_index, line)| {
                            div()
                                .id(("command-line", index * 100_000 + line_index))
                                .flex()
                                .w_full()
                                .min_w_0()
                                .flex_wrap()
                                .font_family(font_family.clone())
                                .text_size(px(self.config.terminal.font_size))
                                .line_height(px(
                                    self.config.terminal.font_size * self.config.terminal.line_height,
                                ))
                                .text_color(Palette::success())
                                .child(if line_index == 0 {
                                    format!("$ {line}")
                                } else {
                                    format!("  {line}")
                                })
                        }))
                        .when(visible_start > 0, |this| {
                            this.child(
                                div()
                                    .py_1()
                                    .text_size(px(10.0))
                                    .text_color(Palette::faint())
                                    .child(format!(
                                        "{visible_start} older lines retained but not materialized"
                                    )),
                            )
                        })
                        .children(
                            block.output[visible_start..]
                                .iter()
                                .enumerate()
                                .filter(|(_, line)| {
                                    !filter_applied || filter_matcher.matches(&line.plain_text())
                                })
                                .map(|(line_index, line)| {
                                    self.render_interactive_output_line(
                                        ("output-line", index * 100_000 + line_index),
                                        block,
                                        visible_start + line_index,
                                        line,
                                        (!search_query.is_empty() && !filter_regex)
                                            .then_some(search_query.as_str()),
                                        font_family.clone(),
                                        semantic_enrichment,
                                        cx,
                                    )
                                }),
                        ),
                )
            })
            .when(!collapsed && !selectable, |this| {
                let semantic_enrichment = !block.flags.output_truncated_before
                    && block.output.len() <= 64;
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .px_4()
                        .pb_4()
                        .when(visible_start > 0, |this| {
                            this.child(
                                div()
                                    .py_1()
                                    .text_size(px(10.0))
                                    .text_color(Palette::faint())
                                    .child(format!(
                                        "{visible_start} older lines retained but not materialized"
                                    )),
                            )
                        })
                        .children(
                            block.output[visible_start..]
                                .iter()
                                .enumerate()
                                .filter(|(_, line)| {
                                    !filter_applied || filter_matcher.matches(&line.plain_text())
                                })
                                .map(|(line_index, line)| {
                                    self.render_interactive_output_line(
                                        ("output-line", index * 100_000 + line_index),
                                        block,
                                        visible_start + line_index,
                                        line,
                                        (!search_query.is_empty() && !filter_regex)
                                            .then_some(search_query.as_str()),
                                        font_family.clone(),
                                        semantic_enrichment,
                                        cx,
                                    )
                                }),
                        )
                        .when(
                            block.flags.output_truncated_before
                                || block.flags.output_truncated_after,
                            |this| {
                                this.child(
                                    div()
                                        .mt_2()
                                        .text_size(px(10.0))
                                        .text_color(Palette::warning())
                                        .child(
                                            "Output was truncated by the configured retention limit",
                                        ),
                                )
                            },
                        )
                        .when(block.flags.used_alternate_screen, |this| {
                            this.child(
                                div()
                                    .mt_2()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(Palette::surface_muted())
                                    .text_size(px(10.0))
                                    .text_color(Palette::muted())
                                    .child("Interactive alternate-screen session completed"),
                            )
                        }),
                )
            })
    }

    fn render_block_menu_overlay(
        &self,
        menu: BlockMenuState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let block = self
            .snapshot
            .blocks
            .iter()
            .find(|block| block.id == menu.block_id)
            .cloned();
        let Some(block) = block else {
            return div().id("missing-block-menu");
        };
        let id = block.id;
        let index = self
            .snapshot
            .blocks
            .iter()
            .position(|candidate| candidate.id == id)
            .unwrap_or_default();
        let collapsed = self.collapsed.contains(&id);
        let selectable = !block.is_running() && !self.styled_blocks.contains(&id);
        let command_for_rerun = block.command.clone();
        let viewport = window.viewport_size();
        let menu_width = px(220.0);
        let margin = px(8.0);
        let top_bar_height = px(42.0);
        // MouseDownEvent coordinates are window-relative while this absolute overlay is
        // pane-relative. Convert once, then independently choose the horizontal and vertical
        // side with enough space. This keeps the menu adjacent to the click and prevents a
        // long menu from extending below a small display.
        let pane_width = pixels_max(menu_width + px(16.0), viewport.width);
        let pane_height = pixels_max(margin, viewport.height - top_bar_height);
        let output_target = menu.output_target.clone();
        let target_item_count = if output_target.is_some() { 2 } else { 0 };
        let item_count = 7usize + target_item_count;
        let estimated_menu_height = px(item_count as f32 * 34.0 + 8.0);
        let available_menu_height = pixels_max(px(120.0), pane_height - px(16.0));
        let menu_height = pixels_min(estimated_menu_height, available_menu_height);
        let anchor_x = menu.anchor.x;
        let anchor_y = menu.anchor.y - top_bar_height;
        let right_x = anchor_x + margin;
        let left_x = anchor_x - menu_width - margin;
        let requested_x = if right_x + menu_width <= pane_width - margin {
            right_x
        } else {
            left_x
        };
        let below_y = anchor_y + margin;
        let above_y = anchor_y - menu_height - margin;
        let requested_y = if below_y + menu_height <= pane_height - margin {
            below_y
        } else {
            above_y
        };
        let max_x = pixels_max(margin, pane_width - menu_width - margin);
        let max_y = pixels_max(margin, pane_height - menu_height - margin);
        let menu_x = clamp_pixels(requested_x, margin, max_x);
        let menu_y = clamp_pixels(requested_y, margin, max_y);

        div()
            .id("block-context-menu")
            .absolute()
            .left(menu_x)
            .top(menu_y)
            .w(menu_width)
            .max_h(menu_height)
            .overflow_y_scroll()
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_raised())
            .shadow_lg()
            .p_1()
            .occlude()
            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
            }))
            .when_some(output_target, |this, target_menu| {
                let open_target = target_menu.clone();
                let copy_text = target_menu.candidate.raw.clone();
                this.child(block_menu_action(
                    ("open-output-target", index),
                    output_target_open_label(&target_menu.candidate),
                    cx.listener(move |this, _, _, cx| {
                        this.activate_output_target(
                            open_target.candidate.clone(),
                            open_target.context.clone(),
                            cx,
                        );
                        this.open_block_menu = None;
                    }),
                ))
                .child(block_menu_action(
                    ("copy-output-target", index),
                    output_target_copy_label(&target_menu.candidate),
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                        this.status_message = Some("Output target copied".to_owned());
                        this.open_block_menu = None;
                        cx.notify();
                    }),
                ))
            })
            .child(block_menu_action(
                ("collapse", index),
                if collapsed {
                    "Expand output"
                } else {
                    "Collapse output"
                },
                cx.listener(move |this, _, _, cx| {
                    if !this.collapsed.insert(id) {
                        this.collapsed.remove(&id);
                    }
                    this.open_block_menu = None;
                    cx.notify();
                }),
            ))
            .child(block_menu_action(
                ("copy", index),
                "Copy",
                cx.listener(move |this, _, _, cx| {
                    this.copy_block_actions(id, false, cx);
                    this.open_block_menu = None;
                    cx.notify();
                }),
            ))
            .child(block_menu_action(
                ("copy-commands", index),
                "Copy commands",
                cx.listener(move |this, _, _, cx| {
                    this.copy_block_actions(id, true, cx);
                    this.open_block_menu = None;
                    cx.notify();
                }),
            ))
            .when(!block.is_running(), |this| {
                this.child(block_menu_action(
                    ("select-text", index),
                    if selectable {
                        "Use styled output"
                    } else {
                        "Select terminal text"
                    },
                    cx.listener(move |this, _, _, cx| {
                        if selectable {
                            this.styled_blocks.insert(id);
                        } else {
                            this.styled_blocks.remove(&id);
                        }
                        this.open_block_menu = None;
                        cx.notify();
                    }),
                ))
            })
            .child(block_menu_action(
                ("search", index),
                "Filter block output",
                cx.listener(move |this, _, window, cx| {
                    this.active_search_block = Some(id);
                    this.composer_focused = false;
                    let query = this
                        .block_search_queries
                        .get(&id)
                        .cloned()
                        .unwrap_or_default();
                    this.block_search.update(cx, |input, cx| {
                        set_input_value(input, &query, window, cx);
                        input.focus(window, cx);
                    });
                    this.open_block_menu = None;
                    cx.notify();
                }),
            ))
            .child(block_menu_action(
                ("rerun", index),
                "Run again",
                cx.listener(move |this, _, _, cx| {
                    this.rerun(command_for_rerun.clone(), cx);
                    this.open_block_menu = None;
                }),
            ))
            .when(block.is_running(), |this| {
                this.child(block_menu_action(
                    ("interrupt", index),
                    "Interrupt",
                    cx.listener(|this, _, _, cx| {
                        if let Some(session) = &this.session
                            && let Err(error) = session.interrupt()
                        {
                            this.status_message = Some(error.to_string());
                        }
                        this.open_block_menu = None;
                        cx.notify();
                    }),
                ))
            })
            .child(block_menu_action(
                ("hide", index),
                "Remove from timeline",
                cx.listener(move |this, _, _, cx| {
                    this.hidden_blocks.insert(id);
                    this.selected_blocks.remove(&id);
                    if this.block_selection_anchor == Some(id) {
                        this.block_selection_anchor = None;
                    }
                    if this.focused_block == Some(id) {
                        this.focused_block = None;
                    }
                    if let Some(session) = &this.session {
                        let _ = session.remove_block(id);
                    }
                    this.open_block_menu = None;
                    cx.notify();
                }),
            ))
    }

    fn resolved_suggestion(&self) -> Option<Suggestion> {
        if !self.config.ergonomics.autosuggestions.enabled || self.history_incognito {
            return None;
        }
        if let Some(suggestion) = self
            .controller
            .suggestion
            .as_ref()
            .filter(|suggestion| suggestion.generation == self.controller.editor_generation)
            .filter(|suggestion| {
                inline_suggestion_is_safe(suggestion, self.controller.editor_snapshot.text.as_ref())
            })
        {
            return Some(suggestion.clone());
        }
        let snapshot = &self.controller.editor_snapshot;
        if snapshot.generation != self.controller.editor_generation
            || self.fallback_suggestion_hidden_generation == Some(snapshot.generation)
            || !matches!(snapshot.interaction_mode, InteractionMode::NativePrompt)
            || snapshot.text.is_empty()
            || snapshot.valid_cursor() != snapshot.text.len()
            || snapshot.selection.is_some()
            || snapshot.ime_active
            || snapshot.paste_active
            || snapshot.password_like
            || snapshot.remote_context
        {
            return None;
        }
        let prefix = snapshot.text.as_ref();
        // This query is served entirely from HistoryService's bounded in-memory cache; no
        // SQLite or shell-file I/O is performed during paint. It preserves ghost suggestions
        // for commands learned in another tab even before the current pane has produced blocks.
        let hot_history = self
            .services
            .history
            .hot_candidates_scoped(prefix, 64, Some(false));
        let command = self
            .snapshot
            .blocks
            .iter()
            .rev()
            .filter(|block| !block.flags.private_submission)
            .map(|block| history_draft_command(&block.command))
            .chain(self.external_prompt_history.iter().cloned())
            .chain(
                hot_history
                    .into_iter()
                    .map(|entry| history_draft_command(&entry.command)),
            )
            .find(|command| {
                command.len() > prefix.len()
                    && command.starts_with(prefix)
                    && !command.chars().any(char::is_control)
            })?;
        let suffix = &command[prefix.len()..];
        if suffix.len() > self.config.ergonomics.autosuggestions.max_suggestion_bytes {
            return None;
        }
        Some(Suggestion {
            generation: snapshot.generation,
            replacement: ByteRange::new(0, prefix.len()),
            full_text: Arc::from(command.as_str()),
            suffix: Arc::from(suffix),
            source: CompletionSource::History,
        })
    }

    fn composer_visual_rows(&self, cx: &Context<Self>) -> usize {
        self.composer.read(cx).nexus_visual_rows().max(1)
    }

    fn composer_wrapped_visual_rows(&self, cx: &Context<Self>) -> usize {
        self.composer.read(cx).nexus_wrapped_visual_rows().max(1)
    }

    fn sync_composer_auto_grow_limit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let max_rows = composer_auto_grow_max_rows(
            self.config.terminal.font_size,
            self.config.terminal.line_height,
            window.viewport_size().height.as_f32(),
        );
        self.composer.update(cx, |input, cx| {
            input.nexus_set_auto_grow_max_rows(max_rows, cx);
        });
    }

    fn composer_overlay_bottom(&self, window: &Window, cx: &Context<Self>) -> f32 {
        composer_visible_metrics(
            self.config.terminal.font_size,
            self.config.terminal.line_height,
            self.composer_visual_rows(cx),
            window.viewport_size().height.as_f32(),
        )
        .total_height
    }

    fn timeline_is_visible(&self) -> bool {
        let mode = self.effective_mode();
        matches!(mode, InteractionMode::NativePrompt)
            || (matches!(mode, InteractionMode::InlinePassthrough)
                && !self.inline_capture_expanded
                && !matches!(&self.snapshot.pane_kind, PaneKind::Ssh { .. }))
    }

    fn capture_input_indent_inline(
        &mut self,
        _: &IndentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.effective_mode(), InteractionMode::NativePrompt) {
            return;
        }
        cx.stop_propagation();
        if !self.accept_intent_tip(window, cx) {
            self.open_completion_with_trigger(CompletionTrigger::Tab, window, cx);
        }
    }

    fn capture_input_move_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.effective_mode(), InteractionMode::NativePrompt) {
            return;
        }
        if self.overlay.is_some() {
            cx.stop_propagation();
            self.picker_previous(&PickerPrevious, window, cx);
            return;
        }
        if self.prompt_history_navigation.is_browsing() {
            cx.stop_propagation();
            self.navigate_prompt_history(true, window, cx);
            return;
        }
        let should_enter_history = {
            let input = self.composer.read(cx);
            input.nexus_cursor_visual_row() == 0 && !input.nexus_has_selection()
        };
        if should_enter_history {
            cx.stop_propagation();
            self.navigate_prompt_history(true, window, cx);
        }
    }

    fn capture_input_move_down(
        &mut self,
        _: &MoveDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.effective_mode(), InteractionMode::NativePrompt) {
            return;
        }
        if self.overlay.is_some() {
            cx.stop_propagation();
            self.picker_next(&PickerNext, window, cx);
            return;
        }
        if self.prompt_history_navigation.is_browsing() {
            cx.stop_propagation();
            self.navigate_prompt_history(false, window, cx);
        }
    }

    fn capture_input_move_left(&mut self, _: &MoveLeft, _: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.effective_mode(), InteractionMode::NativePrompt) || self.overlay.is_some()
        {
            return;
        }
        if self.edit_prompt_history_preview() {
            // Do not stop propagation: InputState must now perform the actual left movement.
            cx.notify();
        }
    }

    fn capture_input_move_right(
        &mut self,
        _: &MoveRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.effective_mode(), InteractionMode::NativePrompt) || self.overlay.is_some()
        {
            return;
        }
        if self.accept_prompt_history_preview() {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let has_terminal_suggestion = {
            let input = self.composer.read(cx);
            input_cursor_byte(&input) == input.value().len() && self.resolved_suggestion().is_some()
        };
        if has_terminal_suggestion {
            cx.stop_propagation();
            self.accept_suggestion_right(&AcceptSuggestionRight, window, cx);
        }
    }

    fn handle_composer_multi_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left || event.click_count < 2 {
            return;
        }
        if event.click_count >= 3 {
            // gpui-component 0.5.1 has no triple-click branch. Dispatch its native SelectAll
            // action so InputState remains the sole owner of selection state.
            window.dispatch_action(Box::new(InputSelectAll), cx);
            cx.stop_propagation();
            return;
        }

        // gpui-component already attempts Unicode word selection on a double click. On the
        // CodeEditor composer path we have observed a one-character selection on macOS, so
        // normalize the resulting selection through the same Unicode word-boundary model and
        // rebuild it using public Input actions rather than reaching into InputState internals.
        let (text, cursor, selected) = self.composer.update(cx, |input, cx| {
            let text = input.value().to_string();
            let cursor = input_cursor_byte(input);
            let selected =
                <InputState as EntityInputHandler>::selected_text_range(input, false, window, cx)
                    .and_then(|selection| {
                        utf16_range_to_byte_range(&text, selection.range.start, selection.range.end)
                    });
            (text, cursor, selected)
        });
        let probe = selected
            .as_ref()
            .map_or(cursor.saturating_sub(1), |range| range.start);
        let Some(range) = composer_word_range(&text, probe) else {
            return;
        };
        self.composer.update(cx, |input, cx| {
            input.set_cursor_position(
                byte_offset_to_input_position(&text, range.start),
                window,
                cx,
            );
        });
        window.dispatch_action(Box::new(InputSelectToNextWordEnd), cx);
        cx.stop_propagation();
    }

    fn capture_input_select_all(
        &mut self,
        _: &InputSelectAll,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composer_focused {
            let changed = self.timeline_selection.take().is_some()
                || self.focused_block.take().is_some()
                || self.open_block_menu.take().is_some();
            if changed {
                cx.notify();
            }
            // Do not stop propagation. InputState owns the focused draft and must
            // receive SelectAll so Cmd/Ctrl+A selects the complete composer value.
            return;
        }
        if self.overlay.is_none()
            && self.active_search_block.is_none()
            && self.timeline_is_visible()
            && self.select_all_timeline_text(cx)
        {
            cx.stop_propagation();
        }
    }

    fn capture_input_copy(&mut self, _: &InputCopy, window: &mut Window, cx: &mut Context<Self>) {
        // The composer intentionally retains keyboard focus after timeline clicks, so copy
        // ownership cannot be inferred from focus alone. Resolve the explicit state-machine
        // instead and stop propagation only when Nexus actually copied something.
        if self.copy_preferred_content(window, cx) {
            cx.stop_propagation();
        }
    }

    fn handle_timeline_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composer_focused
            || self.overlay.is_some()
            || self.active_search_block.is_some()
            || !self.timeline_is_visible()
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let select_all_shortcut = is_a_key(key)
            && !modifiers.alt
            && !modifiers.shift
            && ((modifiers.control && !modifiers.platform)
                || (modifiers.platform && !modifiers.control));
        if select_all_shortcut && self.select_all_timeline_text(cx) {
            cx.stop_propagation();
            return;
        }
        let copy_shortcut = is_c_key(key)
            && !modifiers.alt
            && ((modifiers.platform && !modifiers.control && !modifiers.shift)
                || (modifiers.control && !modifiers.platform));
        if copy_shortcut && (self.timeline_selection.is_some() || !self.selected_blocks.is_empty())
        {
            cx.stop_propagation();
            self.copy_preferred_content(window, cx);
        }
    }

    fn handle_busy_composer_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.foreground_input_active() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.platform {
            // Platform shortcuts remain application-owned. Cmd+C still copies an explicit
            // Nexus text/block selection while a foreground process owns stdin; it never sends
            // SIGINT. Cmd+V remains routed through the scoped PasteForegroundInput action.
            if is_c_key(event.keystroke.key.as_str())
                && !modifiers.control
                && !modifiers.alt
                && self.copy_preferred_content(window, cx)
            {
                cx.stop_propagation();
            }
            return;
        }
        if modifiers.control && is_c_key(event.keystroke.key.as_str()) {
            // Warp-compatible PC behavior: Ctrl+C keeps its terminal interrupt semantics, but
            // if the user has an explicit Nexus selection we also place that selection on the
            // clipboard before interrupting the foreground command.
            self.copy_preferred_content(window, cx);
            cx.stop_propagation();
            self.interrupt_running_command(&InterruptRunningCommand, window, cx);
            return;
        }

        let Some(bytes) = foreground_keystroke_bytes(&event.keystroke, &self.snapshot.modes) else {
            return;
        };
        cx.stop_propagation();
        self.write_foreground_bytes(bytes, cx);
    }

    fn paste_foreground_input(
        &mut self,
        _: &PasteForegroundInput,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.foreground_input_active() {
            return;
        }
        cx.stop_propagation();
        self.paste_clipboard_into_foreground(cx);
    }

    fn paste_clipboard_into_foreground(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let normalized = normalize_foreground_paste(&text);
        if normalized.len() > MAX_FOREGROUND_PASTE_BYTES {
            self.status_message = Some(format!(
                "Paste is too large for direct terminal input ({} bytes; limit {} bytes)",
                normalized.len(),
                MAX_FOREGROUND_PASTE_BYTES
            ));
            cx.notify();
            return;
        }
        let bytes = foreground_paste_bytes(&normalized, self.snapshot.modes.bracketed_paste);
        self.write_foreground_bytes(bytes, cx);
    }

    fn write_foreground_bytes(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if let Some(session) = &self.session
            && let Err(error) = session.write_raw(bytes)
        {
            self.status_message = Some(error.to_string());
            cx.notify();
        }
    }

    fn overlay_exit_boundary(&self, cx: &Context<Self>) -> bool {
        self.overlay.as_ref().is_some_and(|overlay| {
            let input = self.composer.read(cx);
            let value = input.value();
            let cursor = input_cursor_byte(&input);
            match overlay.picker.kind {
                OverlayKind::WorkspaceSearch => value.is_empty() || cursor == 0,
                OverlayKind::Commands => value == "/" || cursor <= 1,
                OverlayKind::Skills => value == "/skill " || cursor <= "/skill ".len(),
                OverlayKind::Completion | OverlayKind::History | OverlayKind::Files => false,
            }
        })
    }

    fn handle_composer_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.effective_mode(), InteractionMode::NativePrompt) {
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        // macOS reports the hardware Fn layer for some arrow-key paths. It is not
        // a semantic command modifier, so history/picker navigation must ignore it.
        let plain = !modifiers.control && !modifiers.alt && !modifiers.shift && !modifiers.platform;

        // The history/completion overlay intentionally keeps focus in the composer.
        // Route its navigation explicitly before InputState can consume the arrows.
        if self.overlay.is_some() && plain {
            if self.overlay_exit_boundary(cx) && is_backspace_key(key) {
                cx.stop_propagation();
                self.close_overlay(true, window, cx);
                return;
            }
            if is_up_key(key) {
                cx.stop_propagation();
                self.picker_previous(&PickerPrevious, window, cx);
                return;
            }
            if is_down_key(key) {
                cx.stop_propagation();
                self.picker_next(&PickerNext, window, cx);
                return;
            }
            if is_enter_key(key) || is_tab_key(key) {
                cx.stop_propagation();
                self.accept_picker(&PickerAccept, window, cx);
                return;
            }
            if is_escape_key(key) {
                cx.stop_propagation();
                self.close_overlay(true, window, cx);
                return;
            }
        }

        if is_escape_key(key) && plain && self.prompt_history_navigation.is_browsing() {
            cx.stop_propagation();
            self.cancel_prompt_history_preview(window, cx);
            return;
        }
        // Cmd+Enter/Ctrl+Enter are left to the input widget; only Shift+Enter and plain Enter
        // are explicit composer ownership boundaries.
        if is_enter_key(key) && modifiers.shift {
            // Editing a recalled preview turns it into a real draft before adding a newline.
            self.accept_prompt_history_preview();
            cx.stop_propagation();
            self.insert_composer_newline(window, cx);
            return;
        }
        if is_enter_key(key) && plain {
            // Submitting a recalled preview also commits it as the current draft prefix first.
            self.accept_prompt_history_preview();
            cx.stop_propagation();
            self.submit_prompt(&SubmitPrompt, window, cx);
            return;
        }
        if is_tab_key(key) && plain {
            // Completion/Cactus operates on the currently displayed preview as an editable draft.
            self.accept_prompt_history_preview();
            cx.stop_propagation();
            if !self.accept_intent_tip(window, cx) {
                self.open_completion_with_trigger(CompletionTrigger::Tab, window, cx);
            }
            return;
        }
        if is_left_key(key) && plain {
            // Exit preview mode, but let InputState move the cursor one character to the left.
            if self.edit_prompt_history_preview() {
                cx.notify();
            }
            return;
        }
        if is_right_key(key) && plain {
            if self.accept_prompt_history_preview() {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            let has_terminal_suggestion = {
                let input = self.composer.read(cx);
                input_cursor_byte(&input) == input.value().len()
                    && self.resolved_suggestion().is_some()
            };
            if has_terminal_suggestion {
                cx.stop_propagation();
                self.accept_suggestion_right(&AcceptSuggestionRight, window, cx);
                return;
            }
        }
        if plain && (is_up_key(key) || is_down_key(key)) {
            let (cursor_visual_row, visual_rows, has_selection) = {
                let input = self.composer.read(cx);
                (
                    input.nexus_cursor_visual_row(),
                    input.nexus_wrapped_visual_rows().max(1),
                    input.nexus_has_selection(),
                )
            };
            let direction = if is_up_key(key) { "up" } else { "down" };
            let history_browsing = self.prompt_history_navigation.is_browsing();
            let route = if has_selection && !history_browsing {
                ComposerVerticalRoute::Editor
            } else {
                composer_vertical_route(direction, cursor_visual_row, visual_rows, history_browsing)
            };
            match route {
                ComposerVerticalRoute::OlderHistory => {
                    cx.stop_propagation();
                    self.previous_command(&PreviousCommand, window, cx);
                }
                ComposerVerticalRoute::NewerHistory => {
                    cx.stop_propagation();
                    self.next_command(&NextCommand, window, cx);
                }
                ComposerVerticalRoute::Editor => {}
            }
        }
    }

    fn render_composer(
        &self,
        cwd: String,
        interactive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let force_classic = self.force_classic;
        let cwd_label = ellipsize_middle_text(&cwd, 52);
        let font_family: SharedString = self
            .config
            .terminal
            .resolved_font_family()
            .to_owned()
            .into();
        let git = &self.controller.git_context;
        let git_review_available =
            git.branch.is_some() && git.is_repository() && self.config.git_review.enabled;
        let editor_text = if interactive {
            self.composer.read(cx).value().to_string()
        } else {
            String::new()
        };
        let editor_line_count = editor_text.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let visual_rows = if interactive {
            self.composer_visual_rows(cx)
        } else {
            1
        };
        let wrapped_visual_rows = if interactive {
            self.composer_wrapped_visual_rows(cx)
        } else {
            1
        };
        let metrics = composer_visible_metrics(
            self.config.terminal.font_size,
            self.config.terminal.line_height,
            visual_rows,
            window.viewport_size().height.as_f32(),
        );
        let composer_scrolls = wrapped_visual_rows > visual_rows;
        // Semantic custom ranges own classified token colors. Keep a neutral base foreground
        // so ordinary/unclassified text stays at the terminal foreground.
        let input_color = Palette::terminal_foreground();
        let input_line_height =
            px(self.config.terminal.font_size * self.config.terminal.line_height);
        let input_content_height = composer_input_content_height(
            self.config.terminal.font_size,
            self.config.terminal.line_height,
            visual_rows,
            metrics.editor_height,
        );
        let prompt_ready = matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Ready);
        let inline_ghost = if interactive && prompt_ready {
            self.resolved_suggestion()
                .map(|suggestion| suggestion.suffix.to_string())
                .filter(|_| self.overlay.is_none() && editor_line_count == 1 && visual_rows == 1)
        } else {
            None
        };
        let ghost_prefix_width = inline_ghost.as_ref().map_or(px(0.0), |_| {
            single_line_text_width(
                &editor_text,
                font_family.clone(),
                self.config.terminal.font_size,
                window,
            )
        });
        let command_tip = if interactive && prompt_ready && inline_ghost.is_none() {
            self.current_intent_tip().cloned()
        } else {
            None
        };
        let online_cactus_tip = if interactive
            && prompt_ready
            && inline_ghost.is_none()
            && self.online_cactus_visible()
        {
            match &self.online_cactus_state {
                OnlineCactusState::InFlight { .. } => Some(("Cactusing...".to_owned(), false)),
                OnlineCactusState::Ready { command, .. } => Some((command.clone(), true)),
                OnlineCactusState::Failed { .. } => {
                    Some(("Cactus couldn't find a command.".to_owned(), false))
                }
                OnlineCactusState::Idle => None,
            }
        } else {
            None
        };
        let cactus_tip = command_tip
            .as_ref()
            .map(|tip| (tip.command.to_string(), true))
            .or(online_cactus_tip);
        let workspace_search_active = self
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.picker.kind == OverlayKind::WorkspaceSearch);
        let workspace_search_label = self
            .overlay
            .as_ref()
            .and_then(|overlay| overlay.workspace_search_mode)
            .map_or("Search", |mode| match mode {
                WorkspaceSearchMode::Path => "Quick Open",
                WorkspaceSearchMode::Content | WorkspaceSearchMode::Combined => "Search",
            });
        let session_starting = self.session_bootstrap_phase.is_pending();
        let show_run_command_placeholder = interactive
            && editor_text.is_empty()
            && inline_ghost.is_none()
            && cactus_tip.is_none()
            && !workspace_search_active;
        let show_cactus_shortcut_hint = self.config.ergonomics.autosuggestions.intent_tip.enabled
            && self
                .config
                .ergonomics
                .autosuggestions
                .intent_tip
                .show_shortcut_hint;
        let overlay_at_exit_boundary = self.overlay_exit_boundary(cx);
        let prompt_context = if !interactive {
            "NexusBusyPrompt"
        } else if overlay_at_exit_boundary {
            "NexusWorkspaceSearchBoundary NexusOverlay"
        } else if self.overlay.is_some() {
            "NexusOverlay"
        } else {
            "NexusPrompt"
        };
        let classic_fallback_ready = matches!(
            self.session_bootstrap_phase,
            SessionBootstrapPhase::ClassicFallbackReady
        );
        let terminal_failed = matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Failed);
        let dormant = matches!(self.session_bootstrap_phase, SessionBootstrapPhase::Dormant);
        let command_running = !dormant
            && !session_starting
            && !classic_fallback_ready
            && !terminal_failed
            && !interactive;
        let persistent_running = command_running
            && matches!(
                self.config.terminal.running_command_presentation,
                RunningCommandPresentation::PersistentComposer
            );
        let warp_running = command_running
            && matches!(
                self.config.terminal.running_command_presentation,
                RunningCommandPresentation::WarpLike
            );
        let startup_label = self.session_bootstrap_phase.label();
        let footer_hint = if dormant {
            "Restored history · starting a fresh local session when this tab becomes active"
                .to_owned()
        } else if session_starting {
            "Draft editing is live · shell startup continues · Enter is enabled when the prompt is ready"
                .to_owned()
        } else if classic_fallback_ready {
            "Warming up shell integration; classic terminal fallback remains available".to_owned()
        } else if terminal_failed {
            "The terminal session is unavailable".to_owned()
        } else if !interactive {
            "Input is owned by the running command; Ctrl+C requests interruption".to_owned()
        } else if composer_scrolls {
            format!(
                "{wrapped_visual_rows} visual rows · composer capped at 50% of window · scroll inside editor · Enter runs"
            )
        } else if editor_line_count > 1 {
            format!("{editor_line_count} lines · Enter runs · Shift+Enter newline")
        } else if workspace_search_active {
            "Live workspace search · Enter opens · Esc or empty Backspace returns to Shell"
                .to_owned()
        } else if cactus_tip.is_some() {
            if show_cactus_shortcut_hint {
                "Tab use Cactus command tip · Esc dismiss · ⌃Y ask Cactus · → accept history hint · ⌃R history".to_owned()
            } else {
                "Tab use Cactus command tip · Esc dismiss · → accept history hint · ⌃R history"
                    .to_owned()
            }
        } else if show_cactus_shortcut_hint {
            "Tab complete · → accept hint · ⌃Y ask Cactus · ⌃R history · ⌃T path".to_owned()
        } else {
            "Tab complete · → accept hint · ⌃R history · ⌃T path".to_owned()
        };

        let composer_height = if warp_running {
            COMPOSER_CHROME_HEIGHT
        } else {
            metrics.total_height
        };
        let root = div()
            .key_context(prompt_context)
            .relative()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w_full()
            .min_h(px(composer_height))
            .max_h(px(composer_height_limit(
                window.viewport_size().height.as_f32(),
            )))
            .h_auto()
            .border_t_1()
            .border_color(Palette::border())
            .bg(Palette::background())
            .px_2()
            .pt_1()
            .pb_1()
            .gap_1();
        let root = if interactive {
            root.capture_action(cx.listener(Self::capture_input_indent_inline))
                .capture_action(cx.listener(Self::capture_input_move_up))
                .capture_action(cx.listener(Self::capture_input_move_down))
                .capture_action(cx.listener(Self::capture_input_move_left))
                .capture_action(cx.listener(Self::capture_input_move_right))
                .capture_action(cx.listener(Self::capture_input_select_all))
                .capture_action(cx.listener(Self::capture_input_copy))
                .capture_key_down(cx.listener(Self::handle_composer_key_down))
                .on_action(cx.listener(Self::open_history))
                .on_action(cx.listener(Self::open_workspace_search))
                .on_action(cx.listener(Self::open_quick_open))
                .on_action(cx.listener(Self::open_files))
                .on_action(cx.listener(Self::open_completion))
                .on_action(cx.listener(Self::accept_suggestion))
                .on_action(cx.listener(Self::accept_suggestion_right))
                .on_action(cx.listener(Self::accept_suggestion_word))
                .on_action(cx.listener(Self::request_intent_tip))
                .on_action(cx.listener(Self::cancel_overlay))
                .on_action(cx.listener(Self::clear_prompt_input))
                .on_action(cx.listener(Self::submit_prompt))
                .on_action(cx.listener(Self::picker_next))
                .on_action(cx.listener(Self::picker_previous))
                .on_action(cx.listener(Self::picker_previous_page))
                .on_action(cx.listener(Self::accept_picker))
                .on_action(cx.listener(Self::delete_history_entry))
                .on_action(cx.listener(Self::toggle_cwd_filter))
                .on_action(cx.listener(Self::toggle_repository_filter))
                .on_action(cx.listener(Self::previous_command))
                .on_action(cx.listener(Self::next_command))
                .on_action(cx.listener(Self::select_all_terminal_text))
                .on_action(cx.listener(Self::copy_terminal_selection))
        } else {
            // The disabled composer is presentation only. Foreground input is captured by
            // the pane-level focus node so the same keyboard path works when Warp mode
            // removes the footer completely.
            root
        };

        let right_controls: AnyElement = if interactive && !session_starting {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(private_action_button(
                    "history-incognito",
                    self.history_incognito,
                    cx.listener(|this, _, _, cx| {
                        this.history_incognito = !this.history_incognito;
                        this.reset_prompt_history_navigation();
                        this.invalidate_intent_tip(IntentTipSuppressReason::Private);
                        if this.history_incognito {
                            this.controller
                                .suppress_next_command(NextCommandSuppressReason::PrivateMode);
                        } else {
                            this.controller
                                .invalidate_next_command(NextCommandSuppressReason::Stale);
                        }
                        this.status_message = Some(if this.history_incognito {
                            "Private mode enabled; commands remain visible in this tab but are excluded from Nexus and shell history.".to_owned()
                        } else {
                            "Private mode disabled for this tab.".to_owned()
                        });
                        cx.notify();
                    }),
                ))
                .child(action_button(
                    "classic-mode",
                    if force_classic { "Blocks" } else { "Terminal" },
                    cx.listener(|this, _, window, cx| {
                        this.set_force_classic(!this.force_classic, window, cx);
                    }),
                ))
                .into_any_element()
        } else if session_starting {
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(10.0))
                .text_color(Palette::muted())
                .child(Spinner::new())
                .child(startup_label)
                .into_any_element()
        } else if classic_fallback_ready {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .mr_1()
                        .text_size(px(10.0))
                        .text_color(Palette::muted())
                        .child("Warming up terminal"),
                )
                .child(action_button(
                    "open-classic-terminal",
                    "Open terminal",
                    cx.listener(|this, _, window, cx| {
                        this.set_force_classic(true, window, cx);
                    }),
                ))
                .into_any_element()
        } else if command_running {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .mr_1()
                        .text_size(px(10.0))
                        .text_color(Palette::muted())
                        .child(
                            div()
                                .id("running-status-dot")
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(Palette::success()),
                        )
                        .child("Running"),
                )
                .child(interrupt_action_button(
                    "interrupt-running-command",
                    "Interrupt",
                    cx.listener(|this, _, window, cx| {
                        this.interrupt_running_command(&InterruptRunningCommand, window, cx);
                    }),
                ))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let editor_surface: Option<AnyElement> = if interactive {
            Some(
                div()
                    .flex()
                    .relative()
                    .h(px(metrics.editor_height))
                    .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        if event.button == MouseButton::Left {
                            // A click turns the currently displayed history preview into normal
                            // editable text before InputState places the cursor at the click point.
                            let history_preview_committed = this.edit_prompt_history_preview();
                            let changed = history_preview_committed
                                || !this.composer_focused
                                || this.timeline_selection.take().is_some()
                                || this.focused_block.take().is_some()
                                || this.open_block_menu.take().is_some();
                            this.composer_focused = true;
                            if changed {
                                cx.notify();
                            }
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(Self::handle_composer_multi_click),
                    )
                    .overflow_hidden()
                    .px_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(metrics.editor_height - 2.0))
                            .w(px(COMPOSER_PROMPT_COLUMN_WIDTH))
                            .flex_shrink_0()
                            .text_color(Palette::accent())
                            .font_family(font_family.clone())
                            .text_size(px(self.config.terminal.font_size))
                            .line_height(input_line_height)
                            .child(if workspace_search_active {
                                "⌕"
                            } else {
                                "❯"
                            }),
                    )
                    .when(workspace_search_active, |this| {
                        this.child(
                            div()
                                .flex()
                                .items_center()
                                .flex_shrink_0()
                                .mr_2()
                                .px_2()
                                .py(px(2.0))
                                .rounded_md()
                                .bg(Palette::accent_soft())
                                .text_size(px(9.5))
                                .text_color(Palette::accent())
                                .child(workspace_search_label),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .flex_1()
                            .w_full()
                            .h(px(metrics.editor_height - 2.0))
                            .min_w_0()
                            .overflow_hidden()
                            .font_family(font_family.clone())
                            .text_size(px(self.config.terminal.font_size))
                            .line_height(input_line_height)
                            .text_color(input_color)
                            .when(show_run_command_placeholder, |this| {
                                this.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top_0()
                                        .bottom_0()
                                        .flex()
                                        .items_center()
                                        .font_family(font_family.clone())
                                        .text_size(px(self.config.terminal.font_size))
                                        .line_height(input_line_height)
                                        .text_color(Palette::faint())
                                        .when(session_starting, |this| {
                                            this.child("Type while shell starts")
                                        })
                                        .when(!session_starting, |this| this.child("Run command")),
                                )
                            })
                            .when_some(inline_ghost.clone(), |this, suffix| {
                                this.child(
                                    div()
                                        .absolute()
                                        .top(px(0.0))
                                        .bottom(px(0.0))
                                        .left(ghost_prefix_width)
                                        .right(px(0.0))
                                        .flex()
                                        .items_center()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .font_family(font_family.clone())
                                        .text_size(px(self.config.terminal.font_size))
                                        .line_height(input_line_height)
                                        .text_color(Palette::faint())
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .line_clamp(1)
                                                .child(suffix),
                                        ),
                                )
                            })
                            .child(
                                Input::new(&self.composer)
                                    .appearance(false)
                                    .px_0()
                                    .py_0()
                                    .h(px(input_content_height))
                                    .flex_1()
                                    .w_full()
                                    .min_w_0()
                                    .font_family(font_family.clone())
                                    .text_size(px(self.config.terminal.font_size))
                                    .line_height(input_line_height)
                                    .text_color(input_color),
                            ),
                    )
                    .into_any_element(),
            )
        } else if warp_running {
            None
        } else {
            Some(
                div()
                    .flex()
                    .relative()
                    .h(px(metrics.editor_height))
                    .overflow_hidden()
                    .px_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .min_h(px(metrics.editor_height - 2.0))
                            .w(px(COMPOSER_PROMPT_COLUMN_WIDTH))
                            .flex_shrink_0()
                            .font_family(font_family.clone())
                            .text_color(Palette::faint())
                            .child("❯"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(metrics.editor_height - 2.0))
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .font_family(font_family.clone())
                            .text_size(px(self.config.terminal.font_size))
                            .text_color(Palette::faint())
                            .child(if dormant {
                                "Restored history"
                            } else if session_starting {
                                "Starting shell…"
                            } else if classic_fallback_ready {
                                "Warming up terminal…"
                            } else if terminal_failed {
                                "Terminal is unavailable"
                            } else {
                                running_command_status()
                            }),
                    )
                    .into_any_element(),
            )
        };

        root.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .gap_2()
                        .child(cwd_chip(
                            cwd_label,
                            cx.listener(|this, _, window, cx| {
                                this.open_cwd_browser(window, cx);
                            }),
                        ))
                        .when_some(git.branch.clone(), |this, branch| {
                            this.child(tinted_chip("⑂", branch, Palette::success()))
                        })
                        .when_some(git_changes_badge(git), |this, badge| {
                            this.child(git_changes_chip(
                                "open-git-review",
                                badge,
                                git_review_available,
                                cx.listener(|this, _, window, cx| {
                                    this.open_git_review(window, cx);
                                }),
                            ))
                        })
                        .when(interactive && editor_line_count > 1, |this| {
                            this.child(chip("↵", format!("{editor_line_count} lines")))
                        }),
                )
                .child(right_controls),
        )
        .when_some(editor_surface, |this, editor_surface| {
            this.child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .w_full()
                    .h(px(metrics.editor_height))
                    .when_some(cactus_tip.clone(), |this, (tip_text, accept_with_tab)| {
                        this.child(
                            div()
                                .absolute()
                                .left(px(COMPOSER_PROMPT_COLUMN_WIDTH + 4.0))
                                .max_w(pixels_max(
                                    px(96.0),
                                    window.viewport_size().width
                                        - px(COMPOSER_PROMPT_COLUMN_WIDTH + 18.0),
                                ))
                                .bottom(px(metrics.editor_height + 1.0))
                                .h(px(18.0))
                                .flex()
                                .items_center()
                                .min_w_0()
                                .px_2()
                                .rounded_md()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::surface_raised())
                                .font_family(font_family.clone())
                                .text_size(px(9.5))
                                .text_color(Palette::muted())
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(tip_text),
                                )
                                .when(accept_with_tab, |this| {
                                    this.child(
                                        div()
                                            .ml_2()
                                            .flex_shrink_0()
                                            .px_1()
                                            .rounded_sm()
                                            .bg(Palette::accent_soft())
                                            .text_color(Palette::accent())
                                            .child("TAB"),
                                    )
                                }),
                        )
                    })
                    .child(editor_surface),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .min_h(px(16.0))
                .justify_between()
                .text_size(px(9.5))
                .text_color(Palette::faint())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(footer_hint),
                )
                .child(
                    div()
                        .ml_3()
                        .max_w(px(360.0))
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(if interactive {
                            self.status_message
                                .clone()
                                .unwrap_or_else(|| self.prompt_mode_label())
                        } else if persistent_running {
                            "PTY input active".to_owned()
                        } else if warp_running {
                            "Running block · PTY input active".to_owned()
                        } else {
                            self.session_bootstrap_phase.label().to_owned()
                        }),
                ),
        )
    }

    fn render_mini_app_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(state) = self.mini_app_panel.clone() else {
            return div().id("empty-mini-app-panel");
        };
        let body: AnyElement = match state {
            MiniAppPanelState::Launch(launch) => {
                let title = launch
                    .summary
                    .ui
                    .title
                    .clone()
                    .unwrap_or_else(|| launch.summary.name.clone());
                let description = launch
                    .summary
                    .ui
                    .description
                    .clone()
                    .unwrap_or_else(|| launch.summary.description.clone());
                let run_label = launch
                    .summary
                    .ui
                    .run_label
                    .clone()
                    .unwrap_or_else(|| "Run".to_owned());
                let drop_label = launch
                    .summary
                    .ui
                    .drop_label
                    .clone()
                    .unwrap_or_else(|| "Drop files or folders here".to_owned());
                let argument_summary = if launch.summary.arguments.is_empty() {
                    "Generic host launcher · paths and positional arguments are passed through"
                        .to_owned()
                } else {
                    launch
                        .summary
                        .arguments
                        .iter()
                        .map(|argument| {
                            let kind = match argument.kind {
                                SkillArgumentType::String => "string",
                                SkillArgumentType::Path => "path",
                                SkillArgumentType::File => "file",
                                SkillArgumentType::Directory => "directory",
                                SkillArgumentType::Integer => "integer",
                                SkillArgumentType::Boolean => "boolean",
                                SkillArgumentType::Enum => "enum",
                            };
                            format!(
                                "{}: {}{}{}",
                                argument.name,
                                kind,
                                if argument.required { " · required" } else { "" },
                                if argument.multiple { " · multiple" } else { "" }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("  ·  ")
                };
                let path_count = launch.paths.len();
                let argument_count = launch.arguments.len();
                let accepts_files = launch.summary.ui.accepts_files;
                let accepts_directories = launch.summary.ui.accepts_directories;
                let allow_multiple = launch.summary.ui.allow_multiple;
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(Palette::foreground())
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(Palette::muted())
                                            .child(description),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(Palette::accent())
                                            .child(if launch.summary.ui.enabled {
                                                "Manifest-defined host UI"
                                            } else {
                                                "Standard host file launcher"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(Palette::faint())
                                            .child(argument_summary),
                                    ),
                            )
                            .child(
                                div()
                                    .id("mini-app-launch-close")
                                    .cursor_pointer()
                                    .rounded_md()
                                    .px_2()
                                    .py_1()
                                    .text_size(px(10.0))
                                    .text_color(Palette::muted())
                                    .child("Close")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.dismiss_mini_app_panel(window, cx);
                                    })),
                            ),
                    )
                    .when(accepts_files || accepts_directories, |this| {
                        this.child(
                            div()
                                .id("mini-app-path-drop-zone")
                                .flex()
                                .flex_col()
                                .gap_1()
                                .min_h(px(84.0))
                                .max_h(px(190.0))
                                .rounded_md()
                                .border_1()
                                .border_color(Palette::border())
                                .bg(Palette::background())
                                .px_2()
                                .py_2()
                                .can_drop(|value, _, _| {
                                    value
                                        .downcast_ref::<ExternalPaths>()
                                        .is_some_and(|paths| !paths.paths().is_empty())
                                })
                                .on_drop(cx.listener(
                                    |this, paths: &ExternalPaths, _, cx| {
                                        this.add_paths_to_skill_gui(paths.paths(), cx);
                                    },
                                ))
                                .when(path_count == 0, |this| {
                                    this.child(
                                        div()
                                            .flex()
                                            .flex_1()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.5))
                                            .text_color(Palette::faint())
                                            .child(drop_label.clone()),
                                    )
                                })
                                .children(launch.paths.iter().enumerate().map(
                                    |(index, path)| {
                                        let display = path.display().to_string();
                                        div()
                                            .id(("mini-app-launch-path", index))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .rounded_md()
                                            .bg(Palette::surface_muted())
                                            .px_2()
                                            .py_1()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .font_family(
                                                        self.config
                                                            .terminal
                                                            .resolved_font_family()
                                                            .to_owned(),
                                                    )
                                                    .text_size(px(10.0))
                                                    .text_color(Palette::foreground())
                                                    .child(display),
                                            )
                                            .child(
                                                div()
                                                    .id(("mini-app-launch-remove", index))
                                                    .cursor_pointer()
                                                    .text_size(px(10.0))
                                                    .text_color(Palette::danger())
                                                    .child("Remove")
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.remove_skill_gui_path(index, cx);
                                                        },
                                                    )),
                                            )
                                    },
                                ))
                                .overflow_y_scrollbar()
                                .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                                    cx.stop_propagation();
                                })),
                        )
                    })
                    .when(!launch.arguments.is_empty(), |this| {
                        this.child(
                            div()
                                .id("mini-app-argument-tags")
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .children(launch.arguments.iter().enumerate().map(
                                    |(index, argument)| {
                                        div()
                                            .id(("mini-app-argument-tag", index))
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .max_w(px(360.0))
                                            .rounded_md()
                                            .border_1()
                                            .border_color(Palette::accent())
                                            .bg(Palette::accent_soft())
                                            .px_2()
                                            .py_1()
                                            .text_size(px(10.0))
                                            .text_color(Palette::foreground())
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .child(argument.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id(("mini-app-remove-argument", index))
                                                    .cursor_pointer()
                                                    .text_color(Palette::danger())
                                                    .child("×")
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.remove_skill_gui_argument(
                                                                index, cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                    },
                                )),
                        )
                    })
                    .when(launch.argument_editor_open, |this| {
                        this.child(
                            div()
                                .id("mini-app-argument-editor")
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(Palette::border())
                                        .bg(Palette::background())
                                        .px_2()
                                        .py_1()
                                        .child(
                                            Input::new(&self.mini_app_launch_args)
                                                .appearance(false),
                                        ),
                                )
                                .child(action_button(
                                    "mini-app-submit-argument",
                                    "Add",
                                    cx.listener(|this, _, window, cx| {
                                        this.add_skill_gui_argument(window, cx);
                                    }),
                                )),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when(accepts_files, |this| {
                                        this.child(
                                            action_button(
                                                "mini-app-add-files",
                                                "Add files…",
                                                cx.listener(|this, _, window, cx| {
                                                    this.pick_skill_gui_paths(false, window, cx);
                                                }),
                                            ),
                                        )
                                    })
                                    .when(accepts_directories, |this| {
                                        this.child(
                                            action_button(
                                                "mini-app-add-folder",
                                                "Add folder…",
                                                cx.listener(|this, _, window, cx| {
                                                    this.pick_skill_gui_paths(true, window, cx);
                                                }),
                                            ),
                                        )
                                    })
                                    .child(action_button(
                                        "mini-app-add-argument",
                                        if launch.argument_editor_open {
                                            "Cancel argument"
                                        } else {
                                            "Add argument"
                                        },
                                        cx.listener(|this, _, window, cx| {
                                            this.toggle_skill_gui_argument_editor(window, cx);
                                        }),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(Palette::faint())
                                            .child(match (allow_multiple, argument_count) {
                                                (true, 0) => {
                                                    format!("{path_count} paths · multiple allowed")
                                                }
                                                (false, 0) => format!("{path_count} path"),
                                                (_, count) => format!(
                                                    "{path_count} paths · {count} arguments"
                                                ),
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id("mini-app-launch-run")
                                            .cursor_pointer()
                                            .rounded_md()
                                            .bg(Palette::accent())
                                            .px_3()
                                            .py_2()
                                            .text_size(px(10.5))
                                            .text_color(Palette::background())
                                            .child(run_label.clone())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.run_skill_gui(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
            MiniAppPanelState::Preparing { id, name } => div()
                .flex()
                .items_center()
                .gap_2()
                .child(Spinner::new())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(name)
                        .child(
                            div()
                                .text_size(px(9.5))
                                .text_color(Palette::faint())
                                .child(format!("Validating manifest, package hash and dependencies · {id}")),
                        ),
                )
                .into_any_element(),
            MiniAppPanelState::Running { name } => div()
                .flex()
                .items_center()
                .gap_2()
                .child(Spinner::new())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(format!("Running {name}"))
                        .child(
                            div()
                                .text_size(px(9.5))
                                .text_color(Palette::faint())
                                .child("Fresh bounded Luau VM · manifest-declared binaries · permissions on first use"),
                        ),
                )
                .into_any_element(),
            MiniAppPanelState::Permission { name, prompt } => {
                let request = &prompt.request;
                let permission_title = match request.kind {
                    PermissionRequestKind::WorkspaceWrite => "Write in current directory",
                    PermissionRequestKind::OutsidePath {
                        access: FileAccessKind::Read,
                    } => "Read outside current directory",
                    PermissionRequestKind::OutsidePath {
                        access: FileAccessKind::Write,
                    } => "Write outside current directory",
                    PermissionRequestKind::Network => "Network access",
                };
                let arguments = (!request.arguments.is_empty()).then(|| {
                    let mut value = request.arguments.join(" ");
                    if value.len() > 240 {
                        value.truncate(237);
                        value.push_str("…");
                    }
                    value
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(Palette::foreground())
                            .child(format!("{name} requests permission")),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .bg(Palette::surface_muted())
                            .px_2()
                            .py_1()
                            .text_size(px(10.5))
                            .text_color(Palette::foreground())
                            .child(permission_title),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Palette::muted())
                            .child(request.operation.clone()),
                    )
                    .when_some(request.resource.clone(), |this, resource| {
                        this.child(
                            div()
                                .font_family(
                                    self.config.terminal.resolved_font_family().to_owned(),
                                )
                                .text_size(px(9.5))
                                .text_color(Palette::muted())
                                .child(format!("Resource: {resource}")),
                        )
                    })
                    .when_some(request.binary.clone(), |this, binary| {
                        this.child(
                            div()
                                .text_size(px(9.5))
                                .text_color(Palette::muted())
                                .child(format!("Declared binary: {binary}")),
                        )
                    })
                    .when_some(arguments, |this, arguments| {
                        this.child(
                            div()
                                .font_family(
                                    self.config.terminal.resolved_font_family().to_owned(),
                                )
                                .text_size(px(9.5))
                                .text_color(Palette::faint())
                                .child(arguments),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(9.0))
                            .text_color(Palette::faint())
                            .child(format!(
                                "Package {} · manifest ceiling {:?} · this action only",
                                request.package_id, request.manifest_max_level
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                div()
                                    .id("mini-app-deny")
                                    .cursor_pointer()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::surface_muted())
                                    .px_3()
                                    .py_1()
                                    .text_size(px(10.0))
                                    .child("Deny")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.deny_pending_skill(window, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("mini-app-approve")
                                    .cursor_pointer()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(Palette::accent())
                                    .bg(Palette::accent_soft())
                                    .px_3()
                                    .py_1()
                                    .text_size(px(10.0))
                                    .text_color(Palette::foreground())
                                    .child("Allow once")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.approve_pending_skill(window, cx);
                                    })),
                            ),
                    )
                    .into_any_element()
            }
            MiniAppPanelState::Completed { result } => {
                let progress = result.progress.as_ref().map(|progress| {
                    format!(
                        "{} / {}{}",
                        progress.current,
                        progress.total,
                        if progress.label.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", progress.label)
                        }
                    )
                });
                let process_rows = result
                    .processes
                    .iter()
                    .take(12)
                    .map(|process| {
                        let status = if process.success { "ok" } else { "failed" };
                        format!(
                            "{status} · {} · {} ms · exit {:?}",
                            process.program,
                            process.duration.as_millis(),
                            process.exit_code
                        )
                    })
                    .collect::<Vec<_>>();
                let output_rows = result
                    .warnings
                    .iter()
                    .map(|warning| format!("Warning: {warning}"))
                    .chain(result.headings.iter().cloned())
                    .chain(result.markdown.iter().cloned())
                    .chain(result.stdout.iter().cloned())
                    .chain(result.logs.iter().cloned())
                    .take(100)
                    .collect::<Vec<_>>();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(Palette::foreground())
                                    .child(format!("{} completed", result.package_name)),
                            )
                            .child(
                                div()
                                    .id("mini-app-close")
                                    .cursor_pointer()
                                    .rounded_md()
                                    .px_2()
                                    .py_1()
                                    .text_size(px(10.0))
                                    .text_color(Palette::muted())
                                    .child("Close")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.dismiss_mini_app_panel(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(9.5))
                            .text_color(Palette::faint())
                            .child(format!(
                                "{} ms · VM peak {} KiB · {} process calls",
                                result.duration.as_millis(),
                                result.memory_bytes / 1024,
                                result.processes.len()
                            )),
                    )
                    .when_some(progress, |this, progress| {
                        this.child(
                            div()
                                .rounded_md()
                                .bg(Palette::accent_soft())
                                .px_2()
                                .py_1()
                                .text_size(px(10.0))
                                .child(progress),
                        )
                    })
                    .children(process_rows.into_iter().map(|row| {
                        div()
                            .text_size(px(9.5))
                            .text_color(Palette::muted())
                            .child(row)
                    }))
                    .child(
                        div()
                            .max_h(px(220.0))
                            .overflow_y_scrollbar()
                            .rounded_md()
                            .bg(Palette::background())
                            .px_2()
                            .py_1()
                            .children(output_rows.into_iter().map(|row| {
                                div()
                                    .font_family(
                                        self.config
                                            .terminal
                                            .resolved_font_family()
                                            .to_owned(),
                                    )
                                    .text_size(px(10.5))
                                    .text_color(Palette::foreground())
                                    .child(row)
                            })),
                    )
                    .into_any_element()
            }
            MiniAppPanelState::Notice {
                title,
                message,
                level,
            } => {
                let tone = match level {
                    SkillNoticeLevel::Info => Palette::accent(),
                    SkillNoticeLevel::Warning => Palette::warning(),
                    SkillNoticeLevel::Error => Palette::danger(),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(tone)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .id("mini-app-notice-close")
                                    .cursor_pointer()
                                    .rounded_md()
                                    .px_2()
                                    .py_1()
                                    .text_size(px(10.0))
                                    .text_color(Palette::muted())
                                    .child("Close")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.dismiss_mini_app_panel(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .max_h(px(220.0))
                            .overflow_y_scrollbar()
                            .rounded_md()
                            .bg(Palette::background())
                            .px_2()
                            .py_1()
                            .font_family(
                                self.config.terminal.resolved_font_family().to_owned(),
                            )
                            .text_size(px(10.5))
                            .text_color(Palette::foreground())
                            .child(message),
                    )
                    .into_any_element()
            }
            MiniAppPanelState::Failed { name, message } => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(Palette::danger())
                                .child(format!("{name} failed")),
                        )
                        .child(
                            div()
                                .id("mini-app-error-close")
                                .cursor_pointer()
                                .rounded_md()
                                .px_2()
                                .py_1()
                                .text_size(px(10.0))
                                .child("Close")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.dismiss_mini_app_panel(window, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Palette::muted())
                        .child(message),
                )
                .into_any_element(),
        };
        div()
            .id("mini-app-panel")
            // Scrollable children own wheel movement while the panel is open. Stop the
            // bubbled event here so it cannot also move the terminal block timeline.
            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
            }))
            .absolute()
            .left(px(16.0))
            .right(px(16.0))
            .bottom(px(self.composer_overlay_bottom(window, cx)))
            .max_h(px(430.0))
            .overflow_hidden()
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_raised())
            .p_3()
            .child(body)
            .child(
                div()
                    .mt_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(Palette::border())
                    .text_size(px(9.0))
                    .text_color(Palette::faint())
                    .child(format!(
                        "Completion block: {} · Settings → General → Mini-app completion blocks",
                        if self.config.skills.emit_completion_block {
                            "On"
                        } else {
                            "Off"
                        }
                    )),
            )
    }

    fn render_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(overlay) = self.overlay.as_ref() else {
            return div().id("empty-overlay");
        };
        let font_family: SharedString = self
            .config
            .terminal
            .resolved_font_family()
            .to_owned()
            .into();
        // History rows contain two text lines and are taller than a completion row.
        // Keep the materialized window inside the fixed 220 px viewport so the
        // selected item can never be clipped outside the visible overlay.
        let configured_row_limit = self.config.ergonomics.completion.max_visible_rows;
        let (visible_row_limit, row_height) = match overlay.picker.kind {
            OverlayKind::History => (configured_row_limit.clamp(1, 4), 52.0),
            OverlayKind::WorkspaceSearch | OverlayKind::Commands | OverlayKind::Skills => {
                (configured_row_limit.clamp(1, 6), 48.0)
            }
            OverlayKind::Completion | OverlayKind::Files => {
                (configured_row_limit.clamp(1, 5), 42.0)
            }
        };
        let (visible_start, visible_rows) = overlay.picker.visible_window(visible_row_limit);
        let mut rows = visible_rows
            .iter()
            .cloned()
            .enumerate()
            .map(|(offset, row)| (visible_start + offset, row))
            .collect::<Vec<_>>();
        if overlay.picker.kind == OverlayKind::History {
            // Shell chronology reads upward from the composer: the newest candidate is the
            // bottom row directly above the input, and increasingly old entries stack above it.
            rows.reverse();
        }
        let viewport_height = row_height * rows.len().max(1) as f32;
        let selected = overlay.picker.selected_id.clone();
        // Position remains a relevance/rank index even when history rows are visually
        // inverted. The best/newest result is therefore still reported as `1 / total`.
        let selected_position = overlay.picker.selected_index().map(|index| index + 1);
        let title = match overlay.picker.kind {
            OverlayKind::History => "Command history",
            OverlayKind::Completion => "Completion",
            OverlayKind::Files if overlay.directory_navigation_root.is_some() => "Change directory",
            OverlayKind::Files => "Files and directories",
            OverlayKind::WorkspaceSearch => match overlay.workspace_search_mode {
                Some(WorkspaceSearchMode::Path) => "Quick open",
                _ => "Workspace search",
            },
            OverlayKind::Commands => "Internal commands",
            OverlayKind::Skills => "Installed skills and mini-apps",
        };
        let delete_confirmation_active = self
            .pending_history_delete
            .is_some_and(|(_, deadline)| Instant::now() <= deadline);
        let footer = if overlay.opening_target {
            "Opening selected target…".to_owned()
        } else if delete_confirmation_active && overlay.picker.kind == OverlayKind::History {
            "Press Shift+Delete again to confirm deletion".to_owned()
        } else if overlay.picker.loading {
            "Loading…".to_owned()
        } else if overlay.picker.truncated {
            "Results truncated · refine the query".to_owned()
        } else {
            match selected_position {
                Some(position) if overlay.picker.kind == OverlayKind::WorkspaceSearch => format!(
                    "{position}/{} · Enter opens search review · navigation wraps",
                    overlay.picker.ranked.len()
                ),
                Some(position) if overlay.picker.kind == OverlayKind::Commands => format!(
                    "{position}/{} · Enter inserts command · Esc closes",
                    overlay.picker.ranked.len()
                ),
                Some(position) if overlay.picker.kind == OverlayKind::Skills => format!(
                    "{position}/{} · Enter inserts /skill <name> · GUI opens the host form",
                    overlay.picker.ranked.len()
                ),
                Some(position) if overlay.directory_navigation_root.is_some() => format!(
                    "{position}/{} · Enter or click changes the working directory",
                    overlay.picker.ranked.len()
                ),
                Some(position) => format!(
                    "{position}/{} · Enter inserts without executing · navigation wraps",
                    overlay.picker.ranked.len()
                ),
                None => "No matching results".to_owned(),
            }
        };
        div()
            .id("native-picker-overlay")
            .absolute()
            .left(px(12.0))
            .right(px(12.0))
            .bottom(px(self.composer_overlay_bottom(window, cx)))
            .max_h(px(360.0))
            .key_context("NexusOverlay")
            .on_action(cx.listener(Self::open_history))
            .on_action(cx.listener(Self::open_workspace_search))
            .on_action(cx.listener(Self::open_quick_open))
            .on_action(cx.listener(Self::picker_next))
            .on_action(cx.listener(Self::picker_previous))
            .on_action(cx.listener(Self::picker_previous_page))
            .on_action(cx.listener(Self::accept_picker))
            .on_action(cx.listener(Self::cancel_overlay))
            .on_action(cx.listener(Self::clear_prompt_input))
            .on_action(cx.listener(Self::delete_history_entry))
            .on_action(cx.listener(Self::toggle_cwd_filter))
            .on_action(cx.listener(Self::toggle_repository_filter))
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                let delta = event.delta.pixel_delta(px(24.0));
                let changed = this.overlay.as_mut().is_some_and(|overlay| {
                    move_picker_selection_by_wheel(&mut overlay.picker, delta.y)
                });
                // Picker wheel input is modal. Never let the same wheel gesture reach the
                // ListState/legacy scroll container behind the popup.
                cx.stop_propagation();
                if changed {
                    cx.notify();
                }
            }))
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_raised())
            .p_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(Palette::foreground())
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Palette::faint())
                            .child(match overlay.picker.kind {
                                OverlayKind::History => format!(
                                    "Composer filters · CWD {} · Repo {}",
                                    on_off(overlay.cwd_filter),
                                    on_off(overlay.repository_filter)
                                ),
                                OverlayKind::WorkspaceSearch => {
                                    "Live local search · Enter opens review · Esc or empty Backspace restores shell draft".to_owned()
                                }
                                OverlayKind::Commands => {
                                    "Internal commands never go to the shell · Enter inserts the selected command".to_owned()
                                }
                                OverlayKind::Skills => {
                                    "Type after /skill to filter · Esc closes · GUI accepts files and folders".to_owned()
                                }
                                OverlayKind::Files if overlay.directory_navigation_root.is_some() => {
                                    "Folders only · .. moves up · selection submits a visible cd command".to_owned()
                                }
                                OverlayKind::Completion | OverlayKind::Files => {
                                    "↑↓ navigate · Esc restore draft".to_owned()
                                }
                            }),
                    ),
            )
            .when(
                !matches!(
                    overlay.picker.kind,
                    OverlayKind::History
                        | OverlayKind::WorkspaceSearch
                        | OverlayKind::Commands
                        | OverlayKind::Skills
                ),
                |this| {

                this.child(
                    div()
                        .rounded_md()
                        .border_1()
                        .border_color(Palette::border())
                        .bg(Palette::background())
                        .px_2()
                        .py_1()
                        .child(Input::new(&self.overlay_query).appearance(false)),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .mt_2()
                    .h(px(viewport_height))
                    .max_h(px(220.0))
                    .id("overlay-scroll")
                    .overflow_hidden()
                    .children(rows.into_iter().map(|(index, row)| {
                        let id = row.item.id.clone();
                        let is_selected = selected.as_ref() == Some(&id);
                        let is_history_command = matches!(
                            &row.item.payload,
                            OverlayPayload::History(_) | OverlayPayload::ShellHistory(_)
                        );
                        let primary = row.item.primary.clone();
                        let skill_summary = match &row.item.payload {
                            OverlayPayload::Skill(summary)
                                if summary.kind == PackageKind::MiniApp =>
                            {
                                Some(summary.clone())
                            }
                            _ => None,
                        };
                        let (badge_background, badge_foreground) =
                            overlay_badge_colors(row.item.badge_tone);
                        div()
                            .id(("overlay-row", index))
                            .flex()
                            .items_center()
                            .justify_between()
                            .h(px(row_height))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .rounded_md()
                            .px_3()
                            .py_1()
                            .bg(if is_selected {
                                Palette::accent_soft()
                            } else {
                                Palette::surface_raised()
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_family(font_family.clone())
                                            .text_size(px(11.5))
                                            .text_color(Palette::foreground())
                                            .when(is_history_command, |this| {
                                                this.child(render_shell_command_preview(
                                                    primary.clone(),
                                                    font_family.clone(),
                                                ))
                                            })
                                            .when(!is_history_command, |this| {
                                                this.child(primary.clone())
                                            }),
                                    )
                                    .when(!row.item.secondary.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(Palette::muted())
                                                .child(row.item.secondary.clone()),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .ml_3()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .rounded_md()
                                            .bg(badge_background)
                                            .px_2()
                                            .py_1()
                                            .text_size(px(9.5))
                                            .text_color(badge_foreground)
                                            .child(row.item.badge.clone()),
                                    )
                                    .when_some(skill_summary, |this, summary| {
                                        this.child(
                                            div()
                                                .id(("skill-gui", index))
                                                .cursor_pointer()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(Palette::accent())
                                                .px_2()
                                                .py_1()
                                                .text_size(px(9.5))
                                                .text_color(Palette::accent())
                                                .child("GUI")
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.open_skill_gui(summary.clone(), window, cx);
                                                })),
                                        )
                                    }),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if let Some(overlay) = this.overlay.as_mut() {
                                    overlay.picker.selected_id = Some(id.clone());
                                }
                                this.accept_picker(&PickerAccept, window, cx);
                            }))
                    })),
            )
            .child(
                div()
                    .px_2()
                    .pt_2()
                    .text_size(px(9.5))
                    .text_color(Palette::faint())
                    .child(footer),
            )
    }

    fn render_workspace_search_review(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(review) = self.workspace_search_review.as_ref() else {
            return div().id("empty-workspace-search-review").into_any_element();
        };
        let entries = review.entries.clone();
        let selected_index = review.selected_index;
        let files_visible = review.files_visible;
        let sidebar_width = 168.0_f32;
        let file_scroll = &review.file_scroll;
        let content_scroll = &review.content_scroll;
        let preview_loading = review.preview_loading;
        let preview_error = review.preview_error.clone();
        let preview = review.preview.clone();
        let selected_is_directory = preview.as_ref().is_some_and(|preview| preview.is_directory);
        let query = review.query.clone();
        let root_label = review.root.display().to_string();
        let selected = entries.get(selected_index).cloned();
        let selected_label = selected.as_ref().map_or_else(
            || "Search result".to_owned(),
            |entry| entry.relative_path.display().to_string(),
        );

        let preview_body: AnyElement = if !self.config.workspace_search.show_preview {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .p_8()
                .text_size(px(11.0))
                .text_color(Palette::muted())
                .child("File preview is disabled in Review & search settings")
                .into_any_element()
        } else if preview_loading {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_size(px(11.0))
                .text_color(Palette::muted())
                .child(Spinner::new())
                .child("Loading search context…")
                .into_any_element()
        } else if let Some(error) = preview_error {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .p_8()
                .text_size(px(11.0))
                .text_color(Palette::danger())
                .child(error)
                .into_any_element()
        } else if let Some(preview) = preview {
            render_workspace_search_preview(
                preview.as_ref(),
                content_scroll,
                self.config
                    .terminal
                    .resolved_font_family()
                    .to_owned()
                    .into(),
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(Palette::muted())
                .child("Select a result")
                .into_any_element()
        };

        div()
            .id("workspace-search-review-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
            }))
            .key_context("NexusWorkspaceSearchReview")
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if is_escape_key(&event.keystroke.key) {
                    cx.stop_propagation();
                    this.close_workspace_search_review(window, cx);
                } else if is_up_key(&event.keystroke.key) {
                    let next = this
                        .workspace_search_review
                        .as_ref()
                        .map(|review| review.selected_index.saturating_sub(1));
                    if let Some(next) = next {
                        cx.stop_propagation();
                        this.request_workspace_search_preview(next, window, cx);
                    }
                } else if is_down_key(&event.keystroke.key) {
                    let next = this.workspace_search_review.as_ref().map(|review| {
                        review
                            .selected_index
                            .saturating_add(1)
                            .min(review.entries.len().saturating_sub(1))
                    });
                    if let Some(next) = next {
                        cx.stop_propagation();
                        this.request_workspace_search_preview(next, window, cx);
                    }
                } else if is_enter_key(&event.keystroke.key) {
                    cx.stop_propagation();
                    this.open_workspace_search_review_target(cx);
                }
            }))
            .flex()
            .flex_col()
            .bg(Palette::background())
            .border_1()
            .border_color(Palette::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(54.0))
                    .flex_shrink_0()
                    .px_4()
                    .border_b_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_muted())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Palette::foreground())
                                    .child(format!("Search Review · {query}")),
                            )
                            .child(
                                div()
                                    .max_w(px(620.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(9.5))
                                    .text_color(Palette::faint())
                                    .child(root_label),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Palette::muted())
                                    .child(format!("{} results", entries.len())),
                            )
                            .child(action_button(
                                "workspace-search-review-close",
                                "Esc · Back to results",
                                cx.listener(|this, _, window, cx| {
                                    this.close_workspace_search_review(window, cx);
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(files_visible, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_col()
                                .w(px(sidebar_width))
                                .min_w(px(sidebar_width))
                                .max_w(px(sidebar_width))
                                .h_full()
                                .min_h_0()
                                .flex_shrink_0()
                                .border_r_1()
                                .border_color(Palette::border())
                                .bg(Palette::surface_muted())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .h(px(36.0))
                                        .flex_shrink_0()
                                        .px_3()
                                        .border_b_1()
                                        .border_color(Palette::border())
                                        .text_size(px(10.0))
                                        .text_color(Palette::muted())
                                        .child("Search results")
                                        .child(action_button(
                                            "workspace-search-review-hide-files",
                                            "Hide ◀",
                                            cx.listener(|this, _, _, cx| {
                                                this.toggle_workspace_search_review_files(cx);
                                            }),
                                        )),
                                )
                                .child(
                                    div()
                                        .id("workspace-search-review-file-list")
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .track_scroll(file_scroll)
                                        .p_2()
                                        .gap_1()
                                        .children(entries.iter().cloned().enumerate().map(
                                            |(index, entry)| {
                                                let selected = index == selected_index;
                                                let line_label = entry.line.map_or_else(
                                                    || "name/path match".to_owned(),
                                                    |line| format!("line {line}"),
                                                );
                                                div()
                                                    .id(("workspace-search-review-result", index))
                                                    .flex()
                                                    .flex_col()
                                                    .gap_1()
                                                    .rounded_md()
                                                    .px_2()
                                                    .py_2()
                                                    .cursor_pointer()
                                                    .border_1()
                                                    .border_color(if selected {
                                                        Palette::accent()
                                                    } else {
                                                        Palette::border()
                                                    })
                                                    .bg(if selected {
                                                        Palette::surface_raised()
                                                    } else {
                                                        Palette::surface_muted()
                                                    })
                                                    .hover(|this| {
                                                        this.bg(Palette::surface_raised())
                                                    })
                                                    .child(
                                                        div()
                                                            .overflow_hidden()
                                                            .whitespace_nowrap()
                                                            .text_ellipsis()
                                                            .text_size(px(10.5))
                                                            .text_color(Palette::foreground())
                                                            .child(
                                                                entry
                                                                    .relative_path
                                                                    .display()
                                                                    .to_string(),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap_2()
                                                            .text_size(px(9.0))
                                                            .text_color(Palette::faint())
                                                            .child(line_label)
                                                            .child(
                                                                div()
                                                                    .min_w_0()
                                                                    .overflow_hidden()
                                                                    .whitespace_nowrap()
                                                                    .text_ellipsis()
                                                                    .child(entry.preview),
                                                            ),
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.request_workspace_search_preview(
                                                                index, window, cx,
                                                            );
                                                        },
                                                    ))
                                            },
                                        )),
                                ),
                        )
                    })
                    .when(!files_visible, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .w(px(40.0))
                                .h_full()
                                .flex_shrink_0()
                                .border_r_1()
                                .border_color(Palette::border())
                                .bg(Palette::surface_muted())
                                .pt_2()
                                .child(action_button(
                                    "workspace-search-review-show-files",
                                    "▶",
                                    cx.listener(|this, _, _, cx| {
                                        this.toggle_workspace_search_review_files(cx);
                                    }),
                                )),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .h(px(42.0))
                                    .flex_shrink_0()
                                    .px_3()
                                    .border_b_1()
                                    .border_color(Palette::border())
                                    .child(
                                        div()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_size(px(11.0))
                                            .text_color(Palette::foreground())
                                            .child(selected_label),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(action_button(
                                                "workspace-search-review-open-file",
                                                if selected_is_directory {
                                                    "Open folder"
                                                } else {
                                                    "Open file"
                                                },
                                                cx.listener(|this, _, _, cx| {
                                                    this.open_workspace_search_review_target(cx);
                                                }),
                                            ))
                                            .child(action_button(
                                                "workspace-search-review-reveal-file",
                                                "Reveal folder",
                                                cx.listener(|this, _, _, cx| {
                                                    this.reveal_workspace_search_review_target(cx);
                                                }),
                                            )),
                                    ),
                            )
                            .child(preview_body),
                    ),
            )
            .into_any_element()
    }

    fn render_git_review(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.git_review_snapshot.clone();
        let loading = self.git_review_loading;
        let error = self.git_review_error.clone();
        let mode = self.git_review_mode;
        let layout = self.git_review_layout;
        let files_visible = self.git_review_files_visible;
        let selected_index = self.git_review_selected_file;
        let font_family: SharedString = self
            .config
            .terminal
            .resolved_font_family()
            .to_owned()
            .into();
        let selected_file = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.files.get(selected_index))
            .map(|file| GitReviewSelectedFile {
                path: file.display_path().to_path_buf(),
                status: file.status,
                binary: file.binary,
            });
        let repository_label = snapshot
            .as_ref()
            .map(|snapshot| snapshot.repository_root.display().to_string())
            .or_else(|| {
                self.controller
                    .git_context
                    .repository_root
                    .as_ref()
                    .map(|root| root.display().to_string())
            })
            .unwrap_or_else(|| "Git repository".to_owned());
        let summary = snapshot.as_ref().map(|snapshot| snapshot.summary);
        let warning = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.warning.clone());
        let files = snapshot
            .as_ref()
            .map(|snapshot| {
                snapshot
                    .files
                    .iter()
                    .map(|file| GitReviewFileEntry {
                        path: file.display_path().display().to_string(),
                        status: file.status,
                        additions: file.additions,
                        deletions: file.deletions,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let diff_rows = self.git_review_render_rows.clone();

        let diff_view: AnyElement = match selected_file.as_ref() {
            Some(file) if file.binary => div()
                .flex()
                .flex_1()
                .flex_col()
                .items_center()
                .justify_center()
                .min_h(px(220.0))
                .gap_2()
                .text_color(Palette::muted())
                .child(
                    div()
                        .text_size(px(26.0))
                        .text_color(Palette::faint())
                        .child("◇"),
                )
                .child("Binary file changed")
                .child(
                    div()
                        .text_size(px(9.5))
                        .text_color(Palette::faint())
                        .child("Text diff is intentionally not generated for binary content."),
                )
                .into_any_element(),
            Some(_) if diff_rows.is_empty() => div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(Palette::muted())
                .child("No textual hunks for this file")
                .into_any_element(),
            Some(_) => match snapshot.clone() {
                Some(snapshot_for_rows) => {
                    let rows = diff_rows.clone();
                    let row_font = font_family.clone();
                    if layout == GitReviewLayout::Split {
                        div()
                            .id("git-review-split-horizontal")
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .track_scroll(&self.git_review_horizontal_scroll)
                            .overflow_x_scrollbar()
                            .on_scroll_wheel(cx.listener(
                                |this, event: &ScrollWheelEvent, _, cx| {
                                    let delta = event.delta.pixel_delta(px(24.0));
                                    // Route the dominant axis to exactly one scroll owner.
                                    // Vertical wheel movement advances the diff rows; horizontal
                                    // trackpad movement pans the no-wrap split columns.
                                    if delta.x != px(0.0) && delta.y == px(0.0) {
                                        let offset = this.git_review_horizontal_scroll.offset();
                                        let maximum =
                                            this.git_review_horizontal_scroll.max_offset();
                                        let next_x = clamp_pixels(
                                            offset.x + delta.x,
                                            -maximum.width,
                                            px(0.0),
                                        );
                                        this.git_review_horizontal_scroll
                                            .set_offset(point(next_x, px(0.0)));
                                    } else if delta.y != px(0.0) {
                                        let offset = this.git_review_diff_scroll.offset();
                                        let maximum =
                                            uniform_list_max_offset(&this.git_review_diff_scroll);
                                        let next_y = clamp_pixels(
                                            offset.y + delta.y,
                                            -maximum.height,
                                            px(0.0),
                                        );
                                        this.git_review_diff_scroll
                                            .set_offset(point(px(0.0), next_y));
                                    }
                                    cx.stop_propagation();
                                    cx.notify();
                                },
                            ))
                            .bg(Palette::background())
                            .child(
                                uniform_list(
                                    "git-review-virtual-diff",
                                    rows.len(),
                                    move |visible_range, _, _| {
                                        let Some(file) =
                                            snapshot_for_rows.files.get(selected_index)
                                        else {
                                            return Vec::new();
                                        };
                                        visible_range
                                            .map(|index| {
                                                render_git_review_row(
                                                    file,
                                                    rows[index].clone(),
                                                    index,
                                                    row_font.clone(),
                                                )
                                                .into_any_element()
                                            })
                                            .collect::<Vec<_>>()
                                    },
                                )
                                .track_scroll(self.git_review_diff_scroll.clone())
                                .flex_1()
                                .h_full()
                                .min_h_0()
                                .min_w(px(1100.0))
                                .bg(Palette::background()),
                            )
                            .into_any_element()
                    } else if let Some(file) = snapshot_for_rows.files.get(selected_index) {
                        div()
                            .id("git-review-unified-diff")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .track_scroll(&self.git_review_unified_scroll)
                            .overflow_y_scrollbar()
                            .bg(Palette::background())
                            .children(rows.iter().enumerate().map(|(index, row)| {
                                render_git_review_row_wrapped(
                                    file,
                                    row.clone(),
                                    index,
                                    row_font.clone(),
                                )
                            }))
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    }
                }
                None => div().into_any_element(),
            },
            None => div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(Palette::muted())
                .child("Select a changed file")
                .into_any_element(),
        };

        let file_detail: AnyElement = if let Some(file) = selected_file {
            let open_path = file.path.clone();
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(42.0))
                        .flex_shrink_0()
                        .px_3()
                        .border_b_1()
                        .border_color(Palette::border())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(git_file_status_color(file.status))
                                        .child(file.status.label()),
                                )
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_size(px(11.0))
                                        .text_color(Palette::foreground())
                                        .child(file.path.display().to_string()),
                                ),
                        )
                        .child(action_button(
                            "git-review-open-file",
                            "Open file",
                            cx.listener(move |this, _, _, cx| {
                                let path = this
                                    .controller
                                    .git_context
                                    .repository_root
                                    .as_ref()
                                    .map(|root| root.join(&open_path));
                                this.status_message = Some(match path {
                                    Some(path) => {
                                        open_target_local(&path, TargetLocation::default())
                                            .map_or_else(
                                                |error| error,
                                                |()| "Opening changed file".to_owned(),
                                            )
                                    }
                                    None => "Repository root is unavailable".to_owned(),
                                });
                                cx.notify();
                            }),
                        )),
                )
                .child(diff_view)
                .into_any_element()
        } else {
            diff_view
        };

        div()
            .id("git-review-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
            }))
            .key_context("NexusGitReview")
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    cx.stop_propagation();
                    this.close_git_review(cx);
                }
            }))
            .flex()
            .flex_col()
            .bg(Palette::background())
            .border_1()
            .border_color(Palette::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(54.0))
                    .flex_shrink_0()
                    .px_4()
                    .border_b_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_muted())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Palette::foreground())
                                    .child("Git Review"),
                            )
                            .child(
                                div()
                                    .max_w(px(620.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(9.5))
                                    .text_color(Palette::faint())
                                    .child(repository_label),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when_some(summary, |this, summary| {
                                this.child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Palette::muted())
                                        .child(format!(
                                            "{} files · +{} / -{}",
                                            summary.files, summary.additions, summary.deletions
                                        )),
                                )
                            })
                            .child(action_button(
                                "git-review-refresh",
                                if loading { "Refreshing…" } else { "Refresh" },
                                cx.listener(move |this, _, window, cx| {
                                    if let Some(root) =
                                        this.controller.git_context.repository_root.clone()
                                    {
                                        this.services.git_review.invalidate(&root);
                                        this.request_git_review(root, mode, window, cx);
                                    }
                                }),
                            ))
                            .child(action_button(
                                "git-review-close",
                                "Esc · Close",
                                cx.listener(|this, _, _, cx| this.close_git_review(cx)),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(42.0))
                    .flex_shrink_0()
                    .px_4()
                    .border_b_1()
                    .border_color(Palette::border())
                    .children(
                        [
                            GitDiffMode::AllLocal,
                            GitDiffMode::Unstaged,
                            GitDiffMode::Staged,
                        ]
                        .into_iter()
                        .map(|candidate| {
                            git_review_mode_button(
                                candidate,
                                candidate == mode,
                                cx.listener(move |this, _, window, cx| {
                                    this.switch_git_review_mode(candidate, window, cx);
                                }),
                            )
                        }),
                    )
                    .child(div().w(px(1.0)).h(px(22.0)).mx_1().bg(Palette::border()))
                    .children(
                        [GitReviewLayout::Unified, GitReviewLayout::Split]
                            .into_iter()
                            .map(|candidate| {
                                git_review_layout_button(
                                    candidate,
                                    candidate == layout,
                                    cx.listener(move |this, _, _, cx| {
                                        this.switch_git_review_layout(candidate, cx);
                                    }),
                                )
                            }),
                    )
                    .when_some(warning, |this, warning| {
                        this.child(
                            div()
                                .ml_2()
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(9.5))
                                .text_color(Palette::warning())
                                .child(warning),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(loading && snapshot.is_none(), |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .gap_2()
                                .text_size(px(11.0))
                                .text_color(Palette::muted())
                                .child(Spinner::new())
                                .child("Loading repository changes…"),
                        )
                    })
                    .when_some(error, |this, error| {
                        this.child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .p_8()
                                .text_size(px(11.0))
                                .text_color(Palette::danger())
                                .child(error),
                        )
                    })
                    .when(!loading && snapshot.is_some() && files.is_empty(), |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .text_color(Palette::muted())
                                .child("No changes in this Git Review mode"),
                        )
                    })
                    .when(!files.is_empty(), |this| {
                        this.when(files_visible, |this| {
                            this.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .w(px(260.0))
                                    .min_w(px(220.0))
                                    .max_w(px(300.0))
                                    .h_full()
                                    .min_h_0()
                                    .border_r_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::surface_muted())
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .h(px(36.0))
                                            .flex_shrink_0()
                                            .px_3()
                                            .border_b_1()
                                            .border_color(Palette::border())
                                            .text_size(px(10.0))
                                            .text_color(Palette::muted())
                                            .child(format!("Files ({})", files.len()))
                                            .child(action_button(
                                                "git-review-hide-files",
                                                "Hide ◀",
                                                cx.listener(|this, _, _, cx| {
                                                    this.toggle_git_review_files(cx);
                                                }),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("git-review-file-list")
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_y_scroll()
                                            .track_scroll(&self.git_review_file_scroll)
                                            .p_2()
                                            .gap_1()
                                            .children(files.iter().cloned().enumerate().map(
                                                |(index, file)| {
                                                    let selected = index == selected_index;
                                                    let status = file.status;
                                                    div()
                                                        .id(("git-review-file", index))
                                                        .flex()
                                                        .flex_col()
                                                        .gap_1()
                                                        .rounded_md()
                                                        .px_2()
                                                        .py_2()
                                                        .cursor_pointer()
                                                        .border_1()
                                                        .border_color(if selected {
                                                            Palette::accent()
                                                        } else {
                                                            Palette::border()
                                                        })
                                                        .bg(if selected {
                                                            Palette::surface_raised()
                                                        } else {
                                                            Palette::surface_muted()
                                                        })
                                                        .hover(|this| {
                                                            this.bg(Palette::surface_raised())
                                                        })
                                                        .child(
                                                            div()
                                                                .overflow_hidden()
                                                                .whitespace_nowrap()
                                                                .text_ellipsis()
                                                                .text_size(px(10.5))
                                                                .text_color(Palette::foreground())
                                                                .child(file.path),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .text_size(px(9.0))
                                                                .text_color(git_file_status_color(
                                                                    status,
                                                                ))
                                                                .child(status.label())
                                                                .child(format!(
                                                                    "+{}  -{}",
                                                                    file.additions, file.deletions
                                                                )),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.git_review_selected_file =
                                                                    index;
                                                                this.rebuild_git_review_rows();
                                                                cx.notify();
                                                            },
                                                        ))
                                                },
                                            )),
                                    ),
                            )
                        })
                        .when(!files_visible, |this| {
                            this.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .w(px(40.0))
                                    .h_full()
                                    .flex_shrink_0()
                                    .border_r_1()
                                    .border_color(Palette::border())
                                    .bg(Palette::surface_muted())
                                    .pt_2()
                                    .child(action_button(
                                        "git-review-show-files",
                                        "▶",
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_git_review_files(cx);
                                        }),
                                    )),
                            )
                        })
                        .child(file_detail)
                    }),
            )
    }
}

fn terminal_grid_needs_sync(
    terminal_cols: usize,
    terminal_rows: usize,
    dimensions: TerminalDimensions,
) -> bool {
    terminal_cols != usize::from(dimensions.cols) || terminal_rows != usize::from(dimensions.rows)
}

impl Render for PaneView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render_started = Instant::now();
        self.sync_pty_dimensions(window, cx);
        let mode = self.effective_mode();
        let inline_capture_visible = inline_capture_visible_for(
            mode,
            self.inline_capture_expanded,
            &self.snapshot.pane_kind,
        );
        let review_surface_open = self.git_review_open || self.workspace_search_review.is_some();
        // Git Review is a full-pane surface; Search Review follows the same review-surface rule.
        // Do not build the occluded terminal/timeline tree while
        // either one is open; unrelated workspace repaints should not pay for both views.
        let element = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .h_full()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .bg(Palette::background())
            .font_family(self.config.terminal.resolved_font_family().to_owned())
            .text_color(Palette::foreground())
            .when(
                matches!(self.snapshot.pane_kind, PaneKind::LocalShell),
                |this| {
                    this.can_drop(|value, _, _| {
                        value
                            .downcast_ref::<ExternalPaths>()
                            .is_some_and(|paths| !paths.paths().is_empty())
                    })
                    .on_drop(cx.listener(
                        |this, paths: &ExternalPaths, window, cx| {
                            this.insert_dropped_local_paths(paths, window, cx);
                        },
                    ))
                },
            )
            .when(
                !review_surface_open
                    && matches!(mode, InteractionMode::ClassicTerminalFallback)
                    && self.force_classic,
                |this| this.child(self.render_forced_classic_capture(cx)),
            )
            .when(
                !review_surface_open
                    && ((matches!(mode, InteractionMode::ClassicTerminalFallback)
                        && !self.force_classic)
                        || matches!(mode, InteractionMode::AlternateScreenCapture)),
                |this| this.child(self.render_capture(cx)),
            )
            .when(!review_surface_open && inline_capture_visible, |this| {
                this.child(self.render_inline_capture(window, cx))
            })
            .when(
                !review_surface_open
                    && (matches!(mode, InteractionMode::NativePrompt)
                        || (matches!(mode, InteractionMode::InlinePassthrough)
                            && !inline_capture_visible)),
                |this| this.child(self.render_timeline(window, cx)),
            )
            .when(
                !review_surface_open && self.clipboard_confirmation.is_some(),
                |this| this.child(self.render_clipboard_confirmation(cx)),
            )
            .when(self.git_review_open, |this| {
                this.child(self.render_git_review(window, cx))
            })
            .when(self.workspace_search_review.is_some(), |this| {
                this.child(self.render_workspace_search_review(window, cx))
            });
        self.performance_metrics
            .record_render(render_started.elapsed());
        self.performance_metrics
            .record_render_phase(self.render_phase_telemetry.take());
        self.performance_metrics
            .report_if_due(self.session_id, self.last_pty_dimensions);
        element
    }
}

fn render_timeline_virtual_item(
    item: &TimelineVirtualItem,
    output_presentation: Option<TimelineOutputChunkPresentation>,
    state: &Arc<TimelineVirtualRenderState>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    match item {
        TimelineVirtualItem::Restored(restored) => {
            let previous_cwd = restored.previous_cwd.as_ref().map_or_else(
                || "not available".to_owned(),
                |path| path.display().to_string(),
            );
            div()
                .w_full()
                .mt_3()
                .px_6()
                .py_1()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Palette::foreground())
                        .child(format!(
                            "Reopened {} as a new session",
                            restored.title
                        )),
                )
                .child(
                    div()
                        .mt_1()
                        .text_size(px(9.5))
                        .text_color(Palette::faint())
                        .child(format!(
                            "Previous CWD: {previous_cwd} · {} commands · previous process not restored",
                            restored.command_count
                        )),
                )
                .into_any_element()
        }
        TimelineVirtualItem::StartupHeader(title) => div()
            .mx_3()
            .mt_3()
            .rounded_lg()
            .border_1()
            .border_color(Palette::border())
            .bg(Palette::surface_muted())
            .px_3()
            .pt_2()
            .pb_1()
            .text_size(px(9.5))
            .text_color(Palette::faint())
            .child(title.clone())
            .into_any_element(),
        TimelineVirtualItem::StartupLine { index, line } => {
            let is_last = index.saturating_add(1) == state.startup_line_count;
            div()
                .mx_3()
                .bg(Palette::surface_muted())
                .px_3()
                .when(is_last, |this| this.pb_3())
                .child(render_output_line(
                    ("startup-virtual-line", *index),
                    line,
                    Palette::muted(),
                    None,
                    state.font_family.clone(),
                ))
                .into_any_element()
        }
        TimelineVirtualItem::BlockHeader(block) => {
            render_timeline_virtual_block_header(block, state, window, cx)
        }
        TimelineVirtualItem::BlockOutputChunk {
            block,
            line_offset,
            line_count,
            ..
        } => render_timeline_virtual_output_chunk(
            block,
            *line_offset,
            *line_count,
            output_presentation,
            state,
            window,
        ),
        TimelineVirtualItem::BlockFooter(block) => {
            render_timeline_virtual_block_footer(block, state, window)
        }
    }
}

fn render_timeline_virtual_block_header(
    block: &TimelineVirtualBlock,
    state: &Arc<TimelineVirtualRenderState>,
    window: &mut Window,
    _cx: &mut App,
) -> AnyElement {
    let record = block.record.as_ref();
    let id = record.id;
    let syntax_mode = if state.show_syntax_selector {
        state.syntax_modes.get(&id).copied().unwrap_or_default()
    } else {
        BlockSyntaxMode::Text
    };
    let surface_color = virtual_block_surface_color(record, state);
    let status_color = virtual_block_status_color(record);
    let status_text = virtual_block_status_text(record);
    let duration = record
        .duration_ms
        .map_or_else(|| "running".to_owned(), format_duration);
    let cwd = record
        .cwd_before
        .as_ref()
        .map_or_else(|| "~".to_owned(), |path| path.display().to_string());
    let search_open = state.active_search_block == Some(id);
    let filter_query = state
        .search_queries
        .get(&id)
        .map(|query| query.trim())
        .unwrap_or_default();
    let filter_requested = !filter_query.is_empty();
    let filter_case_sensitive = state.filter_case_sensitive.contains(&id);
    let filter_regex = state.filter_regex.contains(&id);
    let filter_matcher = BlockFilterMatcher::new(filter_query, filter_case_sensitive, filter_regex);
    let filter_valid = filter_matcher.is_valid();
    let filter_applied = filter_requested && filter_valid;
    let filter_regex_invalid = filter_requested && filter_regex && !filter_valid;
    let filter_match_count = if filter_applied {
        block.output.len()
    } else {
        block.filter_source_lines
    };
    let filter_source_count = block.filter_source_lines;
    let pane_for_filter = state.pane.clone();
    let pane_for_syntax = state.show_syntax_selector.then(|| state.pane.clone());
    let pane_for_menu = state.pane.clone();
    let pane_for_left_mouse = state.pane.clone();
    let pane_for_right_mouse = state.pane.clone();

    let command_lines = if let Some(transcript) = state.transcript.as_ref()
        && let Some(transcript_block) = transcript.block(id)
    {
        transcript_block
            .lines
            .iter()
            .take(transcript_block.command_line_count)
            .enumerate()
            .map(|(line_index, line)| {
                render_timeline_virtual_transcript_line(
                    record,
                    line,
                    None,
                    None,
                    state,
                    false,
                    false,
                    SharedString::from(format!("virtual-command-{}-{line_index}", id)),
                    window,
                )
            })
            .collect::<Vec<_>>()
    } else {
        record
            .command
            .split('\n')
            .enumerate()
            .map(|(line_index, line)| {
                div()
                    .id(SharedString::from(format!(
                        "virtual-command-{}-{line_index}",
                        id
                    )))
                    .w_full()
                    .min_w_0()
                    .font_family(state.font_family.clone())
                    .text_size(px(state.font_size))
                    .line_height(px(state.font_size * state.line_height))
                    .text_color(Palette::success())
                    .child(if line_index == 0 {
                        format!("$ {line}")
                    } else {
                        format!("  {line}")
                    })
                    .into_any_element()
            })
            .collect::<Vec<_>>()
    };

    div()
        .id(SharedString::from(format!("virtual-block-header-{id}")))
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .px_2()
        .bg(surface_color)
        // Bubble ordinary header clicks instead of capturing them. Child controls (filter,
        // syntax, three-dot menu) can therefore consume their own mouse-down before the header
        // starts block/text selection, while clicks on metadata or command text still reach the
        // whole block surface.
        .on_mouse_down(
            MouseButton::Left,
            window.listener_for(
                &pane_for_left_mouse,
                move |this, event: &MouseDownEvent, _, cx| {
                    if event.modifiers.platform || event.modifiers.shift {
                        cx.stop_propagation();
                        this.select_block_with_modifiers(
                            id,
                            event.modifiers.platform,
                            event.modifiers.shift,
                        );
                        this.open_block_menu = None;
                        cx.notify();
                        return;
                    }
                    this.begin_timeline_pointer_interaction(id, event.position);
                    this.open_block_menu = None;
                    cx.notify();
                },
            ),
        )
        .on_mouse_down(
            MouseButton::Right,
            window.listener_for(
                &pane_for_right_mouse,
                move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.prepare_block_context_selection(id);
                    this.open_block_menu = Some(BlockMenuState {
                        block_id: id,
                        anchor: event.position,
                        output_target: None,
                    });
                    cx.notify();
                },
            ),
        )
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .w_full()
                .min_w_0()
                .px_3()
                .pt_2()
                .pb_1()
                .child(
                    div()
                        .id(SharedString::from(format!("virtual-block-focus-{id}")))
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(9.5))
                                .text_color(Palette::muted())
                                .child(format!("{cwd}  ·  {duration}  ·  {status_text}")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .gap_2()
                        .child(div().size(px(6.0)).rounded_full().bg(status_color))
                        .child(
                            div()
                                .id(SharedString::from(format!("virtual-block-filter-{id}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(28.0))
                                .rounded_md()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    window.listener_for(&state.pane, |_, _, _, cx| {
                                        cx.stop_propagation();
                                    }),
                                )
                                .when(filter_applied, |this| this.bg(Palette::accent()))
                                .when(!filter_applied && search_open, |this| {
                                    this.bg(Palette::surface_raised())
                                })
                                .hover(|this| {
                                    this.bg(if filter_applied {
                                        Palette::accent()
                                    } else {
                                        Palette::surface_raised()
                                    })
                                })
                                .child(funnel_icon(if filter_applied {
                                    Palette::background()
                                } else if filter_regex_invalid {
                                    Palette::warning()
                                } else {
                                    Palette::muted()
                                }))
                                .on_click(window.listener_for(
                                    &pane_for_filter,
                                    move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        if this.active_search_block == Some(id) {
                                            this.active_search_block = None;
                                            this.restore_prompt_focus_after_timeline_interaction(
                                                window, cx,
                                            );
                                        } else {
                                            this.active_search_block = Some(id);
                                            this.composer_focused = false;
                                            let query = this
                                                .block_search_queries
                                                .get(&id)
                                                .cloned()
                                                .unwrap_or_default();
                                            this.block_search.update(cx, |input, cx| {
                                                set_input_value(input, &query, window, cx);
                                                input.focus(window, cx);
                                            });
                                            this.open_block_menu = None;
                                        }
                                        cx.notify();
                                    },
                                )),
                        )
                        .when_some(pane_for_syntax, |this, pane_for_syntax| {
                            this.child(
                                div()
                                    .id(SharedString::from(format!("virtual-block-syntax-{id}")))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(24.0))
                                    .min_w(px(44.0))
                                    .rounded_md()
                                    .px_2()
                                    .cursor_pointer()
                                    .text_size(px(9.0))
                                    .text_color(if syntax_mode == BlockSyntaxMode::Text {
                                        Palette::faint()
                                    } else {
                                        Palette::accent()
                                    })
                                    .hover(|this| this.bg(Palette::surface_raised()))
                                    .child(syntax_mode.label())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        window.listener_for(&state.pane, |_, _, _, cx| {
                                            cx.stop_propagation();
                                        }),
                                    )
                                    .on_click(window.listener_for(
                                        &pane_for_syntax,
                                        move |this, _, _, cx| {
                                            let current = this
                                                .block_syntax_modes
                                                .get(&id)
                                                .copied()
                                                .unwrap_or_default();
                                            let next = current.next();
                                            if next == BlockSyntaxMode::Text {
                                                this.block_syntax_modes.remove(&id);
                                            } else {
                                                this.block_syntax_modes.insert(id, next);
                                            }
                                            cx.notify();
                                        },
                                    )),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("virtual-block-menu-{id}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(28.0))
                                .rounded_md()
                                .cursor_pointer()
                                .text_size(px(17.0))
                                .text_color(Palette::muted())
                                .hover(|this| {
                                    this.bg(Palette::surface_raised())
                                        .text_color(Palette::foreground())
                                })
                                .child("⋮")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    window.listener_for(&state.pane, |_, _, _, cx| {
                                        cx.stop_propagation();
                                    }),
                                )
                                .on_click(window.listener_for(
                                    &pane_for_menu,
                                    move |this, _, window, cx| {
                                        this.prepare_block_context_selection(id);
                                        let menu = BlockMenuState {
                                            block_id: id,
                                            anchor: window.mouse_position(),
                                            output_target: None,
                                        };
                                        this.open_block_menu = if this
                                            .open_block_menu
                                            .as_ref()
                                            .is_some_and(|open| open.block_id == id)
                                        {
                                            None
                                        } else {
                                            Some(menu)
                                        };
                                        cx.notify();
                                    },
                                )),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .px_3()
                .pb_2()
                .children(command_lines),
        )
        .when(!record.diagnostics.is_empty(), |this| {
            this.child(
                div()
                    .mx_3()
                    .mb_2()
                    .rounded_md()
                    .bg(Palette::surface())
                    .px_2()
                    .py_1()
                    .text_size(px(9.5))
                    .text_color(Palette::warning())
                    .child(record.diagnostics.join(" · ")),
            )
        })
        .when(search_open, |this| {
            let pane_for_regex = state.pane.clone();
            let pane_for_case = state.pane.clone();
            let pane_for_clear = state.pane.clone();
            this.child(
                div()
                    .id(SharedString::from(format!(
                        "virtual-block-filter-popover-{id}"
                    )))
                    .absolute()
                    .right(px(40.0))
                    .top(px(32.0))
                    .w(px(BLOCK_FILTER_POPOVER_WIDTH))
                    .max_w(px(BLOCK_FILTER_POPOVER_WIDTH))
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded_md()
                    .border_1()
                    .border_color(Palette::border())
                    .bg(Palette::surface_raised())
                    .shadow_lg()
                    .px(px(3.0))
                    .py(px(1.0))
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        window.listener_for(&state.pane, |_, _, _, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .on_scroll_wheel(window.listener_for(&state.pane, |_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .child(
                        div().flex().items_center().flex_1().min_w_0().px_2().child(
                            Input::new(&state.block_search)
                                .appearance(false)
                                .h(px(BLOCK_FILTER_CONTROL_HEIGHT))
                                .text_size(px(BLOCK_FILTER_TEXT_SIZE)),
                        ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_1()
                            .text_size(px(8.0))
                            .text_color(if filter_regex_invalid {
                                Palette::warning()
                            } else {
                                Palette::faint()
                            })
                            .child(if filter_regex_invalid {
                                "regex!".to_owned()
                            } else {
                                format!("{filter_match_count}/{filter_source_count}")
                            }),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "virtual-block-filter-regex-{id}"
                            )))
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(BLOCK_FILTER_CONTROL_HEIGHT))
                            .min_w(px(22.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(px(8.0))
                            .text_color(if filter_regex {
                                Palette::accent()
                            } else {
                                Palette::muted()
                            })
                            .when(filter_regex, |this| this.bg(Palette::surface()))
                            .hover(|this| this.bg(Palette::surface()))
                            .child(".*")
                            .on_click(window.listener_for(
                                &pane_for_regex,
                                move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    if !this.block_filter_regex.remove(&id) {
                                        this.block_filter_regex.insert(id);
                                    }
                                    this.block_search
                                        .update(cx, |input, cx| input.focus(window, cx));
                                    this.timeline_selection = None;
                                    cx.notify();
                                },
                            )),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "virtual-block-filter-case-{id}"
                            )))
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(BLOCK_FILTER_CONTROL_HEIGHT))
                            .min_w(px(22.0))
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(px(8.0))
                            .text_color(if filter_case_sensitive {
                                Palette::accent()
                            } else {
                                Palette::muted()
                            })
                            .when(filter_case_sensitive, |this| this.bg(Palette::surface()))
                            .hover(|this| this.bg(Palette::surface()))
                            .child("Aa")
                            .on_click(window.listener_for(
                                &pane_for_case,
                                move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    if !this.block_filter_case_sensitive.remove(&id) {
                                        this.block_filter_case_sensitive.insert(id);
                                    }
                                    this.block_search
                                        .update(cx, |input, cx| input.focus(window, cx));
                                    this.timeline_selection = None;
                                    cx.notify();
                                },
                            )),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "virtual-block-filter-clear-{id}"
                            )))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(BLOCK_FILTER_CONTROL_HEIGHT))
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(px(10.0))
                            .text_color(Palette::muted())
                            .hover(|this| this.bg(Palette::surface()))
                            .child("×")
                            .on_click(window.listener_for(
                                &pane_for_clear,
                                move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.block_search_queries.remove(&id);
                                    this.block_filter_case_sensitive.remove(&id);
                                    this.block_filter_regex.remove(&id);
                                    this.block_search.update(cx, |input, cx| {
                                        set_input_value(input, "", window, cx);
                                        input.focus(window, cx);
                                    });
                                    this.timeline_selection = None;
                                    cx.notify();
                                },
                            )),
                    ),
            )
        })
        .into_any_element()
}

fn timeline_direct_output_chunk_allowed(
    block: &TimelineVirtualBlock,
    state: &TimelineVirtualRenderState,
) -> bool {
    let record = block.record.as_ref();
    let search_query = state
        .search_queries
        .get(&record.id)
        .map(String::as_str)
        .filter(|query| !query.is_empty());
    let syntax_mode = state
        .syntax_modes
        .get(&record.id)
        .copied()
        .unwrap_or_default();
    state.transcript.is_none()
        && search_query.is_none()
        && syntax_mode == BlockSyntaxMode::Text
        && !state.styled_blocks.contains(&record.id)
        && state.rich_output_block != Some(record.id)
        && !state
            .hovered_output_target
            .as_ref()
            .is_some_and(|target| target.block_id == record.id)
}

fn render_timeline_virtual_output_chunk(
    block: &TimelineVirtualBlock,
    line_offset: usize,
    line_count: usize,
    output_presentation: Option<TimelineOutputChunkPresentation>,
    state: &Arc<TimelineVirtualRenderState>,
    window: &mut Window,
) -> AnyElement {
    let record = block.record.as_ref();
    let block_id = record.id;
    let absolute_start = block.output_start_line.saturating_add(line_offset);
    let absolute_end = absolute_start.saturating_add(line_count);
    let chunk_id = SharedString::from(format!(
        "virtual-output-chunk-{block_id}-{absolute_start}-{absolute_end}"
    ));

    let rows = match output_presentation.unwrap_or(TimelineOutputChunkPresentation::Rich) {
        TimelineOutputChunkPresentation::Direct(chunk) => {
            render_timeline_virtual_terminal_scene_chunk(chunk, state, chunk_id.clone())
        }
        TimelineOutputChunkPresentation::DisplayFallback => render_timeline_virtual_display_chunk(
            block,
            line_offset,
            line_count,
            state,
            chunk_id.clone(),
        ),
        TimelineOutputChunkPresentation::Rich => {
            let started = Instant::now();
            let children = (0..line_count)
                .filter_map(|relative| {
                    let offset = line_offset.saturating_add(relative);
                    let absolute_line = block.output_start_line.saturating_add(offset);
                    let line = block.output.get(offset)?;
                    Some(render_timeline_virtual_output_line(
                        block,
                        offset,
                        absolute_line,
                        line,
                        state,
                        window,
                    ))
                })
                .collect::<Vec<_>>();
            let result = div()
                .id(chunk_id.clone())
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .children(children)
                .into_any_element();
            state
                .render_phase_telemetry
                .record_rich_build(started.elapsed());
            result
        }
    };

    let pane_for_mouse = state.pane.clone();
    div()
        .id(SharedString::from(format!(
            "virtual-output-chunk-container-{block_id}-{absolute_start}-{absolute_end}"
        )))
        .w_full()
        .min_w_0()
        .px_2()
        .bg(virtual_block_surface_color(record, state))
        .capture_any_mouse_down(window.listener_for(
            &pane_for_mouse,
            move |this, event: &MouseDownEvent, _, cx| match event.button {
                MouseButton::Left => {
                    if event.modifiers.platform
                        && !event.modifiers.shift
                        && this.hovered_output_target.is_some()
                    {
                        return;
                    }
                    if event.modifiers.platform || event.modifiers.shift {
                        cx.stop_propagation();
                        this.select_block_with_modifiers(
                            block_id,
                            event.modifiers.platform,
                            event.modifiers.shift,
                        );
                        this.open_block_menu = None;
                        cx.notify();
                        return;
                    }
                    this.begin_timeline_pointer_interaction(block_id, event.position);
                    this.open_block_menu = None;
                    cx.notify();
                }
                MouseButton::Right => {
                    cx.stop_propagation();
                    this.prepare_block_context_selection(block_id);
                    this.open_block_menu = Some(BlockMenuState {
                        block_id,
                        anchor: event.position,
                        output_target: None,
                    });
                    cx.notify();
                }
                _ => {}
            },
        ))
        .child(div().w_full().min_w_0().px_3().child(rows))
        .into_any_element()
}

fn render_timeline_virtual_display_chunk(
    block: &TimelineVirtualBlock,
    line_offset: usize,
    line_count: usize,
    state: &TimelineVirtualRenderState,
    id: SharedString,
) -> AnyElement {
    let started = Instant::now();
    let mut run_count = 0usize;
    let lines = (0..line_count)
        .filter_map(|relative| {
            let offset = line_offset.saturating_add(relative);
            let line = block.output.get(offset)?;
            let (element, runs) = render_timeline_virtual_display_line(
                line,
                state,
                SharedString::from(format!(
                    "{id}-{}",
                    block.output_start_line.saturating_add(offset)
                )),
            );
            run_count = run_count.saturating_add(runs);
            Some(element)
        })
        .collect::<Vec<_>>();
    let built_line_count = lines.len();
    let result = div()
        .id(id)
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .children(lines)
        .into_any_element();
    state.render_phase_telemetry.record_display_fallback_build(
        started.elapsed(),
        built_line_count,
        run_count,
    );
    result
}

fn render_timeline_virtual_display_line(
    line: &StyledLine,
    state: &TimelineVirtualRenderState,
    id: SharedString,
) -> (AnyElement, usize) {
    let plain = line.plain_text();
    let mut run_count = 0usize;
    let rows = terminal_hard_wrap_ranges(&plain, state.wrap_columns)
        .into_iter()
        .filter_map(|range| styled_line_slice(line, range))
        .map(|row| {
            run_count = run_count.saturating_add(row.runs.len());
            div()
                .flex()
                .items_start()
                .w_full()
                .min_w_0()
                .min_h(px(state.font_size * state.line_height))
                .children(row.runs.into_iter().map(|run| {
                    let foreground = if run.style.inverse {
                        run.style
                            .background
                            .map_or(Palette::background(), domain_color)
                    } else {
                        run.style
                            .foreground
                            .map_or(Palette::terminal_foreground(), domain_color)
                    };
                    let background = if run.style.inverse {
                        run.style
                            .foreground
                            .map(domain_color)
                            .or(Some(Palette::foreground()))
                    } else {
                        run.style.background.map(domain_color)
                    };
                    div()
                        .flex_shrink_0()
                        .text_color(foreground)
                        .when(run.style.bold, |this| this.font_weight(FontWeight::BOLD))
                        .when(run.style.faint, |this| this.opacity(0.68))
                        .when(run.style.underline, |this| {
                            this.border_b_1().border_color(foreground)
                        })
                        .when_some(background, |this, background| this.bg(background))
                        .child(run.text)
                }))
        })
        .collect::<Vec<_>>();

    let element = div()
        .id(id)
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .font_family(state.font_family.clone())
        .text_size(px(state.font_size))
        .line_height(px(state.font_size * state.line_height))
        .children(rows)
        .into_any_element();
    (element, run_count)
}

fn render_timeline_virtual_output_line(
    block: &TimelineVirtualBlock,
    line_offset: usize,
    absolute_line: usize,
    line: &StyledLine,
    state: &Arc<TimelineVirtualRenderState>,
    window: &mut Window,
) -> AnyElement {
    let record = block.record.as_ref();
    let block_id = record.id;
    let search_query = state
        .search_queries
        .get(&block_id)
        .map(|query| query.trim())
        .filter(|query| !query.is_empty());
    let filter_case_sensitive = state.filter_case_sensitive.contains(&block_id);
    let filter_regex = state.filter_regex.contains(&block_id);
    let filter_matcher = search_query
        .map(|query| BlockFilterMatcher::new(query, filter_case_sensitive, filter_regex));
    let semantic_enrichment =
        !record.flags.output_truncated_before && block.output_total_lines <= 64;
    let output_id = SharedString::from(format!("virtual-output-{}-{absolute_line}", block_id));
    let text = line.plain_text();
    let transcript_line = state
        .transcript
        .as_ref()
        .and_then(|transcript| transcript.block(block_id))
        .and_then(|transcript_block| {
            transcript_block.lines.get(
                transcript_block
                    .command_line_count
                    .saturating_add(line_offset),
            )
        })
        .cloned()
        .unwrap_or_else(|| {
            let start = absolute_line.saturating_mul(1_000_000);
            TranscriptLine {
                end: start.saturating_add(text.len()),
                text: text.clone(),
                start,
                kind: TranscriptLineKind::Output,
                styled: None,
            }
        });
    let matched = filter_matcher
        .as_ref()
        .is_some_and(|matcher| matcher.is_valid() && matcher.matches(&transcript_line.text));
    render_timeline_virtual_transcript_line(
        record,
        &transcript_line,
        Some(line),
        None,
        state,
        matched,
        semantic_enrichment,
        output_id,
        window,
    )
}

#[cfg(test)]
fn styled_line_fits_terminal_row(line: &StyledLine, max_columns: usize) -> bool {
    terminal_row_geometry(&line.plain_text(), max_columns).fits_terminal_row
}

fn terminal_row_geometry(text: &str, max_columns: usize) -> TerminalRowGeometry {
    if text.is_empty() {
        return TerminalRowGeometry {
            wrap_ranges: vec![0..0].into(),
            fits_terminal_row: true,
        };
    }
    let max_columns = max_columns.max(1);
    let mut ranges = Vec::new();
    let mut row_start = 0usize;
    let mut columns = 0usize;
    let mut fits_terminal_row = true;
    for (offset, grapheme) in text.grapheme_indices(true) {
        if grapheme.contains('\n') {
            ranges.push(row_start..offset);
            row_start = offset.saturating_add(grapheme.len());
            columns = 0;
            fits_terminal_row = false;
            continue;
        }
        let width = if grapheme == "\t" {
            4 - (columns % 4)
        } else {
            terminal_grapheme_cell_width(grapheme)
        };
        if columns > 0 && columns.saturating_add(width) > max_columns {
            ranges.push(row_start..offset);
            row_start = offset;
            columns = 0;
            fits_terminal_row = false;
        }
        columns = columns.saturating_add(width);
        if columns > max_columns {
            fits_terminal_row = false;
        }
    }
    ranges.push(row_start..text.len());
    TerminalRowGeometry {
        wrap_ranges: ranges.into(),
        fits_terminal_row,
    }
}

#[cfg(test)]
fn for_each_terminal_ascii_cell(
    line: &StyledLine,
    mut visit: impl FnMut(TerminalAsciiCell) -> Option<()>,
) -> Option<usize> {
    if line.wrapped {
        return None;
    }
    let mut column = 0usize;
    for run in &line.runs {
        let style = run.style;
        // Hyperlinks are interaction metadata, not visual complexity. They are activated by the
        // one-block rich overlay on Cmd-hover, so they must not eject normal output from the
        // display-first renderer. Cell backgrounds/decorations still use the rich fallback until
        // the direct painter gains equivalent primitives.
        if style.background.is_some() || style.inverse || style.underline || style.strikethrough {
            return None;
        }
        for byte in run.text.bytes() {
            if byte == b'\t' {
                column = column.saturating_add(4 - (column % 4));
                continue;
            }
            if !(b' '..=b'~').contains(&byte) {
                return None;
            }
            visit(TerminalAsciiCell {
                byte,
                column,
                style,
            })?;
            column = column.saturating_add(1);
        }
    }
    Some(column)
}

fn terminal_style_colors(style: TextStyle) -> (TerminalPaintColor, Option<TerminalColorToken>) {
    if style.inverse {
        (
            TerminalPaintColor {
                color: style.background.map_or(
                    TerminalColorToken::DefaultBackground,
                    TerminalColorToken::Rgb,
                ),
                faint: style.faint,
            },
            Some(style.foreground.map_or(
                TerminalColorToken::DefaultForeground,
                TerminalColorToken::Rgb,
            )),
        )
    } else {
        (
            TerminalPaintColor {
                color: style.foreground.map_or(
                    TerminalColorToken::DefaultForeground,
                    TerminalColorToken::Rgb,
                ),
                faint: style.faint,
            },
            style.background.map(TerminalColorToken::Rgb),
        )
    }
}

fn terminal_intern<T: Copy + Eq>(
    values: &mut Vec<T>,
    value: T,
) -> Result<u16, TerminalSceneRejectReason> {
    if let Some(index) = values.iter().position(|candidate| *candidate == value) {
        return u16::try_from(index).map_err(|_| TerminalSceneRejectReason::Capacity);
    }
    let index = u16::try_from(values.len()).map_err(|_| TerminalSceneRejectReason::Capacity)?;
    values.push(value);
    Ok(index)
}

fn push_terminal_background_span(
    spans: &mut Vec<TerminalBackgroundSpan>,
    row: usize,
    start_column: usize,
    end_column: usize,
    color_index: u16,
) -> Result<(), TerminalSceneRejectReason> {
    if start_column >= end_column {
        return Ok(());
    }
    let row = u16::try_from(row).map_err(|_| TerminalSceneRejectReason::Capacity)?;
    let start_column =
        u16::try_from(start_column).map_err(|_| TerminalSceneRejectReason::Capacity)?;
    let end_column = u16::try_from(end_column).map_err(|_| TerminalSceneRejectReason::Capacity)?;
    if let Some(last) = spans.last_mut()
        && last.row == row
        && last.end_column == start_column
        && last.color_index == color_index
    {
        last.end_column = end_column;
    } else {
        spans.push(TerminalBackgroundSpan {
            row,
            start_column,
            end_column,
            color_index,
        });
    }
    Ok(())
}

fn push_terminal_decoration_span(
    spans: &mut Vec<TerminalDecorationSpan>,
    row: usize,
    start_column: usize,
    end_column: usize,
    color_index: u16,
    kind: TerminalDecorationKind,
) -> Result<(), TerminalSceneRejectReason> {
    if start_column >= end_column {
        return Ok(());
    }
    let row = u16::try_from(row).map_err(|_| TerminalSceneRejectReason::Capacity)?;
    let start_column =
        u16::try_from(start_column).map_err(|_| TerminalSceneRejectReason::Capacity)?;
    let end_column = u16::try_from(end_column).map_err(|_| TerminalSceneRejectReason::Capacity)?;
    if let Some(last) = spans.last_mut()
        && last.row == row
        && last.end_column == start_column
        && last.color_index == color_index
        && last.kind == kind
    {
        last.end_column = end_column;
    } else {
        spans.push(TerminalDecorationSpan {
            row,
            start_column,
            end_column,
            color_index,
            kind,
        });
    }
    Ok(())
}

fn finish_terminal_scene_row(
    cells: &[TerminalScenePaintCell],
    row_start: &mut usize,
    row_spans: &mut Vec<TerminalSceneRowSpan>,
) -> Result<(), TerminalSceneRejectReason> {
    row_spans.push(TerminalSceneRowSpan {
        start: u32::try_from(*row_start).map_err(|_| TerminalSceneRejectReason::Capacity)?,
        end: u32::try_from(cells.len()).map_err(|_| TerminalSceneRejectReason::Capacity)?,
    });
    *row_start = cells.len();
    Ok(())
}

fn terminal_scene_source(
    output: &TimelineOutputStorage,
    line_offset: usize,
    line_count: usize,
    wrap_columns: usize,
) -> Result<Arc<TerminalSceneSource>, TerminalSceneRejectReason> {
    if line_count == 0 || line_count > usize::from(u8::MAX) {
        return Err(TerminalSceneRejectReason::Capacity);
    }
    let wrap_columns = wrap_columns.max(1);
    let estimated_cells = line_count.saturating_mul(wrap_columns.min(256));
    let mut cells = Vec::with_capacity(estimated_cells);
    let mut row_spans = Vec::with_capacity(line_count);
    let mut glyphs = Vec::<TerminalSceneGlyph>::with_capacity(128);
    let mut glyph_indices = HashMap::<TerminalSceneGlyphKey, u16>::with_capacity(128);
    let mut foreground_colors = Vec::<TerminalPaintColor>::with_capacity(16);
    let mut background_colors = Vec::<TerminalColorToken>::with_capacity(16);
    let mut background_spans = Vec::<TerminalBackgroundSpan>::with_capacity(32);
    let mut decoration_spans = Vec::<TerminalDecorationSpan>::with_capacity(16);
    let mut row_start = 0usize;
    let mut visual_row = 0usize;

    for logical_row in 0..line_count {
        let line = output
            .get(line_offset.saturating_add(logical_row))
            .ok_or(TerminalSceneRejectReason::MissingLine)?;
        let mut column = 0usize;

        for run in &line.runs {
            let style = run.style;
            let variant = u8::try_from(TerminalFontVariant::from_style(style).atlas_index())
                .map_err(|_| TerminalSceneRejectReason::Capacity)?;
            let (foreground, background) = terminal_style_colors(style);
            let foreground_index = terminal_intern(&mut foreground_colors, foreground)?;
            let background_index = background
                .map(|color| terminal_intern(&mut background_colors, color))
                .transpose()?;

            for grapheme in run.text.graphemes(true) {
                if grapheme == "\n" {
                    finish_terminal_scene_row(&cells, &mut row_start, &mut row_spans)?;
                    visual_row = visual_row.saturating_add(1);
                    column = 0;
                    continue;
                }
                if grapheme == "\t" {
                    let mut remaining = 4 - (column % 4);
                    while remaining > 0 {
                        if column == wrap_columns {
                            finish_terminal_scene_row(&cells, &mut row_start, &mut row_spans)?;
                            visual_row = visual_row.saturating_add(1);
                            column = 0;
                        }
                        let available = wrap_columns.saturating_sub(column).max(1);
                        let advance = remaining.min(available);
                        if let Some(color_index) = background_index {
                            push_terminal_background_span(
                                &mut background_spans,
                                visual_row,
                                column,
                                column.saturating_add(advance),
                                color_index,
                            )?;
                        }
                        if style.underline {
                            push_terminal_decoration_span(
                                &mut decoration_spans,
                                visual_row,
                                column,
                                column.saturating_add(advance),
                                foreground_index,
                                TerminalDecorationKind::Underline,
                            )?;
                        }
                        if style.strikethrough {
                            push_terminal_decoration_span(
                                &mut decoration_spans,
                                visual_row,
                                column,
                                column.saturating_add(advance),
                                foreground_index,
                                TerminalDecorationKind::Strikethrough,
                            )?;
                        }
                        column = column.saturating_add(advance);
                        remaining = remaining.saturating_sub(advance);
                    }
                    continue;
                }
                if grapheme.chars().any(char::is_control) {
                    return Err(TerminalSceneRejectReason::UnsupportedControl);
                }

                let width = terminal_grapheme_cell_width(grapheme);
                if width > wrap_columns {
                    return Err(TerminalSceneRejectReason::Capacity);
                }
                if column > 0 && column.saturating_add(width) > wrap_columns {
                    finish_terminal_scene_row(&cells, &mut row_start, &mut row_spans)?;
                    visual_row = visual_row.saturating_add(1);
                    column = 0;
                }

                let end_column = column.saturating_add(width);
                if let Some(color_index) = background_index {
                    push_terminal_background_span(
                        &mut background_spans,
                        visual_row,
                        column,
                        end_column,
                        color_index,
                    )?;
                }
                if style.underline {
                    push_terminal_decoration_span(
                        &mut decoration_spans,
                        visual_row,
                        column,
                        end_column,
                        foreground_index,
                        TerminalDecorationKind::Underline,
                    )?;
                }
                if style.strikethrough {
                    push_terminal_decoration_span(
                        &mut decoration_spans,
                        visual_row,
                        column,
                        end_column,
                        foreground_index,
                        TerminalDecorationKind::Strikethrough,
                    )?;
                }

                if grapheme != " " {
                    let key = TerminalSceneGlyphKey {
                        text: grapheme.to_owned(),
                        variant,
                    };
                    let glyph_index = if let Some(index) = glyph_indices.get(&key).copied() {
                        index
                    } else {
                        let index = u16::try_from(glyphs.len())
                            .map_err(|_| TerminalSceneRejectReason::Capacity)?;
                        glyphs.push(TerminalSceneGlyph {
                            text: grapheme.to_owned().into(),
                            variant,
                        });
                        glyph_indices.insert(key, index);
                        index
                    };
                    cells.push(TerminalScenePaintCell {
                        column: u16::try_from(column)
                            .map_err(|_| TerminalSceneRejectReason::Capacity)?,
                        glyph_index,
                        color_index: foreground_index,
                    });
                }
                column = end_column;
            }
        }

        finish_terminal_scene_row(&cells, &mut row_start, &mut row_spans)?;
        visual_row = visual_row.saturating_add(1);
    }

    Ok(Arc::new(TerminalSceneSource {
        cells: cells.into(),
        row_spans: row_spans.into(),
        visual_row_count: u16::try_from(visual_row)
            .map_err(|_| TerminalSceneRejectReason::Capacity)?,
        glyphs: glyphs.into(),
        foreground_colors: foreground_colors.into(),
        background_colors: background_colors.into(),
        background_spans: background_spans.into(),
        decoration_spans: decoration_spans.into(),
    }))
}

#[cfg(test)]
fn terminal_ascii_row_source(line: &StyledLine) -> Option<Arc<TerminalAsciiRow>> {
    let mut cells = Vec::new();
    let columns = for_each_terminal_ascii_cell(line, |cell| {
        cells.push(cell);
        Some(())
    })?;
    Some(Arc::new(TerminalAsciiRow {
        cells: cells.into(),
        columns,
    }))
}

fn terminal_ascii_repertoire() -> (String, Vec<(usize, u8)>) {
    let count = usize::from(TERMINAL_ASCII_REPERTOIRE_END - TERMINAL_ASCII_REPERTOIRE_START + 1);
    let mut text = String::with_capacity(count.saturating_mul(2));
    let mut indexed_bytes = Vec::with_capacity(count);
    for byte in TERMINAL_ASCII_REPERTOIRE_START..=TERMINAL_ASCII_REPERTOIRE_END {
        let index = text.len();
        text.push(char::from(byte));
        text.push(' ');
        indexed_bytes.push((index, byte));
    }
    (text, indexed_bytes)
}

fn terminal_fast_color(token: TerminalColorToken) -> gpui::Rgba {
    match token {
        TerminalColorToken::DefaultForeground => Palette::terminal_foreground(),
        TerminalColorToken::DefaultBackground => Palette::background(),
        TerminalColorToken::Rgb(color) => domain_color(color),
    }
}

fn terminal_fast_foreground(color: TerminalPaintColor) -> Hsla {
    let foreground = terminal_fast_color(color.color);
    if color.faint {
        rgba_opacity_local(foreground, 0.68).into()
    } else {
        foreground.into()
    }
}

fn terminal_fast_background(color: TerminalColorToken) -> Hsla {
    terminal_fast_color(color).into()
}

fn render_timeline_virtual_terminal_scene_chunk(
    chunk: Arc<TerminalScenePaintChunk>,
    state: &TimelineVirtualRenderState,
    id: SharedString,
) -> AnyElement {
    let line_height = px(state.font_size * state.line_height);
    let font_size = px(state.font_size);
    let chunk_height = line_height * f32::from(chunk.source.visual_row_count);
    let underline_height = px((state.font_size * 0.08).clamp(1.0, 2.0));
    let strike_height = px((state.font_size * 0.07).clamp(1.0, 2.0));
    let telemetry = Arc::clone(&state.render_phase_telemetry);
    div()
        .id(id)
        .flex_shrink_0()
        .w_full()
        .min_w_0()
        .h(chunk_height)
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| (),
                move |canvas_bounds, (), window, _cx| {
                    let content_bounds = window.content_mask().bounds;
                    let visible_top = content_bounds.origin.y.max(canvas_bounds.origin.y);
                    let visible_bottom = (content_bounds.origin.y + content_bounds.size.height)
                        .min(canvas_bounds.origin.y + canvas_bounds.size.height);
                    if visible_bottom <= visible_top {
                        return;
                    }
                    let first_row = (((visible_top - canvas_bounds.origin.y) / line_height)
                        .floor()
                        .max(0.0) as usize)
                        .min(chunk.source.row_spans.len());
                    let last_row = (((visible_bottom - canvas_bounds.origin.y) / line_height)
                        .ceil()
                        .max(0.0) as usize)
                        .min(chunk.source.row_spans.len());
                    if first_row >= last_row {
                        return;
                    }

                    let started = Instant::now();
                    let mut painted_glyphs = 0usize;
                    let background_start = chunk
                        .source
                        .background_spans
                        .partition_point(|span| usize::from(span.row) < first_row);
                    let background_end = chunk
                        .source
                        .background_spans
                        .partition_point(|span| usize::from(span.row) < last_row);
                    let decoration_start = chunk
                        .source
                        .decoration_spans
                        .partition_point(|span| usize::from(span.row) < first_row);
                    let decoration_end = chunk
                        .source
                        .decoration_spans
                        .partition_point(|span| usize::from(span.row) < last_row);

                    for span in &chunk.source.background_spans[background_start..background_end] {
                        let Some(color) = chunk
                            .background_colors
                            .get(usize::from(span.color_index))
                            .copied()
                        else {
                            continue;
                        };
                        let row_top = canvas_bounds.origin.y + line_height * f32::from(span.row);
                        let left = canvas_bounds.origin.x
                            + chunk.cell_width * f32::from(span.start_column);
                        let width = chunk.cell_width
                            * f32::from(span.end_column.saturating_sub(span.start_column));
                        window.paint_quad(fill(
                            bounds(point(left, row_top), size(width, line_height)),
                            color,
                        ));
                    }

                    for row_index in first_row..last_row {
                        let Some(span) = chunk.source.row_spans.get(row_index) else {
                            continue;
                        };
                        let Some(cells) = chunk.source.cells.get(
                            usize::try_from(span.start).unwrap_or(usize::MAX)
                                ..usize::try_from(span.end).unwrap_or(usize::MAX),
                        ) else {
                            continue;
                        };
                        let row_top = canvas_bounds.origin.y + line_height * row_index as f32;
                        for cell in cells {
                            let Some(glyph_template) =
                                chunk.glyphs.get(usize::from(cell.glyph_index))
                            else {
                                continue;
                            };
                            let Some(color) =
                                chunk.foreground_colors.get(usize::from(cell.color_index))
                            else {
                                continue;
                            };
                            let glyph_x =
                                canvas_bounds.origin.x + chunk.cell_width * f32::from(cell.column);
                            let baseline = row_top
                                + (line_height - glyph_template.ascent - glyph_template.descent)
                                    / 2.0
                                + glyph_template.ascent;
                            for glyph in glyph_template.glyphs.iter() {
                                let origin =
                                    point(glyph_x + glyph.position.x, baseline + glyph.position.y);
                                let result = if glyph.is_emoji {
                                    window.paint_emoji(
                                        origin,
                                        glyph.font_id,
                                        glyph.glyph_id,
                                        font_size,
                                    )
                                } else {
                                    window.paint_glyph(
                                        origin,
                                        glyph.font_id,
                                        glyph.glyph_id,
                                        font_size,
                                        *color,
                                    )
                                };
                                if let Err(error) = result {
                                    tracing::debug!(
                                        %error,
                                        "failed to paint cached terminal glyph"
                                    );
                                } else {
                                    painted_glyphs = painted_glyphs.saturating_add(1);
                                }
                            }
                        }
                    }

                    for span in &chunk.source.decoration_spans[decoration_start..decoration_end] {
                        let Some(color) = chunk
                            .foreground_colors
                            .get(usize::from(span.color_index))
                            .copied()
                        else {
                            continue;
                        };
                        let row_top = canvas_bounds.origin.y + line_height * f32::from(span.row);
                        let left = canvas_bounds.origin.x
                            + chunk.cell_width * f32::from(span.start_column);
                        let width = chunk.cell_width
                            * f32::from(span.end_column.saturating_sub(span.start_column));
                        let (top, height) = match span.kind {
                            TerminalDecorationKind::Underline => {
                                (row_top + line_height - underline_height, underline_height)
                            }
                            TerminalDecorationKind::Strikethrough => {
                                (row_top + line_height * 0.55, strike_height)
                            }
                        };
                        window
                            .paint_quad(fill(bounds(point(left, top), size(width, height)), color));
                    }
                    telemetry.record_direct_paint(
                        started.elapsed(),
                        last_row.saturating_sub(first_row),
                        painted_glyphs,
                        background_end.saturating_sub(background_start),
                        decoration_end.saturating_sub(decoration_start),
                    );
                },
            )
            .size_full(),
        )
        .into_any_element()
}

fn render_timeline_virtual_block_footer(
    block: &TimelineVirtualBlock,
    state: &Arc<TimelineVirtualRenderState>,
    window: &mut Window,
) -> AnyElement {
    let record = block.record.as_ref();
    let id = record.id;
    let retained_before = block.output_start_line;
    let retained_end = block.output_start_line.saturating_add(block.output.len());
    let retained_after = block.output_total_lines.saturating_sub(retained_end);
    let notices = [
        (block.filter_query.is_none() && retained_before > 0).then(|| {
            format!("{retained_before} older lines were dropped by the transcript retention limit")
        }),
        (block.filter_query.is_none() && retained_after > 0)
            .then(|| format!("{retained_after} retained output lines are not materialized")),
        (block.filter_query.is_none() && block.live_gap_before > 0).then(|| {
            format!(
                "Live rendering attached after {} earlier lines; retained output remains bounded",
                block.live_gap_before
            )
        }),
        (record.flags.output_truncated_after)
            .then(|| "Output ended beyond the configured retention limit".to_owned()),
        record
            .flags
            .used_alternate_screen
            .then(|| "Interactive alternate-screen session completed".to_owned()),
        block
            .collapsed
            .then(|| format!("{} output lines collapsed", block.output.len())),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let warp_running_block =
        record.is_running() && state.warp_running && state.active_block == Some(id);

    if notices.is_empty() {
        let pane_for_mouse = state.pane.clone();
        return div()
            .id(SharedString::from(format!("virtual-block-footer-{id}")))
            .w_full()
            .min_h(px(if warp_running_block {
                WARP_RUNNING_FOOTER_RESERVE
            } else {
                10.0
            }))
            .bg(virtual_block_surface_color(record, state))
            .capture_any_mouse_down(window.listener_for(
                &pane_for_mouse,
                move |this, event: &MouseDownEvent, _, cx| match event.button {
                    MouseButton::Left => {
                        if event.modifiers.platform || event.modifiers.shift {
                            cx.stop_propagation();
                            this.select_block_with_modifiers(
                                id,
                                event.modifiers.platform,
                                event.modifiers.shift,
                            );
                            this.open_block_menu = None;
                            cx.notify();
                            return;
                        }
                        this.begin_timeline_pointer_interaction(id, event.position);
                        cx.notify();
                    }
                    MouseButton::Right => {
                        cx.stop_propagation();
                        this.prepare_block_context_selection(id);
                        this.open_block_menu = Some(BlockMenuState {
                            block_id: id,
                            anchor: event.position,
                            output_target: None,
                        });
                        cx.notify();
                    }
                    _ => {}
                },
            ))
            .into_any_element();
    }

    let pane_for_mouse = state.pane.clone();
    div()
        .id(SharedString::from(format!("virtual-block-footer-{id}")))
        .w_full()
        .min_w_0()
        .px_2()
        .bg(virtual_block_surface_color(record, state))
        .capture_any_mouse_down(window.listener_for(
            &pane_for_mouse,
            move |this, event: &MouseDownEvent, _, cx| match event.button {
                MouseButton::Left => {
                    if event.modifiers.platform || event.modifiers.shift {
                        cx.stop_propagation();
                        this.select_block_with_modifiers(
                            id,
                            event.modifiers.platform,
                            event.modifiers.shift,
                        );
                        this.open_block_menu = None;
                        cx.notify();
                        return;
                    }
                    this.begin_timeline_pointer_interaction(id, event.position);
                    cx.notify();
                }
                MouseButton::Right => {
                    cx.stop_propagation();
                    this.prepare_block_context_selection(id);
                    this.open_block_menu = Some(BlockMenuState {
                        block_id: id,
                        anchor: event.position,
                        output_target: None,
                    });
                    cx.notify();
                }
                _ => {}
            },
        ))
        .child(
            div()
                .w_full()
                .min_w_0()
                .px_3()
                .pb_2()
                .children(notices.into_iter().map(|notice| {
                    div()
                        .pt_1()
                        .text_size(px(9.5))
                        .text_color(Palette::warning())
                        .child(notice)
                })),
        )
        .into_any_element()
}

fn render_timeline_virtual_transcript_line(
    block: &BlockRecord,
    line: &TranscriptLine,
    styled_override: Option<&StyledLine>,
    prepared_wrap_ranges: Option<&[std::ops::Range<usize>]>,
    state: &Arc<TimelineVirtualRenderState>,
    matched: bool,
    semantic_enrichment: bool,
    id: SharedString,
    window: &mut Window,
) -> AnyElement {
    let ranges = prepared_wrap_ranges.map_or_else(
        || std::borrow::Cow::Owned(terminal_hard_wrap_ranges(&line.text, state.wrap_columns)),
        std::borrow::Cow::Borrowed,
    );
    let source_styled = styled_override.or(line.styled.as_ref());
    let rows = ranges
        .iter()
        .cloned()
        .enumerate()
        .filter_map(|(row_index, range)| {
            let text = line.text.get(range.clone())?;
            let row_line = TranscriptLine {
                text: text.to_owned(),
                start: line.start.saturating_add(range.start),
                end: line.start.saturating_add(range.end),
                kind: line.kind,
                styled: None,
            };
            let row_styled =
                source_styled.and_then(|styled| styled_line_slice(styled, range.clone()));
            Some(render_timeline_virtual_transcript_row(
                block,
                &row_line,
                row_styled.as_ref(),
                state,
                matched,
                semantic_enrichment,
                SharedString::from(format!("{id}-{row_index}")),
                window,
            ))
        })
        .collect::<Vec<_>>();

    div()
        .id(id)
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .children(rows)
        .into_any_element()
}

fn render_timeline_virtual_transcript_row(
    block: &BlockRecord,
    line: &TranscriptLine,
    styled_override: Option<&StyledLine>,
    state: &Arc<TimelineVirtualRenderState>,
    matched: bool,
    semantic_enrichment: bool,
    id: SharedString,
    window: &mut Window,
) -> AnyElement {
    let block_id = block.id;
    let selected = state
        .selection_range
        .as_ref()
        .and_then(|range| transcript_line_selection_range(line, range));
    let targets = if semantic_enrichment && line.kind == TranscriptLineKind::Output {
        output_targets_for_line(line, styled_override)
    } else {
        Vec::new()
    };
    let mut breaks = vec![0, line.text.len()];
    if let Some(selected) = &selected {
        breaks.extend([selected.start, selected.end]);
    }
    for target in &targets {
        breaks.extend([target.range.start, target.range.end]);
    }
    let ip_ranges = if semantic_enrichment && line.kind == TranscriptLineKind::Output {
        ipv4_ranges(&line.text)
    } else {
        Vec::new()
    };
    for range in &ip_ranges {
        breaks.extend([range.start, range.end]);
    }
    let syntax_mode = state
        .syntax_modes
        .get(&block_id)
        .copied()
        .unwrap_or_default();
    let syntax_ranges = if line.kind == TranscriptLineKind::Output {
        syntax_highlight_ranges(&line.text, syntax_mode)
    } else {
        Vec::new()
    };
    for range in &syntax_ranges {
        breaks.extend([range.range.start, range.range.end]);
    }
    if let Some(styled) = styled_override.or(line.styled.as_ref()) {
        let mut offset = 0usize;
        for run in &styled.runs {
            offset = offset.saturating_add(run.text.len());
            breaks.push(offset.min(line.text.len()));
        }
    }
    breaks.sort_unstable();
    breaks.dedup();

    let activation_context = virtual_output_activation_context(&state.pane_kind, block);
    let children = breaks
        .windows(2)
        .filter_map(|pair| {
            let start = pair[0];
            let end = pair[1];
            if start >= end {
                return None;
            }
            let text = line.text.get(start..end)?.to_owned();
            let is_selected = selected
                .as_ref()
                .is_some_and(|range| start < range.end && end > range.start);
            let target = (!is_selected)
                .then(|| {
                    targets
                        .iter()
                        .find(|target| start >= target.range.start && end <= target.range.end)
                })
                .flatten()
                .cloned();
            let is_ip_address = line.kind == TranscriptLineKind::Output
                && ip_ranges
                    .iter()
                    .any(|range| start >= range.start && end <= range.end);
            let style = transcript_segment_style(line, styled_override, start);
            let syntax_tone = syntax_ranges
                .iter()
                .find(|range| start >= range.range.start && end <= range.range.end)
                .map(|range| range.tone);
            let syntax_color = syntax_tone.map(syntax_tone_color);
            let segment_bold = style.bold || syntax_tone == Some(SyntaxTone::Keyword);
            let color = if is_ip_address {
                Palette::ip_address()
            } else if style.inverse {
                style.background.map_or(Palette::background(), domain_color)
            } else if let Some(syntax_color) = syntax_color {
                syntax_color
            } else {
                style.foreground.map(domain_color).unwrap_or_else(|| {
                    if line.kind == TranscriptLineKind::Command {
                        Palette::success()
                    } else {
                        Palette::terminal_foreground()
                    }
                })
            };
            let background = if style.inverse {
                style
                    .foreground
                    .map(domain_color)
                    .or(Some(Palette::foreground()))
            } else {
                style.background.map(domain_color)
            };

            if let Some(target) = target {
                let key = OutputTargetKey {
                    block_id,
                    line_start: line.start,
                    target_start: target.range.start,
                    target_end: target.range.end,
                };
                let hovered = state.hovered_output_target.as_ref() == Some(&key);
                let hover_key = key.clone();
                let hover_target = target.clone();
                let click_target = target.clone();
                let click_context = activation_context.clone();
                let menu_target = target.clone();
                let menu_context = activation_context.clone();
                let pane_for_hover = state.pane.clone();
                let pane_for_click = state.pane.clone();
                let pane_for_menu = state.pane.clone();
                Some(
                    div()
                        .id(SharedString::from(format!(
                            "virtual-output-target-{}-{}-{}-{}",
                            block_id, line.start, target.range.start, target.range.end
                        )))
                        .text_color(if hovered { Palette::accent() } else { color })
                        .when(segment_bold, |this| this.font_weight(FontWeight::BOLD))
                        .when(style.faint, |this| this.opacity(0.68))
                        .when(style.underline, |this| {
                            this.border_b_1().border_color(color)
                        })
                        .when_some(background, |this, background| this.bg(background))
                        .when(hovered, |this| {
                            this.cursor_pointer()
                                .border_b_1()
                                .border_color(Palette::accent())
                        })
                        .child(text)
                        .on_mouse_move(window.listener_for(
                            &pane_for_hover,
                            move |this, event: &MouseMoveEvent, _, cx| {
                                if event.modifiers.platform && !event.dragging() {
                                    if this.hovered_output_target.as_ref() != Some(&hover_key) {
                                        this.hovered_output_target = Some(hover_key.clone());
                                        this.status_message =
                                            Some(output_target_hint(&hover_target));
                                        cx.notify();
                                    }
                                } else if this.hovered_output_target.as_ref() == Some(&hover_key) {
                                    this.hovered_output_target = None;
                                    cx.notify();
                                }
                            },
                        ))
                        .on_mouse_down(
                            MouseButton::Left,
                            window.listener_for(
                                &pane_for_click,
                                move |this, event: &MouseDownEvent, _, cx| {
                                    if event.modifiers.platform && this.timeline_selection.is_none()
                                    {
                                        cx.stop_propagation();
                                        this.activate_output_target(
                                            click_target.clone(),
                                            click_context.clone(),
                                            cx,
                                        );
                                    }
                                },
                            ),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            window.listener_for(
                                &pane_for_menu,
                                move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.prepare_block_context_selection(block_id);
                                    this.open_block_menu = Some(BlockMenuState {
                                        block_id,
                                        anchor: event.position,
                                        output_target: Some(OutputTargetMenu {
                                            candidate: menu_target.clone(),
                                            context: menu_context.clone(),
                                        }),
                                    });
                                    cx.notify();
                                },
                            ),
                        )
                        .into_any_element(),
                )
            } else if is_selected {
                Some(
                    div()
                        .bg(Palette::accent())
                        .text_color(Palette::background())
                        .child(text)
                        .into_any_element(),
                )
            } else {
                let pane_for_clear = state.pane.clone();
                Some(
                    div()
                        .text_color(color)
                        .when(segment_bold, |this| this.font_weight(FontWeight::BOLD))
                        .when(style.faint, |this| this.opacity(0.68))
                        .when(style.underline, |this| {
                            this.border_b_1().border_color(color)
                        })
                        .when_some(background, |this, background| this.bg(background))
                        .child(text)
                        .on_mouse_move(window.listener_for(&pane_for_clear, |this, _, _, cx| {
                            if this.hovered_output_target.take().is_some() {
                                cx.notify();
                            }
                        }))
                        .into_any_element(),
                )
            }
        })
        .collect::<Vec<_>>();

    div()
        .id(id)
        .flex()
        .items_start()
        .w_full()
        .min_w_0()
        .min_h(px(state.font_size * state.line_height))
        .font_family(state.font_family.clone())
        .text_size(px(state.font_size))
        .line_height(px(state.font_size * state.line_height))
        .when(matched, |this| this.bg(Palette::accent_soft()))
        .children(children)
        .into_any_element()
}

fn virtual_output_activation_context(
    pane_kind: &PaneKind,
    block: &BlockRecord,
) -> OutputActivationContext {
    let remote_host = match pane_kind {
        PaneKind::Ssh { host_id, .. } => uuid::Uuid::parse_str(host_id)
            .ok()
            .map(nexus_ssh::SshHostId),
        PaneKind::LocalShell => None,
    };
    OutputActivationContext {
        cwd: block.cwd_before.clone(),
        remote_host,
    }
}

fn virtual_block_surface_color(
    block: &BlockRecord,
    state: &TimelineVirtualRenderState,
) -> gpui::Rgba {
    if state.selected_block_ids.contains(&block.id) || state.focused_block == Some(block.id) {
        Palette::block_tint()
    } else if block_exit_failed(block.status, block.exit_code) {
        Palette::danger_soft()
    } else {
        Palette::background()
    }
}

fn virtual_block_status_color(block: &BlockRecord) -> gpui::Rgba {
    match block.status {
        BlockStatus::Completed if block.exit_code.unwrap_or_default() == 0 => Palette::success(),
        BlockStatus::Completed => Palette::danger(),
        BlockStatus::Running | BlockStatus::RunningUnconfirmed | BlockStatus::Submitted => {
            Palette::accent()
        }
        BlockStatus::Cancelled | BlockStatus::Interrupted | BlockStatus::FailedToSubmit => {
            Palette::warning()
        }
    }
}

fn virtual_block_status_text(block: &BlockRecord) -> String {
    let status = match block.status {
        BlockStatus::Completed => block
            .exit_code
            .map_or_else(|| "done".to_owned(), |code| format!("exit {code}")),
        BlockStatus::Running => "running".to_owned(),
        BlockStatus::RunningUnconfirmed => "running · metadata unconfirmed".to_owned(),
        BlockStatus::Submitted => "submitted".to_owned(),
        BlockStatus::Cancelled => "cancelled".to_owned(),
        BlockStatus::Interrupted => "interrupted".to_owned(),
        BlockStatus::FailedToSubmit => "submit failed".to_owned(),
    };
    if block.flags.desynchronized {
        format!("{status} · integration desynchronized")
    } else {
        status
    }
}

fn render_workspace_search_preview(
    preview: &WorkspaceSearchPreview,
    content_scroll: &ScrollHandle,
    font_family: SharedString,
) -> impl IntoElement {
    let relative_path = preview.relative_path.display().to_string();
    let name_match_label = if preview.is_directory {
        "Directory found by name"
    } else if preview.matched_by_path {
        "File found by name"
    } else {
        "No readable content matches"
    };

    div()
        .id("workspace-search-preview-content")
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .track_scroll(content_scroll)
        .overflow_y_scrollbar()
        .bg(Palette::background())
        .when_some(preview.warning.clone(), |this, warning| {
            this.child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(Palette::warning())
                    .bg(rgba_opacity_local(Palette::warning(), 0.08))
                    .text_size(px(10.0))
                    .text_color(Palette::warning())
                    .child(warning),
            )
        })
        .when(preview.hunks.is_empty(), |this| {
            this.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_8()
                    .child(
                        div()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgba_opacity_local(Palette::accent(), 0.62))
                            .bg(rgba_opacity_local(Palette::accent(), 0.14))
                            .px_4()
                            .py_2()
                            .text_size(px(11.0))
                            .text_color(Palette::accent())
                            .child(name_match_label),
                    )
                    .child(
                        div()
                            .max_w(px(560.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(10.0))
                            .text_color(Palette::muted())
                            .child(relative_path),
                    ),
            )
        })
        .children(preview.hunks.iter().enumerate().map(|(hunk_index, hunk)| {
            div()
                .id(("workspace-search-preview-hunk", hunk_index))
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(24.0))
                        .px_3()
                        .border_y_1()
                        .border_color(Palette::border())
                        .bg(Palette::surface_muted())
                        .font_family(font_family.clone())
                        .text_size(px(10.0))
                        .text_color(Palette::accent())
                        .child(format!("@@ lines {}–{} @@", hunk.start_line, hunk.end_line)),
                )
                .children(hunk.lines.iter().enumerate().map(|(line_index, line)| {
                    let matched = !line.match_ranges.is_empty();
                    div()
                        .id(SharedString::from(format!(
                            "workspace-search-preview-line-{hunk_index}-{line_index}"
                        )))
                        .flex()
                        .items_start()
                        .w_full()
                        .min_w_0()
                        .min_h(px(GIT_DIFF_ROW_HEIGHT))
                        .py_1()
                        .bg(if matched {
                            rgba_opacity_local(Palette::accent(), 0.10)
                        } else {
                            Palette::background()
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .w(px(66.0))
                                .min_h(px(GIT_DIFF_ROW_HEIGHT))
                                .flex_shrink_0()
                                .pr_2()
                                .pt_1()
                                .border_r_1()
                                .border_color(Palette::border())
                                .font_family(font_family.clone())
                                .text_size(px(9.5))
                                .text_color(Palette::faint())
                                .child(line.line_number.to_string()),
                        )
                        .child(render_workspace_search_line_text(line, font_family.clone()))
                }))
        }))
}

fn render_workspace_search_line_text(
    line: &WorkspaceSearchPreviewLine,
    font_family: SharedString,
) -> AnyElement {
    let mut match_ranges = line.match_ranges.clone();
    match_ranges.sort_by_key(|range| (range.start, range.end));
    let rows = terminal_hard_wrap_ranges(&line.text, 96)
        .into_iter()
        .map(|row_range| {
            let mut boundaries = vec![row_range.start, row_range.end];
            for range in &match_ranges {
                let start = range.start.max(row_range.start);
                let end = range.end.min(row_range.end);
                if start < end {
                    boundaries.extend([start, end]);
                }
            }
            boundaries.sort_unstable();
            boundaries.dedup();
            let segments = boundaries.windows(2).filter_map(|pair| {
                let start = pair[0];
                let end = pair[1];
                let text = line.text.get(start..end)?.to_owned();
                let highlighted = match_ranges
                    .iter()
                    .any(|range| start < range.end && end > range.start);
                Some(
                    div()
                        .flex_shrink_0()
                        .when(highlighted, |this| {
                            this.rounded_sm()
                                .bg(rgba_opacity_local(Palette::accent(), 0.30))
                                .text_color(Palette::foreground())
                        })
                        .child(text),
                )
            });
            div()
                .flex()
                .items_start()
                .w_full()
                .min_w_0()
                .min_h(px(13.0))
                .children(segments)
        });
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .px_2()
        .py_1()
        .font_family(font_family)
        .text_size(px(9.5))
        .line_height(px(12.5))
        .text_color(Palette::foreground())
        .children(rows)
        .into_any_element()
}

fn git_review_mode_button(
    mode: GitDiffMode,
    active: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!(
            "git-review-mode-{}",
            mode.label()
        )))
        .rounded_md()
        .px_3()
        .py_1()
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            Palette::accent()
        } else {
            Palette::border()
        })
        .bg(if active {
            Palette::accent_soft()
        } else {
            Palette::surface_muted()
        })
        .text_size(px(10.0))
        .text_color(if active {
            Palette::foreground()
        } else {
            Palette::muted()
        })
        .hover(|this| this.bg(Palette::surface_raised()))
        .child(mode.label())
        .on_click(listener)
}

fn git_review_layout_button(
    layout: GitReviewLayout,
    active: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!(
            "git-review-layout-{}",
            layout.label()
        )))
        .rounded_md()
        .px_3()
        .py_1()
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            Palette::accent()
        } else {
            Palette::border()
        })
        .bg(if active {
            Palette::accent_soft()
        } else {
            Palette::surface_muted()
        })
        .text_size(px(10.0))
        .text_color(if active {
            Palette::foreground()
        } else {
            Palette::muted()
        })
        .hover(|this| this.bg(Palette::surface_raised()))
        .child(layout.label())
        .on_click(listener)
}

fn git_file_status_color(status: GitFileStatus) -> gpui::Rgba {
    match status {
        GitFileStatus::Added | GitFileStatus::Untracked => Palette::success(),
        GitFileStatus::Deleted => Palette::danger(),
        GitFileStatus::Renamed | GitFileStatus::Copied => Palette::accent(),
        GitFileStatus::TypeChanged | GitFileStatus::Unmerged => Palette::warning(),
        GitFileStatus::Modified | GitFileStatus::Binary => Palette::muted(),
    }
}

fn git_review_render_rows(
    file: &GitFileDiff,
    layout: GitReviewLayout,
) -> Arc<[GitReviewRenderRow]> {
    let mut rows = Vec::new();
    let mut shown_lines = 0usize;
    let mut total_lines = 0usize;

    for (hunk_index, hunk) in file.hunks.iter().enumerate() {
        rows.push(GitReviewRenderRow::HunkHeader(Arc::from(
            hunk.header.as_str(),
        )));
        match layout {
            GitReviewLayout::Unified => {
                total_lines = total_lines.saturating_add(hunk.lines.len());
                for line_index in 0..hunk.lines.len() {
                    if shown_lines >= MAX_VIRTUALIZED_GIT_DIFF_ROWS {
                        break;
                    }
                    rows.push(GitReviewRenderRow::Line {
                        hunk_index,
                        line_index,
                    });
                    shown_lines = shown_lines.saturating_add(1);
                }
            }
            GitReviewLayout::Split => {
                let mut line_index = 0usize;
                while line_index < hunk.lines.len() {
                    let line = &hunk.lines[line_index];
                    if matches!(line.kind, DiffLineKind::Context | DiffLineKind::Meta) {
                        total_lines = total_lines.saturating_add(1);
                        if shown_lines < MAX_VIRTUALIZED_GIT_DIFF_ROWS {
                            rows.push(GitReviewRenderRow::SplitLine {
                                hunk_index,
                                left_line_index: Some(line_index),
                                right_line_index: Some(line_index),
                            });
                            shown_lines = shown_lines.saturating_add(1);
                        }
                        line_index = line_index.saturating_add(1);
                        continue;
                    }

                    let block_start = line_index;
                    while line_index < hunk.lines.len()
                        && matches!(
                            hunk.lines[line_index].kind,
                            DiffLineKind::Addition | DiffLineKind::Removal
                        )
                    {
                        line_index = line_index.saturating_add(1);
                    }
                    let removals = (block_start..line_index)
                        .filter(|index| hunk.lines[*index].kind == DiffLineKind::Removal)
                        .collect::<Vec<_>>();
                    let additions = (block_start..line_index)
                        .filter(|index| hunk.lines[*index].kind == DiffLineKind::Addition)
                        .collect::<Vec<_>>();
                    let visual_rows = removals.len().max(additions.len());
                    total_lines = total_lines.saturating_add(visual_rows);
                    for offset in 0..visual_rows {
                        if shown_lines >= MAX_VIRTUALIZED_GIT_DIFF_ROWS {
                            continue;
                        }
                        rows.push(GitReviewRenderRow::SplitLine {
                            hunk_index,
                            left_line_index: removals.get(offset).copied(),
                            right_line_index: additions.get(offset).copied(),
                        });
                        shown_lines = shown_lines.saturating_add(1);
                    }
                }
            }
        }
    }

    if total_lines > shown_lines {
        rows.push(GitReviewRenderRow::TruncationNotice {
            shown: shown_lines,
            total: total_lines,
        });
    }

    Arc::from(rows)
}

fn render_git_review_row_wrapped(
    file: &GitFileDiff,
    row: GitReviewRenderRow,
    index: usize,
    font_family: SharedString,
) -> AnyElement {
    match row {
        GitReviewRenderRow::HunkHeader(header) => div()
            .id(("git-review-wrapped-hunk-row", index))
            .flex()
            .items_center()
            .w_full()
            .min_h(px(24.0))
            .px_3()
            .py_1()
            .border_y_1()
            .border_color(Palette::border())
            .bg(Palette::surface_muted())
            .font_family(font_family)
            .text_size(px(10.0))
            .text_color(Palette::accent())
            .child(header.to_string())
            .into_any_element(),
        GitReviewRenderRow::Line {
            hunk_index,
            line_index,
        } => file
            .hunks
            .get(hunk_index)
            .and_then(|hunk| hunk.lines.get(line_index))
            .map_or_else(
                || {
                    div()
                        .id(("git-review-wrapped-missing-row", index))
                        .min_h(px(GIT_DIFF_ROW_HEIGHT))
                        .bg(Palette::surface_muted())
                        .into_any_element()
                },
                |line| render_git_diff_line_wrapped(line, index, font_family),
            ),
        GitReviewRenderRow::TruncationNotice { shown, total } => div()
            .id(("git-review-wrapped-truncation-row", index))
            .flex()
            .items_center()
            .w_full()
            .min_h(px(24.0))
            .px_3()
            .py_1()
            .border_y_1()
            .border_color(Palette::warning())
            .bg(Palette::surface_muted())
            .font_family(font_family)
            .text_size(px(10.0))
            .text_color(Palette::warning())
            .child(format!("Showing {shown} of {total} diff lines"))
            .into_any_element(),
        GitReviewRenderRow::SplitLine { .. } => div().into_any_element(),
    }
}

fn render_git_diff_line_wrapped(
    line: &DiffLine,
    index: usize,
    font_family: SharedString,
) -> AnyElement {
    let (prefix, background, foreground) = match line.kind {
        DiffLineKind::Addition => (
            "+",
            rgba_opacity_local(Palette::success(), 0.12),
            Palette::success(),
        ),
        DiffLineKind::Removal => (
            "−",
            rgba_opacity_local(Palette::danger(), 0.12),
            Palette::danger(),
        ),
        DiffLineKind::Context => (" ", Palette::background(), Palette::muted()),
        DiffLineKind::Meta => ("·", Palette::surface_muted(), Palette::faint()),
    };
    let mut cursor = 0usize;
    let mut text_segments = Vec::<AnyElement>::new();
    for span in &line.changed_spans {
        if span.start < cursor
            || span.start > span.end
            || span.end > line.text.len()
            || !line.text.is_char_boundary(span.start)
            || !line.text.is_char_boundary(span.end)
        {
            continue;
        }
        if span.start > cursor {
            text_segments.push(
                div()
                    .text_color(foreground)
                    .child(line.text[cursor..span.start].to_owned())
                    .into_any_element(),
            );
        }
        text_segments.push(
            div()
                .rounded_sm()
                .bg(rgba_opacity_local(foreground, 0.25))
                .text_color(Palette::foreground())
                .child(line.text[span.start..span.end].to_owned())
                .into_any_element(),
        );
        cursor = span.end;
    }
    if cursor < line.text.len() {
        text_segments.push(
            div()
                .text_color(foreground)
                .child(line.text[cursor..].to_owned())
                .into_any_element(),
        );
    }
    if text_segments.is_empty() {
        text_segments.push(
            div()
                .text_color(foreground)
                .child(line.text.clone())
                .into_any_element(),
        );
    }

    div()
        .id(("git-review-wrapped-line", index))
        .flex()
        .items_start()
        .w_full()
        .min_h(px(GIT_DIFF_ROW_HEIGHT))
        .py_1()
        .bg(background)
        .font_family(font_family)
        .text_size(px(10.5))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .w(px(46.0))
                .min_h(px(GIT_DIFF_ROW_HEIGHT))
                .flex_shrink_0()
                .pr_2()
                .pt_1()
                .border_r_1()
                .border_color(Palette::border())
                .text_size(px(9.0))
                .text_color(Palette::faint())
                .child(
                    line.old_line
                        .map_or_else(String::new, |value| value.to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .w(px(46.0))
                .min_h(px(GIT_DIFF_ROW_HEIGHT))
                .flex_shrink_0()
                .pr_2()
                .pt_1()
                .border_r_1()
                .border_color(Palette::border())
                .text_size(px(9.0))
                .text_color(Palette::faint())
                .child(
                    line.new_line
                        .map_or_else(String::new, |value| value.to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(22.0))
                .min_h(px(GIT_DIFF_ROW_HEIGHT))
                .flex_shrink_0()
                .pt_1()
                .text_color(foreground)
                .child(prefix),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .min_w_0()
                .flex_1()
                .px_2()
                .children(text_segments),
        )
        .into_any_element()
}

fn render_git_review_row(
    file: &GitFileDiff,
    row: GitReviewRenderRow,
    index: usize,
    font_family: SharedString,
) -> AnyElement {
    match row {
        GitReviewRenderRow::HunkHeader(header) => div()
            .id(("git-review-hunk-row", index))
            .flex()
            .items_center()
            .w_full()
            .h(px(GIT_DIFF_ROW_HEIGHT))
            .min_h(px(GIT_DIFF_ROW_HEIGHT))
            .max_h(px(GIT_DIFF_ROW_HEIGHT))
            .px_3()
            .border_y_1()
            .border_color(Palette::border())
            .bg(Palette::surface_muted())
            .font_family(font_family)
            .text_size(px(10.0))
            .text_color(Palette::accent())
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(header.to_string())
            .into_any_element(),
        GitReviewRenderRow::Line {
            hunk_index,
            line_index,
        } => file
            .hunks
            .get(hunk_index)
            .and_then(|hunk| hunk.lines.get(line_index))
            .map_or_else(
                || {
                    div()
                        .id(("git-review-missing-row", index))
                        .h(px(GIT_DIFF_ROW_HEIGHT))
                        .min_h(px(GIT_DIFF_ROW_HEIGHT))
                        .max_h(px(GIT_DIFF_ROW_HEIGHT))
                        .bg(Palette::surface_muted())
                        .into_any_element()
                },
                |line| render_git_diff_line(line, index, font_family).into_any_element(),
            ),
        GitReviewRenderRow::SplitLine {
            hunk_index,
            left_line_index,
            right_line_index,
        } => {
            let hunk = file.hunks.get(hunk_index);
            let left = left_line_index
                .and_then(|line_index| hunk.and_then(|hunk| hunk.lines.get(line_index)));
            let right = right_line_index
                .and_then(|line_index| hunk.and_then(|hunk| hunk.lines.get(line_index)));
            render_git_split_line(left, right, index, font_family).into_any_element()
        }
        GitReviewRenderRow::TruncationNotice { shown, total } => div()
            .id(("git-review-truncation-row", index))
            .flex()
            .items_center()
            .w_full()
            .h(px(GIT_DIFF_ROW_HEIGHT))
            .min_h(px(GIT_DIFF_ROW_HEIGHT))
            .max_h(px(GIT_DIFF_ROW_HEIGHT))
            .px_3()
            .border_y_1()
            .border_color(Palette::warning())
            .bg(Palette::surface_muted())
            .font_family(font_family)
            .text_size(px(10.0))
            .text_color(Palette::warning())
            .child(format!("Showing {shown} of {total} diff lines"))
            .into_any_element(),
    }
}

fn render_git_split_line(
    left: Option<&DiffLine>,
    right: Option<&DiffLine>,
    index: usize,
    font_family: SharedString,
) -> impl IntoElement {
    div()
        .id(("git-review-split-line", index))
        .flex()
        .w_full()
        .min_w(px(1100.0))
        .h(px(GIT_DIFF_ROW_HEIGHT))
        .min_h(px(GIT_DIFF_ROW_HEIGHT))
        .max_h(px(GIT_DIFF_ROW_HEIGHT))
        .font_family(font_family.clone())
        .text_size(px(10.5))
        .child(render_git_split_cell(left, true, font_family.clone()))
        .child(render_git_split_cell(right, false, font_family))
}

fn render_git_split_cell(
    line: Option<&DiffLine>,
    left: bool,
    font_family: SharedString,
) -> AnyElement {
    let Some(line) = line else {
        return div()
            .flex()
            .flex_1()
            .h_full()
            .border_r_1()
            .border_color(Palette::border())
            .bg(Palette::surface_muted())
            .into_any_element();
    };
    let (prefix, background, foreground, line_number) = match line.kind {
        DiffLineKind::Removal => (
            "−",
            rgba_opacity_local(Palette::danger(), 0.12),
            Palette::danger(),
            line.old_line,
        ),
        DiffLineKind::Addition => (
            "+",
            rgba_opacity_local(Palette::success(), 0.12),
            Palette::success(),
            line.new_line,
        ),
        DiffLineKind::Context => (
            " ",
            Palette::background(),
            Palette::muted(),
            if left { line.old_line } else { line.new_line },
        ),
        DiffLineKind::Meta => (
            "·",
            Palette::surface_muted(),
            Palette::faint(),
            if left { line.old_line } else { line.new_line },
        ),
    };
    let mut cursor = 0usize;
    let mut text_segments = Vec::<AnyElement>::new();
    for span in &line.changed_spans {
        if span.start < cursor
            || span.start > span.end
            || span.end > line.text.len()
            || !line.text.is_char_boundary(span.start)
            || !line.text.is_char_boundary(span.end)
        {
            continue;
        }
        if cursor < span.start {
            text_segments.push(
                div()
                    .whitespace_nowrap()
                    .text_color(foreground)
                    .child(line.text[cursor..span.start].to_owned())
                    .into_any_element(),
            );
        }
        text_segments.push(
            div()
                .whitespace_nowrap()
                .rounded_sm()
                .bg(rgba_opacity_local(foreground, 0.25))
                .text_color(Palette::foreground())
                .child(line.text[span.start..span.end].to_owned())
                .into_any_element(),
        );
        cursor = span.end;
    }
    if cursor < line.text.len() {
        text_segments.push(
            div()
                .whitespace_nowrap()
                .text_color(foreground)
                .child(line.text[cursor..].to_owned())
                .into_any_element(),
        );
    }
    if text_segments.is_empty() {
        text_segments.push(
            div()
                .whitespace_nowrap()
                .text_color(foreground)
                .child(line.text.clone())
                .into_any_element(),
        );
    }
    div()
        .flex()
        .flex_1()
        .h_full()
        .min_w(px(550.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .border_r_1()
        .border_color(Palette::border())
        .bg(background)
        .font_family(font_family)
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .w(px(54.0))
                .h_full()
                .flex_shrink_0()
                .pr_2()
                .bg(rgba_opacity_local(background, 0.88))
                .text_color(Palette::faint())
                .child(line_number.map_or_else(String::new, |value| value.to_string())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(22.0))
                .h_full()
                .flex_shrink_0()
                .text_color(foreground)
                .child(prefix),
        )
        .child(
            div()
                .flex()
                .items_center()
                .h_full()
                .min_w_0()
                .whitespace_nowrap()
                .text_color(foreground)
                .children(text_segments),
        )
        .into_any_element()
}

fn render_git_diff_line(
    line: &DiffLine,
    index: usize,
    font_family: SharedString,
) -> impl IntoElement {
    let (prefix, background, foreground) = match line.kind {
        DiffLineKind::Addition => (
            "+",
            rgba_opacity_local(Palette::success(), 0.12),
            Palette::success(),
        ),
        DiffLineKind::Removal => (
            "−",
            rgba_opacity_local(Palette::danger(), 0.12),
            Palette::danger(),
        ),
        DiffLineKind::Context => (" ", Palette::background(), Palette::muted()),
        DiffLineKind::Meta => ("·", Palette::surface_muted(), Palette::faint()),
    };
    let mut cursor = 0usize;
    let mut text_segments = Vec::<AnyElement>::new();
    for span in &line.changed_spans {
        if span.start < cursor
            || span.start > span.end
            || span.end > line.text.len()
            || !line.text.is_char_boundary(span.start)
            || !line.text.is_char_boundary(span.end)
        {
            continue;
        }
        if span.start > cursor {
            text_segments.push(
                div()
                    .text_color(foreground)
                    .child(line.text[cursor..span.start].to_owned())
                    .into_any_element(),
            );
        }
        text_segments.push(
            div()
                .rounded_sm()
                .bg(rgba_opacity_local(foreground, 0.25))
                .text_color(Palette::foreground())
                .child(line.text[span.start..span.end].to_owned())
                .into_any_element(),
        );
        cursor = span.end;
    }
    if cursor < line.text.len() {
        text_segments.push(
            div()
                .text_color(foreground)
                .child(line.text[cursor..].to_owned())
                .into_any_element(),
        );
    }
    if text_segments.is_empty() {
        text_segments.push(
            div()
                .text_color(foreground)
                .child(line.text.clone())
                .into_any_element(),
        );
    }

    div()
        .id(("git-review-line", index))
        .flex()
        .w_full()
        .h(px(GIT_DIFF_ROW_HEIGHT))
        .min_h(px(GIT_DIFF_ROW_HEIGHT))
        .max_h(px(GIT_DIFF_ROW_HEIGHT))
        .overflow_hidden()
        .bg(background)
        .font_family(font_family)
        .text_size(px(10.5))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .w(px(46.0))
                .flex_shrink_0()
                .pr_2()
                .border_r_1()
                .border_color(Palette::border())
                .text_size(px(9.0))
                .text_color(Palette::faint())
                .child(
                    line.old_line
                        .map(|line| line.to_string())
                        .unwrap_or_default(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .w(px(46.0))
                .flex_shrink_0()
                .pr_2()
                .border_r_1()
                .border_color(Palette::border())
                .text_size(px(9.0))
                .text_color(Palette::faint())
                .child(
                    line.new_line
                        .map(|line| line.to_string())
                        .unwrap_or_default(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(22.0))
                .flex_shrink_0()
                .text_color(foreground)
                .child(prefix),
        )
        .child(
            div()
                .flex()
                .items_center()
                .min_w_0()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .px_2()
                .children(text_segments),
        )
}

fn rgba_opacity_local(mut color: gpui::Rgba, opacity: f32) -> gpui::Rgba {
    color.a *= opacity.clamp(0.0, 1.0);
    color
}

fn uniform_list_max_offset(handle: &UniformListScrollHandle) -> gpui::Size<Pixels> {
    handle.0.borrow().base_handle.max_offset()
}

fn move_picker_selection_by_wheel<T: PickerItem>(
    picker: &mut PickerState<T>,
    delta_y: Pixels,
) -> bool {
    if delta_y == px(0.0) || picker.ranked.is_empty() {
        return false;
    }

    let current = picker.selected_index().unwrap_or(0);
    let visual_down = delta_y < px(0.0);
    // History is painted newest-at-bottom while every other picker follows ranked order.
    // Wheel navigation is clamped rather than cyclic so a trackpad resting at an edge does
    // not unexpectedly jump from newest to oldest (or first to last).
    let storage_forward = if picker.kind == OverlayKind::History {
        !visual_down
    } else {
        visual_down
    };
    let next = if storage_forward {
        current.saturating_add(1).min(picker.ranked.len() - 1)
    } else {
        current.saturating_sub(1)
    };
    if next == current {
        return false;
    }
    picker.selected_id = Some(picker.ranked[next].item.stable_id());
    true
}

fn clamp_pixels(value: Pixels, minimum: Pixels, maximum: Pixels) -> Pixels {
    if value < minimum {
        minimum
    } else if value > maximum {
        maximum
    } else {
        value
    }
}

fn pixels_max(left: Pixels, right: Pixels) -> Pixels {
    if left > right { left } else { right }
}

fn pixels_min(left: Pixels, right: Pixels) -> Pixels {
    if left < right { left } else { right }
}

fn prompt_history_matches(
    commands_newest_first: impl IntoIterator<Item = String>,
    prefix: &str,
) -> Vec<String> {
    let mut seen = HashSet::new();
    commands_newest_first
        .into_iter()
        .filter(|command| {
            !command.is_empty()
                && command != prefix
                && command.starts_with(prefix)
                && seen.insert(command.clone())
        })
        .collect()
}

fn history_draft_command(command: &str) -> String {
    // History is editor content, not a display label. Preserve explicit line
    // boundaries and indentation so recalling a script never changes its shell
    // semantics. Only platform line endings and terminal record separators at the
    // outer edges are normalized.
    command
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_matches('\n')
        .to_owned()
}

fn history_display_command(command: &str) -> String {
    history_draft_command(command)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ↵ ")
}

fn overlay_badge_colors(tone: OverlayBadgeTone) -> (gpui::Rgba, gpui::Rgba) {
    match tone {
        OverlayBadgeTone::Neutral => (Palette::surface_muted(), Palette::faint()),
        OverlayBadgeTone::Bash => (Palette::accent_soft(), Palette::foreground()),
        OverlayBadgeTone::Zsh => (Palette::block_tint(), Palette::success()),
    }
}

fn render_shell_command_preview(command: String, font_family: SharedString) -> impl IntoElement {
    let mut spans = analyze_shell(&command).spans;
    spans.sort_by_key(|span| (span.range.start, span.range.end));
    let mut cursor = 0usize;
    let mut segments = Vec::new();
    for span in spans {
        if span.range.start < cursor
            || span.range.start > span.range.end
            || span.range.end > command.len()
            || !command.is_char_boundary(span.range.start)
            || !command.is_char_boundary(span.range.end)
        {
            continue;
        }
        if span.range.start > cursor {
            segments.push((
                command[cursor..span.range.start].to_owned(),
                Palette::foreground(),
            ));
        }
        let color = match span.kind {
            SyntaxKind::Command | SyntaxKind::AliasOrFunction => Palette::success(),
            SyntaxKind::Option | SyntaxKind::GitRef => Palette::accent(),
            SyntaxKind::String | SyntaxKind::Escape => Palette::warning(),
            SyntaxKind::Variable | SyntaxKind::CommandSubstitution => Palette::accent(),
            SyntaxKind::Pipe | SyntaxKind::Operator | SyntaxKind::Redirection => Palette::warning(),
            SyntaxKind::Comment => Palette::faint(),
            SyntaxKind::ParseError => Palette::danger(),
            SyntaxKind::ExistingPath => Palette::success(),
            SyntaxKind::Argument | SyntaxKind::Glob => Palette::foreground(),
        };
        segments.push((command[span.range.start..span.range.end].to_owned(), color));
        cursor = span.range.end;
    }
    if cursor < command.len() {
        segments.push((command[cursor..].to_owned(), Palette::foreground()));
    }
    if segments.is_empty() {
        segments.push((command, Palette::foreground()));
    }

    div()
        .flex()
        .items_center()
        .min_w_0()
        .font_family(font_family)
        .children(
            segments
                .into_iter()
                .map(|(text, color)| div().text_color(color).child(text)),
        )
}

fn history_item(entry: HistoryEntry) -> OverlayItem {
    let secondary = format!(
        "{} · {} · {} ms · {}×",
        entry.cwd.as_ref().map_or_else(
            || "unknown CWD".to_owned(),
            |path| path.display().to_string(),
        ),
        entry
            .git_branch
            .clone()
            .unwrap_or_else(|| "no branch".to_owned()),
        entry.duration_ms.unwrap_or_default(),
        entry.repeated_count,
    );
    OverlayItem {
        id: entry.id.to_string(),
        primary: history_display_command(&entry.command),
        secondary,
        badge: entry
            .exit_code
            .map_or_else(|| "Nexus".to_owned(), |code| format!("Nexus · exit {code}")),
        badge_tone: OverlayBadgeTone::Neutral,
        payload: OverlayPayload::History(entry),
    }
}

fn shell_history_item(entry: ShellHistoryEntry) -> OverlayItem {
    let source = entry.source;
    let badge_tone = match source {
        ShellHistorySource::Bash => OverlayBadgeTone::Bash,
        ShellHistorySource::Zsh => OverlayBadgeTone::Zsh,
    };
    let file_name = entry
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("shell history");
    OverlayItem {
        id: format!(
            "shell:{}:{}:{}",
            source.label(),
            entry.path.display(),
            entry.line_number
        ),
        primary: history_display_command(&entry.command),
        secondary: format!("{} · line {}", file_name, entry.line_number),
        badge: format!("{} · L{}", source.label(), entry.line_number),
        badge_tone,
        payload: OverlayPayload::ShellHistory(entry),
    }
}

fn completion_item(candidate: CompletionCandidate) -> OverlayItem {
    let badge = format!("{:?}", candidate.source);
    OverlayItem {
        id: candidate.candidate_id.to_string(),
        primary: candidate.display_text.to_string(),
        secondary: candidate
            .description
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        badge,
        badge_tone: OverlayBadgeTone::Neutral,
        payload: OverlayPayload::Completion(candidate),
    }
}

fn directory_navigation_item(path: PathBuf, label: &str, badge: &str) -> OverlayItem {
    OverlayItem {
        id: format!("cwd:{}", path.display()),
        primary: label.to_owned(),
        secondary: path.display().to_string(),
        badge: badge.to_owned(),
        badge_tone: OverlayBadgeTone::Neutral,
        payload: OverlayPayload::DirectoryNavigation(path),
    }
}

fn file_item(candidate: FileCandidate, replacement: ByteRange, token_raw: &str) -> OverlayItem {
    let badge = if candidate.is_directory {
        "directory"
    } else {
        "file"
    };
    OverlayItem {
        id: candidate.absolute_path.display().to_string(),
        primary: candidate.display_text.clone(),
        secondary: candidate.absolute_path.display().to_string(),
        badge: badge.to_owned(),
        badge_tone: OverlayBadgeTone::Neutral,
        payload: OverlayPayload::File {
            candidate,
            replacement,
            token_raw: token_raw.to_owned(),
        },
    }
}

fn choose_local_skill_paths(directories: bool) -> Result<Vec<PathBuf>, String> {
    #[cfg(target_os = "macos")]
    {
        let chooser = if directories {
            "choose folder with prompt \"Select a folder for the mini-app\""
        } else {
            "choose file with prompt \"Select files for the mini-app\" with multiple selections allowed"
        };
        let normalize = if directories {
            "set chosenItems to {chosen}"
        } else {
            "set chosenItems to chosen"
        };
        let script = format!(
            "set chosen to {chooser}\n{normalize}\nset outputText to \"\"\nrepeat with selectedItem in chosenItems\nset outputText to outputText & POSIX path of selectedItem & linefeed\nend repeat\nreturn outputText"
        );
        let output = std::process::Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(script)
            .output()
            .map_err(|error| format!("could not launch the macOS file picker: {error}"))?;
        if !output.status.success() {
            return Ok(Vec::new());
        }
        return Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect());
    }

    #[cfg(target_os = "linux")]
    {
        let mut command = std::process::Command::new("zenity");
        command.arg("--file-selection");
        if directories {
            command.arg("--directory");
        } else {
            command.arg("--multiple").arg("--separator=\n");
        }
        let output = command
            .output()
            .map_err(|error| format!("could not launch zenity: {error}"))?;
        if !output.status.success() {
            return Ok(Vec::new());
        }
        return Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect());
    }

    #[cfg(target_os = "windows")]
    {
        let script = if directories {
            "Add-Type -AssemblyName System.Windows.Forms; $d=New-Object System.Windows.Forms.FolderBrowserDialog; if($d.ShowDialog() -eq 'OK'){ $d.SelectedPath }"
        } else {
            "Add-Type -AssemblyName System.Windows.Forms; $d=New-Object System.Windows.Forms.OpenFileDialog; $d.Multiselect=$true; if($d.ShowDialog() -eq 'OK'){ $d.FileNames -join [Environment]::NewLine }"
        };
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .map_err(|error| format!("could not launch the Windows file picker: {error}"))?;
        if !output.status.success() {
            return Ok(Vec::new());
        }
        return Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect());
    }

    #[allow(unreachable_code)]
    Err("native file picking is not implemented for this platform; drag paths into the form instead".to_owned())
}

fn workspace_search_item(found: WorkspaceSearchMatch) -> OverlayItem {
    let location = match (found.line, found.column) {
        (Some(line), Some(column)) => format!("{line}:{column}"),
        (Some(line), None) => line.to_string(),
        _ => "path".to_owned(),
    };
    let source = match found.source {
        nexus_workspace_search::SearchResultSource::PathWalk => "path",
        nexus_workspace_search::SearchResultSource::Ripgrep => "rg",
        nexus_workspace_search::SearchResultSource::RustFallback => "scan",
    };
    let preview = found.preview.trim().to_owned();
    OverlayItem {
        id: workspace_search_path_key(&found.relative_path),
        primary: found.relative_path.display().to_string(),
        secondary: if preview.is_empty() {
            location.clone()
        } else {
            format!("{location} · {preview}")
        },
        badge: source.to_owned(),
        badge_tone: OverlayBadgeTone::Neutral,
        payload: OverlayPayload::WorkspaceSearch(found),
    }
}

fn workspace_search_path_key(path: &Path) -> String {
    format!("workspace-search:{}", path.display())
}

fn is_overlay_enter_artifact(previous: &str, current: &str) -> bool {
    if current.len() != previous.len().saturating_add(1) {
        return false;
    }
    current
        .bytes()
        .enumerate()
        .filter(|(_, byte)| *byte == b'\n')
        .any(|(index, _)| {
            previous.as_bytes().get(..index) == Some(&current.as_bytes()[..index])
                && previous.as_bytes().get(index..) == Some(&current.as_bytes()[index + 1..])
        })
}

#[derive(Clone, Debug)]
struct NextCommandOutputExcerpt {
    text: String,
    truncated: bool,
}

fn next_command_user_block_source(source: CommandSource) -> bool {
    matches!(
        source,
        CommandSource::Typed
            | CommandSource::History
            | CommandSource::Completion
            | CommandSource::FilePicker
            | CommandSource::Suggestion
            | CommandSource::Rerun
            | CommandSource::Paste
    )
}

fn next_command_output_excerpt(block: &BlockRecord, max_bytes: usize) -> NextCommandOutputExcerpt {
    if max_bytes == 0 || block.output.is_empty() {
        return NextCommandOutputExcerpt {
            text: String::new(),
            truncated: block.effective_output_total_lines() > 0,
        };
    }

    // Context building deliberately samples only bounded head/tail windows. It must never call
    // BlockRecord::plain_output() for a huge transcript because next-command prediction is a
    // semantic side service, not a reason to materialize the virtualized terminal history.
    let retained = block.output.as_ref();
    let head_len = retained.len().min(NEXT_COMMAND_OUTPUT_TOP_LINES);
    let remaining = retained.len().saturating_sub(head_len);
    let tail_len = remaining.min(NEXT_COMMAND_OUTPUT_BOTTOM_LINES);
    let tail_start = retained.len().saturating_sub(tail_len);
    let omitted_between = tail_start > head_len;
    let mut raw = String::new();
    for line in retained.iter().take(head_len) {
        if !raw.is_empty() {
            raw.push('\n');
        }
        raw.push_str(&line.plain_text());
    }
    if omitted_between {
        if !raw.is_empty() {
            raw.push('\n');
        }
        raw.push_str("[... output omitted ...]");
    }
    for line in retained.iter().skip(tail_start) {
        if !raw.is_empty() {
            raw.push('\n');
        }
        raw.push_str(&line.plain_text());
    }

    let sanitized = sanitize_context_fragment(&raw, max_bytes);
    NextCommandOutputExcerpt {
        text: sanitized.text,
        truncated: omitted_between
            || sanitized.truncated
            || block.flags.output_truncated_before
            || block.flags.output_truncated_after
            || block.effective_output_total_lines() > retained.len(),
    }
}

fn next_command_remote_history_context(
    history_result: &HistoryTransitionResult,
    max_command_bytes: usize,
    remote: bool,
) -> Vec<nexus_history::HistoryTransition> {
    let mut transitions = history_result
        .transitions
        .iter()
        .take(MAX_CONTEXTUAL_HISTORY_EXAMPLES)
        .cloned()
        .collect::<Vec<_>>();
    for transition in &mut transitions {
        for entry in &mut transition.previous {
            sanitize_next_command_remote_history_entry(entry, max_command_bytes, remote);
        }
        sanitize_next_command_remote_history_entry(
            &mut transition.anchor,
            max_command_bytes,
            remote,
        );
        sanitize_next_command_remote_history_entry(&mut transition.next, max_command_bytes, remote);
    }
    transitions
}

fn sanitize_next_command_remote_history_entry(
    entry: &mut nexus_history::HistoryTransitionEntry,
    max_command_bytes: usize,
    remote: bool,
) {
    entry.command = sanitize_context_fragment(&entry.command, max_command_bytes).text;
    // Normalized text is useful to the local scorer, but a future provider needs only the
    // bounded command plus contextual metadata. Do not duplicate user content.
    entry.normalized_command.clear();
    entry.session_id = None;
    entry.tab_lineage_id = None;
    entry.block_id = None;
    entry.project_workspace_id = None;
    entry.session_template_id = None;
    if remote {
        // Remote host/user identity is intentionally not part of the provider preview.
        entry.git_root = None;
    }
}

fn shell_diagnostics_enabled(overlay_kind: Option<OverlayKind>, text: &str) -> bool {
    !is_internal_command_draft(text)
        && !matches!(
            overlay_kind,
            Some(
                OverlayKind::History
                    | OverlayKind::WorkspaceSearch
                    | OverlayKind::Commands
                    | OverlayKind::Skills
            )
        )
}

fn skill_gui_arguments(
    summary: &SkillSummary,
    paths: &[PathBuf],
    scalar_arguments: Vec<String>,
) -> Result<Vec<String>, String> {
    if summary.arguments.is_empty() {
        return Ok(paths
            .iter()
            .map(|path| path.display().to_string())
            .chain(scalar_arguments)
            .collect());
    }

    let mut arguments = Vec::new();
    let mut path_cursor = 0usize;
    let mut scalar_cursor = 0usize;

    for declaration in summary.arguments.iter() {
        let path_argument = matches!(
            declaration.kind,
            SkillArgumentType::Path | SkillArgumentType::File | SkillArgumentType::Directory
        );
        if path_argument {
            if declaration.multiple {
                let remaining = &paths[path_cursor..];
                if remaining.is_empty() {
                    if let Some(default) = declaration.default.as_ref() {
                        arguments.push(default.clone());
                    } else if declaration.required {
                        return Err(format!(
                            "{} requires one or more values for {}",
                            summary.name, declaration.name
                        ));
                    }
                }
                for path in remaining {
                    validate_gui_path_argument(summary, declaration, path)?;
                    arguments.push(path.display().to_string());
                }
                path_cursor = paths.len();
                continue;
            }

            if let Some(path) = paths.get(path_cursor) {
                validate_gui_path_argument(summary, declaration, path)?;
                arguments.push(path.display().to_string());
                path_cursor += 1;
            } else if let Some(default) = declaration.default.as_ref() {
                arguments.push(default.clone());
            } else if declaration.required {
                return Err(format!(
                    "{} requires a value for {}",
                    summary.name, declaration.name
                ));
            } else if scalar_cursor < scalar_arguments.len() {
                return Err(format!(
                    "Add a path for optional argument {} before supplying later positional arguments",
                    declaration.name
                ));
            }
            continue;
        }

        if declaration.multiple {
            let remaining = &scalar_arguments[scalar_cursor..];
            if remaining.is_empty() {
                if declaration.required {
                    return Err(format!(
                        "{} requires one or more values for {}",
                        summary.name, declaration.name
                    ));
                }
            } else {
                arguments.extend(remaining.iter().cloned());
                scalar_cursor = scalar_arguments.len();
            }
            continue;
        }

        if let Some(value) = scalar_arguments.get(scalar_cursor) {
            arguments.push(value.clone());
            scalar_cursor += 1;
        } else if let Some(default) = declaration.default.as_ref() {
            arguments.push(default.clone());
        } else if declaration.required {
            return Err(format!(
                "{} requires a value for {}",
                summary.name, declaration.name
            ));
        } else if path_cursor < paths.len() {
            return Err(format!(
                "Supply optional argument {} before adding later path arguments",
                declaration.name
            ));
        }
    }

    if path_cursor < paths.len() {
        return Err(format!(
            "{} accepts fewer path arguments than the {} selected paths",
            summary.name,
            paths.len()
        ));
    }
    if scalar_cursor < scalar_arguments.len() {
        return Err(format!(
            "{} accepts fewer non-file arguments than the {} supplied values",
            summary.name,
            scalar_arguments.len()
        ));
    }
    Ok(arguments)
}

fn validate_gui_path_argument(
    summary: &SkillSummary,
    declaration: &nexus_skills::SkillArgument,
    path: &Path,
) -> Result<(), String> {
    let matches_kind = match declaration.kind {
        SkillArgumentType::File => path.is_file(),
        SkillArgumentType::Directory => path.is_dir(),
        SkillArgumentType::Path => path.exists(),
        SkillArgumentType::String
        | SkillArgumentType::Integer
        | SkillArgumentType::Boolean
        | SkillArgumentType::Enum => false,
    };
    if matches_kind {
        Ok(())
    } else {
        Err(format!(
            "{} argument {} does not accept {}",
            summary.name,
            declaration.name,
            path.display()
        ))
    }
}

fn build_workspace_search_preview(
    root: &Path,
    relative_path: &Path,
    query: &str,
    matches: &[WorkspaceSearchMatch],
    context_lines: u32,
    max_file_bytes: u64,
) -> Result<WorkspaceSearchPreview, String> {
    let canonical_root = fs::canonicalize(root)
        .map_err(|error| format!("Could not resolve search root {}: {error}", root.display()))?;
    let candidate = canonical_root.join(relative_path);
    let canonical_target = fs::canonicalize(&candidate).map_err(|error| {
        format!(
            "Could not resolve search result {}: {error}",
            relative_path.display()
        )
    })?;
    if !canonical_target.starts_with(&canonical_root) {
        return Err(format!(
            "Search result resolves outside the workspace: {}",
            relative_path.display()
        ));
    }
    let metadata = fs::metadata(&canonical_target).map_err(|error| {
        format!(
            "Could not inspect search result {}: {error}",
            relative_path.display()
        )
    })?;
    if metadata.is_dir() {
        return Ok(WorkspaceSearchPreview {
            relative_path: relative_path.to_path_buf(),
            is_directory: true,
            matched_by_path: true,
            hunks: Vec::new(),
            warning: None,
        });
    }
    if !metadata.is_file() {
        return Err(format!(
            "Search result is not a regular file: {}",
            relative_path.display()
        ));
    }
    let matched_by_path = matches.iter().all(|entry| entry.line.is_none());
    if matched_by_path {
        return Ok(WorkspaceSearchPreview {
            relative_path: relative_path.to_path_buf(),
            is_directory: false,
            matched_by_path: true,
            hunks: Vec::new(),
            warning: None,
        });
    }
    if metadata.len() > max_file_bytes {
        return Ok(WorkspaceSearchPreview {
            relative_path: relative_path.to_path_buf(),
            is_directory: false,
            matched_by_path: false,
            hunks: Vec::new(),
            warning: Some(format!(
                "Preview skipped because the file is {} bytes; the configured limit is {} bytes.",
                metadata.len(),
                max_file_bytes
            )),
        });
    }
    let bytes = fs::read(&canonical_target).map_err(|error| {
        format!(
            "Could not read search result {}: {error}",
            relative_path.display()
        )
    })?;
    if bytes.iter().take(8 * 1024).any(|byte| *byte == 0) {
        return Ok(WorkspaceSearchPreview {
            relative_path: relative_path.to_path_buf(),
            is_directory: false,
            matched_by_path: false,
            hunks: Vec::new(),
            warning: Some("Binary content is not rendered in Search Review.".to_owned()),
        });
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        format!(
            "Search result is not valid UTF-8 and cannot be previewed: {}",
            relative_path.display()
        )
    })?;
    let source_lines = text.lines().collect::<Vec<_>>();
    let mut matched_lines = matches
        .iter()
        .filter_map(|entry| entry.line)
        .filter(|line| *line > 0 && (*line as usize) <= source_lines.len())
        .collect::<Vec<_>>();
    matched_lines.sort_unstable();
    matched_lines.dedup();
    let no_valid_content_lines = matched_lines.is_empty();
    if no_valid_content_lines {
        return Ok(WorkspaceSearchPreview {
            relative_path: relative_path.to_path_buf(),
            is_directory: false,
            matched_by_path: true,
            hunks: Vec::new(),
            warning: None,
        });
    }

    let last_line = source_lines.len().min(u32::MAX as usize) as u32;
    let mut ranges = matched_lines
        .iter()
        .map(|line| {
            (
                line.saturating_sub(context_lines).max(1),
                line.saturating_add(context_lines).min(last_line),
            )
        })
        .collect::<Vec<_>>();
    ranges.sort_unstable();
    let mut merged_ranges = Vec::<(u32, u32)>::new();
    for (start, end) in ranges {
        if let Some((_, previous_end)) = merged_ranges.last_mut()
            && start <= previous_end.saturating_add(1)
        {
            *previous_end = (*previous_end).max(end);
        } else {
            merged_ranges.push((start, end));
        }
    }

    let mut hunks = Vec::with_capacity(merged_ranges.len());
    for (start_line, end_line) in merged_ranges {
        let mut lines = Vec::with_capacity((end_line - start_line + 1) as usize);
        for line_number in start_line..=end_line {
            let line_text = source_lines[(line_number - 1) as usize].to_owned();
            let mut match_ranges = matches
                .iter()
                .filter(|entry| entry.line == Some(line_number))
                .filter_map(|entry| {
                    let start = entry.match_start?;
                    let end = entry.match_end?;
                    (start <= end
                        && end <= line_text.len()
                        && line_text.is_char_boundary(start)
                        && line_text.is_char_boundary(end))
                    .then_some(ByteRange::new(start, end))
                })
                .collect::<Vec<_>>();
            if match_ranges.is_empty() && !query.is_empty() {
                match_ranges.extend(
                    line_text
                        .match_indices(query)
                        .map(|(start, found)| ByteRange::new(start, start + found.len())),
                );
            }
            match_ranges.sort_by_key(|range| (range.start, range.end));
            match_ranges.dedup_by_key(|range| (range.start, range.end));
            lines.push(WorkspaceSearchPreviewLine {
                line_number,
                text: line_text,
                match_ranges,
            });
        }
        hunks.push(WorkspaceSearchPreviewHunk {
            start_line,
            end_line,
            lines,
        });
    }

    Ok(WorkspaceSearchPreview {
        relative_path: relative_path.to_path_buf(),
        is_directory: false,
        matched_by_path: false,
        hunks,
        warning: None,
    })
}

fn brief_status(message: &str) -> String {
    let first_line = message.lines().next().unwrap_or_default().trim();
    if first_line.chars().count() <= 96 {
        return first_line.to_owned();
    }
    let prefix = first_line.chars().take(93).collect::<String>();
    format!("{prefix}…")
}

fn internal_command_item(command: InternalCommandSummary) -> OverlayItem {
    OverlayItem {
        id: command.name.to_owned(),
        primary: command.name.to_owned(),
        secondary: command.description.to_owned(),
        badge: "internal".to_owned(),
        badge_tone: OverlayBadgeTone::Neutral,
        payload: OverlayPayload::InternalCommand(command),
    }
}

fn internal_command_query(draft: &str) -> Option<String> {
    if !draft.starts_with('/') || draft.chars().any(char::is_whitespace) || draft[1..].contains('/')
    {
        return None;
    }
    Some(draft.trim_start_matches('/').to_owned())
}

fn is_internal_command_draft(draft: &str) -> bool {
    let token = draft.split_whitespace().next().unwrap_or_default();
    token.starts_with('/')
        && !token[1..].contains('/')
        && token[1..]
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

fn known_internal_command(draft: &str) -> bool {
    let token = draft.split_whitespace().next().unwrap_or_default();
    INTERNAL_COMMANDS
        .iter()
        .any(|command| command.name == token)
        || matches!(
            token,
            "/skills" | "/skill-dev" | "/skill-dev-init" | "/skill-dev-hash"
        )
}

fn skill_item(summary: SkillSummary) -> OverlayItem {
    let badge = match (
        summary.minimum_argument_count,
        summary.maximum_argument_count,
    ) {
        (0, None) => "0+ args".to_owned(),
        (minimum, None) => format!("{minimum}+ args"),
        (1, Some(1)) => "1 arg".to_owned(),
        (minimum, Some(maximum)) if minimum == maximum => format!("{maximum} args"),
        (minimum, Some(maximum)) => format!("{minimum}–{maximum} args"),
    };
    let validation = if summary.error_count > 0 {
        format!(" · {} validation errors", summary.error_count)
    } else if summary.warning_count > 0 {
        format!(" · {} warnings", summary.warning_count)
    } else {
        String::new()
    };
    let required = if summary.minimum_argument_count == 0 {
        String::new()
    } else {
        format!(" · {} required", summary.minimum_argument_count)
    };
    let package_kind = match summary.kind {
        PackageKind::MiniApp => "Mini-app",
        PackageKind::AgentSkill => "AI skill",
    };
    OverlayItem {
        id: summary.id.clone(),
        primary: summary.name.clone(),
        secondary: format!(
            "{package_kind} · v{} · {}{required}{validation}",
            summary.version, summary.description
        ),
        badge,
        badge_tone: if summary.runnable {
            OverlayBadgeTone::Bash
        } else {
            OverlayBadgeTone::Neutral
        },
        payload: OverlayPayload::Skill(summary),
    }
}

fn skill_query(draft: &str) -> String {
    draft
        .strip_prefix("/skill")
        .unwrap_or(draft)
        .trim_start()
        .to_owned()
}

fn utf16_range_to_byte_range(value: &str, start: usize, end: usize) -> Option<ByteRange> {
    fn offset(value: &str, target: usize) -> Option<usize> {
        if target == 0 {
            return Some(0);
        }
        let mut units = 0usize;
        for (byte, character) in value.char_indices() {
            if units == target {
                return Some(byte);
            }
            units = units.saturating_add(character.len_utf16());
            if units > target {
                return None;
            }
        }
        (units == target).then_some(value.len())
    }
    let start = offset(value, start)?;
    let end = offset(value, end)?;
    Some(ByteRange::new(start.min(end), start.max(end)))
}

fn semantic_debug_preview(value: &str, sensitive: bool) -> String {
    if sensitive {
        return format!("<redacted:{} bytes>", value.len());
    }
    const MAX_CHARS: usize = 160;
    let mut preview = value.chars().take(MAX_CHARS).collect::<String>();
    if value.chars().count() > MAX_CHARS {
        preview.push('…');
    }
    preview
        .replace('\r', "\\r")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

fn semantic_debug_range(text: &str, range: ByteRange, sensitive: bool) -> String {
    if sensitive {
        return format!("<redacted:{}..{}>", range.start, range.end);
    }
    text.get(range.start..range.end).map_or_else(
        || format!("<invalid-range:{}..{}>", range.start, range.end),
        |fragment| semantic_debug_preview(fragment, false),
    )
}

fn likely_sensitive_draft(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "--password",
        "--passwd",
        "--token",
        "--api-key",
        "--api_key",
        "authorization:",
        "bearer ",
        "private key",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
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

fn typed_directory_prefix(value: &str) -> &str {
    value
        .rfind(std::path::MAIN_SEPARATOR)
        .map_or("", |index| &value[..=index])
}

fn file_name_query(value: &str) -> String {
    Path::new(strip_matching_quotes(value))
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn single_line_text_width(
    text: &str,
    font_family: SharedString,
    font_size: f32,
    window: &mut Window,
) -> Pixels {
    if text.is_empty() {
        return px(0.0);
    }
    debug_assert!(!text.contains('\n'));
    let text: SharedString = text.to_owned().into();
    let run = TextRun {
        len: text.len(),
        font: font(font_family),
        color: window.text_style().color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(font_size), &[run], None)
        .width
}

impl PaneView {
    fn render_interactive_output_line(
        &self,
        id: impl Into<gpui::ElementId>,
        block: &BlockRecord,
        line_key: usize,
        line: &StyledLine,
        search: Option<&str>,
        font_family: SharedString,
        semantic_enrichment: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = line.plain_text();
        let line_start = line_key.saturating_mul(1_000_000);
        let transcript_line = TranscriptLine {
            end: line_start.saturating_add(text.len()),
            text,
            start: line_start,
            kind: TranscriptLineKind::Output,
            styled: None,
        };
        let matched = search.is_some_and(|query| {
            !query.is_empty()
                && transcript_line
                    .text
                    .to_lowercase()
                    .contains(&query.to_lowercase())
        });
        self.render_interactive_transcript_line(
            id,
            block,
            &transcript_line,
            Some(line),
            None,
            font_family,
            matched,
            semantic_enrichment,
            cx,
        )
    }

    fn render_interactive_transcript_line(
        &self,
        id: impl Into<gpui::ElementId>,
        block: &BlockRecord,
        line: &TranscriptLine,
        styled_override: Option<&StyledLine>,
        selection: Option<&std::ops::Range<usize>>,
        font_family: SharedString,
        matched: bool,
        semantic_enrichment: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ranges = terminal_hard_wrap_ranges(&line.text, self.terminal_wrap_columns());
        let source_styled = styled_override.or(line.styled.as_ref());
        let mut rows = Vec::with_capacity(ranges.len());
        for (row_index, range) in ranges.into_iter().enumerate() {
            let Some(text) = line.text.get(range.clone()) else {
                continue;
            };
            let row_line = TranscriptLine {
                text: text.to_owned(),
                start: line.start.saturating_add(range.start),
                end: line.start.saturating_add(range.end),
                kind: line.kind,
                styled: None,
            };
            let row_styled =
                source_styled.and_then(|styled| styled_line_slice(styled, range.clone()));
            rows.push(self.render_interactive_transcript_row(
                SharedString::from(format!(
                    "terminal-row-{}-{}-{row_index}",
                    block.id, line.start
                )),
                block,
                &row_line,
                row_styled.as_ref(),
                selection,
                font_family.clone(),
                matched,
                semantic_enrichment,
                cx,
            ));
        }
        div()
            .id(id)
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .children(rows)
            .into_any_element()
    }

    fn render_interactive_transcript_row(
        &self,
        id: impl Into<gpui::ElementId>,
        block: &BlockRecord,
        line: &TranscriptLine,
        styled_override: Option<&StyledLine>,
        selection: Option<&std::ops::Range<usize>>,
        font_family: SharedString,
        matched: bool,
        semantic_enrichment: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = selection.and_then(|range| transcript_line_selection_range(line, range));
        let targets = if semantic_enrichment && line.kind == TranscriptLineKind::Output {
            output_targets_for_line(line, styled_override)
        } else {
            Vec::new()
        };
        let mut breaks = vec![0, line.text.len()];
        if let Some(selected) = &selected {
            breaks.extend([selected.start, selected.end]);
        }
        for target in &targets {
            breaks.extend([target.range.start, target.range.end]);
        }
        let ip_ranges = if semantic_enrichment && line.kind == TranscriptLineKind::Output {
            ipv4_ranges(&line.text)
        } else {
            Vec::new()
        };
        for range in &ip_ranges {
            breaks.extend([range.start, range.end]);
        }
        let syntax_mode = self
            .block_syntax_modes
            .get(&block.id)
            .copied()
            .unwrap_or_default();
        let syntax_ranges = if line.kind == TranscriptLineKind::Output {
            syntax_highlight_ranges(&line.text, syntax_mode)
        } else {
            Vec::new()
        };
        for range in &syntax_ranges {
            breaks.extend([range.range.start, range.range.end]);
        }
        if let Some(styled) = styled_override.or(line.styled.as_ref()) {
            let mut offset = 0usize;
            for run in &styled.runs {
                offset = offset.saturating_add(run.text.len());
                breaks.push(offset.min(line.text.len()));
            }
        }
        breaks.sort_unstable();
        breaks.dedup();

        let activation_context = self.output_activation_context(block);
        let children = breaks
            .windows(2)
            .filter_map(|pair| {
                let start = pair[0];
                let end = pair[1];
                if start >= end {
                    return None;
                }
                let text = line.text.get(start..end)?.to_owned();
                let is_selected = selected
                    .as_ref()
                    .is_some_and(|range| start < range.end && end > range.start);
                let target = (!is_selected)
                    .then(|| {
                        targets
                            .iter()
                            .find(|target| start >= target.range.start && end <= target.range.end)
                    })
                    .flatten()
                    .cloned();
                let is_ip_address = line.kind == TranscriptLineKind::Output
                    && ip_ranges
                        .iter()
                        .any(|range| start >= range.start && end <= range.end);
                let style = transcript_segment_style(line, styled_override, start);
                let syntax_tone = syntax_ranges
                    .iter()
                    .find(|range| start >= range.range.start && end <= range.range.end)
                    .map(|range| range.tone);
                let syntax_color = syntax_tone.map(syntax_tone_color);
                let segment_bold = style.bold || syntax_tone == Some(SyntaxTone::Keyword);
                let color = if is_ip_address {
                    Palette::ip_address()
                } else if style.inverse {
                    style.background.map_or(Palette::background(), domain_color)
                } else if let Some(syntax_color) = syntax_color {
                    syntax_color
                } else {
                    style.foreground.map(domain_color).unwrap_or_else(|| {
                        if line.kind == TranscriptLineKind::Command {
                            Palette::success()
                        } else {
                            Palette::muted()
                        }
                    })
                };
                let background = if style.inverse {
                    style
                        .foreground
                        .map(domain_color)
                        .or(Some(Palette::foreground()))
                } else {
                    style.background.map(domain_color)
                };
                if let Some(target) = target {
                    let key = OutputTargetKey {
                        block_id: block.id,
                        line_start: line.start,
                        target_start: target.range.start,
                        target_end: target.range.end,
                    };
                    let hovered = self.hovered_output_target.as_ref() == Some(&key);
                    let hover_key = key.clone();
                    let hover_target = target.clone();
                    let click_target = target.clone();
                    let click_context = activation_context.clone();
                    let menu_target = target.clone();
                    let menu_context = activation_context.clone();
                    let target_block_id = block.id;
                    Some(
                        div()
                            .id(SharedString::from(format!(
                                "output-target-{}-{}-{}-{}",
                                block.id, line.start, target.range.start, target.range.end
                            )))
                            .text_color(if hovered { Palette::accent() } else { color })
                            .when(segment_bold, |this| this.font_weight(FontWeight::BOLD))
                            .when(style.faint, |this| this.opacity(0.68))
                            .when_some(background, |this, background| this.bg(background))
                            .when(hovered, |this| {
                                this.cursor_pointer()
                                    .border_b_1()
                                    .border_color(Palette::accent())
                            })
                            .child(text)
                            .on_mouse_move(cx.listener(
                                move |this, event: &MouseMoveEvent, _, cx| {
                                    if event.modifiers.platform && !event.dragging() {
                                        if this.hovered_output_target.as_ref() != Some(&hover_key) {
                                            this.hovered_output_target = Some(hover_key.clone());
                                            this.status_message =
                                                Some(output_target_hint(&hover_target));
                                            cx.notify();
                                        }
                                    } else if this.hovered_output_target.as_ref()
                                        == Some(&hover_key)
                                    {
                                        this.hovered_output_target = None;
                                        cx.notify();
                                    }
                                },
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    if event.modifiers.platform && this.timeline_selection.is_none()
                                    {
                                        cx.stop_propagation();
                                        this.activate_output_target(
                                            click_target.clone(),
                                            click_context.clone(),
                                            cx,
                                        );
                                    }
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.prepare_block_context_selection(target_block_id);
                                    this.open_block_menu = Some(BlockMenuState {
                                        block_id: target_block_id,
                                        anchor: event.position,
                                        output_target: Some(OutputTargetMenu {
                                            candidate: menu_target.clone(),
                                            context: menu_context.clone(),
                                        }),
                                    });
                                    cx.notify();
                                }),
                            )
                            .into_any_element(),
                    )
                } else if is_selected {
                    Some(
                        div()
                            .bg(Palette::accent())
                            .text_color(Palette::background())
                            .child(text)
                            .into_any_element(),
                    )
                } else {
                    Some(
                        div()
                            .text_color(color)
                            .when(segment_bold, |this| this.font_weight(FontWeight::BOLD))
                            .when(style.faint, |this| this.opacity(0.68))
                            .when_some(background, |this, background| this.bg(background))
                            .child(text)
                            .on_mouse_move(cx.listener(|this, _, _, cx| {
                                if this.hovered_output_target.take().is_some() {
                                    cx.notify();
                                }
                            }))
                            .into_any_element(),
                    )
                }
            })
            .collect::<Vec<_>>();

        div()
            .id(id)
            .flex()
            .items_start()
            .w_full()
            .min_w_0()
            .min_h(px(
                self.config.terminal.font_size * self.config.terminal.line_height
            ))
            .font_family(font_family)
            .text_size(px(self.config.terminal.font_size))
            .line_height(px(
                self.config.terminal.font_size * self.config.terminal.line_height
            ))
            .when(matched, |this| this.bg(Palette::accent_soft()))
            .children(children)
            .into_any_element()
    }

    fn output_activation_context(&self, block: &BlockRecord) -> OutputActivationContext {
        let remote_host = match &self.snapshot.pane_kind {
            PaneKind::Ssh { host_id, .. } => uuid::Uuid::parse_str(host_id)
                .ok()
                .map(nexus_ssh::SshHostId),
            PaneKind::LocalShell => None,
        };
        OutputActivationContext {
            cwd: block.cwd_before.clone(),
            remote_host,
        }
    }

    fn activate_output_target(
        &mut self,
        target: OutputTargetCandidate,
        context: OutputActivationContext,
        cx: &mut Context<Self>,
    ) {
        let result = match target.kind {
            OutputTargetKind::Uri(uri) => open_uri_with_system(&uri),
            OutputTargetKind::Path { path, line, column } => {
                if let Some(host_id) = context.remote_host {
                    resolve_remote_output_path(&path, context.cwd.as_deref())
                        .and_then(|path| {
                            nexus_ssh::RemotePath::new(path).map_err(|error| error.to_string())
                        })
                        .and_then(|path| {
                            self.services
                                .ssh
                                .start_remote_edit(host_id, path)
                                .map(|_| ())
                                .map_err(|error| error.to_string())
                        })
                } else {
                    resolve_local_output_path(&path, context.cwd.as_deref())
                        .ok_or_else(|| "The output path could not be resolved".to_owned())
                        .and_then(|path| open_target_local(&path, TargetLocation { line, column }))
                }
            }
        };
        self.status_message = Some(match result {
            Ok(()) => "Opening output target".to_owned(),
            Err(error) => error,
        });
        self.hovered_output_target = None;
        cx.notify();
    }
}

fn output_targets_for_line(
    line: &TranscriptLine,
    styled_override: Option<&StyledLine>,
) -> Vec<OutputTargetCandidate> {
    let mut targets = Vec::new();
    if let Some(styled) = styled_override.or(line.styled.as_ref()) {
        let mut offset = 0usize;
        for run in &styled.runs {
            if let Some(uri) = run.hyperlink.as_deref()
                && let Some(target) = exact_uri_target(&run.text, uri, offset)
            {
                targets.push(target);
            }
            offset = offset.saturating_add(run.text.len());
        }
    }
    for candidate in extract_output_targets(&line.text) {
        if targets.iter().all(|target| {
            target.range.end <= candidate.range.start || candidate.range.end <= target.range.start
        }) {
            targets.push(candidate);
        }
    }
    targets.sort_by_key(|target| (target.range.start, target.range.end));
    targets
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SyntaxTone {
    Keyword,
    String,
    Comment,
    Number,
}

#[derive(Clone, Debug)]
struct SyntaxHighlightRange {
    range: std::ops::Range<usize>,
    tone: SyntaxTone,
}

fn syntax_highlight_ranges(text: &str, mode: BlockSyntaxMode) -> Vec<SyntaxHighlightRange> {
    if mode == BlockSyntaxMode::Text || text.len() > 16 * 1024 {
        return Vec::new();
    }
    let keywords: &[&str] = match mode {
        BlockSyntaxMode::Text => &[],
        BlockSyntaxMode::Bash => &[
            "case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function", "if",
            "in", "local", "readonly", "then", "until", "while",
        ],
        BlockSyntaxMode::Python => &[
            "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
            "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import",
            "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return",
            "True", "try", "while", "with", "yield",
        ],
    };
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'#' {
            ranges.push(SyntaxHighlightRange {
                range: index..bytes.len(),
                tone: SyntaxTone::Comment,
            });
            break;
        }
        if byte == b'\'' || byte == b'"' {
            let quote = byte;
            let start = index;
            index += 1;
            while index < bytes.len() {
                if bytes[index] == b'\\' {
                    index = (index + 2).min(bytes.len());
                    continue;
                }
                let current = bytes[index];
                index += 1;
                if current == quote {
                    break;
                }
            }
            ranges.push(SyntaxHighlightRange {
                range: start..index,
                tone: SyntaxTone::String,
            });
            continue;
        }
        if byte.is_ascii_digit() {
            let start = index;
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_digit() || matches!(bytes[index], b'.' | b'_'))
            {
                index += 1;
            }
            ranges.push(SyntaxHighlightRange {
                range: start..index,
                tone: SyntaxTone::Number,
            });
            continue;
        }
        if byte.is_ascii_alphabetic() || byte == b'_' {
            let start = index;
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            if text
                .get(start..index)
                .is_some_and(|word| keywords.contains(&word))
            {
                ranges.push(SyntaxHighlightRange {
                    range: start..index,
                    tone: SyntaxTone::Keyword,
                });
            }
            continue;
        }
        index += 1;
    }
    ranges
}

fn syntax_tone_color(tone: SyntaxTone) -> gpui::Rgba {
    match tone {
        SyntaxTone::Keyword => Palette::accent(),
        SyntaxTone::String => Palette::success(),
        SyntaxTone::Comment => Palette::faint(),
        SyntaxTone::Number => Palette::warning(),
    }
}

fn terminal_hard_wrap_ranges(text: &str, max_columns: usize) -> Vec<std::ops::Range<usize>> {
    terminal_row_geometry(text, max_columns)
        .wrap_ranges
        .as_ref()
        .to_vec()
}

fn styled_line_slice(line: &StyledLine, range: std::ops::Range<usize>) -> Option<StyledLine> {
    if range.start > range.end {
        return None;
    }
    let mut output = StyledLine {
        runs: Vec::new(),
        wrapped: true,
    };
    let mut cursor = 0usize;
    for run in &line.runs {
        let run_end = cursor.saturating_add(run.text.len());
        let start = range.start.max(cursor);
        let end = range.end.min(run_end);
        if start < end {
            let local_start = start - cursor;
            let local_end = end - cursor;
            let text = run.text.get(local_start..local_end)?.to_owned();
            output.runs.push(StyledRun {
                text,
                style: run.style,
                hyperlink: run.hyperlink.clone(),
            });
        }
        cursor = run_end;
        if cursor >= range.end {
            break;
        }
    }
    (!output.runs.is_empty() || range.is_empty()).then_some(output)
}

fn transcript_segment_style(
    line: &TranscriptLine,
    styled_override: Option<&StyledLine>,
    offset: usize,
) -> TextStyle {
    if let Some(styled) = styled_override.or(line.styled.as_ref()) {
        let mut cursor = 0usize;
        for run in &styled.runs {
            let end = cursor.saturating_add(run.text.len());
            if cursor <= offset && offset < end {
                return run.style;
            }
            cursor = end;
        }
    }
    TextStyle::default()
}

fn output_target_open_label(target: &OutputTargetCandidate) -> &'static str {
    match &target.kind {
        OutputTargetKind::Uri(_) => "Open link",
        OutputTargetKind::Path { .. } => "Open file",
    }
}

fn output_target_copy_label(target: &OutputTargetCandidate) -> &'static str {
    match &target.kind {
        OutputTargetKind::Uri(_) => "Copy link",
        OutputTargetKind::Path { .. } => "Copy path",
    }
}

fn output_target_hint(target: &OutputTargetCandidate) -> String {
    match &target.kind {
        OutputTargetKind::Uri(_) => "⌘ Click to open link".to_owned(),
        OutputTargetKind::Path { line, column, .. } => match (line, column) {
            (Some(line), Some(column)) => {
                format!("⌘ Click to open file at {line}:{column}")
            }
            (Some(line), None) => format!("⌘ Click to open file at line {line}"),
            _ => "⌘ Click to open file".to_owned(),
        },
    }
}

fn resolve_local_output_path(raw: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    let path = if let Some(rest) = raw.strip_prefix("~/") {
        std::env::var_os("HOME").map(PathBuf::from)?.join(rest)
    } else {
        PathBuf::from(raw)
    };
    Some(if path.is_absolute() {
        path
    } else {
        cwd?.join(path)
    })
}

fn resolve_remote_output_path(raw: &str, cwd: Option<&Path>) -> Result<String, String> {
    if raw.starts_with("~/") {
        return Err(
            "Remote home-relative paths need a verified absolute remote directory".to_owned(),
        );
    }
    let path = PathBuf::from(raw);
    let resolved = if path.is_absolute() {
        path
    } else {
        let cwd = cwd.ok_or_else(|| {
            "Cannot resolve remote relative path because the block CWD is unknown".to_owned()
        })?;
        cwd.join(path)
    };
    Ok(resolved.to_string_lossy().into_owned())
}

fn open_uri_with_system(uri: &str) -> Result<(), String> {
    if !nexus_intelligence::uri_scheme_allowed(uri) {
        return Err("The output link uses a blocked URI scheme".to_owned());
    }
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg(uri);
        command
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(uri);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", "", uri]);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open output link: {error}"))
}

fn block_exit_failed(status: BlockStatus, exit_code: Option<i32>) -> bool {
    matches!(status, BlockStatus::Completed) && exit_code.is_some_and(|code| code != 0)
}

fn command_token_uses_path_resolution(text: &str, range: ByteRange) -> bool {
    let Some(raw) = text.get(range.start..range.end) else {
        return false;
    };
    let raw = if raw.len() >= 2 {
        let bytes = raw.as_bytes();
        if matches!(
            (bytes[0], bytes[raw.len() - 1]),
            (b'\'', b'\'') | (b'"', b'"')
        ) {
            &raw[1..raw.len() - 1]
        } else {
            raw
        }
    } else {
        raw
    };
    raw.contains('/') || raw.starts_with('~')
}

fn semantic_input_spans(
    text: &str,
    generation: u64,
    snapshot: &SemanticDecorationSnapshot,
    command_decorations: &[CommandDecoration],
    path_decorations: &[PathDecoration],
) -> Vec<InputSemanticSpan> {
    if snapshot.generation != generation || snapshot.text.as_ref() != text {
        return Vec::new();
    }

    let mut spans = snapshot.spans.clone();
    for decoration in path_decorations {
        let command_path_position = command_decorations.iter().any(|command| {
            command.range == decoration.range
                && command_token_uses_path_resolution(text, command.range)
        });
        let kind = if command_path_position {
            match decoration.state {
                PathValidationState::ExistingExecutable => Some(InputSemanticKind::CommandExact),
                PathValidationState::ExistingFile
                | PathValidationState::ExistingDirectory
                | PathValidationState::BrokenSymlink
                | PathValidationState::PermissionDenied
                | PathValidationState::NotFound => Some(InputSemanticKind::CommandMissing),
                PathValidationState::ExistingSymlink
                | PathValidationState::TimedOut
                | PathValidationState::Unknown => None,
            }
        } else if matches!(
            decoration.state,
            PathValidationState::ExistingFile
                | PathValidationState::ExistingDirectory
                | PathValidationState::ExistingExecutable
                | PathValidationState::ExistingSymlink
        ) {
            Some(InputSemanticKind::ExistingPath)
        } else {
            None
        };

        if let Some(kind) = kind {
            spans.retain(|span| span.range != decoration.range);
            spans.push(InputSemanticSpan {
                range: decoration.range,
                kind,
            });
        }
    }

    spans.retain(|span| {
        span.kind != InputSemanticKind::PlainText
            && span.range.start < span.range.end
            && text.get(span.range.start..span.range.end).is_some()
    });
    spans.sort_by(|left, right| {
        left.range
            .start
            .cmp(&right.range.start)
            .then(left.range.end.cmp(&right.range.end))
            .then(left.kind.cmp(&right.kind))
    });
    spans
}

fn semantic_input_highlights(
    spans: &[InputSemanticSpan],
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    spans
        .iter()
        .filter_map(|span| {
            let color = match span.kind {
                InputSemanticKind::CommandExact | InputSemanticKind::CommandPrefix => {
                    Palette::semantic_command_valid()
                }
                InputSemanticKind::CommandMissing => Palette::semantic_command_invalid(),
                InputSemanticKind::Subcommand => Palette::semantic_subcommand(),
                InputSemanticKind::ExistingPath => Palette::semantic_existing_path(),
                InputSemanticKind::PlainText => return None,
            };
            Some((span.range.start..span.range.end, color.into()))
        })
        .collect()
}

const fn semantic_color_role(kind: InputSemanticKind) -> &'static str {
    match kind {
        InputSemanticKind::CommandExact | InputSemanticKind::CommandPrefix => "command-valid",
        InputSemanticKind::CommandMissing => "command-invalid",
        InputSemanticKind::Subcommand => "subcommand",
        InputSemanticKind::ExistingPath => "existing-path",
        InputSemanticKind::PlainText => "neutral",
    }
}

#[cfg(test)]
fn composer_validation_color(
    text: &str,
    commands: &[CommandDecoration],
    paths: &[PathDecoration],
) -> gpui::Rgba {
    if let Some(command) = commands
        .iter()
        .find(|decoration| command_decoration_is_direct(text, decoration))
    {
        return match command.state {
            CommandValidityState::KnownExecutable
            | CommandValidityState::ExistingExecutablePath
            | CommandValidityState::KnownBuiltin
            | CommandValidityState::KnownAlias
            | CommandValidityState::KnownFunction
            | CommandValidityState::KnownPrefix => Palette::success(),
            CommandValidityState::Missing
            | CommandValidityState::NotExecutablePath
            | CommandValidityState::PermissionDenied => Palette::danger(),
            CommandValidityState::Unknown | CommandValidityState::Dynamic => Palette::foreground(),
        };
    }
    if paths.iter().any(|decoration| {
        matches!(
            decoration.state,
            PathValidationState::ExistingFile
                | PathValidationState::ExistingDirectory
                | PathValidationState::ExistingExecutable
                | PathValidationState::ExistingSymlink
        )
    }) {
        return Palette::success();
    }
    composer_input_color(text)
}

#[cfg(test)]
fn composer_input_color(text: &str) -> gpui::Rgba {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return Palette::foreground();
    }
    let analysis = analyze_shell(text);
    if analysis.incomplete {
        return Palette::warning();
    }
    match analysis.spans.first().map(|span| span.kind) {
        Some(SyntaxKind::Comment) => Palette::faint(),
        Some(SyntaxKind::ParseError) => Palette::danger(),
        Some(SyntaxKind::Command | SyntaxKind::AliasOrFunction) => Palette::foreground(),
        _ => Palette::foreground(),
    }
}

fn remove_inserted_newline_before_cursor(value: &str, cursor: Position) -> String {
    let cursor_byte = position_to_byte(value, cursor.line as usize, cursor.character as usize);
    let Some(index) = cursor_byte
        .checked_sub(1)
        .filter(|index| value.as_bytes().get(*index) == Some(&b'\n'))
    else {
        return value.to_owned();
    };
    let mut repaired = value.to_owned();
    repaired.remove(index);
    repaired
}

#[cfg(test)]
fn snapshot_has_meaningful_activity(
    previous: &ProjectionSnapshot,
    current: &ProjectionSnapshot,
) -> bool {
    let status_needs_attention = |status| {
        matches!(
            status,
            BlockStatus::Completed
                | BlockStatus::Cancelled
                | BlockStatus::Interrupted
                | BlockStatus::FailedToSubmit
        )
    };
    let disconnected = previous.status != current.status
        && matches!(
            current.status,
            SessionStatus::Exited | SessionStatus::Disconnected | SessionStatus::Failed
        );
    if disconnected {
        return true;
    }

    current.blocks.iter().rev().take(16).any(|block| {
        let Some(previous_block) = previous.blocks.iter().find(|item| item.id == block.id) else {
            return !block.output.is_empty() || status_needs_attention(block.status);
        };
        if block.effective_output_total_lines() != previous_block.effective_output_total_lines()
            || block.output_start_line != previous_block.output_start_line
        {
            return true;
        }
        let previous_tail = previous_block.output.last().map(StyledLine::plain_text);
        let current_tail = block.output.last().map(StyledLine::plain_text);
        if previous_tail != current_tail {
            return true;
        }
        previous_block.status != block.status && status_needs_attention(block.status)
    })
}

fn shell_operand_is_structural(value: &str) -> bool {
    value.chars().next().is_some_and(|character| {
        character.is_ascii_digit() || matches!(character, '-' | '~' | '$' | '\'' | '"')
    }) || value
        .chars()
        .any(|character| matches!(character, '/' | '\\' | '.' | ':' | '@' | '='))
}

fn composer_word_range(text: &str, byte_offset: usize) -> Option<std::ops::Range<usize>> {
    if text.is_empty() {
        return None;
    }
    let probe = byte_offset.min(text.len().saturating_sub(1));
    UnicodeSegmentation::split_word_bound_indices(text).find_map(|(start, segment)| {
        let end = start.saturating_add(segment.len());
        if start <= probe
            && probe < end
            && segment
                .chars()
                .any(|character| character.is_alphanumeric() || character == '_')
        {
            Some(start..end)
        } else {
            None
        }
    })
}

fn input_cursor_byte(input: &InputState) -> usize {
    let value = input.value();
    let position = input.cursor_position();
    position_to_byte(&value, position.line as usize, position.character as usize)
}

fn position_to_byte(value: &str, line: usize, character: usize) -> usize {
    let mut line_start = 0usize;
    for (current_line, segment) in value.split_inclusive('\n').enumerate() {
        if current_line == line {
            let content = segment.strip_suffix('\n').unwrap_or(segment);
            return line_start
                + content
                    .char_indices()
                    .map(|(offset, _)| offset)
                    .nth(character)
                    .unwrap_or(content.len());
        }
        line_start += segment.len();
    }
    value.len()
}

fn clear_input(input: &Entity<InputState>, window: &mut Window, cx: &mut gpui::App) {
    input.update(cx, |input, cx| input.set_value(String::new(), window, cx));
}

fn set_input_value(
    input: &mut InputState,
    value: &str,
    window: &mut Window,
    cx: &mut Context<InputState>,
) {
    set_input_value_with_cursor(input, value, value.len(), window, cx);
}

fn set_input_value_with_cursor(
    input: &mut InputState,
    value: &str,
    cursor_byte: usize,
    window: &mut Window,
    cx: &mut Context<InputState>,
) {
    input.set_value(value.to_owned(), window, cx);
    input.nexus_reconcile_auto_grow_rows(cx);
    let cursor_byte = floor_char_boundary(value, cursor_byte.min(value.len()));
    input.set_cursor_position(
        byte_offset_to_input_position(value, cursor_byte),
        window,
        cx,
    );
}

fn apply_range(buffer: &str, range: ByteRange, replacement: &str) -> Option<String> {
    if range.start > range.end
        || range.end > buffer.len()
        || !buffer.is_char_boundary(range.start)
        || !buffer.is_char_boundary(range.end)
    {
        return None;
    }
    let mut value = String::with_capacity(buffer.len() + replacement.len());
    value.push_str(&buffer[..range.start]);
    value.push_str(replacement);
    value.push_str(&buffer[range.end..]);
    Some(value)
}

fn action_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .rounded_md()
        .px_2()
        .py_1()
        .text_size(px(10.0))
        .text_color(Palette::muted())
        .hover(|this| {
            this.bg(Palette::surface_raised())
                .text_color(Palette::foreground())
        })
        .child(label.into())
        .on_click(listener)
}

fn interrupt_action_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .rounded_md()
        .px_2()
        .py_1()
        .text_size(px(10.0))
        .text_color(Palette::danger())
        .opacity(0.82)
        .hover(|this| {
            this.bg(Palette::danger_soft())
                .text_color(Palette::danger())
                .opacity(1.0)
        })
        .child(label.into())
        .on_click(listener)
}

fn funnel_icon(color: gpui::Rgba) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .w(px(14.0))
        .h(px(14.0))
        .child(div().w(px(12.0)).h(px(2.0)).rounded_sm().bg(color))
        .child(
            div()
                .mt(px(1.0))
                .w(px(8.0))
                .h(px(2.0))
                .rounded_sm()
                .bg(color),
        )
        .child(
            div()
                .mt(px(1.0))
                .w(px(4.0))
                .h(px(5.0))
                .rounded_sm()
                .bg(color),
        )
}

fn private_action_button(
    id: impl Into<gpui::ElementId>,
    active: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .rounded_md()
        .px_2()
        .py_1()
        .text_size(px(10.0))
        .text_color(if active {
            Palette::foreground()
        } else {
            Palette::muted()
        })
        .when(active, |this| this.bg(Palette::private_surface()))
        .hover(|this| {
            this.bg(if active {
                Palette::private_surface()
            } else {
                Palette::surface_raised()
            })
            .text_color(Palette::foreground())
        })
        .child(if active { "Private on" } else { "Private" })
        .on_click(listener)
}

fn block_menu_action(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w_full()
        .cursor_pointer()
        .rounded_md()
        .px_3()
        .py_2()
        .text_size(px(10.5))
        .text_color(Palette::foreground())
        .hover(|this| this.bg(Palette::surface()))
        .child(label)
        .on_click(listener)
}

fn chip(icon: &'static str, value: impl Into<String>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(rgba_opacity_local(Palette::border(), 0.20))
        .bg(rgba_opacity_local(Palette::surface_muted(), 0.55))
        .px_2()
        .py_1()
        .text_size(px(10.0))
        .text_color(Palette::muted())
        .child(icon)
        .child(value.into())
}

fn ellipsize_middle_text(value: &str, max_chars: usize) -> String {
    let characters = value.chars().collect::<Vec<_>>();
    if characters.len() <= max_chars || max_chars < 5 {
        return value.to_owned();
    }
    let retained = max_chars.saturating_sub(1);
    let head = retained.div_ceil(2);
    let tail = retained / 2;
    let prefix = characters[..head].iter().collect::<String>();
    let suffix = characters[characters.len() - tail..]
        .iter()
        .collect::<String>();
    format!("{prefix}…{suffix}")
}

fn cwd_chip(
    value: String,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id("cwd-browser-chip")
        .flex()
        .items_center()
        .min_w_0()
        .max_w(px(340.0))
        .overflow_hidden()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(rgba_opacity_local(Palette::pastel_teal(), 0.18))
        .bg(rgba_opacity_local(Palette::surface_muted(), 0.45))
        .px_2()
        .py_1()
        .cursor_pointer()
        .text_size(px(10.0))
        .text_color(rgba_opacity_local(Palette::pastel_teal(), 0.72))
        .hover(|this| this.bg(Palette::surface_raised()))
        .child(div().flex_shrink_0().child("▣"))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(value),
        )
        .on_click(listener)
}

fn tinted_chip(
    icon: &'static str,
    value: impl Into<String>,
    color: gpui::Rgba,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(rgba_opacity_local(color, 0.18))
        .bg(rgba_opacity_local(Palette::surface_muted(), 0.45))
        .px_2()
        .py_1()
        .text_size(px(10.0))
        .text_color(rgba_opacity_local(color, 0.72))
        .child(icon)
        .child(value.into())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GitChangesBadge {
    Clean,
    Dirty {
        files: u32,
        additions: u32,
        deletions: u32,
    },
}

fn git_changes_badge(git: &GitContext) -> Option<GitChangesBadge> {
    git.branch.as_deref()?;
    if git.is_clean() {
        Some(GitChangesBadge::Clean)
    } else {
        Some(GitChangesBadge::Dirty {
            files: git.changed_files,
            additions: git.added_lines,
            deletions: git.deleted_lines,
        })
    }
}

fn git_changes_chip(
    id: impl Into<gpui::ElementId>,
    badge: GitChangesBadge,
    enabled: bool,
    listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let chip = div()
        .id(id)
        .flex()
        .items_center()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(if enabled {
            rgba_opacity_local(Palette::accent(), 0.24)
        } else {
            rgba_opacity_local(Palette::border(), 0.18)
        })
        .bg(rgba_opacity_local(Palette::surface_muted(), 0.45))
        .px_2()
        .py_1()
        .text_size(px(10.0))
        .child(
            div()
                .text_color(rgba_opacity_local(Palette::muted(), 0.62))
                .child("▱"),
        );
    let chip = match badge {
        GitChangesBadge::Clean => chip.child(
            div()
                .text_color(rgba_opacity_local(Palette::muted(), 0.62))
                .child("±0"),
        ),
        GitChangesBadge::Dirty {
            files,
            additions,
            deletions,
        } => chip
            .child(
                div()
                    .text_color(rgba_opacity_local(Palette::muted(), 0.62))
                    .child(files.to_string()),
            )
            .child(
                div()
                    .text_color(rgba_opacity_local(Palette::muted(), 0.52))
                    .child("•"),
            )
            .child(
                div()
                    .text_color(Palette::success())
                    .child(format!("+{additions}")),
            )
            .child(
                div()
                    .text_color(Palette::danger())
                    .child(format!("-{deletions}")),
            ),
    };
    if enabled {
        chip.cursor_pointer()
            .hover(|this| this.bg(Palette::surface_raised()))
            .on_click(listener)
            .into_any_element()
    } else {
        chip.into_any_element()
    }
}

fn command_display_name(command: &str) -> Option<String> {
    let command = command.trim_start();
    let first = match command.chars().next()? {
        quote @ ('\'' | '"') => {
            let body = &command[quote.len_utf8()..];
            let end = body
                .char_indices()
                .find_map(|(index, character)| (character == quote).then_some(index))?;
            &body[..end]
        }
        _ => command.split_whitespace().next()?,
    };
    if first.is_empty() {
        return None;
    }
    std::path::Path::new(first)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(ToOwned::to_owned)
}

#[derive(Debug)]
enum BlockFilterMatcher {
    MatchAll,
    LiteralSensitive(String),
    LiteralInsensitive(String),
    Regex(Regex),
    InvalidRegex,
}

impl BlockFilterMatcher {
    fn new(query: &str, case_sensitive: bool, regex_enabled: bool) -> Self {
        if query.is_empty() {
            return Self::MatchAll;
        }
        if regex_enabled {
            return RegexBuilder::new(query)
                .case_insensitive(!case_sensitive)
                .build()
                .map_or(Self::InvalidRegex, Self::Regex);
        }
        if case_sensitive {
            Self::LiteralSensitive(query.to_owned())
        } else {
            Self::LiteralInsensitive(query.to_lowercase())
        }
    }

    fn matches(&self, text: &str) -> bool {
        match self {
            Self::MatchAll => true,
            Self::LiteralSensitive(query) => text.contains(query),
            Self::LiteralInsensitive(query) => text.to_lowercase().contains(query),
            Self::Regex(regex) => regex.is_match(text),
            // Invalid regular expressions are intentionally non-destructive: keep the
            // original block visible while the compact popover reports the invalid mode.
            Self::InvalidRegex => true,
        }
    }

    fn is_valid(&self) -> bool {
        !matches!(self, Self::InvalidRegex)
    }
}

const BLOCK_FILTER_POPOVER_WIDTH: f32 = 296.0;
const BLOCK_FILTER_CONTROL_HEIGHT: f32 = 18.0;
const BLOCK_FILTER_TEXT_SIZE: f32 = 9.0;

const TIMELINE_BLOCK_HEADER_HEIGHT: f32 = 38.0;
const TIMELINE_BLOCK_TEXT_INSET: f32 = 16.0;
const TIMELINE_TRANSCRIPT_LINE_HEIGHT: f32 = 19.0;
const TIMELINE_TRANSCRIPT_CELL_WIDTH: f32 = 7.25;
const TIMELINE_HIT_TEST_LOOKBEHIND_ITEMS: usize = 16;
const TIMELINE_HIT_TEST_LOOKAHEAD_ITEMS: usize = 128;
const TIMELINE_TEXT_DRAG_THRESHOLD_PX: f32 = 3.0;

fn timeline_text_drag_exceeded(origin: Point<Pixels>, position: Point<Pixels>) -> bool {
    let delta_x = (position.x - origin.x) / px(1.0);
    let delta_y = (position.y - origin.y) / px(1.0);
    let threshold_squared = TIMELINE_TEXT_DRAG_THRESHOLD_PX * TIMELINE_TEXT_DRAG_THRESHOLD_PX;
    delta_x.mul_add(delta_x, delta_y * delta_y) >= threshold_squared
}

fn timeline_fallback_item_range(item_count: usize, logical_item: usize) -> std::ops::Range<usize> {
    if item_count == 0 {
        return 0..0;
    }
    let anchor = logical_item.min(item_count);
    let start = if anchor >= item_count {
        item_count.saturating_sub(TIMELINE_HIT_TEST_LOOKAHEAD_ITEMS)
    } else {
        anchor
            .saturating_sub(TIMELINE_HIT_TEST_LOOKBEHIND_ITEMS)
            .min(item_count)
    };
    let end = if anchor >= item_count {
        item_count
    } else {
        anchor
            .saturating_add(TIMELINE_HIT_TEST_LOOKAHEAD_ITEMS)
            .min(item_count)
    };
    start..end.max(start)
}

fn build_timeline_transcript<'a>(
    blocks: impl IntoIterator<Item = &'a BlockRecord>,
) -> TimelineTranscript {
    let mut transcript = TimelineTranscript::default();
    for (block_index, block) in blocks.into_iter().enumerate() {
        if block_index > 0 {
            transcript.text.push_str("\n\n");
        }
        let block_start = transcript.text.len();
        let mut lines = Vec::new();
        let command_lines = block.command.split('\n').collect::<Vec<_>>();
        for (line_index, command_line) in command_lines.iter().enumerate() {
            let text = if line_index == 0 {
                format!("$ {command_line}")
            } else {
                format!("  {command_line}")
            };
            append_transcript_line(
                &mut transcript.text,
                &mut lines,
                text,
                TranscriptLineKind::Command,
                None,
            );
        }
        let command_line_count = lines.len();
        for output_line in block.output.iter() {
            append_transcript_line(
                &mut transcript.text,
                &mut lines,
                output_line.plain_text(),
                TranscriptLineKind::Output,
                None,
            );
        }
        let block_end = transcript.text.len();
        transcript.blocks.push(TranscriptBlock {
            block_id: block.id,
            start: block_start,
            end: block_end,
            command_line_count,
            lines,
        });
    }
    transcript
}

fn append_transcript_line(
    transcript: &mut String,
    lines: &mut Vec<TranscriptLine>,
    text: String,
    kind: TranscriptLineKind,
    styled: Option<StyledLine>,
) {
    if !lines.is_empty() {
        transcript.push('\n');
    }
    let start = transcript.len();
    transcript.push_str(&text);
    let end = transcript.len();
    lines.push(TranscriptLine {
        text,
        start,
        end,
        kind,
        styled,
    });
}

fn byte_offset_for_terminal_column(text: &str, target_column: usize) -> usize {
    let mut column = 0usize;
    for (byte_offset, grapheme) in text.grapheme_indices(true) {
        let width = if grapheme == "\t" {
            4 - (column % 4)
        } else {
            terminal_grapheme_cell_width(grapheme)
        };
        if column.saturating_add(width) > target_column {
            return byte_offset;
        }
        column = column.saturating_add(width);
    }
    text.len()
}

fn floor_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset = offset.saturating_sub(1);
    }
    offset
}

fn timeline_selection_range_for(
    transcript: &str,
    selection: Option<TimelineSelection>,
) -> Option<std::ops::Range<usize>> {
    let selection = selection?;
    let start = floor_char_boundary(transcript, selection.anchor.min(selection.focus));
    let end = floor_char_boundary(transcript, selection.anchor.max(selection.focus));
    (start < end || selection.select_all).then_some(start..end)
}

fn selected_timeline_block_ids_for(
    transcript: &TimelineTranscript,
    selection: &std::ops::Range<usize>,
) -> HashSet<BlockId> {
    transcript
        .blocks
        .iter()
        .filter(|block| selection.start < block.end && selection.end > block.start)
        .map(|block| block.block_id)
        .collect()
}

fn transcript_line_selection_range(
    line: &TranscriptLine,
    selection: &std::ops::Range<usize>,
) -> Option<std::ops::Range<usize>> {
    if selection.start >= line.end || selection.end <= line.start {
        return None;
    }

    let start = selection.start.max(line.start);
    let end = selection.end.min(line.end);
    if start >= end {
        return None;
    }

    let local_start = start.checked_sub(line.start)?;
    let local_end = end.checked_sub(line.start)?;
    if local_start > line.text.len() || local_end > line.text.len() {
        return None;
    }

    let local_start = floor_char_boundary(&line.text, local_start);
    let local_end = floor_char_boundary(&line.text, local_end);
    (local_start < local_end).then(|| local_start..local_end)
}

const COMPOSER_CHROME_HEIGHT: f32 = 56.0;
const COMPOSER_MIN_EDITOR_HEIGHT: f32 = 36.0;
const COMPOSER_EDITOR_VERTICAL_PADDING: f32 = 16.0;
const COMPOSER_PROMPT_COLUMN_WIDTH: f32 = 16.0;
const PATH_VALIDATION_CACHE_TTL: Duration = Duration::from_secs(2);
// Legacy cards still use an 80 px minimum plus mt_3. The virtual Warp-like path has no
// mt_3, so it reserves 32 px below the active command to keep the submitted baseline
// aligned with the one-row composer baseline instead of jumping downward after Enter.
const WARP_RUNNING_BLOCK_MIN_HEIGHT: f32 = 80.0;
const WARP_RUNNING_FOOTER_RESERVE: f32 = 32.0;
const MAX_FOREGROUND_PASTE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default)]
enum PromptHistoryNavigation {
    #[default]
    Editing,
    Browsing {
        values: Vec<String>,
        index: usize,
        draft: String,
        draft_cursor_byte: usize,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum PromptHistoryStep {
    Noop,
    Preview(String),
    RestoreDraft { value: String, cursor_byte: usize },
}

impl PromptHistoryNavigation {
    fn is_browsing(&self) -> bool {
        matches!(self, Self::Browsing { .. })
    }

    fn step(&mut self, older: bool) -> PromptHistoryStep {
        let state = std::mem::take(self);
        match state {
            Self::Editing => PromptHistoryStep::Noop,
            Self::Browsing {
                values,
                index,
                draft,
                draft_cursor_byte,
            } => {
                if older {
                    let next = (index + 1).min(values.len().saturating_sub(1));
                    let changed = next != index;
                    let value = values.get(next).cloned();
                    *self = Self::Browsing {
                        values,
                        index: next,
                        draft,
                        draft_cursor_byte,
                    };
                    if changed {
                        value.map_or(PromptHistoryStep::Noop, PromptHistoryStep::Preview)
                    } else {
                        PromptHistoryStep::Noop
                    }
                } else if index == 0 {
                    *self = Self::Editing;
                    PromptHistoryStep::RestoreDraft {
                        value: draft,
                        cursor_byte: draft_cursor_byte,
                    }
                } else {
                    let next = index - 1;
                    let value = values.get(next).cloned();
                    *self = Self::Browsing {
                        values,
                        index: next,
                        draft,
                        draft_cursor_byte,
                    };
                    value.map_or(PromptHistoryStep::Noop, PromptHistoryStep::Preview)
                }
            }
        }
    }

    fn cancel_and_restore(&mut self) -> Option<(String, usize)> {
        match std::mem::take(self) {
            Self::Editing => None,
            Self::Browsing {
                draft,
                draft_cursor_byte,
                ..
            } => Some((draft, draft_cursor_byte)),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ComposerVerticalRoute {
    Editor,
    OlderHistory,
    NewerHistory,
}

fn is_enter_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return")
}

fn is_tab_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("tab")
}

fn is_up_key(key: &str) -> bool {
    ["up", "arrowup", "arrow_up", "arrow-up"]
        .iter()
        .any(|candidate| key.eq_ignore_ascii_case(candidate))
}

fn is_down_key(key: &str) -> bool {
    ["down", "arrowdown", "arrow_down", "arrow-down"]
        .iter()
        .any(|candidate| key.eq_ignore_ascii_case(candidate))
}

fn is_left_key(key: &str) -> bool {
    ["left", "arrowleft", "arrow_left", "arrow-left"]
        .iter()
        .any(|candidate| key.eq_ignore_ascii_case(candidate))
}

fn is_right_key(key: &str) -> bool {
    ["right", "arrowright", "arrow_right", "arrow-right"]
        .iter()
        .any(|candidate| key.eq_ignore_ascii_case(candidate))
}

fn is_a_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("a")
}

fn is_c_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("c")
}

fn foreground_keystroke_bytes(keystroke: &Keystroke, modes: &TerminalModes) -> Option<Vec<u8>> {
    if let Some(bytes) = modified_terminal_key_bytes(keystroke) {
        return Some(bytes);
    }

    // gpui-terminal owns the canonical ordinary terminal mapping (text, Ctrl+A-Z,
    // Alt, navigation, F-keys). Preserve application-cursor mode for foreground
    // programs that negotiate it while they are still rendered inside a block.
    let mut mode = TermMode::empty();
    if modes.application_cursor {
        mode.insert(TermMode::APP_CURSOR);
    }

    if keystroke.modifiers.alt
        && !keystroke.modifiers.control
        && let Some(key_char) = keystroke.key_char.as_deref()
        && !key_char.is_ascii()
    {
        let mut bytes = Vec::with_capacity(1 + key_char.len());
        bytes.push(0x1b);
        bytes.extend_from_slice(key_char.as_bytes());
        return Some(bytes);
    }

    keystroke_to_bytes(keystroke, mode)
}

fn modified_terminal_key_bytes(keystroke: &Keystroke) -> Option<Vec<u8>> {
    let modifiers = keystroke.modifiers;
    if modifiers.platform || modifiers.function {
        return None;
    }
    let modifier_code = 1
        + u8::from(modifiers.shift)
        + 2 * u8::from(modifiers.alt)
        + 4 * u8::from(modifiers.control);
    if modifiers.shift
        && !modifiers.alt
        && !modifiers.control
        && keystroke.key.eq_ignore_ascii_case("tab")
    {
        return Some(b"\x1b[Z".to_vec());
    }
    if modifier_code == 1 {
        return None;
    }

    let key = keystroke.key.to_ascii_lowercase();
    let sequence = match key.as_str() {
        "up" => format!("\x1b[1;{modifier_code}A"),
        "down" => format!("\x1b[1;{modifier_code}B"),
        "right" => format!("\x1b[1;{modifier_code}C"),
        "left" => format!("\x1b[1;{modifier_code}D"),
        "home" => format!("\x1b[1;{modifier_code}H"),
        "end" => format!("\x1b[1;{modifier_code}F"),
        "insert" => format!("\x1b[2;{modifier_code}~"),
        "delete" => format!("\x1b[3;{modifier_code}~"),
        "pageup" => format!("\x1b[5;{modifier_code}~"),
        "pagedown" => format!("\x1b[6;{modifier_code}~"),
        "f1" => format!("\x1b[1;{modifier_code}P"),
        "f2" => format!("\x1b[1;{modifier_code}Q"),
        "f3" => format!("\x1b[1;{modifier_code}R"),
        "f4" => format!("\x1b[1;{modifier_code}S"),
        "f5" => format!("\x1b[15;{modifier_code}~"),
        "f6" => format!("\x1b[17;{modifier_code}~"),
        "f7" => format!("\x1b[18;{modifier_code}~"),
        "f8" => format!("\x1b[19;{modifier_code}~"),
        "f9" => format!("\x1b[20;{modifier_code}~"),
        "f10" => format!("\x1b[21;{modifier_code}~"),
        "f11" => format!("\x1b[23;{modifier_code}~"),
        "f12" => format!("\x1b[24;{modifier_code}~"),
        _ => return None,
    };
    Some(sequence.into_bytes())
}

fn normalize_foreground_paste(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\0', "")
}

fn foreground_paste_bytes(text: &str, bracketed_paste: bool) -> Vec<u8> {
    if !bracketed_paste {
        return text.as_bytes().to_vec();
    }
    let mut bytes = Vec::with_capacity(text.len() + 12);
    bytes.extend_from_slice(b"\x1b[200~");
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(b"\x1b[201~");
    bytes
}

fn is_escape_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("escape") || key.eq_ignore_ascii_case("esc")
}

fn is_backspace_key(key: &str) -> bool {
    let normalized = key
        .bytes()
        .filter(|byte| byte.is_ascii_alphanumeric())
        .map(|byte| byte.to_ascii_lowercase())
        .collect::<Vec<_>>();
    matches!(
        normalized.as_slice(),
        b"backspace" | b"delete" | b"deletebackward" | b"backwarddelete"
    )
}

fn composer_vertical_route(
    key: &str,
    cursor_visual_row: usize,
    _visual_rows: usize,
    history_browsing: bool,
) -> ComposerVerticalRoute {
    if history_browsing {
        return match key {
            "up" => ComposerVerticalRoute::OlderHistory,
            "down" => ComposerVerticalRoute::NewerHistory,
            _ => ComposerVerticalRoute::Editor,
        };
    }

    // Outside history mode the editor owns vertical movement, including internal scroll. Only
    // Up on the first *visual* row crosses the shell-history boundary. Down cannot start browsing:
    // the live draft is already newer than every history entry.
    match key {
        "up" if cursor_visual_row == 0 => ComposerVerticalRoute::OlderHistory,
        _ => ComposerVerticalRoute::Editor,
    }
}

fn inline_suggestion_is_safe(suggestion: &Suggestion, buffer: &str) -> bool {
    suggestion.replacement == ByteRange::new(0, buffer.len())
        && suggestion.full_text.starts_with(buffer)
        && suggestion.suffix.as_ref() == &suggestion.full_text[buffer.len()..]
        && !suggestion.suffix.is_empty()
        && !suggestion_full_command_is_duplicated(buffer, suggestion.suffix.as_ref())
        && !suggestion.full_text.chars().any(char::is_control)
        && !suggestion.suffix.chars().any(char::is_control)
}

fn suggestion_full_command_is_duplicated(buffer: &str, suffix: &str) -> bool {
    let buffer = buffer.trim();
    let suffix = suffix.trim();
    if buffer.len() < 5 || suffix.is_empty() {
        return false;
    }
    if suffix == buffer {
        return true;
    }
    buffer.split_whitespace().eq(suffix.split_whitespace())
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ComposerMetrics {
    editor_height: f32,
    total_height: f32,
}

fn composer_auto_grow_max_rows(font_size: f32, line_height: f32, viewport_height: f32) -> usize {
    let row_height = (font_size * line_height).max(1.0);
    let usable_editor_height = (composer_height_limit(viewport_height)
        - COMPOSER_CHROME_HEIGHT
        - COMPOSER_EDITOR_VERTICAL_PADDING)
        .max(row_height);
    (usable_editor_height / row_height).floor().max(1.0) as usize
}

fn composer_input_content_height(
    font_size: f32,
    line_height: f32,
    rows: usize,
    editor_height: f32,
) -> f32 {
    // InputState's AutoGrow TextElement paints from the top of its own bounds. Keep the Input
    // itself content-sized and let the surrounding flex row center that complete editor element.
    // This aligns text, caret and hit-testing with the separately centered prompt/ghost without
    // introducing a presentation-only paint offset that would desynchronize interaction geometry.
    let row_height = (font_size * line_height).max(1.0);
    let available_height = (editor_height - 2.0).max(row_height.min(editor_height.max(1.0)));
    (row_height * rows.max(1) as f32).min(available_height)
}

fn composer_metrics(font_size: f32, line_height: f32, rows: usize) -> ComposerMetrics {
    let row_height = font_size * line_height;
    let editor_height = (row_height * rows.max(1) as f32 + COMPOSER_EDITOR_VERTICAL_PADDING)
        .max(COMPOSER_MIN_EDITOR_HEIGHT);
    ComposerMetrics {
        editor_height,
        total_height: COMPOSER_CHROME_HEIGHT + editor_height,
    }
}

fn composer_height_limit(viewport_height: f32) -> f32 {
    // Product invariant: the complete composer never consumes more than half the pane/window.
    // The application minimum window height keeps the normal editor above its one-row minimum.
    viewport_height.max(0.0) * 0.5
}

fn composer_visible_metrics(
    font_size: f32,
    line_height: f32,
    rows: usize,
    viewport_height: f32,
) -> ComposerMetrics {
    let intrinsic = composer_metrics(font_size, line_height, rows);
    let max_total_height = composer_height_limit(viewport_height);
    let total_height = intrinsic.total_height.min(max_total_height);
    ComposerMetrics {
        editor_height: (total_height - COMPOSER_CHROME_HEIGHT).max(0.0),
        total_height,
    }
}

fn render_output_line(
    id: impl Into<gpui::ElementId>,
    line: &StyledLine,
    fallback: gpui::Rgba,
    search: Option<&str>,
    font_family: SharedString,
) -> impl IntoElement {
    let plain = line.plain_text();
    let matched = search.is_some_and(|query| {
        !query.is_empty() && plain.to_lowercase().contains(&query.to_lowercase())
    });
    let rows = terminal_hard_wrap_ranges(&plain, 112)
        .into_iter()
        .filter_map(|range| styled_line_slice(line, range))
        .map(|row| {
            div()
                .flex()
                .items_start()
                .w_full()
                .min_w_0()
                .min_h(px(12.0))
                .children(row.runs.into_iter().map(|run| {
                    let linked = run.hyperlink.is_some();
                    let foreground = if run.style.inverse {
                        run.style
                            .background
                            .map_or(Palette::background(), domain_color)
                    } else if linked {
                        Palette::accent()
                    } else {
                        run.style.foreground.map(domain_color).unwrap_or(fallback)
                    };
                    let background = if run.style.inverse {
                        run.style
                            .foreground
                            .map(domain_color)
                            .or(Some(Palette::foreground()))
                    } else {
                        run.style.background.map(domain_color)
                    };
                    div()
                        .flex_shrink_0()
                        .text_color(foreground)
                        .when(run.style.bold, |this| this.font_weight(FontWeight::BOLD))
                        .when(run.style.faint, |this| this.opacity(0.68))
                        .when(run.style.underline, |this| {
                            this.border_b_1().border_color(foreground)
                        })
                        .when_some(background, |this, background| this.bg(background))
                        .child(run.text)
                }))
        });
    div()
        .id(id)
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .font_family(font_family)
        .text_size(px(9.5))
        .line_height(px(12.0))
        .when(matched, |this| this.bg(Palette::accent_soft()))
        .children(rows)
}

#[cfg(test)]
fn command_decoration_is_direct(text: &str, decoration: &CommandDecoration) -> bool {
    let first_non_whitespace = text.len().saturating_sub(text.trim_start().len());
    decoration.range.start == first_non_whitespace
        && decoration.range.end > decoration.range.start
        && decoration.range.end <= text.len()
}

#[cfg(test)]
fn byte_range_to_input_positions(
    text: &str,
    range: ByteRange,
) -> Option<std::ops::Range<Position>> {
    if range.start > range.end || range.end > text.len() {
        return None;
    }
    if !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) {
        return None;
    }
    Some(
        byte_offset_to_input_position(text, range.start)
            ..byte_offset_to_input_position(text, range.end),
    )
}

fn byte_offset_to_input_position(text: &str, offset: usize) -> Position {
    let prefix = &text[..offset];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() as u32;
    let column = prefix
        .rsplit_once('\n')
        .map_or(prefix, |(_, tail)| tail)
        .chars()
        .count() as u32;
    Position::new(line, column)
}

fn git_context_summary(git: &GitContext, include_ahead_behind: bool) -> String {
    if !git.is_repository() {
        return "—".to_owned();
    }
    let mut parts = Vec::new();
    if git.staged > 0 {
        parts.push(format!("+{}", git.staged));
    }
    if git.modified > 0 {
        parts.push(format!("~{}", git.modified));
    }
    if git.untracked > 0 {
        parts.push(format!("?{}", git.untracked));
    }
    if git.conflicted > 0 {
        parts.push(format!("!{}", git.conflicted));
    }
    if include_ahead_behind {
        if let Some(ahead) = git.ahead.filter(|value| *value > 0) {
            parts.push(format!("↑{ahead}"));
        }
        if let Some(behind) = git.behind.filter(|value| *value > 0) {
            parts.push(format!("↓{behind}"));
        }
    }
    if git.operation != nexus_intelligence::GitOperation::None {
        parts.push(format!("{:?}", git.operation).to_lowercase());
    }
    if git.stale {
        parts.push("stale".to_owned());
    }
    if parts.is_empty() {
        "clean".to_owned()
    } else {
        parts.join(" ")
    }
}

fn format_duration(milliseconds: u64) -> String {
    if milliseconds < 1_000 {
        format!("{milliseconds} ms")
    } else if milliseconds < 60_000 {
        format!("{:.2} s", milliseconds as f64 / 1_000.0)
    } else {
        format!("{:.1} min", milliseconds as f64 / 60_000.0)
    }
}

fn running_command_status() -> &'static str {
    "Command is running… Press Ctrl+C to stop"
}

fn bootstrap_phase_for_snapshot(
    pane_kind: &PaneKind,
    status: SessionStatus,
    interaction_mode: InteractionMode,
) -> SessionBootstrapPhase {
    match status {
        SessionStatus::Failed | SessionStatus::Exited | SessionStatus::Disconnected => {
            SessionBootstrapPhase::Failed
        }
        SessionStatus::Starting => SessionBootstrapPhase::WaitingForPrompt,
        SessionStatus::Ready if !matches!(pane_kind, PaneKind::LocalShell) => {
            SessionBootstrapPhase::Ready
        }
        SessionStatus::Ready => match interaction_mode {
            InteractionMode::NativePrompt => SessionBootstrapPhase::Ready,
            InteractionMode::ClassicTerminalFallback => SessionBootstrapPhase::ClassicFallbackReady,
            InteractionMode::InlinePassthrough | InteractionMode::AlternateScreenCapture => {
                SessionBootstrapPhase::WaitingForPrompt
            }
        },
    }
}

fn stabilized_bootstrap_phase(
    current: SessionBootstrapPhase,
    next: SessionBootstrapPhase,
    user_command_submitted: bool,
) -> SessionBootstrapPhase {
    if user_command_submitted
        && matches!(current, SessionBootstrapPhase::Ready)
        && next.is_pending()
    {
        // Once a command has been accepted from a verified prompt, later
        // inline/alternate-screen snapshots belong to that command. They must not
        // reopen the bootstrap gate and replace the running surface with the
        // provisional composer.
        current
    } else {
        next
    }
}

fn inline_capture_visible_for(mode: InteractionMode, expanded: bool, pane_kind: &PaneKind) -> bool {
    matches!(mode, InteractionMode::InlinePassthrough)
        && (expanded
            || matches!(
                pane_kind,
                PaneKind::Ssh {
                    remote_mode: RemoteInteractionMode::Classic,
                    ..
                }
            ))
}

fn remote_platform_label(platform: &str) -> String {
    match platform {
        "ubuntu" => "Ubuntu".to_owned(),
        "debian" => "Debian".to_owned(),
        "fedora" => "Fedora".to_owned(),
        "rhel" => "RHEL".to_owned(),
        "centos" => "CentOS".to_owned(),
        "alpine" => "Alpine".to_owned(),
        "arch" => "Arch Linux".to_owned(),
        "darwin" | "macos" => "macOS".to_owned(),
        "linux" => "Linux".to_owned(),
        other => {
            let mut chars = other.chars();
            let Some(first) = chars.next() else {
                return "Remote".to_owned();
            };
            first.to_uppercase().collect::<String>() + chars.as_str()
        }
    }
}

fn directory_change_command(shell: ShellFamily, current: &Path, target: &Path) -> String {
    let compact = if current.parent().is_some_and(|parent| parent == target) {
        PathBuf::from("..")
    } else if target.parent().is_some_and(|parent| parent == current) {
        target
            .file_name()
            .map_or_else(|| target.to_path_buf(), PathBuf::from)
    } else {
        target.to_path_buf()
    };

    if shell == ShellFamily::PowerShell {
        let quoted = quoter_for(shell)
            .and_then(|quoter| {
                quoter
                    .quote_path(compact.as_os_str(), QuoteContext::default())
                    .ok()
            })
            .unwrap_or_else(|| compact.to_string_lossy().into_owned());
        return format!("Set-Location {quoted}");
    }

    let value = compact.to_string_lossy();
    let quoted = format!("'{}'", value.replace('\'', "'\"'\"'"));
    if value.starts_with('-') {
        format!("cd -- {quoted}")
    } else {
        format!("cd {quoted}")
    }
}

fn mode_label(mode: InteractionMode) -> &'static str {
    match mode {
        InteractionMode::NativePrompt => "native prompt",
        InteractionMode::InlinePassthrough => "interactive capture · keys go to foreground process",
        InteractionMode::AlternateScreenCapture => "alternate screen · enhanced shortcuts disabled",
        InteractionMode::ClassicTerminalFallback => "classic terminal fallback",
    }
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

#[cfg(test)]
mod tests {
    use super::{
        BLOCK_FILTER_CONTROL_HEIGHT, BLOCK_FILTER_POPOVER_WIDTH, BLOCK_FILTER_TEXT_SIZE,
        BlockFilterMatcher, BlockSyntaxMode, COMPOSER_CHROME_HEIGHT, COMPOSER_MIN_EDITOR_HEIGHT,
        ComposerVerticalRoute, GitReviewLayout, GitReviewRenderRow, PromptHistoryNavigation,
        PromptHistoryStep, SessionBootstrapPhase, SnapshotSemanticRefresh, SyntaxTone,
        TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT, TIMELINE_OUTPUT_CHUNK_LINES, TerminalColorToken,
        TerminalFontVariant, TerminalGlyphVariant, TerminalPaintColor, TerminalScenePaintCell,
        TerminalScenePaintChunk, TerminalSceneRejectReason, TerminalSceneRowSpan,
        TerminalSceneSource, TimelineOutputStorage, TimelineSelection, TimelineTranscript,
        TimelineViewportPipeline, TimelineVirtualBlock, TimelineVirtualItem, TimelineVirtualModel,
        TranscriptBlock, TranscriptLine, TranscriptLineKind, WARP_RUNNING_BLOCK_MIN_HEIGHT,
        WARP_RUNNING_FOOTER_RESERVE, bootstrap_phase_for_snapshot, brief_status,
        build_workspace_search_preview, byte_offset_for_terminal_column,
        byte_range_to_input_positions, command_display_name, composer_auto_grow_max_rows,
        composer_height_limit, composer_input_content_height, composer_metrics,
        composer_validation_color, composer_vertical_route, composer_visible_metrics,
        directory_change_command, ellipsize_middle_text, exact_timeline_tail_offset,
        floor_char_boundary, foreground_keystroke_bytes, foreground_paste_bytes,
        git_context_summary, git_review_render_rows, history_display_command,
        history_draft_command, inline_capture_visible_for, inline_suggestion_is_safe,
        internal_command_query, is_backspace_key, is_down_key, is_enter_key, is_escape_key,
        is_internal_command_draft, is_left_key, is_overlay_enter_artifact, is_right_key,
        is_tab_key, is_up_key, known_internal_command, merge_timeline_output,
        move_picker_selection_by_wheel, normalize_foreground_paste,
        output_line_offset_to_item_index, prompt_history_matches,
        remove_inserted_newline_before_cursor, running_command_status,
        selected_timeline_block_ids_for, shell_diagnostics_enabled, skill_gui_arguments,
        snapshot_has_meaningful_activity, snapshot_repaint_required, snapshot_semantic_refreshes,
        stabilized_bootstrap_phase, styled_line_display_width, styled_line_fits_terminal_row,
        syntax_highlight_ranges, terminal_ascii_repertoire, terminal_ascii_row_source,
        terminal_grid_needs_sync, terminal_hard_wrap_ranges, terminal_row_geometry,
        terminal_scene_source, timeline_fallback_item_range, timeline_overdraw_pixels,
        timeline_selection_range_for, timeline_text_drag_exceeded, transcript_line_selection_range,
        virtual_output_total_lines, workspace_search_path_key,
    };
    use crate::semantic_output::ipv4_segments;
    use gpui::{Keystroke, bounds, point, px, size};
    use gpui_component::input::Position;
    use nexus_domain::{
        BlockId, BlockRecord, BlockStatus, ByteRange, CommandSource, InteractionMode, PaneId,
        PaneKind, ProjectionSnapshot, RemoteInteractionMode, SessionId, SessionStatus, StyledLine,
        StyledRun, TerminalDimensions, TerminalModes, TextStyle,
    };
    use nexus_ergonomics::{
        CommandDecoration, CommandValidityState, CompletionSource, InputSemanticKind,
        InputSemanticSpan, SemanticDecorationSnapshot, Suggestion,
    };
    use nexus_git_review::{DiffHunk, DiffLine, DiffLineKind, GitFileDiff, GitFileStatus};
    use nexus_intelligence::{
        GitContext, GitOperation, PathDecoration, PathValidationState, ShellHistorySource,
        parse_shell_history_bytes,
    };
    use nexus_picker::{OverlayKind, PickerItem, PickerState};
    use nexus_skills::{MiniAppUi, PackageKind, SkillArgument, SkillArgumentType, SkillSummary};
    use nexus_workspace_search::{SearchResultSource, WorkspaceSearchMatch};
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::Arc,
    };
    use uuid::Uuid;

    #[test]
    fn timeline_tail_hit_test_fallback_covers_the_visible_tail_window() {
        assert_eq!(timeline_fallback_item_range(0, 0), 0..0);
        assert_eq!(timeline_fallback_item_range(300, 300), 172..300);
        assert_eq!(timeline_fallback_item_range(300, 280), 264..300);
        assert_eq!(timeline_fallback_item_range(40, 40), 0..40);
    }

    #[test]
    fn block_click_does_not_enter_text_selection_until_pointer_is_actually_dragged() {
        let origin = point(px(100.0), px(100.0));
        assert!(!timeline_text_drag_exceeded(
            origin,
            point(px(102.0), px(102.0))
        ));
        assert!(timeline_text_drag_exceeded(
            origin,
            point(px(103.0), px(100.0))
        ));
        assert!(timeline_text_drag_exceeded(
            origin,
            point(px(100.0), px(104.0))
        ));
    }

    #[test]
    fn exact_tail_uses_prepainted_item_bounds_when_liststate_bounds_are_unavailable() {
        let mut pipeline = TimelineViewportPipeline {
            known_item_count: 300,
            ..TimelineViewportPipeline::default()
        };
        pipeline.record_painted_item_bounds(
            299,
            bounds(point(px(10.0), px(20.0)), size(px(100.0), px(30.0))),
        );

        assert_eq!(
            pipeline
                .visible_item_at_position(point(px(50.0), px(35.0)))
                .map(|(index, _)| index),
            Some(299)
        );
        assert!(
            pipeline
                .visible_item_at_position(point(px(50.0), px(55.0)))
                .is_none()
        );

        pipeline.invalidate_from(299);
        assert!(
            pipeline
                .visible_item_at_position(point(px(50.0), px(35.0)))
                .is_none()
        );

        pipeline.record_painted_item_bounds(
            298,
            bounds(point(px(10.0), px(20.0)), size(px(100.0), px(30.0))),
        );
        pipeline.begin_frame(300);
        assert!(
            pipeline
                .visible_item_at_position(point(px(50.0), px(35.0)))
                .is_none(),
            "prepaint interaction geometry must never leak across frames"
        );
    }

    #[test]
    fn timeline_overdraw_covers_one_output_chunk() {
        assert_eq!(
            timeline_overdraw_pixels(10.0, 1.0),
            px(10.0 * TIMELINE_OUTPUT_CHUNK_LINES as f32)
        );
        assert_eq!(timeline_overdraw_pixels(4.0, 1.0), px(192.0));
        assert_eq!(timeline_overdraw_pixels(40.0, 1.0), px(640.0));
    }

    fn test_skill_summary(arguments: Vec<SkillArgument>) -> SkillSummary {
        let minimum_argument_count = arguments
            .iter()
            .filter(|argument| argument.required)
            .count();
        let maximum_argument_count =
            if arguments.is_empty() || arguments.iter().any(|argument| argument.multiple) {
                None
            } else {
                Some(arguments.len())
            };
        SkillSummary {
            kind: PackageKind::MiniApp,
            id: "test-skill".to_owned(),
            name: "Test Skill".to_owned(),
            version: "1.0.0".to_owned(),
            description: "Test".to_owned(),
            trigger: "test-skill".to_owned(),
            content_hash: Arc::from("hash"),
            runnable: true,
            warning_count: 0,
            error_count: 0,
            package_root: Arc::new(PathBuf::from(".")),
            arguments: arguments.into(),
            minimum_argument_count,
            maximum_argument_count,
            ui: MiniAppUi::default(),
        }
    }

    fn test_styled_line(text: &str) -> StyledLine {
        StyledLine {
            runs: vec![StyledRun {
                text: text.to_owned(),
                style: TextStyle::default(),
                hyperlink: None,
            }],
            wrapped: false,
        }
    }

    fn empty_paint_chunk() -> Arc<TerminalScenePaintChunk> {
        Arc::new(TerminalScenePaintChunk {
            source: Arc::new(TerminalSceneSource {
                cells: Arc::<[TerminalScenePaintCell]>::from([]),
                row_spans: Arc::from([TerminalSceneRowSpan { start: 0, end: 0 }]),
                visual_row_count: 1,
                glyphs: Arc::from([]),
                foreground_colors: Arc::from([TerminalPaintColor {
                    color: TerminalColorToken::DefaultForeground,
                    faint: false,
                }]),
                background_colors: Arc::from([]),
                background_spans: Arc::from([]),
                decoration_spans: Arc::from([]),
            }),
            cell_width: px(8.0),
            glyphs: Arc::from([]),
            foreground_colors: Arc::from([]),
            background_colors: Arc::from([]),
        })
    }

    #[test]
    fn completed_virtual_output_uses_materialized_extent_as_authoritative_total() {
        let mut record = BlockRecord::submitted(
            SessionId::new(),
            PaneId::new(),
            "report".to_owned(),
            CommandSource::Typed,
            None,
            0,
        );
        record.output = Arc::new(vec![test_styled_line("first"), test_styled_line("last")]);
        record.output_total_lines = 3;
        record.complete(Some(0), None);
        assert_eq!(virtual_output_total_lines(&record), 2);

        record.output_total_lines = 5;
        assert_eq!(virtual_output_total_lines(&record), 5);

        record.flags.output_truncated_after = true;
        assert_eq!(virtual_output_total_lines(&record), 5);
    }

    #[test]
    fn timeline_output_chunk_maps_lines_and_footer() {
        let mut record = BlockRecord::submitted(
            SessionId::new(),
            PaneId::new(),
            "chunked".to_owned(),
            CommandSource::Typed,
            None,
            0,
        );
        record.output = Arc::new(
            (0..49)
                .map(|index| test_styled_line(&format!("line-{index}")))
                .collect(),
        );
        record.output_total_lines = record.output.len();
        let output = TimelineOutputStorage::Shared(Arc::clone(&record.output));
        let block = TimelineVirtualBlock {
            record: Arc::new(record),
            output,
            output_start_line: 100,
            output_total_lines: 49,
            item_start: 7,
            collapsed: false,
            presentation_signature: 11,
            live_gap_before: 0,
            filter_query: None,
            filter_source_lines: 49,
            pending_live_rewrites: Vec::new(),
        };

        assert_eq!(TIMELINE_OUTPUT_CHUNK_LINES, 24);
        assert_eq!(block.visible_output_chunk_len(), 3);
        assert_eq!(block.output_chunk_range(0), 0..24);
        assert_eq!(block.output_chunk_range(1), 24..48);
        assert_eq!(block.output_chunk_range(2), 48..49);
        let first_source = terminal_scene_source(&block.output, 0, 24, 153)
            .expect("visible chunk should be prepared lazily");
        assert_eq!(first_source.row_spans.len(), 24);
        assert_eq!(first_source.row_spans[0].start, 0);
        assert_eq!(
            usize::try_from(first_source.row_spans[23].end).ok(),
            Some(first_source.cells.len())
        );
        assert_eq!(
            terminal_scene_source(&block.output, 48, 1, 153).map(|chunk| chunk.visual_row_count),
            Ok(1)
        );
        assert_eq!(block.item_count(), 5);
        assert_eq!(block.footer_index(), 11);
        assert_eq!(output_line_offset_to_item_index(block.item_start, 0), 8);
        assert_eq!(output_line_offset_to_item_index(block.item_start, 23), 8);
        assert_eq!(output_line_offset_to_item_index(block.item_start, 24), 9);
        assert_eq!(output_line_offset_to_item_index(block.item_start, 48), 10);

        let mut model = TimelineVirtualModel {
            blocks: vec![block],
            ..TimelineVirtualModel::default()
        };
        model.recalculate_item_starts();
        assert!(matches!(
            model.item(0),
            Some(TimelineVirtualItem::BlockHeader(_))
        ));
        assert!(matches!(
            model.item(1),
            Some(TimelineVirtualItem::BlockOutputChunk {
                line_offset: 0,
                line_count: 24,
                ..
            })
        ));
        assert!(matches!(
            model.item(2),
            Some(TimelineVirtualItem::BlockOutputChunk {
                line_offset: 24,
                line_count: 24,
                ..
            })
        ));
        assert!(matches!(
            model.item(3),
            Some(TimelineVirtualItem::BlockOutputChunk {
                line_offset: 48,
                line_count: 1,
                ..
            })
        ));
        assert!(matches!(
            model.item(4),
            Some(TimelineVirtualItem::BlockFooter(_))
        ));
    }

    #[test]
    fn terminal_chunk_source_is_built_only_for_requested_slice() {
        let output = TimelineOutputStorage::Shared(Arc::new(
            (0..50)
                .map(|index| test_styled_line(&format!("line-{index}")))
                .collect(),
        ));
        let middle = terminal_scene_source(&output, 24, 24, 153)
            .expect("requested viewport chunk should be eligible");
        assert_eq!(middle.visual_row_count, 24);
        assert!(middle.cells.len() < 24 * 153);
    }

    #[test]
    fn hyperlink_metadata_keeps_visual_chunk_on_direct_path() {
        let mut linked = test_styled_line("https://example.test");
        linked.runs[0].hyperlink = Some("https://example.test".to_owned());
        let output = TimelineOutputStorage::Shared(Arc::new(vec![linked]));
        assert!(terminal_scene_source(&output, 0, 1, 153).is_ok());

        let mut decorated = test_styled_line("inverse");
        decorated.runs[0].style.inverse = true;
        decorated.runs[0].style.underline = true;
        decorated.runs[0].style.strikethrough = true;
        let output = TimelineOutputStorage::Shared(Arc::new(vec![decorated]));
        let source = terminal_scene_source(&output, 0, 1, 153)
            .expect("visual decorations stay on the terminal scene path");
        assert_eq!(source.visual_row_count, 1);
        assert!(!source.background_spans.is_empty());
        assert_eq!(source.decoration_spans.len(), 2);
    }

    #[test]
    fn terminal_scene_accepts_terminal_soft_wrap_metadata() {
        let mut line = test_styled_line("wrapped-row");
        line.wrapped = true;
        let output = TimelineOutputStorage::Shared(Arc::new(vec![line]));
        assert!(terminal_scene_source(&output, 0, 1, 20).is_ok());
    }

    #[test]
    fn terminal_scene_wraps_long_lines_without_display_fallback() {
        let output = TimelineOutputStorage::Shared(Arc::new(vec![test_styled_line("123456")]));
        let source = terminal_scene_source(&output, 0, 1, 5)
            .expect("long visual rows must stay on the direct scene path");
        assert_eq!(source.visual_row_count, 2);
        assert_eq!(source.row_spans.len(), 2);
        assert_eq!(source.cells.len(), 6);
    }

    #[test]
    fn exact_tail_offset_uses_gpui_bottom_sentinel() {
        assert!(exact_timeline_tail_offset(0).is_none());
        let offset = exact_timeline_tail_offset(17).expect("non-empty timeline has a tail");
        assert_eq!(offset.item_ix, 17);
        assert_eq!(offset.offset_in_item, px(0.0));
    }

    #[test]
    fn complex_emoji_sequences_use_terminal_cell_width_not_scalar_count() {
        let text = "🧑🏿‍🦰👩‍🦲🧔🏿‍♂️";
        let line = test_styled_line(text);
        assert_eq!(styled_line_display_width(&line), 6);

        let output = TimelineOutputStorage::Shared(Arc::new(vec![line]));
        let source = terminal_scene_source(&output, 0, 1, 6)
            .expect("complex emoji must stay on the direct terminal scene path");
        assert_eq!(source.visual_row_count, 1);
        assert_eq!(source.cells.len(), 3);
        assert_eq!(
            source
                .cells
                .iter()
                .map(|cell| cell.column)
                .collect::<Vec<_>>(),
            vec![0, 2, 4]
        );
    }

    #[test]
    fn terminal_scene_accepts_unicode_graphemes() {
        let output = TimelineOutputStorage::Shared(Arc::new(vec![test_styled_line("λ🙂界")]));
        let source = terminal_scene_source(&output, 0, 1, 20)
            .expect("printable unicode must stay on the direct scene path");
        assert_eq!(source.visual_row_count, 1);
        assert_eq!(source.glyphs.len(), 3);
        assert_eq!(source.cells.len(), 3);
    }

    #[test]
    fn terminal_scene_rejects_only_unsupported_controls() {
        let output = TimelineOutputStorage::Shared(Arc::new(vec![test_styled_line("ok\u{0007}")]));
        assert_eq!(
            terminal_scene_source(&output, 0, 1, 20).unwrap_err(),
            TerminalSceneRejectReason::UnsupportedControl
        );
    }

    #[test]
    fn hidden_terminal_grid_tracks_block_pty_before_capture_handoff() {
        let dimensions = TerminalDimensions {
            cols: 173,
            rows: 52,
            pixel_width: 1_440,
            pixel_height: 900,
        };

        assert!(terminal_grid_needs_sync(120, 36, dimensions));
        assert!(terminal_grid_needs_sync(173, 36, dimensions));
        assert!(terminal_grid_needs_sync(120, 52, dimensions));
        assert!(!terminal_grid_needs_sync(173, 52, dimensions));
    }

    #[test]
    fn exact_terminal_width_does_not_create_a_phantom_wrap_row() {
        let exact = terminal_hard_wrap_ranges("123456", 6);
        assert_eq!(exact, vec![0..6]);
        let wrapped = terminal_hard_wrap_ranges("123456", 5);
        assert_eq!(wrapped, vec![0..5, 5..6]);
    }

    #[test]
    fn fast_virtual_row_accepts_only_one_terminal_row() {
        assert!(styled_line_fits_terminal_row(
            &test_styled_line("123456"),
            6
        ));
        assert!(!styled_line_fits_terminal_row(
            &test_styled_line("123456"),
            5
        ));
        assert!(styled_line_fits_terminal_row(&test_styled_line("a\tb"), 5));
        assert!(!styled_line_fits_terminal_row(&test_styled_line("a\tb"), 4));
        assert!(!styled_line_fits_terminal_row(
            &test_styled_line("a\nb"),
            20
        ));
    }

    #[test]
    fn terminal_row_geometry_computes_wraps_and_fit_together() {
        let exact = terminal_row_geometry("123456", 6);
        assert_eq!(exact.wrap_ranges.as_ref(), [0..6]);
        assert!(exact.fits_terminal_row);

        let wrapped = terminal_row_geometry("123456", 5);
        assert_eq!(wrapped.wrap_ranges.as_ref(), [0..5, 5..6]);
        assert!(!wrapped.fits_terminal_row);

        let tabbed = terminal_row_geometry("a\tb", 5);
        assert_eq!(tabbed.wrap_ranges.as_ref(), [0..3]);
        assert!(tabbed.fits_terminal_row);

        let emoji = terminal_row_geometry("a👩🏽‍💻b", 4);
        assert_eq!(emoji.wrap_ranges.as_ref(), [0.."a👩🏽‍💻b".len()]);
        assert!(emoji.fits_terminal_row);

        let complex_emoji = terminal_row_geometry("🧑🏿‍🦰👩‍🦲🧔🏿‍♂️", 6);
        assert_eq!(complex_emoji.wrap_ranges.as_ref(), [0.."🧑🏿‍🦰👩‍🦲🧔🏿‍♂️".len()]);
        assert!(complex_emoji.fits_terminal_row);

        let multiline = terminal_row_geometry("a\nb", 20);
        assert_eq!(multiline.wrap_ranges.as_ref(), [0..1, 2..3]);
        assert!(!multiline.fits_terminal_row);

        let empty = terminal_row_geometry("", 20);
        assert_eq!(empty.wrap_ranges.as_ref(), [0..0]);
        assert!(empty.fits_terminal_row);
    }

    #[test]
    fn live_virtual_output_merges_rewrites_and_appends_without_rebuilding_history() {
        let mut record = BlockRecord::submitted(
            SessionId::new(),
            PaneId::new(),
            "progress".to_owned(),
            CommandSource::Typed,
            None,
            0,
        );
        record.mark_running(true);
        record.output = Arc::new(vec![test_styled_line("start"), test_styled_line("10%")]);
        record.output_total_lines = 2;
        let mut cached = TimelineVirtualBlock {
            record: Arc::new(record.clone()),
            output: TimelineOutputStorage::Live(Arc::new(record.output.iter().cloned().collect())),
            output_start_line: 0,
            output_total_lines: 2,
            item_start: 0,
            collapsed: false,
            presentation_signature: 0,
            live_gap_before: 0,
            filter_query: None,
            filter_source_lines: 2,
            pending_live_rewrites: Vec::new(),
        };

        record.output = Arc::new(vec![test_styled_line("20%"), test_styled_line("done")]);
        record.output_start_line = 1;
        record.output_total_lines = 3;
        let merge = merge_timeline_output(&mut cached, &record, 1_000);

        assert_eq!(merge.changed_from, Some(1));
        assert_eq!(cached.output.len(), 3);
        assert_eq!(
            cached.output.get(0).map(StyledLine::plain_text).as_deref(),
            Some("start")
        );
        assert_eq!(
            cached.output.get(1).map(StyledLine::plain_text).as_deref(),
            Some("20%")
        );
        assert_eq!(
            cached.output.get(2).map(StyledLine::plain_text).as_deref(),
            Some("done")
        );

        record.output = Arc::new(vec![StyledLine {
            runs: Vec::new(),
            wrapped: false,
        }]);
        record.output_start_line = 1;
        record.output_total_lines = 3;
        let erased = merge_timeline_output(&mut cached, &record, 1_000);
        assert_eq!(erased.changed_from, None);
        assert_eq!(cached.pending_live_rewrites.len(), 1);
        assert_eq!(
            cached.output.get(1).map(StyledLine::plain_text).as_deref(),
            Some("20%")
        );

        record.output = Arc::new(Vec::new());
        record.output_start_line = 1;
        record.output_total_lines = 1;
        let transient_erase = merge_timeline_output(&mut cached, &record, 1_000);
        assert_eq!(transient_erase.changed_from, None);
        assert_eq!(cached.pending_live_rewrites.len(), 1);
        assert_eq!(cached.output.len(), 3);
        assert_eq!(
            cached.output.get(0).map(StyledLine::plain_text).as_deref(),
            Some("start")
        );
        assert_eq!(
            cached.output.get(1).map(StyledLine::plain_text).as_deref(),
            Some("20%")
        );
        assert_eq!(
            cached.output.get(2).map(StyledLine::plain_text).as_deref(),
            Some("done")
        );

        // A partial redraw that is still narrower than the displayed row remains quarantined;
        // multi-read clear/redraw sequences must not leak a second intermediate width.
        record.output = Arc::new(vec![test_styled_line("2")]);
        record.output_start_line = 1;
        record.output_total_lines = 3;
        let partial_redraw = merge_timeline_output(&mut cached, &record, 1_000);
        assert_eq!(partial_redraw.changed_from, None);
        assert_eq!(cached.pending_live_rewrites.len(), 1);
        assert_eq!(cached.pending_live_rewrites[0].line.plain_text(), "2");
        assert_eq!(
            cached.output.get(1).map(StyledLine::plain_text).as_deref(),
            Some("20%")
        );

        // A following redraw for the same absolute row is the coalescing barrier. The cached
        // presentation jumps directly from the old content to the redraw and never publishes the
        // transport-boundary erase as a one-frame, shorter line.
        record.output = Arc::new(vec![
            test_styled_line("30%"),
            test_styled_line("done again"),
        ]);
        record.output_start_line = 1;
        record.output_total_lines = 3;
        let redraw = merge_timeline_output(&mut cached, &record, 1_000);
        assert_eq!(redraw.changed_from, Some(1));
        assert!(cached.pending_live_rewrites.is_empty());
        assert_eq!(cached.output.len(), 3);
        assert_eq!(
            cached.output.get(1).map(StyledLine::plain_text).as_deref(),
            Some("30%")
        );
        assert_eq!(
            cached.output.get(2).map(StyledLine::plain_text).as_deref(),
            Some("done again")
        );

        // A genuinely shorter live line is still allowed. It is quarantined once, then becomes
        // authoritative if the next output-bearing snapshot repeats the same shorter row instead
        // of redrawing it to a wider value.
        record.output = Arc::new(vec![test_styled_line("3%")]);
        record.output_start_line = 1;
        record.output_total_lines = 3;
        let first_short = merge_timeline_output(&mut cached, &record, 1_000);
        assert_eq!(first_short.changed_from, None);
        assert_eq!(cached.pending_live_rewrites.len(), 1);
        assert_eq!(
            cached.output.get(1).map(StyledLine::plain_text).as_deref(),
            Some("30%")
        );

        let stable_short = merge_timeline_output(&mut cached, &record, 1_000);
        assert_eq!(stable_short.changed_from, Some(1));
        assert!(cached.pending_live_rewrites.is_empty());
        assert_eq!(
            cached.output.get(1).map(StyledLine::plain_text).as_deref(),
            Some("3%")
        );

        // Completion is the synchronization barrier: the non-running snapshot is authoritative
        // and may compact trailing rows that were kept only to stabilize live animation.
        record.output = Arc::new(vec![test_styled_line("final")]);
        record.output_start_line = 0;
        record.output_total_lines = 1;
        record.complete(Some(0), None);
        let completed = merge_timeline_output(&mut cached, &record, 1_000);
        assert_eq!(completed.changed_from, Some(0));
        assert_eq!(cached.output.len(), 1);
        assert_eq!(
            cached.output.get(0).map(StyledLine::plain_text).as_deref(),
            Some("final")
        );
    }

    #[test]
    fn skill_gui_preserves_manifest_argument_order() {
        let summary = test_skill_summary(vec![
            SkillArgument {
                name: "quality".to_owned(),
                kind: SkillArgumentType::Integer,
                required: true,
                ..SkillArgument::default()
            },
            SkillArgument {
                name: "target".to_owned(),
                kind: SkillArgumentType::Directory,
                required: true,
                ..SkillArgument::default()
            },
        ]);
        let arguments = skill_gui_arguments(&summary, &[PathBuf::from(".")], vec!["22".to_owned()])
            .expect("host form arguments should be valid");
        assert_eq!(arguments, vec!["22".to_owned(), ".".to_owned()]);
    }

    #[test]
    fn generic_skill_gui_passes_paths_before_freeform_arguments() {
        let summary = test_skill_summary(Vec::new());
        let arguments = skill_gui_arguments(
            &summary,
            &[PathBuf::from(".")],
            vec!["--verbose".to_owned()],
        )
        .expect("generic host form arguments should be valid");
        assert_eq!(arguments, vec![".".to_owned(), "--verbose".to_owned()]);
    }

    #[test]
    fn picker_wheel_navigation_is_modal_ordered_and_clamped() {
        #[derive(Clone, Debug)]
        struct WheelItem(&'static str);

        impl PickerItem for WheelItem {
            type Id = &'static str;

            fn stable_id(&self) -> Self::Id {
                self.0
            }

            fn search_text(&self) -> &str {
                self.0
            }
        }

        let items = vec![WheelItem("alpha"), WheelItem("beta"), WheelItem("gamma")];
        let mut completion = PickerState::new(OverlayKind::Completion, String::new(), 0);
        completion.replace_items(items.clone());
        assert_eq!(completion.selected_index(), Some(0));
        assert!(move_picker_selection_by_wheel(&mut completion, px(-24.0),));
        assert_eq!(completion.selected_index(), Some(1));
        completion.selected_id = Some("gamma");
        assert!(!move_picker_selection_by_wheel(&mut completion, px(-24.0),));
        assert_eq!(completion.selected_index(), Some(2));

        let mut history = PickerState::new(OverlayKind::History, String::new(), 0);
        history.replace_items(items);
        assert_eq!(history.selected_index(), Some(0));
        assert!(move_picker_selection_by_wheel(&mut history, px(24.0),));
        assert_eq!(history.selected_index(), Some(1));
        history.selected_id = Some("alpha");
        assert!(!move_picker_selection_by_wheel(&mut history, px(-24.0),));
        assert_eq!(history.selected_index(), Some(0));
        assert!(!move_picker_selection_by_wheel(&mut history, px(0.0),));
    }

    #[test]
    fn overlay_enter_artifact_preserves_ranked_selection_until_accept() {
        assert!(is_overlay_enter_artifact("needle", "needle\n"));
        assert!(is_overlay_enter_artifact("needle", "nee\ndle"));
        assert!(!is_overlay_enter_artifact("needle", "needle x"));
        assert!(!is_overlay_enter_artifact("needle", "needle\n\n"));
    }

    #[test]
    fn enhanced_ssh_keeps_block_timeline_for_non_alternate_commands() {
        let enhanced = PaneKind::Ssh {
            host_id: "host".to_owned(),
            connection_id: "connection".to_owned(),
            remote_mode: RemoteInteractionMode::Enhanced,
        };
        let classic = PaneKind::Ssh {
            host_id: "host".to_owned(),
            connection_id: "connection".to_owned(),
            remote_mode: RemoteInteractionMode::Classic,
        };
        assert!(!inline_capture_visible_for(
            InteractionMode::InlinePassthrough,
            false,
            &enhanced
        ));
        assert!(inline_capture_visible_for(
            InteractionMode::InlinePassthrough,
            false,
            &classic
        ));
        assert!(inline_capture_visible_for(
            InteractionMode::InlinePassthrough,
            true,
            &enhanced
        ));
    }

    #[test]
    fn command_validation_colors_known_commands_without_marking_missing_commands_red() {
        let known = CommandDecoration {
            range: ByteRange::new(0, 5),
            state: CommandValidityState::KnownExecutable,
            detail: None,
        };
        let missing = CommandDecoration {
            range: ByteRange::new(0, 5),
            state: CommandValidityState::Missing,
            detail: None,
        };
        assert_eq!(
            composer_validation_color("cargo", &[known], &[]),
            crate::theme::Palette::success()
        );
        assert_eq!(
            composer_validation_color("nope!", &[missing], &[]),
            crate::theme::Palette::foreground()
        );
    }

    #[test]
    fn directory_browser_prefers_readable_relative_quoted_cd_commands() {
        let current = PathBuf::from("/Users/user/project");
        assert_eq!(
            directory_change_command(
                nexus_domain::ShellFamily::Zsh,
                &current,
                &current.join("config")
            ),
            "cd 'config'"
        );
        assert_eq!(
            directory_change_command(
                nexus_domain::ShellFamily::Bash,
                &current,
                PathBuf::from("/Users/user").as_path()
            ),
            "cd '..'"
        );
        assert_eq!(
            directory_change_command(
                nexus_domain::ShellFamily::Bash,
                &current,
                PathBuf::from("/srv/releases").as_path()
            ),
            "cd '/srv/releases'"
        );
    }

    #[test]
    fn internal_and_nested_mode_drafts_skip_shell_diagnostics() {
        assert!(!shell_diagnostics_enabled(None, "/skill inventory"));
        assert!(!shell_diagnostics_enabled(
            Some(OverlayKind::WorkspaceSearch),
            "needle"
        ));
        assert!(!shell_diagnostics_enabled(
            Some(OverlayKind::History),
            "cargo test"
        ));
        assert!(shell_diagnostics_enabled(None, "cargo test"));
        assert!(shell_diagnostics_enabled(
            Some(OverlayKind::Completion),
            "cargo te"
        ));
    }

    #[test]
    fn workspace_search_identity_is_file_scoped() {
        let path = PathBuf::from("src/lib.rs");
        assert_eq!(
            workspace_search_path_key(&path),
            "workspace-search:src/lib.rs"
        );
    }

    #[test]
    fn workspace_search_wraps_every_long_context_line() {
        let text =
            "this-context-line-has-no-spaces-and-must-wrap-before-it-overflows-the-review-pane";
        let ranges = terminal_hard_wrap_ranges(text, 20);
        assert!(ranges.len() > 1);
        assert!(
            ranges
                .iter()
                .all(|range| { text[range.clone()].chars().count() <= 20 })
        );
        assert_eq!(
            ranges
                .iter()
                .map(|range| &text[range.clone()])
                .collect::<String>(),
            text
        );
    }

    #[test]
    fn prompt_history_filters_by_prefix_and_preserves_newest_order() {
        let matches = prompt_history_matches(
            [
                "uv sync".to_owned(),
                "cargo test".to_owned(),
                "uv list".to_owned(),
                "uv sync".to_owned(),
                "uv".to_owned(),
            ],
            "uv",
        );
        assert_eq!(matches, vec!["uv sync", "uv list"]);
    }

    #[test]
    fn session_bootstrap_phase_exposes_only_real_pending_states() {
        assert!(SessionBootstrapPhase::Spawning.is_pending());
        assert!(SessionBootstrapPhase::Attaching.is_pending());
        assert!(SessionBootstrapPhase::WaitingForPrompt.is_pending());
        assert!(!SessionBootstrapPhase::ClassicFallbackReady.is_pending());
        assert!(!SessionBootstrapPhase::Ready.is_pending());
        assert!(!SessionBootstrapPhase::Failed.is_pending());
        assert_eq!(
            SessionBootstrapPhase::WaitingForPrompt.label(),
            "Waiting for prompt"
        );
    }

    #[test]
    fn local_bootstrap_uses_the_authoritative_session_state_without_a_second_grace_timer() {
        assert_eq!(
            bootstrap_phase_for_snapshot(
                &PaneKind::LocalShell,
                SessionStatus::Ready,
                InteractionMode::ClassicTerminalFallback,
            ),
            SessionBootstrapPhase::ClassicFallbackReady
        );
        assert_eq!(
            bootstrap_phase_for_snapshot(
                &PaneKind::LocalShell,
                SessionStatus::Ready,
                InteractionMode::NativePrompt,
            ),
            SessionBootstrapPhase::Ready
        );
        assert_eq!(
            bootstrap_phase_for_snapshot(
                &PaneKind::LocalShell,
                SessionStatus::Ready,
                InteractionMode::AlternateScreenCapture,
            ),
            SessionBootstrapPhase::WaitingForPrompt
        );
    }

    #[test]
    fn running_command_label_is_static_and_requires_no_timer() {
        assert_eq!(
            running_command_status(),
            "Command is running… Press Ctrl+C to stop"
        );
    }

    #[test]
    fn unread_activity_ignores_repaint_generation_but_tracks_disconnect() {
        let snapshot = ProjectionSnapshot::empty(PaneId::new());
        let mut repaint_only = snapshot.clone();
        repaint_only.generation = 42;
        assert!(!snapshot_has_meaningful_activity(&snapshot, &repaint_only));

        let mut disconnected = repaint_only;
        disconnected.status = SessionStatus::Disconnected;
        assert!(snapshot_has_meaningful_activity(&snapshot, &disconnected));
    }

    #[test]
    fn foreground_input_uses_terminal_control_and_modified_key_sequences() {
        let modes = TerminalModes::default();
        assert_eq!(
            foreground_keystroke_bytes(&Keystroke::parse("ctrl-z").unwrap(), &modes),
            Some(vec![0x1a])
        );
        assert_eq!(
            foreground_keystroke_bytes(&Keystroke::parse("ctrl-\\").unwrap(), &modes),
            Some(vec![0x1c])
        );
        assert_eq!(
            foreground_keystroke_bytes(&Keystroke::parse("ctrl-shift-up").unwrap(), &modes),
            Some(b"\x1b[1;6A".to_vec())
        );
        assert_eq!(
            foreground_keystroke_bytes(&Keystroke::parse("shift-tab").unwrap(), &modes),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            foreground_keystroke_bytes(&Keystroke::parse("f8").unwrap(), &modes),
            Some(b"\x1b[19~".to_vec())
        );
    }

    #[test]
    fn foreground_paste_is_normalized_bounded_and_bracket_aware() {
        let normalized = normalize_foreground_paste("one\r\ntwo\rthree\0");
        assert_eq!(normalized, "one\ntwo\nthree");
        assert_eq!(
            foreground_paste_bytes(&normalized, false),
            b"one\ntwo\nthree".to_vec()
        );
        assert_eq!(
            foreground_paste_bytes(&normalized, true),
            b"\x1b[200~one\ntwo\nthree\x1b[201~".to_vec()
        );
    }

    #[test]
    fn warp_running_block_replaces_the_single_row_composer_budget() {
        assert_eq!(
            WARP_RUNNING_BLOCK_MIN_HEIGHT + 12.0,
            COMPOSER_CHROME_HEIGHT + COMPOSER_MIN_EDITOR_HEIGHT
        );
    }

    #[test]
    fn virtual_warp_running_footer_compensates_for_the_missing_card_margin() {
        assert_eq!(WARP_RUNNING_FOOTER_RESERVE, 32.0);
        assert!(WARP_RUNNING_FOOTER_RESERVE > WARP_RUNNING_BLOCK_MIN_HEIGHT * 0.25);
    }

    #[test]
    fn block_filter_is_case_insensitive_by_default_and_can_be_case_sensitive() {
        let insensitive = BlockFilterMatcher::new("round", false, false);
        let sensitive_lower = BlockFilterMatcher::new("round", true, false);
        let sensitive_exact = BlockFilterMatcher::new("Round", true, false);
        let empty = BlockFilterMatcher::new("", false, false);
        assert!(insensitive.matches("Round-trip min/avg/max"));
        assert!(!sensitive_lower.matches("Round-trip min/avg/max"));
        assert!(sensitive_exact.matches("Round-trip min/avg/max"));
        assert!(empty.matches("anything"));
    }

    #[test]
    fn block_filter_regex_mode_is_bounded_and_invalid_patterns_are_non_destructive() {
        let insensitive = BlockFilterMatcher::new(r"^error\s+\d+$", false, true);
        assert!(insensitive.is_valid());
        assert!(insensitive.matches("ERROR 42"));
        assert!(!insensitive.matches("prefix ERROR 42"));

        let sensitive = BlockFilterMatcher::new(r"^ERROR$", true, true);
        assert!(sensitive.matches("ERROR"));
        assert!(!sensitive.matches("error"));

        let invalid = BlockFilterMatcher::new("[", false, true);
        assert!(!invalid.is_valid());
        assert!(invalid.matches("keep original output visible"));
    }

    #[test]
    fn block_filter_popover_geometry_stays_compact() {
        assert!(BLOCK_FILTER_POPOVER_WIDTH <= 320.0);
        assert!(BLOCK_FILTER_CONTROL_HEIGHT <= 22.0);
        assert!(BLOCK_FILTER_TEXT_SIZE <= 10.0);
    }

    #[test]
    fn accepted_command_keeps_bootstrap_ready_during_terminal_capture() {
        assert_eq!(
            stabilized_bootstrap_phase(
                SessionBootstrapPhase::Ready,
                SessionBootstrapPhase::WaitingForPrompt,
                true,
            ),
            SessionBootstrapPhase::Ready
        );
        assert_eq!(
            stabilized_bootstrap_phase(
                SessionBootstrapPhase::Ready,
                SessionBootstrapPhase::Failed,
                true,
            ),
            SessionBootstrapPhase::Failed
        );
    }

    #[test]
    fn remote_bootstrap_does_not_wait_for_a_local_native_prompt() {
        let remote = PaneKind::Ssh {
            host_id: "host".to_owned(),
            connection_id: "connection".to_owned(),
            remote_mode: nexus_domain::RemoteInteractionMode::Classic,
        };
        assert_eq!(
            bootstrap_phase_for_snapshot(
                &remote,
                SessionStatus::Ready,
                InteractionMode::InlinePassthrough,
            ),
            SessionBootstrapPhase::Ready
        );
    }

    #[test]
    fn terminal_column_mapping_respects_wide_characters_and_tabs() {
        let text = "a界b";
        assert_eq!(byte_offset_for_terminal_column(text, 0), 0);
        assert_eq!(byte_offset_for_terminal_column(text, 1), 1);
        assert_eq!(byte_offset_for_terminal_column(text, 2), 1);
        assert_eq!(byte_offset_for_terminal_column(text, 3), "a界".len());
        assert_eq!(byte_offset_for_terminal_column("a\tb", 4), 2);
    }

    #[test]
    fn stale_selection_offsets_are_clamped_to_utf8_boundaries() {
        let text = "a界b";
        assert_eq!(floor_char_boundary(text, 2), 1);
        assert_eq!(floor_char_boundary(text, usize::MAX), text.len());
    }

    #[test]
    fn timeline_selection_keeps_exact_cross_block_text_and_block_membership() {
        let first = BlockId::new();
        let second = BlockId::new();
        let transcript = TimelineTranscript {
            text: "$ one\nout\n\n$ two\nerr".to_owned(),
            blocks: vec![
                TranscriptBlock {
                    block_id: first,
                    start: 0,
                    end: 9,
                    command_line_count: 1,
                    lines: Vec::new(),
                },
                TranscriptBlock {
                    block_id: second,
                    start: 11,
                    end: 20,
                    command_line_count: 1,
                    lines: Vec::new(),
                },
            ],
        };
        let range = timeline_selection_range_for(
            &transcript.text,
            Some(TimelineSelection {
                anchor: 2,
                focus: 16,
                dragging: false,
                select_all: false,
            }),
        )
        .unwrap();
        assert_eq!(&transcript.text[range.clone()], "one\nout\n\n$ two");
        let selected = selected_timeline_block_ids_for(&transcript, &range);
        assert_eq!(selected.len(), 2);
        assert!(selected.contains(&first));
        assert!(selected.contains(&second));
    }

    #[test]
    fn transcript_line_selection_ignores_disjoint_global_ranges_without_underflow() {
        let line = TranscriptLine {
            text: "alpha".to_owned(),
            start: 10,
            end: 15,
            kind: TranscriptLineKind::Output,
            styled: None,
        };
        assert_eq!(transcript_line_selection_range(&line, &(0..5)), None);
        assert_eq!(transcript_line_selection_range(&line, &(20..25)), None);
        assert_eq!(transcript_line_selection_range(&line, &(8..12)), Some(0..2));
        assert_eq!(
            transcript_line_selection_range(&line, &(12..20)),
            Some(2..5)
        );
    }

    #[test]
    fn semantic_input_ranges_merge_commands_subcommands_plain_text_and_existing_paths() {
        let text = "uv run summaries /Users/user/Desktop/Валом/subtitles/ missing/path";
        let uv = ByteRange::new(0, 2);
        let run_start = text.find("run").expect("run");
        let run = ByteRange::new(run_start, run_start + 3);
        let summaries_start = text.find("summaries").expect("summaries");
        let summaries = ByteRange::new(summaries_start, summaries_start + "summaries".len());
        let existing_start = text.find("/Users").expect("existing path");
        let existing_end = existing_start + "/Users/user/Desktop/Валом/subtitles/".len();
        let missing_start = text.find("missing/path").expect("missing path");
        let missing_end = missing_start + "missing/path".len();
        let snapshot = SemanticDecorationSnapshot {
            generation: 7,
            text: Arc::from(text),
            spans: vec![
                InputSemanticSpan {
                    range: uv,
                    kind: InputSemanticKind::CommandExact,
                },
                InputSemanticSpan {
                    range: run,
                    kind: InputSemanticKind::Subcommand,
                },
                InputSemanticSpan {
                    range: summaries,
                    kind: InputSemanticKind::PlainText,
                },
                InputSemanticSpan {
                    range: ByteRange::new(existing_start, existing_end),
                    kind: InputSemanticKind::PlainText,
                },
                InputSemanticSpan {
                    range: ByteRange::new(missing_start, missing_end),
                    kind: InputSemanticKind::PlainText,
                },
            ],
        };
        let decorations = vec![
            PathDecoration {
                range: ByteRange::new(existing_start, existing_end),
                state: PathValidationState::ExistingDirectory,
                resolved: Some(PathBuf::from("/Users/user/Desktop/Валом/subtitles")),
            },
            PathDecoration {
                range: ByteRange::new(missing_start, missing_end),
                state: PathValidationState::NotFound,
                resolved: None,
            },
        ];
        let spans = super::semantic_input_spans(text, 7, &snapshot, &[], &decorations);
        assert!(spans.contains(&InputSemanticSpan {
            range: uv,
            kind: InputSemanticKind::CommandExact
        }));
        assert!(spans.contains(&InputSemanticSpan {
            range: run,
            kind: InputSemanticKind::Subcommand
        }));
        assert!(!spans.iter().any(|span| span.range == summaries));
        assert!(spans.contains(&InputSemanticSpan {
            range: ByteRange::new(existing_start, existing_end),
            kind: InputSemanticKind::ExistingPath,
        }));
        assert!(
            !spans
                .iter()
                .any(|span| span.range == ByteRange::new(missing_start, missing_end))
        );
        assert_eq!(super::semantic_input_highlights(&spans).len(), 3);
    }

    #[test]
    fn semantic_input_ranges_preserve_same_literal_at_distinct_positions() {
        let text = "echo echo";
        let snapshot = SemanticDecorationSnapshot {
            generation: 4,
            text: Arc::from(text),
            spans: vec![
                InputSemanticSpan {
                    range: ByteRange::new(0, 4),
                    kind: InputSemanticKind::CommandExact,
                },
                InputSemanticSpan {
                    range: ByteRange::new(5, 9),
                    kind: InputSemanticKind::PlainText,
                },
            ],
        };
        let spans = super::semantic_input_spans(text, 4, &snapshot, &[], &[]);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].range, ByteRange::new(0, 4));
        assert_eq!(spans[0].kind, InputSemanticKind::CommandExact);
    }

    #[test]
    fn semantic_input_ranges_keep_duplicate_literals_with_distinct_semantic_roles() {
        let text = "tool tool";
        let snapshot = SemanticDecorationSnapshot {
            generation: 8,
            text: Arc::from(text),
            spans: vec![
                InputSemanticSpan {
                    range: ByteRange::new(0, 4),
                    kind: InputSemanticKind::CommandExact,
                },
                InputSemanticSpan {
                    range: ByteRange::new(5, 9),
                    kind: InputSemanticKind::Subcommand,
                },
            ],
        };
        let spans = super::semantic_input_spans(text, 8, &snapshot, &[], &[]);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].range, ByteRange::new(0, 4));
        assert_eq!(spans[1].range, ByteRange::new(5, 9));
        assert_ne!(spans[0].kind, spans[1].kind);
    }

    #[test]
    fn semantic_input_ranges_reject_stale_snapshot() {
        let snapshot = SemanticDecorationSnapshot {
            generation: 3,
            text: Arc::from("uv"),
            spans: vec![InputSemanticSpan {
                range: ByteRange::new(0, 2),
                kind: InputSemanticKind::CommandExact,
            }],
        };
        assert!(super::semantic_input_spans("uv", 4, &snapshot, &[], &[]).is_empty());
        assert!(super::semantic_input_spans("u", 3, &snapshot, &[], &[]).is_empty());
    }

    #[test]
    fn ordinary_command_prefix_cannot_be_overridden_by_path_not_found() {
        let text = "freeb";
        let range = ByteRange::new(0, text.len());
        let snapshot = SemanticDecorationSnapshot {
            generation: 11,
            text: Arc::from(text),
            spans: vec![InputSemanticSpan {
                range,
                kind: InputSemanticKind::CommandPrefix,
            }],
        };
        let commands = [CommandDecoration {
            range,
            state: CommandValidityState::KnownPrefix,
            detail: None,
        }];
        // Defensive regression: even if a future path producer accidentally emits a plain
        // command token, path truth is not authoritative unless the command itself is path-like.
        let paths = [PathDecoration {
            range,
            state: PathValidationState::NotFound,
            resolved: None,
        }];
        let spans = super::semantic_input_spans(text, 11, &snapshot, &commands, &paths);
        assert_eq!(
            spans,
            vec![InputSemanticSpan {
                range,
                kind: InputSemanticKind::CommandPrefix,
            }]
        );
    }

    #[test]
    fn direct_command_path_uses_path_truth_for_command_color() {
        let text = "./tool";
        let range = ByteRange::new(0, text.len());
        let snapshot = SemanticDecorationSnapshot {
            generation: 5,
            text: Arc::from(text),
            spans: Vec::new(),
        };
        let commands = [CommandDecoration {
            range,
            state: CommandValidityState::Unknown,
            detail: None,
        }];
        let executable = [PathDecoration {
            range,
            state: PathValidationState::ExistingExecutable,
            resolved: Some(PathBuf::from("./tool")),
        }];
        assert!(
            super::semantic_input_spans(text, 5, &snapshot, &commands, &executable).contains(
                &InputSemanticSpan {
                    range,
                    kind: InputSemanticKind::CommandExact
                }
            )
        );

        let missing = [PathDecoration {
            range,
            state: PathValidationState::NotFound,
            resolved: None,
        }];
        assert!(
            super::semantic_input_spans(text, 5, &snapshot, &commands, &missing).contains(
                &InputSemanticSpan {
                    range,
                    kind: InputSemanticKind::CommandMissing
                }
            )
        );
    }

    #[test]
    fn semantic_input_ranges_reject_invalid_utf8_boundaries() {
        let text = "é";
        let snapshot = SemanticDecorationSnapshot {
            generation: 9,
            text: Arc::from(text),
            spans: vec![InputSemanticSpan {
                range: ByteRange::new(1, 2),
                kind: InputSemanticKind::CommandExact,
            }],
        };
        assert!(super::semantic_input_spans(text, 9, &snapshot, &[], &[]).is_empty());
    }

    #[test]
    fn semantic_debug_preview_redacts_sensitive_drafts() {
        assert_eq!(
            super::semantic_debug_preview("curl --token secret-value", true),
            "<redacted:25 bytes>"
        );
    }

    #[test]
    fn path_byte_ranges_map_to_unicode_positions() {
        let text = "cat ./папка/file.txt\nprintf ok";
        let start = text.find("./папка").expect("path start");
        let end = start + "./папка/file.txt".len();
        assert_eq!(
            byte_range_to_input_positions(text, ByteRange { start, end }),
            Some(Position::new(0, 4)..Position::new(0, 20))
        );
    }

    #[test]
    fn path_byte_ranges_reject_invalid_utf8_boundaries() {
        let text = "é";
        assert!(byte_range_to_input_positions(text, ByteRange { start: 1, end: 2 }).is_none());
    }

    #[test]
    fn tab_command_title_uses_first_executable_token() {
        assert_eq!(
            command_display_name("cargo test -p nexus-ui"),
            Some("cargo".to_owned())
        );
        assert_eq!(
            command_display_name("  /usr/bin/python3 script.py"),
            Some("python3".to_owned())
        );
        assert_eq!(
            command_display_name("\"/Applications/My Tool/tool\" --version"),
            Some("tool".to_owned())
        );
        assert_eq!(command_display_name("   "), None);
    }

    #[test]
    fn git_summary_reports_worktree_state() {
        let context = GitContext {
            repository_root: Some(PathBuf::from("/tmp/repo")),
            branch: Some("main".to_owned()),
            staged: 2,
            modified: 3,
            untracked: 1,
            conflicted: 1,
            ahead: Some(4),
            behind: Some(2),
            operation: GitOperation::Rebase,
            ..GitContext::default()
        };
        assert_eq!(
            git_context_summary(&context, true),
            "+2 ~3 ?1 !1 ↑4 ↓2 rebase"
        );
    }

    #[test]
    fn backspace_key_normalization_covers_gpui_variants() {
        assert!(is_backspace_key("backspace"));
        assert!(is_backspace_key("delete_backward"));
        assert!(is_backspace_key("BackwardDelete"));
        assert!(!is_backspace_key("delete_forward"));
        assert!(!is_backspace_key("left"));
    }

    #[test]
    fn middle_ellipsis_is_unicode_safe_and_bounded() {
        assert_eq!(ellipsize_middle_text("/tmp/Проект", 32), "/tmp/Проект");
        let shortened = ellipsize_middle_text(
            "/Users/user/Очень-длинная-папка/вложенная-папка/project",
            24,
        );
        assert!(shortened.contains('…'));
        assert!(shortened.chars().count() <= 24);
        assert!(shortened.starts_with("/Users"));
        assert!(shortened.ends_with("project"));
    }

    #[test]
    fn ipv4_highlighting_accepts_only_valid_octets() {
        let segments = ipv4_segments("from 95.182.114.99:22 to 10.0.0.1");
        assert_eq!(
            segments
                .iter()
                .filter(|(_, is_address)| *is_address)
                .map(|(text, _)| text.as_str())
                .collect::<Vec<_>>(),
            vec!["95.182.114.99", "10.0.0.1"]
        );
    }

    #[test]
    fn shell_history_multiline_command_preserves_editor_semantics() {
        assert_eq!(
            history_draft_command(concat!("echo alpha \\", "\n", "  beta\n  gamma")),
            "echo alpha \\\n  beta\n  gamma"
        );
        assert_eq!(history_draft_command("\r\none\r\ntwo\r\n"), "one\ntwo");
        assert_eq!(
            history_display_command("one\n  two\n\nthree"),
            "one ↵ two ↵ three"
        );
    }

    #[test]
    fn nonzero_completed_exit_uses_failure_tint() {
        assert!(super::block_exit_failed(BlockStatus::Completed, Some(1)));
        assert!(!super::block_exit_failed(BlockStatus::Completed, Some(0)));
        assert!(!super::block_exit_failed(BlockStatus::Running, Some(1)));
        assert!(!super::block_exit_failed(BlockStatus::Completed, None));
    }

    #[test]
    fn arrow_key_aliases_cover_gpui_platform_spellings() {
        assert!(super::is_up_key("up"));
        assert!(super::is_up_key("arrow_up"));
        assert!(super::is_down_key("arrow-down"));
        assert!(super::is_left_key("ArrowLeft"));
        assert!(super::is_right_key("ArrowRight"));
    }

    #[test]
    fn composer_auto_grow_limit_tracks_half_window_height() {
        let rows = composer_auto_grow_max_rows(14.0, 1.2, 600.0);
        assert!(rows > 3);
        let metrics = composer_metrics(14.0, 1.2, rows);
        assert!(metrics.total_height <= composer_height_limit(600.0));

        let shorter = composer_auto_grow_max_rows(14.0, 1.2, 420.0);
        assert!(shorter < rows);
        assert!(shorter >= 1);
    }

    #[test]
    fn composer_input_is_content_sized_for_centered_single_row_baseline() {
        let metrics = composer_metrics(14.0, 1.2, 1);
        let content_height = composer_input_content_height(14.0, 1.2, 1, metrics.editor_height);
        assert!((content_height - 16.8).abs() < 0.001);
        assert!(content_height < metrics.editor_height - 2.0);

        let three_rows = composer_metrics(14.0, 1.2, 3);
        let three_row_content =
            composer_input_content_height(14.0, 1.2, 3, three_rows.editor_height);
        assert!((three_row_content - 50.4).abs() < 0.001);
        assert!(three_row_content < three_rows.editor_height);
    }

    #[test]
    fn composer_metrics_follow_native_visual_rows_without_a_fixed_three_row_cap() {
        let single = composer_metrics(14.0, 1.2, 1);
        let six = composer_metrics(14.0, 1.2, 6);
        let many = composer_metrics(14.0, 1.2, 100);
        assert!(six.editor_height > single.editor_height);
        assert!(many.editor_height > six.editor_height);
        assert!(single.total_height > single.editor_height);
    }

    #[test]
    fn composer_visible_metrics_cap_the_entire_composer_at_half_the_window() {
        let visible = composer_visible_metrics(14.0, 1.2, 100, 600.0);
        assert_eq!(composer_height_limit(600.0), 300.0);
        assert_eq!(visible.total_height, 300.0);
        assert_eq!(visible.editor_height, 300.0 - COMPOSER_CHROME_HEIGHT);

        let one_row = composer_visible_metrics(14.0, 1.2, 1, 600.0);
        assert!(one_row.editor_height >= COMPOSER_MIN_EDITOR_HEIGHT);
        assert!(one_row.total_height < visible.total_height);
    }

    #[test]
    fn composer_vertical_navigation_uses_visual_boundary_only_to_enter_history() {
        assert_eq!(
            composer_vertical_route("up", 0, 3, false),
            ComposerVerticalRoute::OlderHistory
        );
        assert_eq!(
            composer_vertical_route("up", 1, 3, false),
            ComposerVerticalRoute::Editor
        );
        assert_eq!(
            composer_vertical_route("down", 2, 3, false),
            ComposerVerticalRoute::Editor
        );
        assert_eq!(
            composer_vertical_route("up", 4, 6, true),
            ComposerVerticalRoute::OlderHistory
        );
        assert_eq!(
            composer_vertical_route("down", 1, 6, true),
            ComposerVerticalRoute::NewerHistory
        );
    }

    #[test]
    fn history_navigation_browses_multiline_candidates_and_restores_draft_cursor() {
        let mut navigation = PromptHistoryNavigation::Browsing {
            values: vec![
                "uv run summary\n  --mode default".to_owned(),
                "uv sync".to_owned(),
            ],
            index: 0,
            draft: "uv Валом".to_owned(),
            draft_cursor_byte: "uv В".len(),
        };

        assert_eq!(
            navigation.step(true),
            PromptHistoryStep::Preview("uv sync".to_owned())
        );
        assert_eq!(
            navigation.step(false),
            PromptHistoryStep::Preview("uv run summary\n  --mode default".to_owned())
        );
        assert_eq!(
            navigation.step(false),
            PromptHistoryStep::RestoreDraft {
                value: "uv Валом".to_owned(),
                cursor_byte: "uv В".len(),
            }
        );
        assert!(!navigation.is_browsing());
    }

    #[test]
    fn history_navigation_escape_restores_original_utf8_cursor() {
        let draft = "echo 🦀 Валом".to_owned();
        let cursor_byte = "echo 🦀 В".len();
        let mut navigation = PromptHistoryNavigation::Browsing {
            values: vec!["echo previous".to_owned()],
            index: 0,
            draft: draft.clone(),
            draft_cursor_byte: cursor_byte,
        };

        assert_eq!(navigation.cancel_and_restore(), Some((draft, cursor_byte)));
        assert!(!navigation.is_browsing());
    }

    #[test]
    fn composer_key_aliases_cover_gpui_and_platform_spellings() {
        assert!(is_enter_key("enter"));
        assert!(is_enter_key("Return"));
        assert!(is_tab_key("tab"));
        assert!(is_up_key("up"));
        assert!(is_up_key("ArrowUp"));
        assert!(is_down_key("down"));
        assert!(is_down_key("ArrowDown"));
        assert!(is_left_key("left"));
        assert!(is_left_key("ArrowLeft"));
        assert!(is_right_key("right"));
        assert!(is_right_key("ArrowRight"));
        assert!(is_escape_key("escape"));
        assert!(is_escape_key("Esc"));
    }

    #[test]
    fn inline_suggestion_accepts_only_a_single_line_exact_continuation() {
        let valid = Suggestion {
            generation: 1,
            replacement: ByteRange::new(0, 6),
            full_text: Arc::from("uv run main.py"),
            suffix: Arc::from(" main.py"),
            source: CompletionSource::History,
        };
        assert!(inline_suggestion_is_safe(&valid, "uv run"));

        let multiline = Suggestion {
            full_text: Arc::from("uv run\nmain.py"),
            suffix: Arc::from("\nmain.py"),
            ..valid.clone()
        };
        assert!(!inline_suggestion_is_safe(&multiline, "uv run"));

        let duplicated_buffer = "uv run start_server --port 8001";
        let duplicate_command = Suggestion {
            generation: 1,
            replacement: ByteRange::new(0, duplicated_buffer.len()),
            full_text: Arc::from("uv run start_server --port 8001uv run start_server --port 8001"),
            suffix: Arc::from("uv run start_server --port 8001"),
            source: CompletionSource::History,
        };
        assert!(!inline_suggestion_is_safe(
            &duplicate_command,
            duplicated_buffer
        ));

        let token_replacement = Suggestion {
            replacement: ByteRange::new(3, 6),
            ..valid
        };
        assert!(!inline_suggestion_is_safe(&token_replacement, "uv run"));
    }

    #[test]
    fn git_review_rows_are_flat_and_uniformly_addressable() {
        let file = GitFileDiff {
            old_path: Some(PathBuf::from("src/lib.rs")),
            new_path: PathBuf::from("src/lib.rs"),
            status: GitFileStatus::Modified,
            additions: 1,
            deletions: 1,
            binary: false,
            hunks: vec![DiffHunk {
                header: "@@ -1 +1 @@".to_owned(),
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 1,
                lines: vec![
                    DiffLine {
                        kind: DiffLineKind::Removal,
                        old_line: Some(1),
                        new_line: None,
                        text: "old".to_owned(),
                        changed_spans: Vec::new(),
                    },
                    DiffLine {
                        kind: DiffLineKind::Addition,
                        old_line: None,
                        new_line: Some(1),
                        text: "new".to_owned(),
                        changed_spans: Vec::new(),
                    },
                ],
            }],
        };

        let rows = git_review_render_rows(&file, GitReviewLayout::Unified);
        assert_eq!(rows.len(), 3);
        assert!(matches!(&rows[0], super::GitReviewRenderRow::HunkHeader(_)));
        assert!(matches!(
            &rows[1],
            super::GitReviewRenderRow::Line {
                hunk_index: 0,
                line_index: 0
            }
        ));
        assert!(matches!(
            &rows[2],
            super::GitReviewRenderRow::Line {
                hunk_index: 0,
                line_index: 1
            }
        ));

        let split_rows = git_review_render_rows(&file, GitReviewLayout::Split);
        assert_eq!(split_rows.len(), 2);
        assert!(matches!(&split_rows[0], GitReviewRenderRow::HunkHeader(_)));
        assert!(matches!(
            &split_rows[1],
            GitReviewRenderRow::SplitLine {
                hunk_index: 0,
                left_line_index: Some(0),
                right_line_index: Some(1),
            }
        ));
    }

    #[test]
    fn internal_commands_are_distinct_from_filesystem_paths() {
        assert_eq!(internal_command_query("/"), Some(String::new()));
        assert_eq!(internal_command_query("/ski"), Some("ski".to_owned()));
        assert_eq!(internal_command_query("/skill "), None);
        assert!(is_internal_command_draft("/skill example"));
        assert!(known_internal_command("/skill example"));
        assert!(!is_internal_command_draft("/usr/bin/env"));
    }

    #[test]
    fn brief_status_keeps_multiline_errors_out_of_prompt_chrome() {
        let status = brief_status(
            "host-call budget exceeded while rendering inventory\nfull diagnostic belongs in panel",
        );
        assert_eq!(
            status,
            "host-call budget exceeded while rendering inventory"
        );
        assert!(!status.contains('\n'));
    }

    #[test]
    fn workspace_search_preview_merges_three_line_context_and_highlights_match() {
        let root = std::env::temp_dir().join(format!("nexus-search-preview-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("src")).expect("create search preview fixture");
        let path = root.join("src/lib.rs");
        fs::write(
            &path,
            "one\ntwo\nthree\nfour needle\nfive\nsix\nseven\neight\n",
        )
        .expect("write search preview fixture");
        let found = WorkspaceSearchMatch {
            id: Uuid::new_v4(),
            relative_path: PathBuf::from("src/lib.rs"),
            line: Some(4),
            column: Some(6),
            preview: "four needle".to_owned(),
            match_start: Some(5),
            match_end: Some(11),
            source: SearchResultSource::Ripgrep,
        };

        let preview = build_workspace_search_preview(
            &root,
            PathBuf::from("src/lib.rs").as_path(),
            "needle",
            &[found],
            3,
            1024 * 1024,
        )
        .expect("build search preview");
        assert_eq!(preview.hunks.len(), 1);
        assert_eq!(preview.hunks[0].start_line, 1);
        assert_eq!(preview.hunks[0].end_line, 7);
        let matched = preview.hunks[0]
            .lines
            .iter()
            .find(|line| line.line_number == 4)
            .expect("matched line");
        assert_eq!(matched.match_ranges, vec![ByteRange::new(5, 11)]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn plain_enter_recovery_removes_only_the_newly_inserted_newline() {
        assert_eq!(
            remove_inserted_newline_before_cursor("echo one\necho two\n", Position::new(2, 0)),
            "echo one\necho two"
        );
        assert_eq!(
            remove_inserted_newline_before_cursor("echo one\necho two", Position::new(1, 8)),
            "echo one\necho two"
        );
    }

    #[test]
    fn remote_shell_history_uses_source_aware_byte_parser_newest_first() {
        let entries = parse_shell_history_bytes(
            ShellHistorySource::Zsh,
            Path::new(".zsh_history"),
            b": 1710000000:0;apt update\n: 1710000001:0;systemctl status ssh\n",
        );
        let values = entries
            .into_iter()
            .rev()
            .map(|entry| entry.command)
            .collect::<Vec<_>>();
        assert_eq!(
            values,
            vec!["systemctl status ssh".to_owned(), "apt update".to_owned()]
        );
    }

    #[test]
    fn terminal_wrap_keeps_emoji_clusters_intact() {
        let text = "ab👨‍👩‍👧‍👦cd";
        let ranges = terminal_hard_wrap_ranges(text, 4);
        assert_eq!(ranges.len(), 2);
        assert_eq!(&text[ranges[0].clone()], "ab👨‍👩‍👧‍👦");
        assert_eq!(&text[ranges[1].clone()], "cd");
    }

    #[test]
    fn terminal_column_hit_testing_never_splits_emoji_cluster() {
        let text = "A👍🏽B";
        let emoji_start = text.find('👍').expect("emoji start");
        assert_eq!(byte_offset_for_terminal_column(text, 1), emoji_start);
        assert_eq!(byte_offset_for_terminal_column(text, 2), emoji_start);
        assert_eq!(
            byte_offset_for_terminal_column(text, 3),
            text.find('B').expect("B")
        );
    }

    #[test]
    fn pure_output_snapshot_skips_semantic_refreshes() {
        assert_eq!(
            snapshot_semantic_refreshes(false, false, false, false, false),
            SnapshotSemanticRefresh::default()
        );
    }

    #[test]
    fn unchanged_live_presentation_does_not_repaint_at_tail() {
        assert!(!snapshot_repaint_required(
            true, false, false, false, false, false, false
        ));
        assert!(snapshot_repaint_required(
            true, false, false, false, true, false, false
        ));
    }

    #[test]
    fn semantic_or_interaction_changes_still_force_repaint() {
        assert!(snapshot_repaint_required(
            false, false, true, false, false, false, false
        ));
        assert!(snapshot_repaint_required(
            false, false, false, true, false, false, false
        ));
        assert!(snapshot_repaint_required(
            false, true, false, false, false, false, false
        ));
        assert!(snapshot_repaint_required(
            false, false, false, false, false, true, false
        ));
        assert!(snapshot_repaint_required(
            false, false, false, false, false, false, true
        ));
    }

    #[test]
    fn lifecycle_snapshot_refreshes_only_relevant_services() {
        assert_eq!(
            snapshot_semantic_refreshes(true, true, false, true, true),
            SnapshotSemanticRefresh {
                clipboard: true,
                history: true,
                workspace_bootstrap: true,
                shell_catalog: true,
                git: true,
            }
        );
        assert_eq!(
            snapshot_semantic_refreshes(false, false, true, false, false),
            SnapshotSemanticRefresh {
                git: true,
                ..SnapshotSemanticRefresh::default()
            }
        );
    }

    #[test]
    fn background_completion_is_acknowledged_once() {
        let block_id = BlockId::new();
        let mut attention = super::BackgroundCompletionAttention::default();
        attention.observe(false, Some((block_id, BlockStatus::Running, None)));
        assert_eq!(attention.failed(), None);
        attention.observe(false, Some((block_id, BlockStatus::Completed, Some(0))));
        assert_eq!(attention.failed(), Some(false));

        attention.acknowledge();
        assert_eq!(attention.failed(), None);
        attention.observe(false, Some((block_id, BlockStatus::Completed, Some(0))));
        assert_eq!(attention.failed(), None);
    }

    #[test]
    fn unread_completion_updates_when_exit_code_arrives_late() {
        let block_id = BlockId::new();
        let mut attention = super::BackgroundCompletionAttention::default();
        attention.observe(false, Some((block_id, BlockStatus::Completed, None)));
        assert_eq!(attention.failed(), Some(false));

        attention.observe(false, Some((block_id, BlockStatus::Completed, Some(2))));
        assert_eq!(attention.failed(), Some(true));
    }

    #[test]
    fn acknowledged_completion_can_be_replaced_by_a_new_background_result() {
        let first = BlockId::new();
        let second = BlockId::new();
        let mut attention = super::BackgroundCompletionAttention::default();
        attention.observe(false, Some((first, BlockStatus::Running, None)));
        attention.observe(false, Some((first, BlockStatus::Completed, Some(0))));
        attention.acknowledge();

        attention.observe(false, Some((second, BlockStatus::Running, None)));
        attention.observe(false, Some((second, BlockStatus::Completed, Some(7))));

        assert_eq!(attention.failed(), Some(true));
    }

    #[test]
    fn ordinary_ansi_rows_use_fixed_terminal_cells() {
        let line = StyledLine {
            runs: vec![
                StyledRun {
                    text: "12:34:56".to_owned(),
                    style: TextStyle {
                        foreground: Some(nexus_domain::RgbColor::from_hex(0x005e_e561)),
                        faint: true,
                        ..TextStyle::default()
                    },
                    hyperlink: None,
                },
                StyledRun {
                    text: " DEBUG".to_owned(),
                    style: TextStyle {
                        foreground: Some(nexus_domain::RgbColor::from_hex(0x0000_d7d7)),
                        bold: true,
                        ..TextStyle::default()
                    },
                    hyperlink: None,
                },
            ],
            wrapped: false,
        };

        let row = terminal_ascii_row_source(&line).expect("printable ANSI row");
        assert_eq!(row.cells.len(), "12:34:56 DEBUG".len());
        assert_eq!(row.columns, "12:34:56 DEBUG".len());
        assert_eq!(row.cells.first().map(|cell| cell.column), Some(0));
        assert_eq!(row.cells.last().map(|cell| cell.column), Some(13));
        assert!(row.cells.iter().any(|cell| cell.style.bold));
    }

    #[test]
    fn terminal_ascii_repertoire_is_printable_and_separator_delimited() {
        let (text, indexed_bytes) = terminal_ascii_repertoire();
        assert_eq!(indexed_bytes.len(), 94);
        for (index, byte) in indexed_bytes {
            assert!((b'!'..=b'~').contains(&byte));
            assert_eq!(text.as_bytes().get(index), Some(&byte));
            assert_eq!(text.as_bytes().get(index + 1), Some(&b' '));
        }
    }

    #[test]
    fn terminal_ascii_row_rejects_contextual_text_and_decorations() {
        let unicode = StyledLine {
            runs: vec![StyledRun {
                text: "λ".to_owned(),
                style: TextStyle::default(),
                hyperlink: None,
            }],
            wrapped: false,
        };
        assert!(terminal_ascii_row_source(&unicode).is_none());

        for style in [
            TextStyle {
                underline: true,
                ..TextStyle::default()
            },
            TextStyle {
                strikethrough: true,
                ..TextStyle::default()
            },
            TextStyle {
                inverse: true,
                ..TextStyle::default()
            },
            TextStyle {
                background: Some(nexus_domain::RgbColor::from_hex(0x0011_2233)),
                ..TextStyle::default()
            },
        ] {
            let line = StyledLine {
                runs: vec![StyledRun {
                    text: "decorated".to_owned(),
                    style,
                    hyperlink: None,
                }],
                wrapped: false,
            };
            assert!(terminal_ascii_row_source(&line).is_none());
        }
    }

    #[test]
    fn glyph_atlas_font_variant_indices_are_stable() {
        let variants = TerminalFontVariant::ALL
            .into_iter()
            .collect::<std::collections::HashSet<_>>();
        let indices = TerminalFontVariant::ALL.map(TerminalFontVariant::atlas_index);

        assert_eq!(variants.len(), TERMINAL_GLYPH_ATLAS_VARIANT_LIMIT);
        assert!(variants.contains(&TerminalFontVariant::NORMAL));
        assert_eq!(indices, [0, 1, 2, 3]);
    }

    #[test]
    fn terminal_chunk_cells_and_row_index_remain_compact() {
        assert!(std::mem::size_of::<TerminalScenePaintCell>() <= 6);
        assert!(std::mem::size_of::<TerminalSceneRowSpan>() <= 8);
    }

    #[test]
    fn glyph_atlas_is_independent_from_viewport_eviction() {
        let mut viewport = super::TimelineViewportPipeline::default();
        viewport.glyph_atlas.typography_signature = Some(7);
        viewport.glyph_atlas.variants[TerminalFontVariant::NORMAL.atlas_index()] =
            Some(Arc::new(TerminalGlyphVariant {
                glyphs: std::array::from_fn(|_| None),
                cell_width: px(8.0),
            }));
        viewport
            .source_chunk_cache
            .insert(5, Err(TerminalSceneRejectReason::Capacity));
        viewport.paint_chunk_cache.insert(5, empty_paint_chunk());

        viewport.recenter_resident_window(&(480..512), 1_000);

        assert!(!viewport.source_chunk_cache.contains_key(&5));
        assert!(!viewport.paint_chunk_cache.contains_key(&5));
        assert!(viewport.glyph_atlas.variants[TerminalFontVariant::NORMAL.atlas_index()].is_some());
    }

    #[test]
    fn viewport_pipeline_keeps_stable_window_without_maintenance() {
        let mut model = super::TimelineVirtualModel {
            startup_title: "stable".to_owned(),
            startup_lines: Arc::new(vec![StyledLine::default(); 1_502]),
            wrap_columns: 153,
            ..super::TimelineVirtualModel::default()
        };
        model.recalculate_item_starts();
        let mut viewport = super::TimelineViewportPipeline::default();
        for index in 700..732 {
            assert!(viewport.item(index, &model).is_some());
        }
        viewport.begin_frame(model.item_count);
        let maintenance_after_first_frame = viewport.cache_maintenance_passes();
        for _ in 0..64 {
            for index in 704..728 {
                assert!(viewport.item(index, &model).is_some());
            }
            viewport.begin_frame(model.item_count);
        }
        assert_eq!(
            viewport.cache_maintenance_passes(),
            maintenance_after_first_frame
        );
        assert!(viewport.cache_item_count() <= super::TIMELINE_VIEWPORT_CACHE_LIMIT);
    }

    #[test]
    fn viewport_pipeline_prunes_when_item_count_shrinks() {
        let mut model = super::TimelineVirtualModel {
            startup_title: "shrink".to_owned(),
            startup_lines: Arc::new(vec![StyledLine::default(); 128]),
            wrap_columns: 80,
            ..super::TimelineVirtualModel::default()
        };
        model.recalculate_item_starts();
        let mut viewport = super::TimelineViewportPipeline::default();
        for index in 80..112 {
            assert!(viewport.item(index, &model).is_some());
        }
        viewport.begin_frame(model.item_count);
        let before_shrink = viewport.cache_maintenance_passes();
        viewport.begin_frame(64);
        assert_eq!(viewport.cache_maintenance_passes(), before_shrink + 1);
        assert!(viewport.item_cache.keys().all(|index| *index < 64));
        viewport.begin_frame(64);
        assert_eq!(viewport.cache_maintenance_passes(), before_shrink + 1);
    }

    #[test]
    fn viewport_paint_chunks_follow_invalidate_from() {
        let mut viewport = super::TimelineViewportPipeline::default();
        viewport
            .source_chunk_cache
            .insert(12, Err(TerminalSceneRejectReason::Capacity));
        viewport
            .source_chunk_cache
            .insert(24, Err(TerminalSceneRejectReason::Capacity));
        viewport.paint_chunk_cache.insert(12, empty_paint_chunk());
        viewport.paint_chunk_cache.insert(24, empty_paint_chunk());

        viewport.invalidate_from(20);

        assert!(viewport.source_chunk_cache.contains_key(&12));
        assert!(!viewport.source_chunk_cache.contains_key(&24));
        assert!(viewport.paint_chunk_cache.contains_key(&12));
        assert!(!viewport.paint_chunk_cache.contains_key(&24));
    }

    #[test]
    fn viewport_chunk_cache_is_pruned_with_resident_window() {
        let mut viewport = super::TimelineViewportPipeline::default();
        viewport
            .source_chunk_cache
            .insert(5, Err(TerminalSceneRejectReason::Capacity));
        viewport
            .source_chunk_cache
            .insert(500, Err(TerminalSceneRejectReason::Capacity));
        viewport.paint_chunk_cache.insert(5, empty_paint_chunk());
        viewport.paint_chunk_cache.insert(500, empty_paint_chunk());

        viewport.recenter_resident_window(&(480..512), 1_000);

        assert!(!viewport.source_chunk_cache.contains_key(&5));
        assert!(viewport.source_chunk_cache.contains_key(&500));
        assert!(!viewport.paint_chunk_cache.contains_key(&5));
        assert!(viewport.paint_chunk_cache.contains_key(&500));
        assert!(viewport.source_chunk_cache.len() <= super::TIMELINE_VIEWPORT_CACHE_LIMIT);
        assert!(viewport.paint_chunk_cache.len() <= super::TIMELINE_VIEWPORT_CACHE_LIMIT);
    }

    #[test]
    fn resident_window_reapplies_hard_limit_for_programmatic_outliers() {
        let mut viewport = super::TimelineViewportPipeline::default();
        let resident = super::TimelineViewportPipeline::resident_window_for(&(480..512), 1_000);
        viewport.resident_window = Some(resident.clone());
        for index in resident.clone() {
            viewport
                .source_chunk_cache
                .insert(index, Err(TerminalSceneRejectReason::Capacity));
            viewport
                .paint_chunk_cache
                .insert(index, empty_paint_chunk());
        }
        viewport
            .source_chunk_cache
            .insert(5, Err(TerminalSceneRejectReason::Capacity));
        viewport.paint_chunk_cache.insert(5, empty_paint_chunk());

        viewport.recenter_resident_window(&(480..512), 1_000);

        assert!(!viewport.source_chunk_cache.contains_key(&5));
        assert!(!viewport.paint_chunk_cache.contains_key(&5));
        assert_eq!(viewport.resident_window, Some(resident));
        assert!(viewport.source_chunk_cache.len() <= super::TIMELINE_VIEWPORT_CACHE_LIMIT);
        assert!(viewport.paint_chunk_cache.len() <= super::TIMELINE_VIEWPORT_CACHE_LIMIT);
    }

    #[test]
    fn viewport_pipeline_recenters_after_crossing_guard() {
        let mut model = super::TimelineVirtualModel {
            startup_title: "guard".to_owned(),
            startup_lines: Arc::new(vec![StyledLine::default(); 1_502]),
            wrap_columns: 153,
            ..super::TimelineVirtualModel::default()
        };
        model.recalculate_item_starts();
        let mut viewport = super::TimelineViewportPipeline::default();
        for index in 100..132 {
            assert!(viewport.item(index, &model).is_some());
        }
        viewport.begin_frame(model.item_count);
        let first_window = viewport.resident_window.clone().expect("resident window");
        let maintenance = viewport.cache_maintenance_passes();

        for index in 116..140 {
            assert!(viewport.item(index, &model).is_some());
        }
        viewport.begin_frame(model.item_count);
        assert_eq!(viewport.cache_maintenance_passes(), maintenance);

        let near_end = first_window.end.saturating_sub(4);
        for index in near_end..near_end.saturating_add(24).min(model.item_count) {
            assert!(viewport.item(index, &model).is_some());
        }
        viewport.begin_frame(model.item_count);
        assert!(viewport.cache_maintenance_passes() > maintenance);
        assert_ne!(viewport.resident_window, Some(first_window));
    }

    #[test]
    fn viewport_pipeline_bounds_cache_while_scrolling() {
        let mut model = super::TimelineVirtualModel {
            startup_title: "stress".to_owned(),
            startup_lines: Arc::new(vec![StyledLine::default(); 1_502]),
            wrap_columns: 153,
            ..super::TimelineVirtualModel::default()
        };
        model.recalculate_item_starts();
        let mut viewport = super::TimelineViewportPipeline::default();
        for start in (0..model.item_count).step_by(24) {
            for index in start..start.saturating_add(32).min(model.item_count) {
                assert!(viewport.item(index, &model).is_some());
            }
            viewport.begin_frame(model.item_count);
            assert!(viewport.cache_item_count() <= super::TIMELINE_VIEWPORT_CACHE_LIMIT);
        }
        assert!(viewport.cache_item_count() < model.item_count);
        assert!(viewport.cache_evictions > 0);
    }

    #[test]
    fn git_badges_require_branch_and_expose_line_statistics() {
        assert_eq!(super::git_changes_badge(&GitContext::default()), None);
        let detached = GitContext {
            repository_root: Some(PathBuf::from("/tmp/repo")),
            detached_head: Some("abcdef123456".to_owned()),
            modified: 1,
            ..GitContext::default()
        };
        assert_eq!(super::git_changes_badge(&detached), None);
        let clean = GitContext {
            repository_root: Some(PathBuf::from("/tmp/repo")),
            branch: Some("main".to_owned()),
            ..GitContext::default()
        };
        assert_eq!(
            super::git_changes_badge(&clean),
            Some(super::GitChangesBadge::Clean)
        );
        let dirty = GitContext {
            changed_files: 3,
            added_lines: 12,
            deleted_lines: 4,
            modified: 1,
            ..clean
        };
        assert_eq!(
            super::git_changes_badge(&dirty),
            Some(super::GitChangesBadge::Dirty {
                files: 3,
                additions: 12,
                deletions: 4,
            })
        );
    }

    #[test]
    fn viewport_pipeline_tracks_only_requested_indices() {
        let mut viewport = super::TimelineViewportPipeline::default();
        viewport.record_request(12);
        viewport.record_request(9);
        viewport.record_request(15);
        assert_eq!(viewport.current_requested_range(), Some(9..16));
        viewport.begin_frame(1_000);
        assert_eq!(viewport.last_materialized_range(), Some(9..16));
        assert_eq!(viewport.current_requested_range(), None);
    }

    #[test]
    fn per_block_syntax_highlighting_is_bounded_and_language_specific() {
        let python = syntax_highlight_ranges("def run(value): # comment", BlockSyntaxMode::Python);
        assert!(python.iter().any(|range| range.tone == SyntaxTone::Keyword));
        assert!(python.iter().any(|range| range.tone == SyntaxTone::Comment));
        assert!(syntax_highlight_ranges("plain text", BlockSyntaxMode::Text).is_empty());
    }
    #[test]
    fn structural_shell_operand_detection_keeps_product_nouns_eligible_for_semantics() {
        assert!(super::shell_operand_is_structural("8.8.8.8"));
        assert!(super::shell_operand_is_structural("./app.log"));
        assert!(super::shell_operand_is_structural("-p"));
        assert!(!super::shell_operand_is_structural("processes"));
        assert!(!super::shell_operand_is_structural("процессы"));
    }

    #[test]
    fn composer_word_range_uses_unicode_word_boundaries() {
        let text = "docker процессы --port 8080";
        let docker = super::composer_word_range(text, 2).expect("docker word");
        assert_eq!(&text[docker], "docker");
        let ru_offset = text.find("процессы").expect("Russian word") + 2;
        let russian = super::composer_word_range(text, ru_offset).expect("Russian word range");
        assert_eq!(&text[russian], "процессы");
        assert!(super::composer_word_range("   ", 1).is_none());
    }
}
