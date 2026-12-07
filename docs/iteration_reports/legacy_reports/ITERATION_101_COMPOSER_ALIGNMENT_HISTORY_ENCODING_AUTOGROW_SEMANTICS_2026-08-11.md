# Iteration 101 — composer alignment, shell-history encoding and AutoGrow semantic paint

Date: 2026-08-11  
Status: PARTIAL pending target-Mac native gates and live GPUI acceptance.

## Source and evidence

The user-supplied `archive_v99.zip` is the sole authoritative source snapshot. The iteration uses `it100run.md` and `curresnt-100-1.png` as runtime/visual evidence. Earlier artifacts were not used as a replacement source; only previously requested history/AutoGrow behavioral invariants were reimplemented on top of the supplied snapshot where they were absent.

The runtime trace establishes two important boundaries. First, after the shell catalog becomes ready the semantic classifier correctly produces `CommandExact` for `uv`, `Subcommand` for `run`, and `ExistingDirectory` for the real `/Users/user/Desktop/Валом/subtitles/` path, and it publishes the corresponding byte ranges. Therefore the missing colors are downstream of classification. Second, the same session later restores a history value containing `Ѓ�алом` and `у�...`, so the corruption exists in the input value before semantic classification and path validation.

## 1. One-row baseline alignment

### Root cause

After the native AutoGrow conversion the composer row retained a minimum editor surface height while `Input` filled that entire surface. The pinned input text element paints its first visual row from the top of its own bounds. The left prompt and inline ghost are separate flex children centered vertically. This creates different baseline geometry even though font size and line height match.

### Repair

Nexus now calculates the visible text-content height from font size, line height and visible AutoGrow rows. The native `Input` itself receives that content height and is centered by the already existing editor flex row. This moves text, caret, selection and hit-testing as one unit. No renderer-only Y offset or mirrored text layer is introduced.

The inline history ghost is emitted only for a true single visual row, not merely a single hard line that has soft-wrapped.

## 2. Shell-history byte decoding

### Root cause

The old local history loader converted the entire file with `String::from_utf8_lossy` before shell-specific parsing. zsh may store history in its metafied byte representation: Meta byte `0x83` escapes the following byte as `byte XOR 0x20`. A valid UTF-8 Cyrillic sequence can therefore be temporarily non-UTF-8 on disk. Lossy UTF-8 decoding destroys those bytes before zsh decoding can restore them.

The observed corruption is byte-exact with this failure mode. For example, a UTF-8 byte in `В` can appear in metafied history as `0x83` plus the XOR-transformed following byte; decoding the metafied stream as UTF-8 first produces the visible `Ѓ�` artifact. The same mechanism explains the observed `ь` → `у�` form.

### Repair

`parse_shell_history_bytes(source, path, bytes)` is the shared local/SSH entry point.

For zsh, Nexus splits physical records, reverses Meta escaping first, then performs strict UTF-8 validation, and finally feeds the decoded text to the existing extended-history/multiline parser. A malformed trailing Meta byte invalidates that physical record rather than poisoning following history.

For Bash, valid UTF-8 records are preserved exactly. Bash history does not self-describe arbitrary legacy encodings, so invalid records are skipped rather than guessed or repaired with U+FFFD. This is safer than presenting a visually corrupted command that the user might execute. A custom `$HISTFILE` is associated with the active `zsh`/`bash` shell first, with filename inference only as a fallback.

Regression tests cover the exact Cyrillic byte forms from the supplied runtime evidence, soft sign restoration, malformed zsh Meta and valid/invalid Bash neighbors.

## 3. Semantic foreground in AutoGrow

### Root cause

The Nexus classifier remained correct. The renderer seam did not: upstream `gpui-component 0.5.1` `highlight_lines` historically exits for every input mode except `CodeEditor`. The earlier custom semantic-range merge lived after that mode gate. Native composer AutoGrow therefore bypassed custom semantic styles even though Nexus published correct ranges.

### Repair

The exact-version patch now clips Nexus custom ranges to the current visible byte interval before mode dispatch.

- AutoGrow/TextArea returns non-empty custom semantic styles directly. There is no syntax layer to merge in these modes, so no additional combine/allocation pass is required.
- CodeEditor retains its syntax highlighter and diagnostic presentation. Nexus custom semantic foreground is merged as the host override layer.
- The idempotent setter only notifies when normalized custom ranges actually change.
- Per-frame paint logs stay on the explicit `nexus::composer_semantic_paint` TRACE target; ordinary semantic DEBUG remains change-driven.

The semantic product policy is unchanged: exact/live-prefix command green, authoritative missing first command red, known second subcommand turquoise, existing path pale green, ordinary arguments/options and missing paths neutral.

## 4. Duplicate semantic work

The trace contains paired identical semantic generations around programmatic history restoration and clear operations. `InputState::set_value` already emits `InputEvent::Change`, whose Nexus subscriber reconciles AutoGrow and updates semantic state. Several callers then manually repeated `update_editor_snapshot`.

Iteration 101 removes the redundant manual publication on history preview mutation, prompt clear and Shift+Enter newline. This is intentionally not a global text-only dedupe: the same text can need reclassification later when shell diagnostics/catalog authority changes. No typing debounce was added.

## 5. Multiline history and AutoGrow invariants retained

Because `archive_v99` is authoritative and did not contain all behavior from the immediately preceding requested iteration, the required behavior was reimplemented rather than copying the old tree wholesale. The composer keeps an explicit Editing/Browsing history state, frozen draft and UTF-8 cursor restore, visual-row boundary routing, selection ownership, Right/Left/mouse/Escape transitions, AutoGrow shrink-to-one reconciliation, dynamic half-window maximum rows and native internal scrolling.

## 6. Validation boundary

Dependency-free source contracts, Python/model gates and shell/TOML syntax checks can run on the packaging host. Native Rust, Clippy, zsh parsing and live GPUI rendering cannot be proven here because the host lacks Cargo/Rust/zsh and is not the target macOS runtime. Promotion to `current` therefore remains blocked until the target-Mac matrix in `BUILD_AND_VALIDATION_NOTE.md` passes.

The transitive future-incompatibility warnings reported for pinned dependencies are recorded but intentionally not addressed by a broad GPUI dependency upgrade in this focused iteration.
