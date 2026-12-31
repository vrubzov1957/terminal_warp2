# Iteration 182 — Git Review chrome, tab naming, pane history, shortcuts, macOS folder service, GPUI 0.3.0

- **Product version 0.1.182.** `[workspace.package].version` in `Cargo.toml` and the workspace
  entries in `Cargo.lock` advance from `0.1.181` to `0.1.182`.
- **Git Review sticky file pill.** While the diff is scrolled, a small floating pill centered at
  the top of the visible diff names the file that owns the top visible row, with the theme
  background/text and border and fully rounded corners. The relative path is rendered with the
  directory prefix muted and the file name in the theme foreground. Clicking the pill opens the
  file (as a project in Zed when the Zed CLI is installed and quickly detectable, otherwise the
  system default application); Alt/Option-click reveals the file in the system file manager. The
  same Zed-first file open applies to the file-header links.
- **Git Review vertical scrollbar.** The diff body now renders a vertical scrollbar bound to its
  own scroll handle, kept in sync with wheel and keyboard scrolling. It uses the diff body's
  overlay bounds as its viewport, so the track stays on the visible right edge even though the
  horizontally scrolled diff list is wider than the panel.
- **Pixel-smooth terminal scrolling by default.** `TerminalConfig::default().scroll_mode` is now
  `ScrollMode::Smooth`; existing configs keep their stored mode.
- **Tabs can be renamed.** The tab context menu offers Rename Tab; the tab's title turns into an
  inline editor inside that tab (no dialog or overlay), with a blinking caret, mouse selection
  and Cmd/Ctrl+A/C/V. An already-renamed tab starts with its saved custom name; an automatic tab
  starts from an empty field. Enter or clicking elsewhere commits, Escape cancels, and leaving
  the field empty restores the automatic folder/program name. A custom name is shown regardless
  of the running program or path, with the cwd path still shown faintly on the right, and it
  persists through layout/archive round trips.
- **SSH hosts default to Enhanced blocks; Classic SSH accepts keyboard input.** Newly added
  hosts (and `ssh_config` imports) preselect Enhanced Bash blocks by default (Windows hosts still
  use Classic, and any failed Bash probe falls back to Classic). Classic SSH host tabs previously
  accepted no keyboard input at all — neither terminal nor composer owned input in Classic mode —
  and now route keystrokes, Ctrl+C, Tab and paste directly to the SSH PTY. Existing saved hosts
  keep their stored mode.
- **Untracked files count as additions.** The Git change badge now adds the line count of new
  untracked files (binary files skipped, large files capped) instead of showing `1 +0 -0`.
- **Pane-first command history with global fallback.** Up/Down in a local pane walks its own
  history first (keyed by the stable daemon `pane_key` plus the pane's blocks), so it does not
  suggest commands typed in a sibling split pane before its own. Once own matches run out — or
  when the tab/pane has no history of its own yet, or only global/older `pane_key = NULL` rows
  exist — Up/Down continues into global history (Nexus local history across tabs and the global
  shell history files), for both an empty draft and a typed prefix. `Ctrl+R` stays global search.
- **New-tab and new-session shortcuts.** `Cmd+N` (`Ctrl+N` off macOS) now creates a new tab, the
  same as the `+` button; `Cmd+Option+N` (`Ctrl+Alt+N`) opens a new session; `Cmd+T` stays Quick
  Open. Hints and the shortcut settings table follow the same platform mapping.
- **macOS Finder/Services "New Nexus Tab Here".** `packaging/macos/Info.plist` declares the
  service and the new `nexus-macos-services` crate registers an AppKit services provider that
  forwards the selected folder to the running window as a new local tab.
- **Centered agent-status ring.** The tab status ring and inner dot are laid out with explicit
  concentric offsets, so the dot no longer appears off-center.
- **Official GPUI 0.3.0 and Rust 1.100.** The workspace pins `gpui =0.3.0`,
  `gpui_platform =0.3.0`, `gpui-component =1.2.0` and `gpui-base =1.2.0`; the semantic composer
  seam is ported to `gpui-base 1.2.0`; `rust-toolchain.toml` and `rust-version` pin Rust 1.100.
  ADR-0109 records the migration and supersedes ADR-0033; ADR-0110 records the iteration-182
  product/data decisions.

# Iteration 181 — Git Review context menu opens at the mouse press position

- **Product version 0.1.181.** `[workspace.package].version` in `Cargo.toml` and the workspace
  entries in `Cargo.lock` advance from `0.1.159` to `0.1.181`, per the user request.
- **Git Review right-click menu position.** The Copy / Select all menu now anchors to the Git Review
  overlay's own bounds instead of the timeline's stale `content_bounds`: it opens next to the
  window-space mouse-down point, converts to overlay-local pixels for split/restored panes, flips
  left/above at an edge, and clamps inside the pane with a margin so it never extends past the
  screen edge. Shared pure helper `context_menu_origin` with unit tests; ADR-0108.

# Iteration 180 — Restored tab status, persisted Git Review pane, tab-scoped prompt history

- **Inactive restored tabs show live status with a running daemon.** The daemon `PaneInfo` now
  carries the newest running command, and the GUI polls `ListPanes` off the UI thread while any
  restored tab is dormant. Running program names, dots/spinner, agent state, running-pane counts
  and cwd reach inactive tabs without opening them.
- **Git Review survives restarts and cold shells.** The open review and repository root are
  persisted in the daemon layout (`LayoutPane.git_review_root`, `SetPaneGitReview`) and in the
  session archive, restored on activation, layout adoption and project restore, and shown as the
  `Git` tab title on dormant tabs. Closing the review clears the marker.
- **Tab-specific Up/Down history works with splits and the daemon model.** All panes of a tab
  share one `tab_lineage_id`; dormant archive saves keep the daemon pane key, pane list, split
  tree and lineage instead of replacing them; local Up/Down reads the tab's own history (lineage
  hot cache, pane blocks, persistent history by lineage) and no longer falls back to the global
  shell-history file. Direct SSH and remote-daemon panes keep host/template history. Ctrl+R
  remains the global history search.

# Iteration 179 — Git Review live edits, text selection/copy, file links, tab status across panes

- **Git Review updates after in-place edits.** The Git worker now hashes the dirty paths, their
  size/mtime and the index mtime into `GitContext.worktree_fingerprint`; a change triggers the
  existing silent review refresh. Editing a typo in an already modified file refreshes the diff
  without a new dependency or extra `git` process.
- **Git Review text can be selected and copied.** Drag selects text across the diff rows with a
  highlight; Cmd/Ctrl+C copies, Cmd/Ctrl+A selects all, and right-click opens a menu with `Copy`
  and `Select all`. Selection is cleared when rows change or the review closes.
- **File headers are links.** Plain click or Cmd/Ctrl+click on the file name opens the file; plain
  click or Cmd/Ctrl+click on the parent path opens its folder in the system file manager;
  Alt/Option+click opens the folder from either part. Dragging from a header still selects text,
  and the pointer turns into a hand over links.
- **Tab status follows any pane in the tab.** The tab spinner/dot no longer disappears when focus
  moves to an idle pane of the same split; 2–3 running panes show overlapping dimmer dots and the
  title gutter widens for them.
- **Git Review names the focused tab.** While the review is open in the focused pane, the tab
  primary name is `Git`; the dim path stays the pane working directory.
- **Code syntax highlighting in Git Review is deferred.** The workspace has no ready
  multi-language highlighter or grammar dependency (only the shell command lexer for the
  composer); adding one is a separate dependency decision.

# Iteration 178 — coding-agent integration, agent status in tabs, horizontal dot gap, macOS header drag

- **Coding agents can report live state and a session title.** A new Rex-compatible `OSC 7501`
  terminal sequence and `nexus agent report` command write an agent status record into the pane
  snapshot. The tab title uses the reported session title while the agent is active, and
  `nexus inspect` shows the same record.
- **Agent state has its own tab marker.** The command activity dot stays solid (running / success /
  failure); the agent state is an outer ring around it (working accent, blocked warning, done
  success, error danger), or a ring alone when no command is running. The tab tooltip lists the
  agent state, program, title and message.
- **Skill and hooks are managed by the CLI.** `nexus skill setup`, `status`, `remove` and `show`
  install a small skill stub that points at the dynamic guide from `nexus __internal skill`, add
  fail-open `SessionStart` hooks for Claude Code, Codex and Gemini CLI, and install the OpenCode
  plugin. Paths follow `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `OPENCODE_CONFIG_DIR`, `XDG_CONFIG_HOME`
  and `PI_CODING_AGENT_DIR`; existing hooks and unrelated settings are preserved. Pi gets the skill
  only because it has no hook mechanism used here; Aider is not integrated.
- **Horizontal tab titles clear the status dot.** The title gets a left gap when the activity dot or
  agent ring is visible; the vertical rail is unchanged.
- **The macOS window drags by its header again.** The header uses app-owned titlebar drag
  (`app_owns_titlebar_drag` plus explicit `start_window_move()` on blank header regions) instead of
  toggling native window movability, with no visual change. This covers the horizontal top bar
  (traffic-light inset and tab gap) and, for vertical tabs, the traffic-light band above the rail
  and the blank middle of the rail header row; the Settings titlebar keeps its drag strip and blank
  middle. Tab drag and double-click on the tab gap keep working.

# Repository hygiene — no machine-specific values in tracked files

- **Local paths, hosts and test addresses were removed from the repository.** Absolute home
  directories, the Windows bench checkout path, its SSH user, the LAN address and the public test
  server IP are replaced with neutral placeholders (`$HOME/...`, `D:/dev/terminal_warp2`,
  `203.0.113.10`). Historical reports keep their meaning but no longer point at a real machine.
- **The Windows bench is configured locally.** `scripts/windows-check.sh` now requires
  `NEXUS_WIN_HOST` and `NEXUS_WIN_USER` and reads an optional, git-ignored
  `scripts/dev-env.local.sh`. Copy `scripts/dev-env.example.sh` once per machine; each iteration can
  supply its own host and paths without committing them.
- **Test fixtures use neutral accounts and folders.** `/Users/example`, `C:\Users\example` and
  `Desktop/subtitles` replace the personal home, Windows account and document folder. The Cyrillic
  history regression still exercises metafied bytes, now against a neutral folder name.
- **Personal sibling projects are no longer named.** `.llm/project.json` refers to a sibling
  reference project and a local Warp checkout instead of concrete directories.

# Iteration 177 — Git Review focus and live refresh, tab labels, remote host removal, running spinner

- **Git Review text clicks focus the pane.** Clicking the diff, its header or the search box focuses
  the review pane like clicking the pane header; the click and wheel handlers no longer leave the
  pane card behind an occluding hitbox and do not apply scroll twice.
- **Git Review follows Git state changes.** While the review pane is visible, a commit, reset or
  working-tree edit refreshes the diff in the background; scroll position is kept, unchanged
  snapshots are not rebuilt, and a failed silent refresh keeps the last good diff.
- **Tab labels follow the Rex layout.** Tabs (horizontal strip and vertical rail) show a bright
  primary name followed by the working directory in dim text, left-aligned and clipped on the
  right; the user's home folder appears as `~`. A new Appearance setting, off by default, uses the
  shell interpreter name (`zsh`, `bash`, …) for an idle local tab instead of the folder name.
- **Remote hosts can be removed from the session list.** Right-click a remote host row or remote
  session row and choose `Remove Remote Host…`; after confirmation the host is removed from
  `hosts.json`, its sessions and tabs close, cached tunnels drop, and the window keeps a local
  session. The remote daemon keeps running until `nexus server uninstall` is run on the server.
- **Running commands can show a spinner in the tab icon slot.** A new Appearance setting, off by
  default, replaces the tab icon with a rotating spinner while a command runs; the spinner takes
  the tab icon colour (including a custom tab colour). The spinner is its own tiny view, so only it
  repaints per animation frame, not the workspace.

# Iteration 176 — OSC 52 dialog, Git Review scrolling, remote daemon sessions, remote Tab completion

- **The OSC 52 clipboard confirmation is a real modal.** The dialog is centred inside the pane with
  its own background and styled buttons, no stray text, and it owns focus: every key is swallowed
  while it is open, Escape denies, Enter allows, and both paths return focus to the terminal.
- **Git Review scrolls like an editor diff preview.** A single wheel handler drives both axes, so a
  gesture never scrolls diagonally and no tick is applied twice; horizontal scrolling works across
  the full diff width with a draggable scrollbar, and clicking anywhere on the diff focuses the
  review (Escape closes it).
- **Git Review file headers show per-file counters.** Green `+N` and red `-N` sit directly after the
  file name.
- **Remote daemon sessions are remote.** The session starts in the server home, `cd ~` and paths are
  the server's, the tab, pane header and session switcher identify the host, and the session is
  grouped under its host instead of "This Mac".
- **Tab completion works in remote sessions.** With a Nexus-verified integration the host-side
  completion protocol runs and mirrors the completed buffer; otherwise the raw Tab key is forwarded
  to the remote shell instead of opening the local filesystem selector.

# Iteration 175 — terminal geometry, Git Review rewrite, focus and cwd fixes

- **Startup terminal margins are stable.** Rich output rows now use the same
  `timeline_output_horizontal_padding_px` inset as the direct terminal scene, so the first frames
  no longer start with a wider side margin that shrinks after a couple of seconds.
- **The terminal tail has breathing room without lifting the viewport.** A 10 px (scaled) trailing
  inset is owned by the last timeline item's footer, not by a fixed gap above the composer; smooth
  pixel scrolling can still bring output text right up to the composer edge.
- **Git Review is a single virtualized list with search.** All changed files and their diff lines
  render in one fixed-row `uniform_list` with a per-file name/path header; the title, mode/layout
  switches, file sidebar, detail header and Esc button are gone. The only top chrome is a search
  field with previous/next navigation and match highlighting across paths, hunks, additions,
  removals and context lines (ADR-0096).
- **Restarts keep the tab's real folder.** Restore prefers the archive snapshot cwd over a legacy
  daemon layout cwd, restored local panes spawn in that folder, and the daemon layout now mirrors
  cwd updates through `LayoutCommand::SetPaneCwd` (ADR-0097).
- **Git change counters follow working-tree edits.** The active pane polls Git context on a short
  cadence while visible, so files changing every couple of seconds (for example from opencode)
  update the header badge without waiting for a shell block or HEAD change.
- **Input cursor defaults to a block.** `TerminalConfig.cursor_style` defaults to `Block`, with a
  `cursor_style_explicit` marker so old default configs migrate while an explicit Beam/Underline
  choice in Settings is kept.
- **Tab close and pane focus behave.** Closing a background tab preserves the active tab; closing
  the active tab selects the next/previous tab in the session strip. Pane focus is captured before
  child mouse handlers, so clicking anywhere in a pane (including a TUI such as opencode with mouse
  reporting) focuses it and clears the dim state.
- **Tab kind icons stay visible.** Local tabs no longer replace their kind icon with a connection
  spinner while a newly split shell starts (including the Git Review split).

# Iteration 174 — visible UI text moves into the embedded Russian catalog

- **The interface actually changes language.** Settings rows and descriptions, hosts/SSH management,
  the AI panel, session menus, dialogs, notifications, the pane composer, block menu, mini-app
  panel, Workspace Search, Git Review and About now render labels and messages through
  `nexus_i18n::tr` / `tr_args` instead of bare English literals. Technical data — commands, paths,
  action ids, keycaps, glyphs, logs and terminal output — stays English (ADR-0095).
- **Dynamic text keeps its values.** Status sentences use named placeholders (`{count}`, `{name}`,
  `{error}`, `{path}`), so counts, paths and error details are interpolated in Russian rather than
  frozen into the id. Helper-rendered labels and settings descriptions are translated inside their
  match arms so the audit still sees the literal id.
- **The catalog audit sees data labels.** `scripts/i18n_catalog.py` now scans settings search
  titles/keywords, `shortcut!` labels and groups, and session-menu rows that are translated at
  render time. The stale `Search commands, tabs and settings…` key is replaced by the real
  `Search commands…` placeholder.
- **The audit is a build gate.** `scripts/check.sh` runs `python3 scripts/i18n_catalog.py --check`;
  missing, empty, duplicate or placeholder-mismatched Russian ids fail the gate. `ru.json` now
  covers every scanned id instead of the earlier 65-entry sample.

# Iteration 173 — block menu toggle, composer inset, split chrome, SSH probe and build identity

- **The block menu closes on the second click.** The deferred dismiss layer closed the menu on
  mouse-down, then the same click reached the ⋮ toggle with an empty state and re-opened it. Both
  block-header toggles (transcript and virtual Blocks timeline) now record the dismissing click
  (block, position within 2 pt, 400 ms) and consume it once, so click / close / open behaves.
- **The timeline reaches the composer.** The half-row `TIMELINE_BOTTOM_AIR_ROWS` band is gone in
  both scroll modes; line mode keeps only its whole-row remainder (measured 18 px) and smooth mode
  stops at the descender (6 px).
- **Split/close motions freeze one header state.** `freeze_pane_header_widths` uses the settled
  leaf rectangle for every pane, lays the header out at that frozen width during the motion, and
  skips `text_ellipsis`/`text_ellipsis_start` until settle. The header no longer reflows or
  re-measures text per frame (ADR-0094).
- **Windows keeps SSH working without ControlMaster.** The broker no longer refuses to start when
  the installed client cannot multiplex: sessions use a direct `ssh -tt` (no `-S`, no `BatchMode`,
  with port/identity/jump/host-key options repeated), and the capability probe runs even if broker
  startup fails. Only a truly missing client produces the "install OpenSSH" toast; SFTP and remote
  file errors explain that multiplexing is required (ADR-0092).
- **About shows the build identity.** A `nexus-ui` build script compiles in commit, dirty marker,
  timestamp, profile, target and enabled modules; the About page shows Build, Built, Profile,
  Modules and Package alongside the existing rows. All packaging scripts stamp the UTC build time
  and package form, including CI through the same scripts (ADR-0093).

# Iteration 172 — Windows ConPTY parity, remote command evidence and tab chrome

- **ConPTY strips the alternate-screen switch; Nexus now recognises the repaint.** A raw capture
  proved `opencode` emits `ESC[?1049h`, but the bytes Nexus receives from its own ConPTY contain
  only `ESC[?25l ESC[H …`. A hidden cursor plus absolute addressing (or a full-screen erase) after
  the trusted `C` marker now enters a synthetic `AlternateScreenCapture`; the next prompt marker
  ends it. Fullscreen TUIs paint the capture surface without a timeline scrollbar on Windows.
- **Native Windows commands get a real console interrupt.** `ping -t` reads console input records
  and does not treat an ETX byte as Ctrl+C. Block-mode local commands now use
  `SessionHandle::interrupt_native()` (`AttachConsole` + `GenerateConsoleCtrlEvent`), with the ETX
  byte as fallback. Fullscreen capture keeps the single ETX path. The verification run stopped
  `ping 8.8.8.8 -t` and returned to the prompt.
- **Restored inactive tabs keep their folder.** `effective_cwd` prefers the live snapshot, then the
  archived context, then the spawn cwd; the restore loop seeds an empty archive snapshot from the
  persisted pane kind. An inactive tab no longer shows `/` on macOS or `Nexus Terminal` on Windows.
- **The scrollbar thumb is stable.** `TimelineViewportPipeline` keeps a painted-height sample per
  item index instead of an EMA over the visible window, so the thumb no longer drifts after a
  command or while scrolling.
- **Fast scrolling no longer crosses a zero-height gap.** End-spliced rows are marked stale; the
  first wheel or selection drag stamps the terminal row pitch on the list before GPUI converts the
  delta. The palette reveals its selected row from painted bounds, so arrow keys cannot walk the
  selection off screen.
- **Windows finds its OpenSSH client.** Discovery probes `%SystemRoot%\System32\OpenSSH`, the
  stand-alone OpenSSH directories and Git's `usr/bin` before relying on the GUI PATH.
- **The tab context menu can toggle vertical tabs.** A checkable “Vertical tabs” row calls the
  existing action.
- **Command validity follows the shell family.** PowerShell and cmd match command names without
  case for highlighting, catalog lookups and completion, and insert the lowercase spelling.
  POSIX shells stay case-sensitive, including Bash on a Windows host.
- **Remote exact commands use the curated dictionary.** `KnownDictionary` paints an exact curated
  word green without claiming a verified executable; the local PATH still never colors remote
  words. Enhanced-SSH Tab now reaches the host line editor: Nexus clears the draft, sends it plus
  Tab and a private report key, and the Bash integration answers with the completed Readline
  buffer, which the composer applies only while the draft is unchanged. The binding is advertised
  on Bash 4+; Bash 3.2 keeps the local selector. ADR-0091 records the contract.
- **The block filter matches the other controls.** The popover is 26 pt high with 10.5 pt text,
  268 pt wide and `rounded_lg`, in both the transcript and virtual block renderers.

# Iteration 169 follow-up — Tab completion is a selector session


- **Tab no longer changes the composer before you choose.** `cat ass` + Tab used to auto-accept the
  lone `assets/` match, replace the word with `assets/` and reopen the menu inside it with an empty
  filter; Esc could not bring `ass` back. Tab now always opens the selector: the composer keeps
  `cat ass`, the filter shows `ass`, and `assets/` is the selected row. Enter or a click commits;
  Esc closes and leaves the composer untouched.
- **Directories are entered inside the selector.** Tab or Right on a directory shows its contents
  with a muted accent chip for the directory prefix (`assets/`), one level at a time. Backspace on
  an empty filter returns to the parent with the child name restored as the filter; at the session
  root it closes. No recursive nested dump and no secondary surface.
- **The filter matches what is visible.** Path rows show the name relative to the scanned directory
  (`components/`), while accepting inserts the full typed path (`src/components/`). A request is
  made once per directory level; typing stays local and instant. Hidden entries are included only
  when the filter starts with `.`.
- **Completion and highlighting now share one token model.** The public
  `nexus_intelligence::completion_anchor` is built on the existing shell lexer, so wrappers
  (`sudo cat ass`), `VAR=value`, control operators (`ls|gr`), quotes and `--flag=value` agree with
  command highlighting. Only the value after `=` is replaced.
- **Windows is kept in scope.** Prefix splitting and the parent walk accept `/` and `\`, preserve
  drive and UNC roots, and keep backslashes verbatim in the search text. The existing quoter owns
  insertion quoting.
- **Deleted the old fast path.** `single_tab_match_is_acceptable`, `accept_single_tab_completion`,
  `reopen_tab_completion_inside_directory`, `TabCompletionIntent`, the descend-depth bound and
  `CompletionBatch::directories_only` are gone. The decision and its rejected alternatives are
  recorded in ADR-0088.

# Iteration 171 — line-mode text rows start on the same grid as the scroll

- **Command rows no longer get cut in half.** Iteration 170 put every *item* on the terminal row
  grid and snapped every scroll offset, but a block header still padded its command text band by
  half a row above and below and centered the text. The command glyph rows therefore ran at
  `n + 0.5` rows while the clip edge ran at whole rows, so a viewport edge inside the band sliced
  `$ cd ..` or `$ j run-package` through the middle even though the surrounding output was whole.
  The command band is now exactly its wrapped row count, the text starts one whole status row below
  the item top, and the breathing room is one whole empty row after the command. The header keeps
  the same total height, so output rows do not move. Hit-testing uses the same offset.
- **The remote startup title is one row.** It used to sit centered inside a two-row card, which put
  the title line at a half-row offset for the same reason. It is now a one-row card between a
  one-row gap above and below: still a three-row item, but its text is on the scroll grid.
- **The invariant is pinned.** A unit test checks integer and fractional pitches: status row,
  every command text row, the command band, the whole header and the first output row are all exact
  row multiples. The visual harness can now log the list viewport (`NEXUS_TIMELINE_DEBUG_BOUNDS=1`)
  so its height and top offset can be asserted against the row.

# Iteration 170 — line scrolling keeps the row grid everywhere

- **A scrollbar drag no longer leaves half a row.** Line mode quantized the wheel but the thumb
  drag, block-footer reveal, selection auto-scroll and anchor restoration wrote raw pixels into the
  list. A drag could leave the viewport 1.5 px into a row, so the first line was cut at the top and
  the last at the bottom until the next wheel event. The row snap now runs in the paint pass on
  every concrete line-mode offset, after layout applied whichever scroll API produced it, so every
  one of those paths settles on the same grid as the wheel. Smooth mode is untouched.
- **The thumb drag itself is quantized.** `TimelineScrollbarHandle` carries the row pitch and snaps
  `offset_in_item` before it reaches `ListState`; the thumb and content can no longer disagree by a
  sub-row remainder.
- **Selection auto-scroll moves in whole rows.** The edge ramp multiplied the row by a fractional
  pointer penetration, so dragging a selection past the viewport edge produced a partial row on
  every tick. The row count is rounded, and the unit test asserts `step % row == 0`.
- **The SSH/remote startup card is a whole number of rows.** Its title and banner lines used raw
  3/2/1 paddings and a 12 px line box, which only matched the grid at the default font size; every
  block below the card was shifted at any other pitch or zoom. The title is now a three-row band
  (one row of top gap plus two rows of card) and each banner line is its wrapped rows plus one
  closing row, all computed from the live terminal row.

# Iteration 169 — word-aware completion, an honest composer grip, remote command truth and a TUI that fills its pane

- **Tab completion knows the word under the caret.** The selector used to open with an empty filter
  even when the user had already typed `folde`. It now prefills the filter with the token after the
  previous whitespace, so `cd folde` + Tab lists `folder1/`, `folder2/` immediately, and accepting a
  row replaces that whole word. Tab after a space still starts with an empty filter and the full
  command/file rules. A single match auto-accepts only while the prefilled filter is untouched; any
  edit keeps the list open.
- **The composer grip no longer doubles the panel.** The manual minimum was 72 px while the empty
  composer is 36 px, so a 1 px drag clamped to exactly twice the natural height and the panel could
  never shrink below it. The floor is now the natural one-row height, a drag at or below it returns
  to Auto, and a double-click clears the manual height.
- **A manual composer height stays in the pane that owns it.** The height lived in the shared
  `AppConfig`, and `apply_config` assigned that config to every pane, so one drag leaked across
  tabs. It is now `PaneView::composer_manual_height`; the config value is only the startup default
  and the persisted value. A settings save no longer changes live composer geometry.
- **Remote command highlighting stops borrowing the local PATH.** An SSH pane with no verified
  environment catalog used the local executable list, so `hto` was green because the developer's
  machine has it, while `htop` was neutral. Remote prefix claims now come only from a verified
  remote shell catalog (aliases, functions, builtins); with no catalog they are neutral, never red,
  and never the local machine's answer.
- **SSH panes show which OS they are on.** A small muted platform icon sits left of `Blocks` in the
  pane header, using the runtime platform the connection reported and falling back to the host's
  configured or inferred platform. Local panes render nothing. The tooltip names the host OS
  (`Ubuntu host`); the coloured platform tile stays in the Hosts manager.
- **A full-screen TUI paints edge to edge, like Rex.** Alternate-screen edge cells now extend their
  background into the capture surface: the top and bottom insets, the left and right insets and the
  sub-row remainder take the neighbouring cell's colour, while glyphs stay on the grid. The
  extension is clipped to the pane surface and gated on the alternate screen, so the primary screen
  keeps the neutral inset and coloured shell output never bleeds into the chrome.
- **The extended background follows the pane's rounded bottom corners.** GPUI's `overflow_hidden`
  is a rectangular scissor, so a square edge quad painted over the card's rounded border at the
  bottom-left and bottom-right. The first and last bottom-row spans now carry the card's inner
  corner radius (10 pt × zoom minus the 1 px border, shared with `render_pane_card`), leaving the
  border stroke visible and the TUI background seamless with the card.
- **The trackpad gets one wheel row per row, not one per gesture.** A Mac trackpad reports 1–4 px
  deltas at ~120 Hz; rounding each event threw a slow swipe away and let it fall through to the
  history list, while a momentum frame collapsed many rows into one SGR notch. A per-pane
  accumulator keeps the remainder, sends one SGR wheel report per whole row, and resets on a 400 ms
  pause or a direction change. The gesture is consumed whenever the TUI claims the wheel, even
  before a whole row accumulates.
- **Automation commands no longer reopen the shell gate.** `run_programmatic_command` submitted
  through the session but did not mark the submission, so a long-running program regressed the
  composer to `Starting shell…` and rejected later commands. It now records the submission exactly
  like the composer.
- **The i18n test helper actually serializes.** `with_language` claimed to serialize the tests that
  change the process-wide language but took no lock; under the workspace parallel test load
  `russian_catalog_translates_known_messages` could observe `English` and fail. A `static Mutex`
  makes the gate deterministic.

# Iteration 168 — honest scroll geometry and a working durable archive

- **The scrollbar no longer lies about a long block.** The ghostty surface counted page evictions
  twice when it advanced the scrollback trim base, so a 60 000-line `seq` reported 106 952 logical
  rows. The timeline therefore painted ~1.8× the real line count, the thumb shrank while the block
  finished and the position jumped. The tracked bottom-row delta is now the only trim authority:
  the same block reports 60 002 items and the count is stable at completion.
- **A block longer than the scrollback ring keeps its body.** The ghostty path never streamed rows
  into the durable store while a command ran, so completion could freeze only the engine tail and
  the timeline painted the gap as blank rows. A live capture now hands every history row to the
  store as it scrolls off, in chunks that never exceed half the history ring.
- **A pre-156D archive no longer disables the durable store.** Version-1 chunks used to turn the
  whole store off, which silently sent every completed block back to full in-memory retention: a
  live app with seven panes retained ~1.6 GB while `output.sqlite3` was not even open. The store
  now migrates legacy chunks in place on first open and logs how many it rewrote, so completed
  blocks keep a 512-row preview and the rest stays on disk.
- **The inflating scroll anchors are gone.** With exact absolute row ids the completion path
  applies a small, correct identity remap instead of a huge delta, so a long log no longer
  teleports when the running block becomes completed.

# Iteration 167 — Windows completion parity, focusable completion filter and vertical-tab controls

- **Completion filter takes real focus.** The popup's filter row is a focusable field with an
  accent ring while focused, so the caret is visible and typing filters the list live. Clicking
  anywhere in the row (including its padding) focuses the input instead of selecting the first
  candidate underneath it.
- **Windows completion parity.** Tab completion on Windows now goes through the same Fig
  dictionary and filesystem presentation as macOS: relative child names, no POSIX quoting, and
  directory rows styled like the macOS list.
- **One selector, no file-browser fallback.** When a prefix matched nothing, Tab used to hand the
  user the grey `Files and directories` browser with its deep recursive scan — on Windows that
  listed `...\\Bin-w32\\*.dll`-style nested paths for `cd ne`. The fallback is gone from the code:
  the compact completion list stays, with a muted `No matches` row and a reserved row height, so
  an empty result explains itself instead of switching surfaces.
- **Every list above the composer is one compact strip.** The quick-open picker, the internal
  commands and the skills list no longer paint the big two-line card with a title, hint, per-row
  badge and absolute path. Each renders one 28 pt row per entry in the terminal font, inside the
  same inset filter field, on macOS and Windows alike. The wide-card renderer, its title/footer
  text and the badge palette are gone.
- **A slash does nothing without the skills runtime.** `/skill` is the only internal command and it
  is compiled only with the opt-in `skills` feature; the product build had an empty list and a
  slash still opened an empty popup. `open_internal_commands` and `refresh_internal_commands` now
  return immediately when the list is empty, so the draft keeps the slash and nothing dead opens.
- **`cd` stays on the first level.** A directories-only argument slot scans only depth 1, even for
  a non-Tab trigger, and a lone directory is no longer auto-accepted, so `cd ` lists `AppData\`
  instead of entering it and showing `AppData\Local\…`. Accepting a row still inserts only the
  child name after the typed prefix.
- **One overlay per Tab.** A single Tab keystroke can reach both the capture handler and the input
  action; a second open within 50 ms is now ignored instead of starting a duplicate scan and
  replacing the overlay.
- **Windows window controls in vertical mode.** Vertical tabs replace the top bar, which used to
  take the native caption buttons with it. A slim 30 pt caption band now sits above the rail and
  content, using the same `WindowControlArea` hit-testing for minimize, maximize and close. It is
  Windows-only and hidden in fullscreen; macOS keeps its `AppKit` traffic lights and paints
  nothing extra.
- **Vertical right-click.** Right-clicking a vertical row opens the same tab menu as the horizontal
  pill (new tab, close, close others/right, colour), anchored at the pointer. Tab tooltips are
  suppressed while the menu is open so it does not fight a hover card.
- **Vertical custom colour is icon-only.** The vertical row no longer paints `TabColor::tint()` on
  its border; the colour tints the leading icon through `tab_icon_color`, matching the horizontal
  strip and the iteration-166 rule.
- **Visual harness.** `type:\s` types a space, so `type:cd\s` reaches the composer with its
  trailing separator intact after the script trims the line. The harness log keeps
  `nexus::completion=debug`, which reports the trigger and whether the filter received focus.

# Iteration 166 — Rex tab strip, icon tint, session selector and remote-host routing

- **Tabs.** The strip is a row of capsule pills on the bare titlebar with an always-visible subtle
  backing and a faint 1 px active outline. Every tab carries the same 1 px border (transparent when
  inactive), so switching tabs no longer moves the icon or close cross. The close cross and the
  draft pencil are theme greys. Custom tab colours now tint the leading icon instead of the outline:
  local and disconnected-SSH icons stay grey by default, a connected SSH icon uses the accent, a
  custom colour tints local icons and connected SSH icons, and a disconnected SSH icon stays grey.
  The six custom swatches were re-mixed for a 14 pt glyph (they were tuned for a hairline) and now
  read as saturated blue, teal, violet, rose, amber and moss on both Rex themes.
  Preferred width is 192 pt, the measured Rex minimum is 64 pt, and the width never drops below it
  even with a hundred tabs.
- **Overflow and scrolling.** Tabs overflow the titlebar and scroll horizontally under the
  trackpad/Magic Mouse. The offset is a spring in the project's motion style; opening, activating or
  inserting a tab in the middle animates it fully into view and never clips the newest tab's right
  edge. The `+` trails the active tab and the tab plane now runs to within 8 pt of the corner
  controls instead of leaving a reserved hole.
- **Session selector.** The pill is compact (no chevron, no width inflation for a short name, hard
  cap for long names), uses the new workspace glyph, has no backing until hover/open, and its picker
  is left-aligned with the pill. Clicking the pill while the picker is open now closes it.
- **Rounder surfaces.** The session picker, `Cmd+P` panel and Settings cards use 16 pt corners; the
  Settings search field, language/running-command segmented controls and the search fields in the
  picker, command palette and Add Remote Host are capsules; value chips and Settings nav rows use
  12 pt; the component theme raises its input radius from 6 to 10 pt. Colours stay on `Palette`
  tokens so every bundled theme, including the Rex import, follows.
- **Remote hosts.** Opening a host while the active session runs on a remote daemon now builds the
  tunnel with `ssh -J <active session host>`, so the second hop originates on the remote machine
  rather than the local one. Cache keys include the proxy. An opt-in e2e test proves the pane opens
  through a jump host to a target that only exists on that host's loopback.
- **OpenSSH advisory.** Opening the Hosts screen runs one cheap async `ssh` capability probe and
  shows a corner toast when the client is missing or older than 8.0; nothing blocks paint.
- **Line-scroll row grid.** In line-scroll mode the timeline viewport is an integer number of
  terminal rows and every timeline item is a whole-row multiple: output rows, command rows, block
  headers and footers. The sub-row remainder becomes blank air above the composer instead of
  cutting the last row, and fallback-font lines or underline borders can no longer grow an item
  and shift the rows below. Smooth mode keeps pixel scrolling.
- **Status dots.** The tab activity dot can no longer be squeezed into an ellipse by a tight tab
  gutter (the icon box and dot are `flex_shrink_0`). The pane-header running dot is now the
  theme's activity green instead of the accent blue; the tab's running dot stays accent blue.
- **Vertical rail parity.** Vertical tabs now use the same capsule rows as the horizontal strip:
  the same 1 px selected outline, subtle inactive backing, icon tint, hover fill, close cross,
  draft pencil and activity dot. The rail background is the common black (`Palette::background()`)
  instead of the grey `surface_muted`, so the session pill's hover is visible. A new tab unfolds
  from zero height and fades in; a closing tab collapses through the shared presence spring and a
  full-height ghost, so rows below slide up without a jump.
- **One-axis tab drag.** Both strips draw the lifted pill inside the strip and clamp it to a single
  axis (X for the titlebar, Y for the rail); GPUI's own drag preview is zero-sized, so the old free
  2D ghost, the 45 px vertical stub and the icon/title swap are gone. The pill keeps the real icon,
  tint, title, close cross and activity dot; tab tooltips are suppressed while a drag is active;
  a 2 px accent insertion marker is drawn above the pill at the target slot. Neighbouring tabs
  spring one slot into place when the placeholder moves, and on release the lifted pill glides to
  the final slot before the real tab appears.
- **Visual harness.** New `draghold:X1,Y1,X2,Y2` and `release:X,Y` inputs press and glide without
  releasing, so the harness can capture the lifted tab and insertion marker mid-gesture; `drag:`
  keeps its one-shot press/glide/release behaviour.

# Iteration 165 — Rex-parity polish across chrome, capture, remote hosts and settings

- **Chrome.** The pane-header `● Running / Interrupt` dot now uses the same blue accent as the
  active tab. A custom tab colour paints the whole 1 px tab outline (horizontal, vertical, drag
  preview and closing ghost) instead of a bottom strip. The redundant top-bar Settings button is
  gone; `Cmd+,`/`Cmd+.` and the menu remain.
- **Terminal capture.** Classic Line-scroll capture clips to whole rows, so the composer no longer
  cuts the last row in half; Smooth mode keeps pixel rows. Ghostty reflow restarts the running block
  at the cursor and keeps the carry-over rows, removing the narrow-resize garbage at line starts.
  On Windows ConPTY, a frozen block drops the echoed prompt/command rows (including a wrapped
  echo) that duplicated the first output line.
- **Remote hosts.** `Add Remote Host…` now matches Rex: the session switcher stays open, the row is
  highlighted, and a focused endpoint field opens beside it (Esc returns to the switcher). Remote
  failures are classified: `Server unavailable` for an unreachable host (works for daemon-backed
  sessions and plain SSH tabs) and `Nexus daemon is not installed` for a reachable host without the
  helper, with a compact grey command pill and an embedded copy icon. Opening a host that already
  has a live remote tab switches to that session instead of spawning a duplicate PTY.
- **Settings.** The dark and light theme rails scroll independently. The System/Light/Dark
  appearance cards share the row evenly, with equal left and right margins at any width.
- **Command palette and quick open.** The palette is now local GPUI instead of the
  `gpui-component` widget: a 460 pt panel, uniform 40 pt rows (also in the full list), full-width
  accent selection, keycaps, a magnifier in the query row and the `↑↓ navigate   ↩ run` / `esc close`
  footer. It opens instantly (no frame-dependent fade). `init.lua` can define
  `nexus.action { name, title, run, description?, category?, keywords? }`; those actions appear in
  the palette, filter by title/category/description/keywords, run on Enter and can queue built-in
  actions with `nexus.invoke(id)`. `Cmd+T`/`Cmd+O` filter the current directory's first-level
  entries and insert the chosen name into the prompt on Enter without executing it.

# Iteration 158 — Settings in its own window

- **Settings is a real OS window.** `Cmd+,`, the macOS `Settings…` menu item and a sliders button in
  the main title bar open one non-modal Settings window over the live terminal. `Done`, the back
  control, `Esc` and `Cmd+W` close only that window; closing the terminal closes Settings. The
  in-window screen remains behind `NEXUS_SETTINGS_WINDOW=0` for headless paths.
- **One config, two hosts.** The window reuses the existing settings tree and `WorkspaceView`
  state through a small `SettingsWindowRoot`, so themes, typography and diagnostics stay in step
  with the terminal. Saves made in Settings apply against the workspace window.
- **Day/night control moved to Settings.** The top right of the Settings titlebar toggles explicit
  Light/Dark (never System; System stays on the Appearance page). The old gear entry in the main
  bar read as a sun and is now a sliders glyph.
- **Animated switches without the open-time flicker.** Switches use a seeded element-local spring:
  already-on rows paint at target on the first frame, and save/apply is debounced 220 ms after the
  last click so persistence does not compete with the motion.
- **Small settings-screen polish.** The settings content now has a real vertical scrollbar, and
  search-result rows keep their text at full width instead of collapsing into one-character
  columns.
- **Windows window identity.** The Settings window is matched by window handle, not title, for
  lifecycle, config apply, self-capture and harness input. GPUI's title accessor is macOS-only, so
  the title comparison silently treated both windows as the terminal on Windows.
- **Windows caption controls in Settings.** With the native title bar hidden on Windows, the
  Settings titlebar now draws the same minimize/maximize/close controls as the main window and
  makes the empty middle draggable.

# Iteration 160 — layered keymap and optional `init.lua` (implemented after 164)

- **Shortcuts are one layered keymap.** `crates/nexus-keymap` resolves the built-in defaults, the
  optional Lua layer and recorded Settings overrides with a clear `Default < Lua < Recorded`
  precedence. `unbind` removes a default, a later layer replaces the same context/sequence, and a
  sequence that is also a complete binding is rejected with a diagnostic instead of being guessed.
- **The Settings table follows Rex.** Keyboard shortcuts is now a grouped table: the action name on
  the left, one wide keycap on the right, a filter that also matches chords (`cmd+k`), reset for
  recorded rows, and a tiny source label (`settings`, `init.lua:12`). Diagnostics and compiler-style
  `file:line` messages sit above the groups.
- **Settings looks like Rex across the whole surface.** A shared 220 pt sidebar, compact search with a
  magnifier, 560 pt content column, semibold sentence-case group headers and 40 pt rows replace the
  previous mixed chrome. The redundant "Save settings file" footer is gone: settings save and apply
  automatically.
- **Optional `init.lua` keymap layer.** With the `lua-config` cargo feature, the user's `init.lua`
  next to `config.toml` can call `nexus.bind("ctrl+b>n", "next-tab")`, bind a context, or
  `nexus.unbind("cmd-k")`. The Luau sandbox removes `os`, `io`, `package`, `debug`, `load*`,
  `require`, `print` and friends, and enforces 32 MiB / 2M instructions / 500 ms. Lua runs only at
  startup or on the explicit "Reload init.lua" action. A reload error keeps the previous valid
  layer; deleting the file restores defaults.
- **The feature is off by default.** The normal binary still has no `mlua` dependency. Build with
  `--features lua-config`, or set `NEXUS_BUNDLE_EXTRA_FEATURES=lua-config` for a package.
- **Deliberately not in this stage:** `nexus.config` data overrides, `nexus.command`, arbitrary
  palette actions through `RunCommand`, modes, project-local Lua and event hooks. They need a
  two-writer config story and an off-thread command model; the keymap layer does not depend on them.

# Iteration 164 — one rectangle per pane for float, dock, zoom and maximize

- **Float, Dock and Zoom now morph one rectangle per pane.** The previous float/dock mixed an
  explicit floating-card lerp with a flex-based slot presence, so the card and the survivor
  followed different curves; a recording showed the card stretching width-first while still
  floating. Before the first frame, the exact start and target rectangles of every leaf are
  computed from the split tree, and the tab body renders each leaf at
  `lerp(start, target, progress)` while the motion runs. All four edges of every pane, including
  the survivor and the card, move on the same spring. The normal flex path still renders settled
  frames, and the transition layer exists only for the roughly 200 ms motion.
- **Smart dock and the return trip are deterministic.** A dock restructures the tree once, then
  animates every leaf from the geometry the user saw to the geometry the tree will keep; a left
  half docks left, a right half docks right, and the final frame matches the next tiled frame.
  A lone floating pane also animates back to the body instead of snapping.
- **`⤢` on a floating card zooms the card itself.** The pane stays floating; its rectangle
  animates to the whole tab body and back to the stored floating rectangle, and the maximize icon
  is accent while zoomed. The float icon keeps its accent. Dragging or resizing ends the zoom
  state.
- **Header controls stay inside the card during live motion.** Float, dock, zoom and maximize pass
  the card's current rectangle width to the header every frame, so the fit cascade retires the
  path, git chip and mode label as the card narrows and the close button never leaves the right
  edge. Only a closing card freezes its pre-close content width. A split still freezes the
  pre-motion header and re-lays out once at settle.
- **Maximize and restore animate through the same rectangle transition.** `⤢` on a tiled pane
  expands it from its split rectangle to the whole tab body and back; the icon is accent from the
  click and the neighbours stay behind the growing card. A floating `⤢` keeps the card and returns
  to the stored floating rectangle.
- **The morph cannot be swallowed by a slow first frame.** `SpringValue` already clamps every
  integration step to one display frame; the transition loop now also calls `cx.notify()` with
  `request_animation_frame()` so a heavy event frame cannot skip the repaint.
- **Focus dim is instant; header chrome still fades.** The terminal output switches between full
  brightness and the inactive dim in one frame, as in the reference. The right-side header block
  keeps its focus fade, but the git chip, mode label and buttons are one always-mounted opacity
  group, so they fade together and focus changes cannot reflow the title or path.

# Iteration 163 — one continuous split-close animation and honest tab ellipsis

- **A horizontal split or close reflows the terminal exactly once, at the start.** The split tree
  already knows the final flexes, so the settled content width of every leaf is computed before the
  first spring frame (children area minus the 17 px dividers, flex ratio, 2 px card border) and
  published to the panes. While the motion runs, that target is the only PTY geometry: no 40 ms
  debounce and no per-frame resize of the animating rectangle. The divider slides and the new card
  fades over already-final text; `set_layout_animating(false)` no longer produces a settle resize.
  A post-removal clone supplies survivor widths for a horizontal close; a vertical close keeps the
  live, debounced row path so the composer moves monotonically. This removes the observed
  `128 → 85 → 69 → 59` column storm and its full-history reflows.
- **The UI thread never waits for the daemon layout mirror.** `layout_sync_tick` used blocking
  `GetLayout` / `MutateLayoutBatch` calls with 5 s timeouts on the GPUI thread. Both now run on the
  background executor; while a reply is in flight the tick only keeps the fast cadence and leaves
  revision events queued, and the result is applied through `update_in`. A busy daemon can no
  longer freeze input or paint.
- **A slow shell spawn no longer blocks every later daemon request on that connection.** The
  per-client read loop handled `CreateOrAttachPane` inline (2.2 s with a real Powerlevel10k
  profile) and polled `WaitPane` in the same thread. Both are queued to an 8-thread worker pool;
  `WaitPane` waits on a pane exit condvar instead of a 50 ms poll, and pane spawns are serialized
  per key so two windows cannot leak a duplicate shell. Resize, input and close stay responsive
  while a shell starts.
- **Remote helper checks are bounded and UI stalls are recorded.** Every helper ssh command now uses
  `BatchMode`, `RequestTTY=no`, server-alive probes and a 20 s cap; one updater pass starts no new
  host after 60 s and logs `duration_ms` per host. A background frame watchdog logs `ui_stall` after
  750 ms without paint, above the idle cursor-blink cadence. A later incident showed the perceived
  freeze was system window recording (`screencapture`/ScreenCaptureKit), while the app kept painting
  and its sessions stayed intact.
- **Closing a split no longer ends with a second layout step.** During the close the animated
  frame collapsed both dividers around the closing child, but the post-removal tree still needs
  one 17 px gap between the two survivors. The settle frame therefore inserted that divider in
  one step. `closing_divider_factor` now knows the child count and keeps the divider that becomes
  the survivors' gap (interior close), collapsing only the one that actually disappears; the
  last animated frame and the next tree are identical.
- **Survivors reflow with the close, not after it.** The pane separates "suppress row snapping /
  follow the live height" from "defer the PTY resize". A vertical close keeps the first and clears
  the second, so the existing 40 ms debounce applies the row change while the card moves; a
  horizontal close uses the published target width instead. The closing card itself still freezes
  its content.
- **Tab titles are ellipsized with a real measurement.** The old fixed 0.62 em estimate produced
  a string wider than the pill, and the centered overflow clipped the first character and the
  trailing `…`. The label is now shaped through the platform text system and cached per tab by
  title/slot/font, so ordinary terminal frames do no text work. The first character and the
  ellipsis stay inside the pill at every width.
- **Report filenames are normalized.** Six reports that still used the short prefix
  (`nexus-terminal-156D`, `156E`, `156FG`, `156K`, `161`, `162`) were renamed to
  `nexus-terminal-iteration-N-report.md`; all references were updated.
- **The terminal canvas no longer lags or jumps at the end of a split.** A post-163 review showed
  the last output row being dropped on spring frames whose height was not a whole row, then the
  content shifting when the list switched back to an explicit row height. The list and the direct
  scene now share one live bottom edge (ADR-0071): the list always fills the card, and the scene
  clips to the list's own viewport. Line scrolling still snaps scroll offsets to whole rows and
  the PTY still uses `rows = floor(height / row)`.
- **The last output row has breathing room above the composer.** The timeline container gets half
  a terminal row of bottom air (`TIMELINE_BOTTOM_AIR_ROWS = 0.5`), so the separation scales with
  the font and does not break the row grid.
- **Dragging a split divider no longer panics.** The divider carried a raw child index while the
  resize math expected the boundary before that child; a two-pane split therefore read
  `flexes[2]`. The payload now carries `index - 1`, and `resize_flexes_at_boundary` validates both
  slots so a stale drag after a close is a no-op. The pointer fraction also subtracts the divider
  pixels, so the divider follows the cursor instead of lagging by one span. Ratio dragging works on
  2- and 3-pane axes.
- **The first output row no longer disappears, and a transient prompt stays out of the block**
  (iteration 162 follow-up, ADR-0072). Powerlevel10k's transient prompt (`❯ pwd`) could be stored as
  the first output line, and about one command in ten lost one or two first rows because the block
  anchor stayed below the trusted `OSC 133;C` cursor. On Unix the cursor at `C` is now authoritative:
  confirmation adopts it and resets the block minimum. Only Windows ConPTY, which delivers markers
  before rows, keeps the submit-time floor. Pinned by
  `unix_confirmed_boundary_can_move_above_the_submit_anchor`,
  `confirmed_boundary_drops_the_transient_prompt_from_a_multi_line_prompt` and
  `unix_marker_can_move_above_the_submit_anchor`.

- **The pane header buttons now fade with focus.** The split/float/maximize/close controls used a
  boolean mount and a static active/inactive opacity, so a split popped the shifted pane's buttons
  away and a close popped the survivor's buttons in. A per-pane `pane_controls_opacity` spring
  (same `focus_config` as the title) now fades the block to zero and back, and the block stays
  mounted while its opacity is above `0.001`. Hover reveals the same controls through the fade.
- **The pane header now lays out once per motion.** The header read the live pane width on every
  spring frame, so the name, path and control chips reflowed during a split even though the
  terminal content already reflowed once at `t = 0`. The pre-motion view width is frozen at motion
  start: the header stays at its old layout and is clipped while the card moves, then re-lays out
  once when the motion settles. Content first, chrome last.

# Iteration 162 — live multi-row progress bars on the Ghostty backend

- **Homebrew's download bars update live again.** Brew 7 redraws its download block with
  synchronized output (`DEC 2026`), one `\r`-rewritten row per download, then `CSI N F` back to the
  first row. On the Ghostty engine Nexus rendered only that first row and froze the rest until
  Ctrl+C. The cause was in the engine wrapper, not the renderer: `GhosttyVt::dirty()` read the
  render state's dirty report but never acknowledged it with `ghostty_render_state_clean`, so the
  global FULL flag stayed set forever. The live block extent treats FULL as "redraw everything" and
  clamps to the cursor row, so every later progress row was silently outside the frame. Binding and
  calling `ghostty_render_state_clean` restores partial damage, and the full block renders and
  advances at the shell's cadence. Alacritty was never affected.
- **The contract is pinned by tests.** `dirty_tracking.rs` asserts that an acknowledged frame is
  `Clean` and that a six-row in-place rewrite reports `Partial` plus all six rows (runs in the
  cross-platform `vt-ghostty` CI job); the session test
  `running_frame_covers_every_row_of_an_in_place_redraw` asserts the active-block frame spans every
  rewritten row. The session test fails on the pre-fix code.
- **Measured before and after.** Before: `dirty_full=true`, `dirty_rows=0`, live extent
  `start=1 end=3` for a six-row frame, one visible bar. After: `dirty_full=false`, `dirty_rows=6`,
  extent `start=1 end=8`, six bars with counters advancing.

- **Every block keeps its first output row.** The block was anchored at `cursor + 1` after the
  shell echo had already advanced the cursor, so `seq`, `brew` and the six-row probes started at
  the second or third row. The anchor now comes from the last trusted `OSC 133;A` prompt row
  (`prompt + 1`); the `C` marker can still move it down for shells that echo on a separate line.
  The prompt/echo row stays block chrome, so the Warp-style block layout is unchanged.
- **App updates replace a stale daemon.** The GUI now compares the daemon's process start time with
  the installed daemon binary's mtime. A same-version daemon that predates the package is retired
  and respawned (the CLI only replaces an idle one), so an old daemon can no longer mask session
  fixes after an update.
- **Packaging no longer blocks on the optional Cactus runtime.** The Cactus/Needle probe runs only
  when the `cactus` feature is enabled, and it is non-interactive: a missing cache prints the
  explicit setup command and the build continues without local command tips.

# Iteration 161 — oh-my-zsh-quality completion and command highlighting

- **Tab is context-aware.** The composer now knows the command word, the argument index and the
  words already typed. Command position lists commands; `cd ` lists directories only; `touch `
  lists files and directories; `git ` lists git subcommands and refs; nothing else falls back to
  arbitrary repository files.
- **The dictionary is data, not Rust strings.** A path-based TOML tree is built at startup from a
  vendored, MIT-licensed Fig package (2735 nodes) plus a small curated layer for argument policies,
  platform filters and commands Fig lacks (ADR-0069). Users can drop their own `.toml` files into
  `<config-dir>/completions` or point `NEXUS_COMPLETIONS_DIR` at a folder.
- **Per-command behaviour is dictionary data.** `policy` (files/directories/none), `refs` (Git
  branches for `git checkout`, never for `git add`) and `tasks` (node/just/make) are TOML fields,
  so a new command is a data edit rather than another Rust list.
- **Nested subcommands resolve like a shell.** `docker ` → `docker compose ` → `docker compose up `
  each show the next slot's words. Directories come first and files follow (`list-dirs-first`), and
  flags wait for a `-` (zsh's argument/option split), so `touch ` lists folders and files while
  `touch -` lists flags. Resolution stops at the first word the node does not
  own, so `docker compose -f x up` does not silently become `docker`.
- **Native shells are queried when they can answer.** Bash uses its registered `bash-completion`
  function through `COMPREPLY`; PowerShell uses `TabExpansion2` for cmdlets and parameters.
  Results are cached for five minutes and bounded by a deadline; a failure falls back to the
  static tree. zsh keeps the static tree, filesystem and git refs because its completion functions
  require ZLE context.
- **Commands are highlighted by real availability.** A command that is on PATH stays green, a
  prefix of a known command is a known prefix, and a command that exists only in the dictionary is
  neutral instead of red. PowerShell aliases, functions and cmdlets are catalogued on the first
  prompt, so `sleep` on Windows is recognized as an alias.
- **A replaced draft keeps its colours.** `InputState::set_value` drops the semantic highlight
  ranges (they describe the previous buffer) and suppresses `InputEvent::Change`, so accepting a
  suggestion with Right or Tab, then cancelling with Escape, used to leave the draft plain white.
  Every programmatic replacement now goes through one boundary that republishes the snapshot for
  the final text and caret and clears the stale programmatic flag, so colours survive accept,
  cancel and the next keystroke.
- **Quick Open answers the keystroke, then confirms it.** Cmd+T used to empty its list on every
  keystroke and refill it after the debounce, so it looked frozen or "searching folders". The rows
  are now pre-filtered locally from the previous result pool (case-insensitive substring and
  subsequence), the debounced search replaces that preview with authoritative results, and only a
  confirmed empty batch shows "no results". Same principle as zsh completion: a cached pool filters
  instantly, the expensive lookup runs behind it. The selector also stops vanishing while it
  searches: once a query is typed, an empty list shows `Searching…`, then `No matching files`,
  instead of collapsing to a zero-height card; an untouched Cmd+T still shows no panel. On Windows,
  `/` in a query now narrows `\`-separated paths.
- **The cursor-style setting drives the command-bar caret.** Beam, block and underline now change
  the caret in Nexus' own input bar, not the terminal grid. A lit block paints the glyph under it in
  the editor background colour (classic terminal inversion), and when the caret blinks off the
  normal glyph shows again. Other inputs keep the beam.
- **Directories read as directories.** Completion rows for directories carry the platform
  separator and an accent, semibold style, and Tab sorts by class then name instead of grouping
  every file ahead of every directory.
- **One command refreshes the dictionary.** `scripts/update-completion-dictionaries.sh` pins the
  Fig version and SHA256, downloads, converts, writes the license/source metadata and validates
  the result; Node is required only for that developer task and fails fast with a clear message.
  `tools/completion/check-dictionaries.py` fails the gate when the curated layer starts repeating
  vendored data.
- **Packages ship the dictionary.** macOS, Windows and Linux bundles include
  `Resources/completions` and the package verifier checks both TOML files.

# Iteration 156K — Remote parity, one product version and a green gate

- **A desktop client can drive a remote Linux daemon over the user's SSH.** `nexus -S ssh://host`
  (or a stored host label) resolves the remote endpoint, forwards it and speaks the same protocol
  as a local session. macOS/Linux forward a private Unix socket; Windows forwards a loopback TCP
  port because Windows OpenSSH cannot bind a local `AF_UNIX` listener (ADR-0067).
- **Remote layout is a first-class operation.** `new`, `run` and `split` create panes on the remote
  daemon with its own shell, home and `SessionEndpoint::RemoteDaemon`; the client never sends a
  local Windows path to Linux.
- **Windows OpenSSH pipe hangs are gone.** Endpoint discovery, helper upload, the systemd unit and
  every remote command capture stdout/stderr in files with a deadline instead of waiting for a
  pipe EOF that Windows OpenSSH never sends.
- **The product version is centralized.** `Cargo.toml` owns `0.1.159`; every crate inherits it and
  the macOS plists are stamped from it plus the git commit count. The wire protocol stays a
  separate `PROTOCOL_VERSION` (4), matching Rex's product-version/API-revision split.
- **`scripts/check.sh` is green again.** Point-in-time validators 58–127 are retired (ADR-0066);
  `validate-current.py` holds the current contracts, and the canonical all-features cargo pass
  stages the optional libghostty archive instead of failing on it.
- **Packages follow the compiled features.** `skills`, `mascot` and `cactus` payloads are staged
  only when the matching cargo feature is enabled, and `verify-package.py` rejects a folder that
  ships a surface the binary cannot load.
- **The Linux helper build provisions its own tools.** `cargo-zigbuild` and a repo-local Zig are
  installed on demand, so `package-windows` no longer stops with a manual-install hint.
- **Windows block chrome is quieter and more compact.** A trailing backslash in a Windows path is
  no longer a warning, and block diagnostics live in the one-line status header instead of a
  separate yellow row that shifted the terminal grid.
- **Windows command highlighting knows its shells.** PowerShell and cmd.exe builtins/aliases keep
  `cd ` green after the argument separator instead of flipping to red.
- **Background SSH probes stay invisible.** The GUI spawns `ssh` with `CREATE_NO_WINDOW`, so host
  checks no longer flash empty console windows on Windows 11.
- **Settings toggles are static on page open.** The knob renders at its final position, so
  navigating between settings pages cannot animate an enabled toggle from off.
- **A Windows package replaces a busy stage.** `package-windows` stops only the executables that
  live inside the stage (never a sibling folder or the AppData daemon), then deletes, renames or
  clears the folder in place, so a running package or a shell cwd no longer blocks a rebuild.

# Iteration 156FG — Multiplatform local daemon

- **Windows runs the daemon-backed model.** The GUI and CLI attach to one `nexus-daemon.exe` over
  AF_UNIX (`uds_windows`, ADR-0064); closing the last window leaves the PTYs running and a relaunch
  reattaches the same pane and scrollback. Named pipes were rejected because the protocol needs
  cloned handles and read/write timeouts.
- **Portable updates no longer fight a running daemon.** Release daemons are staged per build under
  the data directory's `daemon/bin/<version>-<build-hash>/` with their DLLs, and old builds are
  pruned (ADR-0065).
- **Linux and Windows run the same e2e suites.** The daemon and CLI tests are no longer Unix-gated;
  they isolate their data/config/cache directories and use cmd.exe or PowerShell where needed.
  Ubuntu 22.04, Windows and macOS all pass.
- **Restore is visually clean.** A hot-reattached pane is treated as past bootstrap and follows the
  tail, so a running command no longer leaves a large empty area or a permanent "Starting shell…".
- **New profiles default to dark.** The selector still offers system/light/dark and does not
  overwrite an existing choice.

# Iteration 159 — Interface polish, localization and interaction parity

- **Composer selectors are compact.** Tab completion now shares the Cmd+T/Cmd+R single-line
  geometry: no header, footer or two-sided badges, one row per candidate, the terminal mono family
  and the composer text size. Non-selected rows have a pointer hover.
- **Tab activity is one projection.** Running/blue, successful/green and failed/red dots come from
  `PaneView::tab_activity()`; unread survives repaint and is acknowledged only by activating the
  tab.
- **Shortcuts are user data.** A Rust `SHORTCUTS` registry plus `AppConfig.shortcuts` drives the
  Settings recorder, conflict validation, per-row/all reset, filtering and a Lua export; live
  recording rebuilds only the owned GPUI bindings. ADR-0056.
- **Localization is incremental and audited.** `nexus-i18n` has English ids, a Russian catalog and
  `tr`/`tr_args`; the Settings language row appears only when a catalog exists. The catalog covers
  the palette, settings, menus and idle composer (28/68 ids); the audit fails only on dead keys,
  duplicates, empty values and placeholder mismatch. ADR-0059.
- **Block boundaries are prompt-anchored.** Trusted `OSC 133;A` names the next prompt row; the
  freeze clamps there on both VT engines and emits an empty body for `true`. ConPTY's
  marker-before-rows order is handled by the submit-row floor and the deferred-settle override.
  ADR-0060.
- **Floating panes, git badge, type scale, notifications.** The header button floats a leaf without
  removing it from `SplitTree` (drag/resize/clamp; persistence deferred to 160-F). The git chip
  shows the branch when clean and counts when dirty and polls a 2 s `.git` signature instead of
  spawning git. `TextScale`/`rem` move tabs, headers, settings and tooltips together; the terminal
  cursor honours Block/Beam/Underline tokens. macOS completion notifications route a click back to
  the finished pane. ADR-0057/0061/0062/0063/0058.
- **Windows, macOS and WSL verified.** macOS: 80 workspace suites, 0 failed. Windows: 5/5
  PowerShell integration tests (real ConPTY), clippy and fmt clean. WSL Ubuntu: session/i18n
  check, 78 session tests and the `nexus-ui`/`nexus-app` check pass on the same commit.
- **Icon candidates.** Five bright OKLCH-gradient variants and a contact sheet live in
  `assets/icons/candidates/`; the shipping ICNS is untouched until a winner is chosen.

# Iteration 156E — Desktop packaging completeness

- **Every desktop artifact carries the full runtime.** The macOS `.app`/zip contain the GUI,
  daemon, CLI, nested `Nexus Server.app` and the static Linux helper; the Windows portable folder
  contains the GUI, daemon, CLI, `ghostty-vt.dll`, helper, assets, licenses and icon; the new Linux
  packager stages the same runtime plus a desktop entry and `Nexus-Terminal-linux-<arch>.tar.gz`.
  `scripts/verify-package.py` fails the build when a required executable, payload or archive
  member is missing.
- **One shared x86_64 static helper.** A release helper job builds it once and every packager
  stages it under `Resources/linux/x86_64`; the client, CLI, skills and Cactus resolve portable
  `Resources/...` paths next to the executable.
- **Isolated directories.** `NEXUS_DATA_DIR`, `NEXUS_CONFIG_DIR` and `NEXUS_CACHE_DIR` route
  `AppConfig` and all background stores, so portable folders and visual runs never depend on
  Windows known folders.
- **Windows is green.** The full suite passes 900 tests / 79 suites after fixing non-macOS daemon
  launch, non-Unix forward-socket ownership, the Unix-only `signal-hook` dependency, the `whoami`
  uid, Windows verbatim paths, and PowerShell prompt readiness races. The release GUI/daemon/CLI
  package passes the verifier with 13 checks.
- **The visual harness runs on Windows.** It launches through `Popen` with piped stdout, reads
  with `read1` so the startup marker is not delayed, uses `taskkill` for the daemon, and treats
  app-render captures as evidence. The macOS PTY/CoreGraphics path is unchanged. Because an SSH
  shell runs in session 0, the real run is started in the interactive console with PsExec `-i 1`.
- **Windows named pipes remain deferred (ADR-0048).** The package includes the daemon and CLI for
  layout parity, but Windows currently uses in-process sessions; the portable README says so.
- **Line endings are LF.** The single CRLF outlier became LF and `.gitattributes` enforces LF for
  text files while keeping `.bat`/`.cmd` on CRLF.
- **Verification.** macOS `cargo test --workspace` 904 passed / 78 suites / 0 failed; Windows
  900 passed / 79 suites / 0 failed; macOS package verifier 15 checks; Windows package verifier
  13 checks and 24 archive members with matching executable hashes; Linux package verifier
  13 checks on WSL Ubuntu 22.04, with a 46 MB archive and a live packaged daemon+CLI round trip.
- **Limits.** Windows named-pipe daemon mode remains the next platform step (ADR-0048); the
  packaged Windows app uses in-process sessions. The macOS bundle is arm64-only and both desktop
  artifacts are unsigned.

# Iteration 156D — Client-resolved terminal colors

- **ANSI colors now belong to the client.** `TextStyle.foreground/background` carry `TerminalColor::{Indexed, Rgb}`; the daemon and both VT adapters preserve palette indices, and the GUI resolves them through its own theme at paint time. A remote daemon can no longer tint output with its own palette, two clients can show different themes for one pane, and a theme switch recolors live and archived text without a daemon round-trip. ADR-0054.
- **Rex themes are the palette.** All 41 Rex themes were already present in `assets/themes/nexus-themes.json` with matching ANSI values; the three local extras (`nexus-eva-dim`, `horizon`, `horizon-bright`) remain.
- **Hard protocol break.** `PROTOCOL_VERSION` is 4 because a 3 peer cannot decode the tagged style. Rebuild/reinstall every remote helper before using it.
- **Archive codec v2.** New chunks use `nexus-binary-deflate/2` with an explicit color tag (`none`/`indexed`/`rgb`). Runtime reads accept only v2 and refuse a legacy store with an actionable message.
- **One-off local migration.** `scripts/migrate-terminal-colors` backs up both stores, rewrites `open-sessions.json` color objects, decodes/re-encodes every v1 SQLite chunk, recomputes the CRC and updates the encoding. It supports `--dry-run`; deleting the archive is an acceptable alternative when history is disposable. It never runs automatically.
- **Deferred:** the extended 256-color theme palette, Rex contrast correction, and protocol-4 helper verification on remote test hosts.

# Iteration 156C-2 — GUI layout adoption and `nexus new|run|split`

- **The daemon is the only layout writer.** The window reads the daemon layout at startup and
  converts it with `nexus_activity::persisted_from_layout`; `open-sessions.json` now contributes
  only snapshots, drafts and shell lineage. The 500 ms topology clock diffs the live entity graph
  against the last revision and sends one atomic command batch. Dormant tabs keep their last daemon
  entry instead of collapsing to a single pane.
- **Live adoption without duplicate panes.** `LayoutChanged { revision }` is broadcast after every
  successful mutation and exposed through `DaemonClient::subscribe_layout_events()`. An open window
  adopts a newer revision when it has no unsynced local change; a simultaneous local change adopts
  the daemon and shows a notice. Pane entities are reused by `pane_key`, so the window never
  reattaches its own panes. Adoption does not move keyboard focus unless the active tab or focused
  pane actually changed.
- **One revision per action.** `MutateLayoutBatch` applies session, tab and pane creation as one
  revision, persists once and broadcasts one event. `LAYOUT_SCHEMA_VERSION` is 2; create commands
  accept explicit ids; `LayoutSession.project_workspace_id` and `LayoutTab.tab_lineage_id` survive
  the round trip. `nexus_domain::layout_diff::diff_layouts` is the pure GUI→daemon translator.
- **`nexus new|run|split`.** `new` creates session + tab + pane and prints ids; `run` appends a tab
  or `--split` pane; `split` splits the target/focused pane with `--direction`, `--ratio`,
  `--focus`, `--keep-open` and `--wait`. Pane spawn precedes the batch and rolls back if the batch
  fails. A revision conflict retries the same idempotent batch on the newer layout. `--focus=false`
  is the default and `new` does not steal the app-wide session.
- **Local-only for now.** A remote (`ssh://`) endpoint is refused with a usage error that points to
  157. External adoption of a remote/project leaf created by another client stays dormant and uses
  the normal connect path on activation.
- **Dead-pane reattach and close no longer wedge the daemon.** `create_or_attach` kept
  `state.panes.read()` alive across `remove_pane()`, which needs `state.panes.write()`; a GUI
  reattaching a pane whose command had already exited self-deadlocked the accept loop. `ClosePane`
  had the same read-guard-in-the-`if` pattern. Both lookups are now bound to a local before the
  write, covered by `daemon_reattaches_a_dead_pane_without_wedging` and
  `daemon_closes_a_live_pane_without_wedging`.
- **Visual verification and a two-writer harness.** The screenshot harness gained
  `--external NAME=SECONDS=COMMAND` (a real CLI against the isolated daemon), `--cli-binary`,
  `--no-restored-actions` and `--assert-daemon-layout`; topology JSON now carries `pane_key` and the
  real pane list of a dormant tab. A real run with `NEXUS_SESSION_BACKEND=daemon` combined GUI
  `split-right`/`new-tab` with CLI `split`/`run`/`new`: six unique panes, daemon and GUI topology
  identical in both runs, `active_session` still `Main`, and relaunch restored the same layout on
  the same daemon PID (`/tmp/nexus-156c2-visual/initial.png`, `restored.png`).
- **Verification.** `cargo test --workspace` → 903 passed / 78 suites / 0 failed; `nexus-cli`
  e2e covers `new`/`run`/`split` plus a daemon restart.

# Iteration 156C — daemon, helper and GUI/CLI lifecycle update

- **An app update no longer gets stuck behind an old daemon.** A new build can inspect, stop and
  replace a daemon from any protocol 1–4 over the socket. It never signals a PID from a record and
  never spawns a second listener while the old endpoint is still open. ADR-0055.
- **Stable lifecycle control.** `ClientMessage::Control { action }` / `ServerMessage::Control`
  (`Status`, `Shutdown`, `ShutdownIfIdle`) run before `Hello` and are not gated by
  `PROTOCOL_VERSION`; `CONTROL_API_VERSION = 1`. Future protocol bumps must keep this channel.
- **Two replacement policies.** GUI startup retires an outdated daemon even with live panes and
  restores the layout/archive; the CLI and explicit Start use idle-only and return `Outdated`
  instead of ending shells. Same-protocol older versions are replaced too.
- **Idle semantics.** `nexus-daemon --exit-empty` stops as soon as no pane and no client remain;
  `--idle-timeout N` keeps the grace period and `0` still means never for the remote service.
- **Remote helper auto-update.** The app compares the SHA-256 of its bundled Linux helper with the
  remote `~/.local/bin/nexus-daemon`, uploads atomically when different and restarts the user
  service only when the remote daemon is idle. A background updater retries every five minutes;
  `nexus server update HOST|--all [--force]` is the explicit form.
- **CLI/GUI switch.** `nexus server status` now reports an old daemon's real protocol and occupancy,
  `nexus server restart` replaces the local daemon, `server stop --if-idle` leaves a busy daemon
  alone, and Background Sessions Status explains an outdated daemon and points to Restart.

# Iteration 156C-1 — daemon-owned layout foundation

- **A lean layout model, not the GUI topology.** `nexus_domain::layout::WorkspaceLayout` stores
  sessions → tabs → a split tree of `pane_key` leaves and the owning `SessionEndpoint`. It carries
  no output, drafts or snapshots; terminal data stays in the existing archive. Mutations are
  explicit `LayoutCommand`s (`CreateSession`, `CreateTab`, `AddPane`, `SplitPane`, `MovePane`,
  `ClosePane`, `FocusPane`, rename) and every success bumps one revision. ADR-0053.
- **The daemon persists it.** `LayoutStore` writes `layout.json` atomically (0600, 8 MiB cap), and
  the first daemon start imports schema-4 `open-sessions.json` once, preserving `pane_key`s. An
  empty topology imports as empty and writes no file. A corrupt file disables mutation instead of
  being silently replaced.
- **Protocol 3.** `GetLayout` and `MutateLayout { expected_revision, idempotency_key, command }`
  are in `nexus-ipc`; a stale revision is `Conflict`, and a reused idempotency key returns the
  first reply instead of duplicating a session/tab/pane. `DaemonClient::layout()` and
  `mutate_layout()` expose both.
- **Still ahead (156C-2):** the GUI does not read or send the layout yet, layout change events are
  not emitted, and `nexus new|run|split` deliberately stay unregistered until the GUI can adopt a
  CLI-created pane. Protocol 3 also requires rebuilding/reinstalling remote helpers.

# Iteration 157 — Remote sessions over the user's SSH

- **A remote host is a normal Nexus endpoint.** `nexus-client` opens `ssh -N -T -o ExitOnForwardFailure=yes ... -L <local-sock>:<remote-sock> -- user@host` and speaks the existing `nexus-ipc` protocol over the forwarded socket. The system `ssh` uses the user's `~/.ssh/config`, agent and `ProxyJump`; Nexus stores no credentials and opens no TCP port. ADR-0051 records the transport decision.
- **The helper installs by copy, not by package.** `nexus server install ssh://user@host` detects `Linux x86_64/aarch64`, picks a statically linked `nexus-daemon` (built with `cargo zigbuild`, 6.5 MB), uploads it over SSH and writes a `systemd --user` service with `--idle-timeout 0`. It checks `loginctl enable-linger`, prints the remote endpoint and verifies the tunnel with `server status`. No apt repository, no root and no package key. `nexus server uninstall` removes the unit and binary.
- **A file-backed address book shared by CLI and GUI.** `nexus hosts add|list|remove|check`, and `--server`/`-S` accepts a host label, `ssh://user@host`, `unix:///path` or a socket path. `hosts check` reports reachability and the remote version. The same `hosts.json` feeds the app.
- **Remote sessions in the app.** The session switcher lists `Remote` hosts under `This Mac`; "Add Remote Host…" opens an inline address field (`ssh://me@host, user@host, or /sock`) with the same parser as the CLI. Selecting a host creates a session with `SessionEndpoint::RemoteDaemon`, a remote pane and a normal tab; splits inherit the remote backend. A dormant remote tab restores by `pane_key`, so relaunching the app reattaches the remote PTY instead of spawning a duplicate. `https://` is recognised and refused with "TLS listeners are not available in iteration 157".
- **Drops reconnect, failures are visible.** A dropped remote tunnel does not close the shell: the pane retries three times (immediately, after 1 s, after 3 s) and reattaches the same `pane_key`, preserving the view. A neutral bottom-right toast shows `Reconnecting to <host>` with the attempt count; it disappears when the tunnel returns. After the last attempt the same surface turns danger-tinted with the error, `Retry` and close. An unreachable or failed host never silently becomes a local shell.
- **CLI works with the GUI closed.** `nexus -S nexus-remote status|ls|capture|send --submit|wait|events` runs against the remote daemon. The daemon socket is discovered with `nexus-daemon --print-endpoint`; the installer records the stable path in `~/.config/nexus/remote-endpoint`.
- **Packaging and tests.** `scripts/build-linux-helper.sh` builds the static helper and `SHA256SUMS`; `package-macos.sh` copies `Resources/linux/<arch>/nexus-daemon` so an installed app can install a remote host. `cargo test -p nexus-client --test remote_ssh` (opt-in `NEXUS_REMOTE_TEST_ENDPOINT`) proves detach, reconnect, `pane_key` reuse and capture over SSH. The visual harness gained `--seed-remote-host`.
- **Deferred:** indefinite reconnect/jitter (three attempts then manual `Retry`), `aarch64` helper verification, remote checksum enforcement after upload, TLS/`https://`, Windows server, and the 50 ms RTT budget. Remote layout mutation remains **156C**.

# Iteration 156A — `nexus` CLI

- **A thin `nexus` client now controls the daemon without the GUI.** New `crates/nexus-cli` binary (no GPUI, no PTY) with `version`, `status`, `whoami`, `ls [--panes]`, `inspect`, `send [--submit]`, `send-key`, `capture [text|html|vt]`, `wait`, `events [--json]`, `server start|status|stop` and `completion`. All requests use the same `nexus-ipc` protocol as the app.
- **Stable automation contract.** Immutable ids are printed in full in JSON; target resolution is exact id → case-insensitive label → 1-based position → unique suffix (≥4 chars) and ambiguity exits `3` before mutation. Exit codes: `0` success, `1` command error, `2` bad command line, `3` target, `4` daemon unavailable. `events --json` is NDJSON flushed per line; `wait` returns the child's exit code.
- **Read-only daemon operations.** `CapturePane` returns the viewport, active block and snapshot without attaching, stealing resize ownership or changing focus. `Subscribe` streams lifecycle events without viewport traffic unless `--frames` is requested. `WaitPane` keeps the last exit code, so waiting after a fast command still works. Protocol version is now 2.
- **Context and PATH.** Daemon-owned shells export `NEXUS_PANE_KEY`, `NEXUS_TAB_ID`, `NEXUS_SERVER` and `NEXUS_BIN_DIR`, and prepend the binary directory to `PATH`. The installed macOS app publishes `~/.local/bin/nexus` on a background thread (without overwriting a real file); debug bundles leave the user's PATH alone.
- **Portable first.** `nexus-cli` contains no GPUI, no UI and no PTY code; CI checks and unit-tests it natively on Linux and Windows. The macOS package is the first verified host; the Windows named-pipe transport and non-macOS installers remain follow-ups.
- **Accurate session identity.** The GUI mirrors its existing workspace session id and label into `PaneMeta` on the topology clock, so `nexus ls`, `whoami` and `-s` report the real session and its panes instead of one pseudo-session per process. Panes from older clients fall back to tab grouping.
- **Deferred:** layout mutation (`new`/`run`/`split`), rename/kill, remote/Tailscale targets, `api` and skills. The GUI still owns the layout tree and its persistence; moving that authority to the daemon is **156C** (ADR-0050) and is not a thin command addition. The tray stays **156B**; 157/158 are not renumbered.

# Iteration 156 — Background daemon, hot sessions and reattach

- **PTYs and the VT model moved out of the GUI.** `nexus-daemon` is a headless local process that owns one `SessionIo` per pane, the authoritative terminal model, projection snapshots and the continuous durable-output writer. `nexus-terminal` attaches as a rendering client; closing, crashing or force-quitting the GUI no longer kills shells or TUIs.
- **Relaunch reattaches the same screen.** Every pane gets a UUID `pane_key`, persisted additively in the topology (schema stays 4). On restore the client sends `CreateOrAttachPane`: a live key returns the current viewport and scrollback with `reused = true`; a dead or unknown key spawns a fresh PTY.
- **One protocol for the future remote transport.** New `nexus-ipc` crate: `PROTOCOL_VERSION = 1`, `u32` length prefix, CBOR (`ciborium`) payloads capped at 32 MiB, `Hello`/`Welcome`, correlated requests, one-way input/resize/command, frames, snapshots and events. CBOR replaced postcard because postcard cannot deserialize `time::OffsetDateTime`. macOS/Linux use a `0600` Unix socket in a private `0700` runtime directory (`$TMPDIR/nexus-<uid>-<hash>/d.sock`, short enough for macOS `sockaddr_un`) with a same-uid peer check; the Windows named pipe is compile-gated and currently falls back to inproc.
- **The daemon starts when the app opens, never as a login item.** `nexus-app` connects or spawns once before the first window. Debug defaults to inproc, release to daemon. `NEXUS_SESSION_BACKEND=daemon` spawns or attaches, `auto` attaches only and never spawns, `inproc` never touches the daemon. A failed start is remembered; a failed attach after launch falls back that pane to inproc and repairs on Start/Reconnect.
- **Window close is not app quit.** In the packaged macOS app the red traffic light closes only the window: the icon stays in the Dock, clicking it reopens the window attached to the same daemon panes, and the client connection is never dropped. A development binary still exits on the last window close so the launching shell gets its prompt back. `Cmd+Q` and Dock → Quit close the socket and leave every PTY running. The menu's new **Quit & Kill Background Sessions** sends `Shutdown { KillAll }`. The daemon exits 15 s after the last client only when no pane is alive.
- **Daemon control without a tray.** The command palette gained **Background Sessions: Status / Start / Reconnect / Restart (Ends Sessions) / Stop (Ends Sessions)**. Status reports PID, endpoint, protocol, panes and clients. Restart and Stop require a second invocation within 15 seconds; results appear in a transient toast. Existing panes receive `ReaderClosed` and show `Disconnected` instead of a frozen frame. The global client is resettable and the backend can switch at runtime for new panes.
- **The daemon now survives a real app quit on macOS.** MacOS 26/27 background permission is keyed by the app that submits the work: once Nexus was denied background activity, launchd killed every daemon it started (`setsid`, disclaimed responsibility, `launchctl submit` and direct bootstrap all failed). Packaged builds now ship a separate `Nexus Server.app` (`LSUIElement`, own bundle id) in `Contents/Resources`; the GUI asks it to bootstrap the launchd job, so the job belongs to Nexus Server rather than the GUI. Window close, `Cmd+Q`, Dock Quit and icon disappearance all leave the daemon and PTYs alive, like Rex's `Rex Server.app`; Stop/Restart/Quit & Kill boot it out. If macOS asks whether Nexus Server may run in the background, allow it. Linux keeps the `setsid` spawn and Windows the `DETACHED_PROCESS` spawn.
- **Cold restore belongs to the daemon.** If a `pane_key` has no live PTY, the daemon reads the session topology under its `--data-dir`, marks the old running block `Interrupted`, and merges that history into its first snapshot. The GUI no longer seeds archived blocks in daemon mode. The block service band shows `interrupted`; the yellow "application closed before this command completed" sentence is gone, so that status only appears after a force-killed daemon.
- **Closing a daemon tab detaches it.** Tab/pane/session and window close no longer ask for destructive confirmation when the pane is daemon-backed; the pane is detached and keeps running. A closed tab records its `pane_key`, so reopening it reattaches to the same shell. In-process panes keep the confirmation and terminate as before.
- **Reattach prefers the live block.** A restored archive marks the block that was running when the old GUI closed as `Interrupted`; if the daemon still owns that same block, the archived copy is discarded so the pane shows `Running` again. Daemon/client log targets are enabled by default, so a failed attach is no longer silent.
- **Packaging and proof.** `package-macos.sh` builds, signs and ships `nexus-daemon` in `Contents/MacOS`. The visual harness builds the daemon, records its PID and requires the same PID on relaunch, replays UI-only actions on the restored run, and stops the isolated daemon before deleting its HOME.
- **Gates:** fmt, workspace clippy `-D warnings`, workspace tests (829 passed / 0 failed, 73 suites), daemon/client integration test, static validation with `iteration_156_contracts()`. Visual evidence: real app quit (AppKit terminate) with `ping` running → relaunch → the same live `Running` block, same daemon PID and matching topology (`/tmp/nexus-visual-156-helper2`), plus kill/relaunch evidence in `/tmp/nexus-visual-156-final2`.

# Iteration 155 — Sessions as first-class workspaces

- **Sessions own tabs.** A session is a named workspace with its own tab strip and an endpoint; a window holds several at once. `SessionRecord` lives in `nexus-domain` (`Local` today, `RemoteDaemon(host)` is the 157 seam), every tab carries `Tab.session_id`, and switching a session swaps the visible strip without attaching or laying out the inactive session's panes.
- **The session pill and switcher follow Rex.** The pill sits left of the tabs with a host icon, semibold label and an activity dot for other sessions. Clicking it or pressing `Cmd+K` opens an anchored dropdown with `Filter or create…`, a `This Mac` group, the checked active row, `⌘1…⌘8` hints, `New Session ⌘N` and `Add Remote Host…`. Right-clicking a row offers New Tab in Session, Rename Session, Move Session Up/Down and Close Session.
- **Generated `word-word` names.** New sessions use a local generator over 64 adjectives × 64 nouns (`electric-oasis`, `morning-cove`) with collision checks. Typing a query that matches no session creates a session with that name.
- **Per-session state.** Each session keeps its own active tab, closed-tab history and activity summary. Closing a session with live foreground work asks first, names the affected panes and terminates only that session's PTYs. Project Workspace activation opens or focuses its named session.
- **Restart and migration.** Topology schema 4 persists sessions, ownership and the active session. A schema-≤3 archive migrates every tab into one `Main` session; a corrupt owner id falls back to a real session instead of hiding the tab.
- **Shortcuts.** `Cmd+N` New Session, `Cmd+Alt+N` New Tab, `Cmd+K` Go to Session, `Cmd+1…8` direct session switch; Clear Terminal moves to `Cmd+Shift+K`. `Cmd+Shift+N` stays with the existing Hosts/session launcher.
- **Gates:** workspace 811 tests passed / 0 failed, clippy `-D warnings`, static validation with `iteration_155_contracts()`. Visual evidence: compact switcher with two sessions and two tabs, rename to `api-work`, guarded close naming `terminal_warp2`, `Cmd+1`/`Cmd+2` switching, and a three-session relaunch with identical topology (`/tmp/nexus-visual-155-final`, `-rename`, `-guard`, `-switch2`, `-relaunch`).

# Iteration 154 — Rex line scrolling, 41 themes and a Rex-grade Settings screen

- **Line scrolling is the default, and the direction now matches every other list.** `scroll_mode = line` quantizes wheel deltas to whole visual rows, carries the sub-row remainder through momentum frames and treats one notched wheel line as three rows. The closing pass fixed an inverted sign: `line_scroll_step` now returns `ListState::scroll_by` units (`-delta`), matching GPUI's native `scroll_top - delta.y`. `smooth` remains an opt-in pixel mode (`NEXUS_SCROLL_MODE` override).
- **The configured line height is normalized before it reaches the layout.** `font_size × line_height` is often fractional (12 × 1.22 = 14.64), while GPUI snaps laid-out lengths to a whole device pixel (14.5 at 2x). The raw product was used for the list viewport, block chrome, scene rows and the overlay clip, so a full 14.5-high output row could be rejected as "not a whole row": a command showed while its output stayed blank. `normalize_terminal_row_height` applies GPUI's half-toward-zero device-pixel rule and `TimelineVirtualRenderState::row_height` is now the single row value for the list, chrome, output rows, scene overlay, PTY cell height and hit testing. At 2x the real `line_height = 1.22` config normalizes to 14.5; at 1x to 15.0. Any in-range value renders correctly; the composer and Settings preview keep their own text metrics.
- **A partial row at the viewport edge is never painted.** Terminal glyphs are painted by a pane-level direct-scene overlay that is a sibling of the virtual list and only saw the outer timeline mask. The list lays out an item as soon as its top enters the viewport, so a scrollbar drag or keyboard page (both stay pixel-based) could leave the last item crossing the list edge: the composer cut its glyphs in half. In line mode the overlay now intersects each scene with the row-quantized list height and rounds the top/bottom clip to the scene's own row grid, so a row that does not fit entirely is dropped and the sub-row remains a blank inset until a whole row fits. Tail and wheel views are unchanged. `terminal_scene_row_clip` and `iteration_154_partial_rows_are_clipped_from_the_scene_overlay` cover the guarantee.
- **Every block row is on the terminal grid.** The service band (`cwd · duration · exit`) is exactly one row with its muted text nudged toward the bottom and smaller one-row filter/syntax/menu controls; the command container gets half a row of padding above and below (the two halves add up to one whole row), so the visible command/output gap is half a row rather than too tight or too airy. The diagnostics pill is one row, `timeline_chrome_height` rounds the footer/running reserve, and a plain completed block collapses its empty footer to 0. Measured prepaint item heights at row 12 are only 0, 12 and 36 px (60 px for a wrapped three-row command); 2x pixel measurements show command/output bands 36 device px apart and output rows exactly 24 px apart, so line scrolling cannot drift into clipped edge rows.
- **The viewport is a whole number of rows and the running block follows the tail.** `timeline_row_viewport` measures the timeline and renders the list shorter than the card by less than one row; the remainder is a bottom inset, not a clipped line. The list uses GPUI `FollowMode::Tail` (Warp's `FollowsBottomOfMostRecentBlock`): the newest item's bottom stays on the viewport bottom while a command runs, so new output never freezes behind a "not at tail" gate. Non-tail wheel offsets still snap to `snap_scroll_offset`; the tail sentinel itself is never converted to a concrete item top. Submitting, the latest-block jump and tab activation re-engage follow; scrolling up stops it, and revealing an older block's footer pauses it. A short Blocks session stays bottom-pinned, and the classic/capture surface is untouched.
- **A running block owns only its own output rows.** Ghostty reports damage in viewport rows, and a screen scroll or full repaint marks every visible row dirty. The block extent now keeps a submit-time floor (the row after the prompt), trusts partial damage only for a non-scrolling, non-full write, and otherwise bounds the extent by the cursor. The command echo and the previous command's output can no longer become part of the block, and the blank rows below the cursor no longer stretch the live block. This fixes the `ping 8.8.8.8` report where a block contained the earlier `ls` listing, repeated the command, reserved a large empty tail and made the divider seem to disappear. The divider itself now reads `cwd · running` while the command runs and switches to `cwd · duration · exit` when it completes, instead of saying `running` twice. The same extent guard is applied to the alacritty surface.
- **Theme data lives outside Rust.** `assets/themes/nexus-themes.json` holds the three historical palettes and all 41 Rex themes (UI, terminal and 16 ANSI tokens), regenerated deterministically by `scripts/port-rex-themes.py`. `nexus-domain::theme` embeds and parses it once; `theme_list`/`theme_by_key`/`set_active_theme_key` replace the hard-coded palette table.
- **Dark/light pair, System mode and Merino defaults.** `appearance_mode` (`system|light|dark`) chooses `dark_theme`/`light_theme`, defaulting to `merino-dark`/`merino-light`. The window appearance drives System mode; picking a theme never forces the mode. Legacy `theme`/`sync_with_os` keys migrate once; unknown values keep the Legacy palette.
- **Settings is a Rex screen.** The Settings tab is replaced by a full-window screen with a slim titlebar, a 12-icon sidebar (white SVG on Oklab-interpolated saturated tiles), grouped card rows and animated toggles. Appearance has three large interface-mode cards with miniature window previews; Themes has Light/Dark horizontal rails with live preview cards, default-first sorting and a visible scrollbar; Terminal has a typography block with a searchable font picker, four controls and a live terminal preview.
- **Pane chrome and headers.** Panes are 10 px rounded cards with a background gutter. The header is a fixed 28 px slot. The left title/cwd always renders and fades with the inactive content; the right-side controls appear only for the focused pane or the pane under the pointer, so hover never reflows the PTY. An inactive header keeps the normal terminal-background colour instead of a gray surface strip. Closing a pane re-divides the remaining children of its axis by count (3 → 2 panes gives 50/50, not 2/3 + 1/3) and runs as a spring transition on a snappier critical curve (≈200 ms): the closing card fades as a whole over its still-live session, its frozen content is clipped instead of reflowed, and the dividers touching it collapse with the slot so nothing jumps when the leaf is removed. Unmaximizing uses the same springs to shrink back from the maximized ratios. Narrow headers degrade by width (path/git 460, Blocks 390, Duplicate 270, Maximize 240, splits 170) while the title ellipsizes and the close button stays pinned at the right edge. The Blocks/Classic label reports the current mode. Classic mode no longer adds a second explanatory strip (and a duplicate Blocks button) under the header; the capture content starts directly under the pane header. Restored sessions are marked by a compact `R` badge left of Blocks (the old centered "Reopened" banner is gone), and tabs close with the same shrinking-pill motion: the removed pill keeps its title, fades and clips to zero while the survivors spring to their new widths. Tab labels ellipsize to the settled width, so the text does not re-truncate and re-shape on every animation frame. The ghost also owns and fades its trailing gap, so the `+` button does not jump when the ghost is removed.
- **Gates:** fmt, workspace check, 803 tests passed / 0 failed, workspace clippy `-D warnings` on the pinned 1.99.1 toolchain, `vt-ghostty` session tests (84 passed) and clippy, static validation with `iteration_154_contracts()`. Visual: a live `ping` tail at 300 ms cadence, correct `ls`/`ping` separation, a wheel-up during ping, and the stored ping block starting at `PING` with no command echo (`/tmp/nexus-visual-154ping5`, `-154ping6`, `-154ping7`). One pre-existing `map_unwrap_or` in `nexus-session` was fixed mechanically for the lockfile toolchain. Visual: mode cards, sorted rails in light/dark, live theme switch, hovered pane header and a row-aligned 20 000-line tail (`/tmp/nexus-visual-154j`, `-154k`, `-154l`, `-154m`, `-154n`, `-154o`, `-154z`). The visual harness gained an in-app `scroll:X,Y,DX,DY[,lines]` input; one 120 px event moves exactly 10 rows, eight events move 80 rows, and a live trackpad stream kept the rows aligned. Steady-state scroll render cost is 0.038–0.052 ms average and ≈0.1 ms max.

# Iteration 153 — libghostty-vt default, measured fallback and bulk snapshots

- **libghostty-vt is the default engine in builds that link it.** `nexus-domain` mirrors the `vt-ghostty` feature; `TerminalConfig::default()` and `AppConfig::validated` select Ghostty when it is compiled, and every other build keeps alacritty as a first-class product build. A pre-153 config is migrated once; an explicit Settings choice is preserved through `vt_engine_explicit`. `VtEngineKind::effective` clamps a stored Ghostty choice when the library is absent, and the surface constructor still falls back on an initialisation failure.
- **The viewport snapshot is one bulk render-state pass.** `GhosttyVt::viewport_rows()` no longer builds a grid reference, cell, style, grapheme and row query per column. On a 200-column, 200k-line viewport the snapshot p95 fell from 19.1 ms to 0.43 ms; a 5 000-row completed-block tail uses render-state overscan and fell from 8.95 s to 44 ms.
- **Ghostty panes join the process grid budget.** `GhosttySurfaceState` registers with `GridBudget`, reserves and releases cells on resize/trim, clamps an unaffordable history instead of leaving it unbounded, rebalances when the epoch changes, and releases its claim on drop. The alacritty path is unchanged.
- **The corpus is a real gate and CI exercises it.** `nexus-vt-ghostty/tests/conformance.rs` runs all 14 differential cases against both engines (it was already wired in 150). The manual workflow gains a `vt-ghostty` matrix job for macOS 14, Ubuntu and Windows that stages the library, runs the corpus and builds the app; the stale 146 TODO and comments are gone.
- **`tools/nexus-vt-bench` and `scripts/bench-vt-engines.sh` measure the flip.** Engine scenarios cover mixed parsing, warm/cold/non-blocking snapshots, a 1M-line block tail, resize storms, memory and trim; the wrapper also runs the release app on a 200k-line session and parses the existing `pane performance sample` telemetry into JSON + Markdown.
- **Measured macOS arm64 release:** parse 159.9 vs 141.4 MiB/s, warm snapshot p95 0.11 vs 0.43 ms, cold 0.09 vs 0.38 ms, completed 5 000-row tail 12.4 vs 44.2 ms, resize p95 17.5 vs 0.58 ms, memory equal at 160 001 600 cells; app-layer 200k stream render max 8.2 vs 8.0 ms. Binary delta +513 584 bytes (0.75 %). The accepted gates use absolute budgets; the ratio is recorded in ADR 0046.
- **Settings and About report the engine.** Terminal has a libghostty-vt toggle for new panes; About shows the active engine and whether the library is linked. `NEXUS_VT_ENGINE=alacritty` remains the support kill switch.
- **Bounded archive contract tested.** A 10 000-line stream with a 64-row completion budget keeps the newest tail and reports `truncated_before` on both engines.
- **Release packaging ships Ghostty.** `package-macos.sh` stages the universal xcframework and builds `--features vt-ghostty`; `package-windows.sh` copies `ghostty-vt.dll` next to `nexus-terminal.exe`. Both bundles keep the alacritty fallback and the `NEXUS_VT_ENGINE=alacritty` kill switch.
- Gates: fmt, workspace clippy `-D warnings`, 783 tests passed / 0 failed, feature clippy and corpus tests, static validation with `iteration_153_contracts()`. Visual: default Ghostty on a 200k-line session (`/tmp/nexus-153-ghostty`) and the alacritty kill switch (`/tmp/nexus-153-alacritty`). CI run `47939012897`: Rust workspace and the macOS/Ubuntu/Windows `vt-ghostty` matrix are green; Windows links `ghostty-vt.dll` through its import library. Local Windows bench: 5 + 2 tests in 6 s warm, app build in 7m21s.

# Iteration 152 — kind-aware splits, split restore, compact search and a relaunch harness

- **Every pane kind splits.** `PaneView` keeps its `SessionCommand`/`WorkspacePaneContext`; `new_pane_like` clones the source leaf, so Split and Duplicate never insert a local pane into an SSH or project tab. An SSH split opens a second terminal channel over the shared OpenSSH ControlMaster asynchronously and inserts at the captured pane id; a project split clones the archived session plan.
- **SSH and project split topology survives a restart.** Dormant tabs rebuild every `PersistedSplitNode` leaf (`install_restored_split`) instead of collapsing to the first pane: SSH leaves share the archived control-master command, project leaves clone the plan, and each leaf gets its archived snapshot and draft. Persistence stays schema 3 because `PersistedPaneState.pane_kind` already described every leaf.
- **The harness proves restore.** `scripts/visual_test.sh --relaunch` starts a second process on the same isolated HOME; the app writes `NEXUS_VISUAL_TEST_TOPOLOGY_PATH` JSON (tabs, titles, pinned flags, kinds, project flag, focus, drafts) and the manifest gains a `restored` section. A mismatch exits 4. `--seed-history` seeds the isolated shell history so history screenshots are deterministic. The harness can synthesise clicks, typing and key chords (`--input`) and seed real SSH credentials/hosts (`--seed-ssh`, `--seed-ssh-host`); `--command-startup-ms`/`--action-startup-ms` let a latency run wait for a 200k-line command to finish before measuring. `scripts/static-validate.py::iteration_152_contracts()` guards the split/restore/harness/search markers.
- **History and file search are composer-attached again, but compact.** `Cmd/Ctrl+R` and `Cmd/Ctrl+T` open a 28 px single-line picker pinned exactly above the composer at console width and background, growing upward with a multi-row input. There is no title row, no footer hint and no empty card: nothing is painted when there are no matches. Workspace search keeps the path as a muted right suffix; history shows the colourised command.
- **Hosts is one full-width page.** The 228 px navigation column and five placeholder pages are gone; a Back button, header actions and one even row per host remain. `open-hosts` is a first-class command.
- **SSH leaf status, in-place reconnect and prompt ownership.** `AuthPrompt` now carries the owning `connection_id`; status/detail maps exist per connection so two leaves of one host no longer overwrite each other, a non-connected leaf shows a warning/danger dot in the pane header, clicking it reconnects only that leaf in place (`SplitTree::replace_pane`), and the authentication sheet names the pane title.
- **Close guard names the affected panes.** Closing a tab or pane with a running job lists the panes that need confirmation instead of a generic message.
- **Chrome and motion follow-ups.** Content-sized tab slots and Settings share one width model; vertical tabs drag with row-pitch hit-testing; kind icons and a small cascade mark split tabs; 3+ pane splits re-balance to `1/n`; split surface reads use `try_frame_*` so a contended mutex keeps the cached frame instead of blocking.
- **Measured release latency** (action→first-render probe, no self-capture pollution): vertical toggle 2–10 ms, tab switch 2–10 ms, pane switch 2–8 ms, split 0.3–15 ms, new tab 2–10 ms, Settings 18 ms; p95 ≤ ~18 ms, under the 30 ms target. Re-run on a 200k-line session (`seq 1 200000`, `virtual_items=200002`): toggle 8.1–8.8 ms, split 22.3 ms, new tab 23.4 ms, tab switch 7.8–9.1 ms, Settings 7.8 ms — worst 23.4 ms, p95 ≈ 23 ms, none over 30 ms. Two hotspots were removed: layout-only toggles now persist config on the background executor (was ~119 ms of validation/write/apply), and installed font families are cached process-wide (was ~116–118 ms of `all_font_names` per new pane).
- **The right-hand side panel is opt-in and off in the default build.** The SSH/workspaces/AI panel lives behind the `side-panel` Cargo feature: its render methods and widgets are compiled out, `cmd-shift-s`/`cmd-shift-a`/`cmd-shift-n` are unbound, the three palette commands and the vertical-rail launcher icon are gone, and the toggle/open handlers are no-ops. SSH is reached only through the full-screen Hosts page. The visual harness builds without the feature and skips side-panel actions unless `NEXUS_VISUAL_TEST_SIDE_PANEL=1` is set; the opt-in mixed local+SSH+project run stays an explicit feature test.
- Gates: fmt, workspace clippy `-D warnings`, 779 tests passed / 0 failed, static validation with the new contracts. Visual evidence: `/tmp/nex-152-hist-nofoot`, `/tmp/nex-152-hist-wide`, `/tmp/nex-152-hist-empty2`, `/tmp/nex-152-relaunch-split/restored.png`, `/tmp/nex-152-quickopen-after`, `/tmp/nex-152-ssh-two-panes5`, `/tmp/nex-152-click-focus4`, `/tmp/nex-152-close-guard5`, `/tmp/nex-152-four-panes`, `/tmp/nex-152-latency-200k-shot/vtabs.png`.

# Iteration 151 follow-up — split completion no longer flickers

- **The last split jump is fixed at the layout level.** The 12 px empty strip that appeared to the right of the right pane (and, for a frame, at the bottom of a vertical split) came from taffy's partial-fill branch: it only distributes all free space when `sum(flex_grow) >= 1.0`, and two child springs that converge to `0.5 + 0.5` repeatedly sum to `0.99999994` in `f32`. taffy then subtracts the row gaps twice and leaves a gap-sized hole. Split children now receive normalized factors (`split_grow_factors`, total `2.0`) for both axes, so the row always fills while the animated ratio is unchanged.
- **Scrollbars remain pane-owned overlays.** No ancestor of the pane tree reserves a scrollbar gutter; the empty SSH overlay placeholder is now absolutely positioned so it cannot participate in the split row either.
- **Regression coverage.** Three unit tests assert the grow threshold (`0.49999994 + 0.50000006`), ratio preservation and degenerate weights; 40 captured horizontal frames and the vertical-split capture show the pane border on the container edge throughout the animation.
- Gates: fmt, workspace clippy, `cactus`/`skills`/`mascot` clippy, workspace tests, static validation (`split_grow_factors`/`SPLIT_GROW_TOTAL` contract).

# Iteration 151 — Rex-style chrome, palette focus and the polish list

- **The tab strip is real chrome now.** The root no longer pads the title area: a full-bleed 40 px strip hosts one rounded tab group with 28–30 px pills. The active pill is a neutral raised surface, custom tab colours are a 2 px strip at the bottom instead of the tab background, and the macOS traffic-light inset collapses in fullscreen.
- **Tabs animate on add and close.** A new tab grows from zero presence while neighbours shrink continuously; a removed tab leaves a shrinking `ClosingTabGhost` in its slot. Titles truncate at the end with `…` instead of showing the tail of the path.
- **Vertical tabs own the full window height on every screen.** The compact top strip is gone; the rail's first row carries the session launcher, Hosts/SSH, command palette and new-tab actions. Settings and Hosts render inside the rail, so enabling vertical tabs no longer hides navigation or traps the user. macOS windowed mode reserves a top inset for the traffic lights; fullscreen does not.
- **The command palette follows the product theme.** `apply_component_theme` maps the active `Palette` into gpui-component's colors and tokens at startup and on every theme switch; the palette element also receives the product background, foreground and border directly. Horizon and Horizon Bright both render correctly, including the keybinding badges.
- **The palette owns the keyboard.** `PaneView::chrome_overlay_owns_focus` stops a foreground TUI from re-asserting focus while the palette is open, and a root-level capture closes the palette on `Esc` before the program sees it.
- **Pane header actions are project icons.** Split Right, Split Down, Duplicate, Maximize and Close are SVG assets in fixed 22 px hit boxes; the mode toggle now reads `Classic`/`Blocks`, and the palette command is `Toggle Classic / Blocks`.
- **cwd opens the file manager.** Clicking the path chip in the pane header reveals that folder in Finder/Explorer/xdg-open. SSH tabs do not attach the handler.
- **Git Review is a split.** Clicking the Git summary splits horizontally and opens the review in the new right pane with smaller diff typography (19 px rows, 9.5 px text).
- **Split completion flushes early.** The deferred PTY/grid resize now runs when springs are within 0.4 % of target instead of only at full settle, removing the 148 completion jerk while the divider still moves.
- **Cactus recommendations are opt-in.** New `cactus` feature on `nexus-ui`/`nexus-app`, off by default; the default build never schedules local or online command tips.
- Gates: fmt, workspace clippy, `cactus`/`skills`/`mascot` clippy, `nexus-ui` 236 tests, workspace tests, static validation with `iteration_151_contracts()`. Visual evidence: default chrome, vertical tabs, vertical Settings, split, new tab, palette on Horizon and Horizon Bright, classic mode.

# Iteration 150 — libghostty-vt behind the conformance seam, runtime engine selection

- **The neutral engine contract now carries a structured screen snapshot.** `nexus-vt-engine::VtEngine` gains `snapshot()` with styled runs, grapheme widths, resolved/default colors, cursor, modes, dirty state and scrollback/total rows. The differential corpus grew from 8 to 14 cases (colors/attributes, 256/truecolor, combining marks and wide glyphs, hyperlinks, alternate screen, input/mouse modes, growing resize) and compares cells instead of strings.
- **The Ghostty adapter reads the real render state.** `nexus-vt-ghostty` now traverses grid references for cells, styles, graphemes, rows and hyperlinks, queries modes, tracks dirty rows through a persistent render state and wraps tracked grid references. `NEXUS_LIBGHOSTTY_VT=1` still stages 1.0.2; the default build never links it.
- **`TerminalSurfaceHandle` dispatches at runtime.** The shipping implementation is renamed `AlacrittySurface`; a wrapper selects `terminal.vt_engine` or `NEXUS_VT_ENGINE=ghostty|alacritty`, logs and falls back to alacritty when the feature is absent or initialisation fails. `vt-ghostty` stays out of the default feature set.
- **Blocks materialize from engine scrollback.** The Ghostty path does not use `LiveOutputCapture`: a completed block is read from `anchor..max` absolute rows and appended to SQLite once. Input is written in 256-line chunks with a tracked bottom row, so appended and trimmed rows stay distinguishable after the scrollback ring caps.
- **The 149 model, reflow and theming hold.** Active/completed/viewport frames keep the same contract; resize freezes a carry-over, lets the engine reflow and re-anchors at the cursor; alt-screen pixels are never frozen; a theme switch re-applies the palette and clears the row memo.
- Evidence: `seq 1 200000` tail `200000`, running `seq 1 4000000` live tail, 900×620 resize tail `5000`, split and Horizon theme switch, all with `libghostty-vt terminal surface selected` in the log and RSS 280–335 MB. Known gaps: cross-OS runtime matrix not re-run, bounded completion archive, grid-reference per-frame cost, alacritty-only `GridBudget`.

# Iteration 149 — line-exact timeline, one row per item and no placeholder rows

- **One output line is one timeline item.** The 24-row chunk model (`TIMELINE_OUTPUT_CHUNK_LINES`, logical chunk ranges, `output_chunks`) is gone. `TimelineVirtualItem::BlockOutputRow { line_offset }` maps a source row directly to a list item, so `item_index_for_line` is arithmetic and scroll anchors count rows instead of chunks. The old chunk tests were migrated to row math.
- **The footer and cold rows no longer change the measured height after paint.** The block footer is a fixed 12 px band (32 px for the Warp running block); retention/truncation/collapse facts moved into a hover tooltip on a compact `…` badge. Cold pages reserve one line and paint no text — `"Loading history…"` and `"N retained output lines are not materialized"` are removed from the timeline.
- **Scroll-to-bottom is exact.** Tail following uses GPUI’s `scroll_to_end` sentinel against the source-row item count; `seq 1 200000` lands on the last line on the first attempt, and a running `seq 1 4000000` keeps its live tail without a materialization notice.
- **Reflow, paging and rich glyphs keep their existing contracts.** Completed blocks are re-wrapped by the pane-owned reflow pass into physical rows at the current width; the durable store still serves rows on demand; the rich path keeps per-cell grid fragments so fallback glyphs stay pinned.
- **`ListState` stays, `uniform_list` is deferred to Milestone A2.** The block header is still fixed 38 px chrome, so a uniform row list would be a product change; 149 removes every *unknown* height and uses the native bottom sentinel instead. The A2 canvas decision is recorded in ADR 0042.
- Gates: `fmt --all`, workspace clippy `-D warnings`, `skills`/`mascot` feature clippy, `test --workspace`, static validation and the visual harness with a 200k-line tail, a running 4M-line tail, a resize and a split.

# Iteration 148 — minimal chrome, Horizon themes, vertical tabs and opt-in Lua

- **Lua and skills compile out of the default binary.** `nexus-skills` is an optional dependency behind the `skills` Cargo feature (forwarded from `nexus-app`), and `SkillsConfig::default().enabled = false` keeps the runtime off even when it is compiled in. The default `cargo tree -p nexus-ui` contains no `nexus-skills`/`mlua`; `--features skills` restores the picker, mini-apps, settings rows and commands.
- **The chord surface is two pickers plus the essentials.** `Cmd+R` is history, `Cmd+T` is file/folder quick open, `Cmd+N` is New Tab, `Cmd+P` is the palette, `Cmd+,` is Settings. `Cmd+O` and `Cmd+Shift+F` lose their chords; content search, fullscreen, side panel, notifications, private mode and the Terminal/Blocks toggle are palette commands.
- **The composer is one compact strip.** The breadcrumb row, branch/cwd chips, diff badge, line counts, footer shortcut hints and private/classic buttons are gone. A single row of fixed metrics (`COMPOSER_CHROME_HEIGHT=8`, `COMPOSER_MIN_EDITOR_HEIGHT=28`) keeps only the draft, a transient status and a top-edge resize handle; the height persists in `AppearanceConfig.composer_height` and double-click resets it.
- **Pane and split-tab headers own the metadata.** Every pane card (including single-pane tabs) renders `>_ command|cwd`, the full path, git `files • +A -D`, `Running` + `Interrupt`, the `Terminal`/`Blocks` toggle and fixed-width split right/down, duplicate, maximize and close icons. The active border is a neutral gray (`active_border`), never the accent.
- **The top bar is 28 px and quieter.** Chrome uses the darker `surface_muted` token; the Hosts text button becomes a monochrome SSH SVG; fullscreen, notification and side-panel buttons are removed from the header. A `10 * zoom` root padding keeps the pane card's rounded corners inside the macOS window clip.
- **Vertical tabs are opt-in and push content.** `AppearanceConfig.vertical_tabs` (default false) renders a left rail with a drag divider and its own new-tab button; `vertical_tabs_width` (default 200, clamped 140–360) persists. The rail is inside the flex row, so the terminal and every composer shrink instead of being covered.
- **Themes are a registry, and Horizon is the default for new installs.** `nexus-domain/src/theme.rs` owns `ThemeId`/`Theme`/`UiPalette` plus a process-wide active theme; `nexus_ui::Palette` and `TerminalPalette` delegate to it. Horizon (dark), Horizon Bright (light) and Legacy are selectable live in Settings and from the palette; the persisted `"nexus-eva-dim"` maps to Legacy so existing configs keep their colors. Horizon uses the Zed Horizon terminal accent `#EC697A`; its chrome is darker than the pane surface and its active pane border is neutral gray.
- **A tab is named after its focused pane.** With splits, focus can move without the tab changing; both the horizontal strip and the vertical rail resolve the title through `focused_pane_tab_title()` from `tab.active_pane()` and re-render on focus changes.
- Gates: `fmt --all`, workspace clippy `-D warnings`, `skills`/`mascot` feature clippy, `test --workspace`, static validation and the visual harness plus real-window screenshots for the dark/bright themes, vertical rail, split headers and a running block.

# Iteration 147 — split panes, `Cmd+P` command palette, animated chrome and mascot off

- **Tabs can now hold a recursive split tree.** `SplitTree` stores leaves (`PaneView`) and axes with stable flexes; `Cmd+D` splits right, `Cmd+Shift+D` splits down, `Cmd+W` closes the focused pane (and the tab only when it is the last leaf), and `Cmd+Shift+Enter` maximizes/restores the focused pane. Every split has its own shell, cwd, composer, overlays and close guard. Tree operations (`split`, `remove` with axis collapse, focus order, drag resize, duplicate) live in `nexus-ui/src/split_tree.rs`.
- **A real command palette replaces the avatar popup.** `Cmd+P` opens a centered, searchable palette built on `gpui-component::command`; typing filters commands, Enter dispatches the real action, and `Esc` closes. Quick open moves to `Cmd+O`. `Settings` (still a normal tab), `Keyboard Shortcuts` and `Back to Terminal` are palette commands. The `N` profile circle and its menu are gone; the header keeps a compact `⌘` trigger.
- **One command registry drives the palette and the visual harness.** `COMMANDS: &[CommandSpec]` is the single list; `dispatch_named_action` resolves ids through it, so a command cannot exist in the palette but be missing from `scripts/visual-test.sh --action`. New harness actions: `open-command-palette`, `split-right`, `split-down`, `close-pane`, `maximize-pane`, `focus-pane-*`.
- **Inactive panes dim and the focused pane is explicit.** Pane cards appear only when a tab has splits: a compact `>_ cwd` header with five fixed-width actions (split right/down, duplicate, maximize, close), a brighter border for the focused leaf, and an opacity transition (~120 ms) between 0.58 and 1.0. Header text never shifts when buttons appear.
- **Motion is retargetable and finite.** Split ratios use an overdamped spring (`k=300`, `c=38`) so the divider approaches the centre monotonically; an earlier 0.95 damping ratio caused the visible overshoot/two twitches at the end. Frames are requested only while a spring is unsettled; `reduced_motion` snaps all targets. Palette fades in; new tabs fade in.
- **PTY/grid geometry is coalesced and deferred during split springs.** Window drags resize at most once per 40 ms with a trailing final apply; while a split spring moves, geometry is queued and applied once after the spring settles (260 ms). The pane rectangle animates smoothly without a `zsh`/`p10k` resize storm. Closing a pane removes it from the tree, terminates the session and fades an overlay for ~170 ms instead of squeezing a live PTY to zero.
- **Splits are local-tab-only in this release.** SSH and project-workspace tabs keep a single leaf and show a clear status message for Split; their tab-level metadata and reconnect/restore semantics need per-leaf design. Topology schema v3 persists the tree and every leaf's snapshot; v2 archives restore as the original single pane, and restore bounds tree depth to 16.
- **The mascot is opt-in.** `nexus-ui` has an optional `mascot` feature, `nexus-app` forwards it, and `MascotConfig::default().enabled = false`. The default binary has no `nexus-mascot` dependency and no mascot UI; `--features mascot` still renders it when the user enables it.
- Evidence: real-window visual runs show the palette, a 3-pane layout, maximize and close (screenshots under `/tmp/nexus-visual-147-*`); startup logs show PTY open/spawn at 1–5 ms, first snapshot at 17–38 ms, and split pane attach at 17 ms. Gates: pinned 1.99.1, workspace clippy `-D warnings`, mascot-feature clippy, workspace tests, `fmt --check`, static validation.

# Iteration 146 — libghostty-vt spike, engine-neutral conformance and logical chunk boundaries

- **The Ghostty VT engine is proven behind a feature flag, not wired into the app.** A new `nexus-vt-ghostty` crate links the signed `libghostty-vt` 1.0.2 release and exposes create/write/resize/viewport reads; `scripts/prepare-libghostty-vt.sh` stages the macOS xcframework, the Windows static archive, or builds Linux from the signed source with Zig 0.17.x. Ordinary builds never download or link it.
- **A single conformance corpus now guards against engine drift.** `nexus-vt-engine` defines the narrow `VtEngine` contract and one 8-case parsing/state corpus; both `GhosttyVt` and the shipping `TerminalSurfaceHandle` (via `SurfaceVtEngine`) implement it and run the same test. macOS and Linux aarch64 pass; the Windows x86_64 static link was cross-verified. The known shrinking-resize viewport difference stays pinned by its own test.
- **A wrapped line no longer breaks at the 24-row chunk boundary for finished blocks.** Completed resident blocks (≤4096 source rows) build chunks only at logical line boundaries, so render-time reflow joins a unit that used to be cut at row 24; running and large/paged blocks keep the bounded uniform layout.
- **The visual harness now drives real actions instead of pointer clicks.** `--action new-tab`, close/next/previous tab, settings, side panel and filters dispatch the actual GPUI actions; `--action new-tab` was verified on the real window.
- **CI for the new engine is documented but not added yet.** The repository still has only the manual macOS workflow; the per-OS staging commands and the exact conformance test are recorded as TODOs in the workflow, build script and prepare script.

# Iteration 145 — one authoritative source of terminal output, exact scroll capture and bounded caches

- **The emulator now reports the exact rows that leave the primary screen.** `alacritty_terminal 0.25.1` is patched (anchored, stamped, rebuilt by `scripts/cargo-nexus.sh`) with `Term::set_scroll_capture` / `Term::take_scrolled_rows`; `advance_observing_scroll` feeds each PTY chunk once and drains the batch. The per-line-feed / `history_size()` guess is gone, so `brew upgrade`, `rich.Live`, `CSI S`, scroll regions and a saturated ring can no longer duplicate or drop rows. Regression tests cover a `\r` progress line settling to one row and `CSI 5 S` capturing exactly the six rows that entered history.
- **A running block pages from the durable store instead of pretending its tail is the whole command.** The writer publishes each committed 256-line chunk to the resident layout directory; the timeline builds `TimelineOutputStorage::running_live`, serving the live grid tail immediately and older rows through the existing page cache. Running output is no longer capped at the visible ~50 lines or reported as “retained but not materialized”.
- **Completed output reflows on read at the live window width.** `reflow_output_chunk_rows` joins rows chained by the wrap flag inside a visible 24-row chunk and re-wraps them at the current layout width; the direct terminal scene, DOM fallback and display chunk share the helper. Durable rows are not rewritten in SQLite, and running capture rows keep their physical grid. A logical line longer than 24 rows still gets a hard break at a chunk boundary.
- **Switching back to a background tab re-reads the authoritative model.** `set_tab_active(true)` requests a snapshot, forces a Lifecycle frame at the current revision, bumps the output epoch and re-anchors the tail when it was following. A TUI or log snapshot no longer stays frozen after `Ctrl-Tab` until the command prints again.
- **Tab close is one guarded path and narrow titles behave.** The “×” button, Cmd-W and the context menu all route through `request_close_tab(TabId)`, so a running job or SSH tab always shows the same confirmation; “×” no longer activates a background tab first. The title box shrinks, centres, ellipsises and keeps the close button overlaid, including in Settings.
- **Picker and ghost suggestions deduplicate by command, not by row.** `PickerItem::dedupe_key` collapses a Nexus history UUID, a shell-history line and a completion for the same normalized command while keeping source metadata on the first row. The fallback ghost rejects candidates that glue a second copy of the draft at a non-whitespace seam (“brew upgradebrew upgrade”), and filtered rows use authoritative per-cell widths so a wide glyph cannot shift the rest of the line.
- **Scroll-to-bottom lands on the exact tail.** `ListState::scroll_to_end` replaces a measured-height reveal of an unmeasured 24-line chunk, and appending while tail-following re-anchors to the exact bottom instead of the first new chunk.
- **A visual test harness exists for agents, and it never asks for Screen Recording.** `scripts/visual-test.sh` (backed by `scripts/visual_test.py`) launches the app with an isolated HOME/XDG tree, and a `visual-test-capture` build renders *its own* frame to PNG through GPUI's offscreen path (`Window::render_to_image`) — no `screencapture`, no permission over the developer's terminal, no capture of other windows. The app also runs the scripted commands itself (a GUI process does not read stdin) and can resize its real window on a schedule, so the harness can prove PTY geometry, reflow and timeline anchoring. The manifest records window bounds, frame files, commands, RSS samples and the log tail. The first real run caught a completed-durable bug: a block cached while running kept its live in-memory tail after completion and reported “N retained output lines are not materialized”; completion now swaps to `for_record` when the frozen preview Arc changes.
- **`libghostty-vt` was evaluated and deferred to iteration 146.** Upstream `vt-1.0.0` (2026-11-06) and `vt-1.0.2` (2026-11-24) are real and semver/ABI-managed with Zig 0.17, but replacing the 3.7 k-line `TerminalSurfaceHandle`, Windows and SSH paths is a 2–3 week project that would make this iteration’s regressions ambiguous. See ADR 0037.
- Gates: pinned 1.99.1 through `scripts/cargo-nexus.sh`; `test --workspace` passes (61 suites, exit 0), clippy `--workspace --all-targets -D warnings`, `fmt --check` and `scripts/static-validate.py` pass. The checked-in `.cargo/config.toml` now patches `alacritty_terminal` as well, because `cargo clippy`’s nested `cargo check` does not inherit a command-line `--config` patch.

# Iteration 144 — block output moves to SQLite and is fetched page by page

- Added **`nexus-output-store`**, a durable store for completed and live command output in a separate `output.sqlite3` (WAL, schema version 1). A block's body is written in 256-line chunks through `nexus-binary-deflate/1` (a length-prefixed run codec + deflate + CRC32, 64 MiB decompressed ceiling), while the metadata table keeps `total_lines`, `stored_lines`, `stored_from_line`, `truncated_before` and the timing/exit fields. The store is fail-open: a missing database, a corrupt payload or an unknown encoding leaves the app running with the previous in-memory behavior.
- **One writer and one reader thread own the SQLite connections.** The terminal model buffers captured rows and sends chunks; `append_rows`/`finish_block` use blocking `send` for backpressure instead of dropping output, and `take_updates()` reports a landed read so the workspace repaints once per batch. No SQLite call runs on the GPUI thread.
- **Live output is captured when it leaves the visible grid**, not when the scrollback ring overflows: `LiveOutputCapture` follows parser advances, skips the alternate screen, catches scrolls that produced no line feed (`CSI S`, scroll regions) from the history tail, and de-duplicates overlapping appends. Its logical counter is monotone across resize and `OSC 133;C` re-anchors; resetting it made the writer discard fresh rows as duplicates (found by the paging test).
- **Completed blocks keep a bounded preview, not their body.** `BlockRecord` gains `output_durable` and `output_preview_start`; completion writes every remaining row, finalizes the block and keeps the last 512 rows in memory for an immediate first paint and cheap tail selection. `output_start_line` remains the first line the store can serve, and a durable block is not reflowed (each chunk remembers its physical width).
- **The timeline pages from the store through the existing 24-line virtual items.** `TimelineOutputStorage` is now in-memory or paged; a paged block reports its full height, serves the resident preview immediately and asks the 32 MiB page cache for older rows. A cold row renders “Loading history…” and appears after the background read, with no frame stall.
- **The topology archive no longer carries output.** `persisted_snapshot` writes metadata only for durable blocks. A one-time migration imports pre-store archives into SQLite for **all tabs, including dormant ones**; measured on the 26 MB profile it imported 182 blocks / 737 650 lines into a 2.3 MB database and shrank `open-sessions.json` to 544 KB with zero output bytes (`PRAGMA integrity_check` ok).
- **Quota is a disk policy:** 2 GiB / 10 000 blocks by default, oldest blocks pruned first, with `stored_from_line` so the UI shows an honest truncated prefix instead of invented rows. Deleting the database loses historical output but not topology, command history or live terminals.
- **The global grid budget is now fair and rebalanced by delta.** The ceiling rises to 12 000 000 cells and is split per live surface; a new or closed surface triggers a delta reserve/release instead of releasing the whole claim (which let a concurrent pane take the cells and starve this one). Five wide panes now all keep scrollback. Shrinking is deferred while a block runs so visible output is never discarded mid-command.
- **Fixed the macOS 27 memory-pressure probe.** `parse_footprint_bytes` accepts both `Physical footprint:` and the macOS 27 header `… Footprint: 276 MB (16384 bytes per page)` and still rejects the `(peak)` line, so the monitor ADR 0034 added actually runs on current macOS.
- **Honest limitation:** selection/filter over a durable block is bounded to the resident preview this iteration; streaming a million stored rows through the filter on the UI thread would reintroduce the stall the store exists to prevent. See ADR 0035.
- Gates: pinned 1.99.1 through `scripts/cargo-nexus.sh`; `test --workspace` **749 passed, 0 failed, 61 suites**, clippy `-D warnings`, `fmt --check` and `scripts/static-validate.py` pass. The static validator's terminal-core contract now accepts the multi-line `advance_observing_scroll(term, parser, bytes, …)` call. Root `Cargo.lock` was refreshed from the generated lock (only `nexus-output-store` was new).

# Iteration 143 — the terminal gets a real memory budget, and the block projection stops retaining everything

- Fixed the architectural retention behind the 2.4 GiB footprint. The scrollback budget was divided by a flat 256 bytes per *line* while a grid row costs `columns × 24` bytes; `nexus-session` now models the actual `Vec<Cell>` capacity (including the doubling caused by `Row::grow`) and converts the byte budget into rows at that cost. The default ceiling does drop from the nonsensical 2 000 000 lines to **10 000 lines / 64 MiB** (validation clamps 1 000–10 000 lines, 8–256 MiB), but the same budget now buys far more history than the old formula implied, and the visible screen and frozen block output are untouched.
- Removed the resize ratchet at the budget level: before a widening resize the surface computes the post-growth row capacity, re-claims the cell budget and calls `Term::set_options` to cut history *before* `Term::resize`. A 200→268 drag on a full scrollback can no longer add ~500 MiB; the per-pane byte budget is the hard ceiling across the drag. A process-wide **4 000 000-cell budget** (≈96 MiB) bounds all panes together, with exact release on resize and drop.
- Completed blocks are now actually evicted: `ProjectionEngine` enforces `blocks.max_retained_blocks` (500) and `blocks.max_total_output_bytes` (128 MiB) by dropping the oldest completed blocks, and `remove_block` / clear-history release the frozen output instead of only setting `removed_from_timeline`. Added `enforce_retention`/`retained_output_bytes` and regression tests for count and byte eviction.
- `plain_output_cache` is `Option<Arc<str>>` and is never serialized; snapshot clones share it. All-one `cell_widths` vectors are dropped in memory and width vectors are no longer written to the archive. `persisted_snapshot` applies the block cap before cloning, and restored archives are capped at 100 blocks per pane.
- Topology persistence streams JSON through `BufWriter` with a counting limit adapter instead of allocating a whole-file `Vec<u8>` (measured at 58 MiB). Draft text left `topology_signature`, so typing no longer rebuilds and serializes the archive twice a second; draft-only changes save on a 3 s debounce. A save larger than 8 MiB asks the allocator to return free pages in the background.
- Diagnostics now report `physical_footprint_bytes` (macOS `footprint`, the number Activity Monitor shows) in addition to RSS, plus per-pane grid rows/columns/history, the modelled row capacity, reserved cells, estimated grid bytes, block-output bytes, plain-cache bytes, restored-block count and row-memo entries.
- Added a process-wide pressure monitor (`nexus-platform-memory`) that probes the footprint every 20 s: warning releases row memos and the last terminal frame; critical trims hidden panes to 2 000 history rows and calls `malloc_zone_pressure_relief`. It is started from `nexus-app`, never in tests.
- Secondary caches got bounds: git-context cache 32 cwds (LRU by insertion time), git-review cache 16 repositories×modes, finished SSH transfers 50, AI chat 400 messages, and closing Git Review releases its snapshot and render rows. Closing a session now escalates to `SIGKILL` for the process group after a 5 s grace period, so a wedged tab cannot keep nine workers and its grid alive.
- The row-materialization memo drops from 128k to 8k entries, is cleared when a block is frozen, and is rebuilt rather than `clear()`-ed on overflow so its bucket array does not stay at high-water size.
- Fixed a startup abort introduced by the restore cap: `seed_restored_snapshot` used `Vec::clone_from_slice` with an empty destination and a non-empty archive, which panics with “destination and source slices have different lengths”. Because the restore runs inside the AppKit did-finish-launching callback, the panic crossed the `extern "C"` boundary and the OS killed the app before the first window (`EXC_CRASH`/`SIGABRT`). Restores now clear and extend through `replace_restored_blocks`, with a regression test that seeds an empty target with 125 blocks.
- Honest scope: §10.7's dense `FlatStorage` is **not** implemented. `alacritty_terminal` owns the grid and exposes no scrollback hook, so the bounded-tail variant was taken (hard-bounded grid history + frozen block output). See ADR 0034.
- Gates: `scripts/cargo-nexus.sh` on the pinned 1.99.1 toolchain; details and the exact commands are in the iteration report.

# Iteration 142 — the UI moves to the `gpui-pre` 0.3.9 line, and the semantic seam moves under the components

- The whole program now builds on **`gpui-pre 0.3.9`** instead of `gpui 0.2.2`, and on **`gpui-component 0.7.3` + `gpui-base 0.7.3`** instead of `gpui-component 0.5.1`. The workspace dependency is spelled `gpui = { package = "gpui-pre", version = "=0.3.9" }`, so every `use gpui::…` in the tree is unchanged and the exact pin makes a second framework copy impossible. `gpui-component 0.7.3`'s manifest pins `gpui-pre =0.3.9` exactly, which is why this pair was chosen over `gpui-component 0.9.1` / `gpui-pre 0.3.12`: the newer pair is a second undocumented API delta, while 0.3.9 is the version the sibling reference project already migrated to.
- `gpui-pre-platform 0.3.9` replaces the old unified entry point. `nexus-app` starts through `gpui_platform::application()`, the platform crate owns the `font-kit`/`x11`/`wayland` features that used to live on `gpui` itself, `Menu` carries the new `disabled: false` field, and the window-closed callback's signature is the 0.3.9 one.
- **`gpui-terminal 0.1.0` is gone.** It was the only published version and it depended on `gpui 0.2.2`, so keeping it would have linked a second copy of the framework. Nexus only ever used two framework-free modules of it, so `terminal_keys` and `terminal_mouse` are now vendored into `nexus-ui` with the upstream MIT/Apache-2.0 attribution in the file headers and their tests intact — the PTY key encoding and the SGR 1006 reports are byte-identical.
- The **semantic-input patch moved from `gpui-component 0.5.1` to `gpui-base 0.7.3`**, i.e. from `src/input/{state,element}.rs` to `src/input/base/{state,element}.rs`. `gpui-base` is the engine `gpui-component 0.7.3` is built on, so the seam now sits at the layer that actually paints instead of inside a widget crate that re-exports it. The contract is unchanged (`custom_highlights`, `set_custom_highlights`, the `nexus_*` queries, `nexus_semantic_styles` with full coverage and a `debug_assert_eq!` over the painted ranges), and all eleven `nexus_*` call sites in `pane.rs` kept their shape: 0.5.1's `InputMode::AutoGrow{…}` + `TextWrapper` facts exist in 0.7.3 as `LayoutMode::AutoGrow{…}` + `DisplayMap::wrap_row_count()` / `offset_to_wrap_display_point()`, and `selected_range()` is public. The prepare script is now `scripts/prepare-gpui-base-semantic-patch.sh`, the patch generator `scripts/patch-gpui-base-semantic-input.py` and the guard `scripts/verify-gpui-base-resolution.sh`.
- The composer, the AI prompt and the AI subject field moved from `InputState` to **`TextareaState`** with the `Textarea` element (`form_textarea` for the fields). 0.7.3 has one generic `InputBaseState<M>` behind two aliases and `auto_grow`/`multi_line` only exist on the multi-line mode, so a single-line state could not express the composer at all. The generic helpers stay generic over `InputModeKind`, so single-line inputs did not change. Keys, cursor restore, selection/IME gating and the auto-grow row reconciliation are unchanged.
- **Shift-Enter was repaired, not merely ported.** 0.2.2's `Enter` action carried no fields and 0.3.9's carries `{ secondary, shift }`; without the new match shape every Enter would have been read as a plain submit, so the composer now matches `PressEnter { secondary: false, shift: false }` for submit and any other variant for newline.
- **The composer's text no longer drifts off its own row.** The first live run showed the draft and its caret sitting slightly lower (8 px) and further right (10 px) than the prompt column, the placeholder and the completion hint. Cause: `gpui-component 0.7.3` republishes `Size::input_px()`/`input_py()` as `editor_paddings` on every frame, and those insets move the edited text only — `.px_0().py_0()` on the builder zeroes the outer frame, not them. The `gpui-base` seam gained `nexus_use_unpadded_surface` (after it, `set_editor_paddings` is a no-op for that state); the composer opts in once, so the element's content box is the row box and paint, caret, hit-testing and every host-painted sibling share one origin. `validate-iteration-96.py` fails if the seam or its call site disappears.
- Remaining 0.3.9 API changes at their call sites: `PixelsExt` no longer exists (`as_f32`/`as_f64` → `f32::from(..)`/`.into()`), `Timer::after(..)` → `cx.background_executor().timer(..)`, `window.focus(cx)` is infallible, `ScrollbarMode::Always` replaces the old visibility flag, `UniformList`'s max offset is a `Point<Pixels>`, and the scrollbar handle needs `viewport_bounds` + `track_scroll`.
- **The per-frame semantic paint TRACE is removed rather than ported.** `gpui-base` has no `tracing` dependency, and adding one to a renderer seam to preserve a diagnostic is a bad trade. `nexus::composer_semantics` DEBUG stays change-driven and now names `renderer = "gpui-custom-byte-ranges"`; `NEXUS_SEMANTIC_PAINT_TRACE`, the `just run-semantic-paint-trace` recipe and its README section are gone, and `scripts/validate-iteration-96.py` now asserts the new contract (change-driven only, renderer logging-free) instead of the old recipe.
- Gates on the pinned 1.99.1 toolchain: `check --workspace --all-targets`, `clippy --workspace --all-targets -D warnings`, `test --workspace` (**719 passed, 0 failed, 57 suites**) and `scripts/static-validate.py` all pass (its file count includes build artifacts, so it moves with `target/`); `scripts/verify-gpui-base-resolution.sh` proves the patched path source is the one Cargo selected. `clippy::assert_is_empty` is allowed workspace-wide because a pre-existing test assertion trips it and no assertion was changed to satisfy the gate. Validators 91, 96, 102 and 103 were re-anchored to the new crate; the 71 validators that were already red on the base commit stay red (each confirmed against a clean worktree of `27b1a17`, so this iteration adds no new failure).
- Live acceptance: the app was started on the target Mac and the composer alignment was measured and confirmed there after the fix above. Still not exercised: multi-row auto-grow beyond one line, semantic colours on a live IME session, the alternate-screen capture, and the Windows build of the new platform entry point. See ADR 0033.

# Iteration 141 — the compiler pin moves to 1.99.1 and the lockfile moves inside semver

- Raised the pinned compiler from 1.97.1 to **1.99.1** (`rustup check` reports it as the newest stable) at every site that names one: `rust-toolchain.toml`, the workspace `rust-version` (`1.99.0` — the MSRV moves with the pin because nothing builds 1.97 any more), `.github/workflows/ci.yml` and `release.yml` (`dtolnay/rust-toolchain` `toolchain: 1.99.1`) and `scripts/bootstrap-macos.sh` (`rustup toolchain install` + `rustup override set`). `scripts/lib/toolchain.sh` carries no literal — it resolves `rustup which cargo` from the pin, which is why it needs no edit.
- Raised the dependency graph inside semver only: the committed `Cargo.lock` moved `+575 / −532` lines. It has to be updated the way the prepare scripts fetch it — `cd /tmp && cargo update --manifest-path <repo>/Cargo.toml` — because `.cargo/config.toml` points `resolver.lockfile-path` at `target/nexus-third-party/Cargo.lock`, a generated file, so a `cargo update` run from the repository root writes the generated lock and disappears with `target/`.
- The exact pins (`gpui =0.2.2`, `portable-pty`, `mlua`, `ring`, …) and the two `[patch.crates-io]` sources were left exactly where they were: a `gpui` move is a UI-framework iteration, and a patch bump would re-resolve the baseline the patches were written against.
- Fixed two **host-dependent** defects the first full test run exposed (seven failures across two crates, none introduced by the bump). `ShellFamily::from_executable_path` and `runtime_from_executable_path` used `Path::file_name()`, which splits only on the *host's* separator, so a Windows shell path was classified `Unknown` on macOS — even though this crate compiles the Windows resolver on every host; one `executable_basename` helper now splits on both `/` and `\` everywhere, and a trailing separator names no executable. `launch::same_directory` was documented as separator-insensitive but compared interior separators literally, so the `%SystemRoot%\System32` exclusion silently did not work on macOS (`root.join("System32")` spells the host's separator); both separators are now folded before the case-insensitive comparison. The remaining five failures were one stale test fixture: it returned a raw `/var/…` path while `validated_directory` canonicalises to `/private/var/…` on macOS, so the fixture now canonicalises once and the assertions are unchanged.
- Both patched sources were re-staged after the move (`scripts/prepare-gpui-component-semantic-patch.sh`, `scripts/prepare-portable-pty-windows-patch.sh`). The second is a **bash** script: running it with `sh` fails at its first process substitution, which is a shell-dialect mistake in the invocation, not a defect.

# Iteration 140 — a redrawn `rich` region is no longer duplicated in a running block

- Fixed the reported duplication of Python `rich` output, which appeared only in a tab that had been open for a long time: the block showed the same live region (`Общий прогресс …` plus its task lines) dozens of times, while a fresh tab running the same command was correct. Root cause: iteration 139's fallback for a saturated scrollback estimated the scroll of a chunk as `cursor_row + count('\n') − (rows − 1)`, which assumes the cursor only moves down. A cursor-addressed renderer erases its region, moves the cursor up and rewrites it, so one 2 KiB chunk of `rich`'s `Live` carries ~15 line feeds and scrolls nothing; `scroll_total` ran ahead of the grid on every redraw, the block's start row slid up through the scrollback (its `min_absolute_line` is a running minimum, so it froze while `scroll_total` grew) and the block re-rendered rows it had already emitted. A fresh tab was spared only because it had no scrollback to slide into.
- The scroll is now measured per line feed instead of per chunk: the chunk is fed to the parser one line at a time and the cursor row is read where the feed actually applies, so "the cursor did not move" is exactly one row that left the top of the screen — correct on a full screen and inside a scroll region. `history_size()` growth stays as a lower bound because it is exact while the ring is not saturated and it also catches scrolls with no line feed (`CSI S`). The `active_block` special case is gone, so the steady-state and block paths can no longer disagree.
- The iteration-139 fix is unchanged and re-proved: saturated-scrollback output that really scrolls still shows every row, and the alternate-screen tests pass as before. Throughput on the PTY hot path is unaffected (release build, 94 MiB of append-style output: 121.9 MiB/s against 121.0 MiB/s; 20 000 in-place redraws: 157 ms against 169 ms).
- Added `a_redrawn_live_region_does_not_repeat_its_rows`, which fails on the base commit — the block claims 20 rows, 14 of them from before its own anchor — and passes here; it also checks the frozen block after completion. See ADR 0032, which supersedes decision 2 of ADR 0031.

# Iteration 139 — a running block no longer collapses to one line, and TUIs receive mouse input

- Fixed the reported "single-line output": after a long-running command, a block showed only the command row plus one output row that kept changing, while a brand-new tab worked normally. Root cause: absolute row ids were `grid.history_size() + grid_row`, but `alacritty_terminal`'s scrollback is a fixed-capacity ring — once it is full, `history_size()` is pinned while the ring keeps rotating, so every id silently starts pointing at different content and the block window collapses to the cursor row. Ids are now monotone (`scroll_total + grid_row`), where `scroll_total` is measured from the chunk itself (history growth versus the rows the chunk must have pushed off the screen), because a scrolled grid raises `TermDamage::Full` and a saturated ring has no counter. Behaviour is unchanged while the scrollback is not saturated, and the extra measurement only runs while a block is active.
- Fixed the same symptom from a second cause: a TUI that is force-killed (`SIGKILL`) while owning the alternate screen never sends `\x1b[?1049l`, so the pane stayed in the alternate buffer — whose history is permanently empty — and every *later* command inherited a one-row window. `begin_block` now leaves a dead alternate screen first (swap back, reset damage) and reports it, so the semantic projection replays the same transition; the PTY is never touched. A block completes only after its `OSC 133;D` marker, so this cannot fight a live program.
- Fixed the third cause: a window resize during the alternate screen left the block anchor on a stale `geometry_epoch`, and the stale path clamped the window to `start == end == cursor row`. A stale epoch now resolves to the whole visible screen (clamped to the block's own range), i.e. it can over-report but never hide output.
- Alternate-screen chunks no longer fold their `history_size()` jump into the primary id space, which previously shifted every primary id by a whole scrollback.
- Implemented mouse input for foreground programs (`DECSET 1000/1002/1003/1006`, FR-TERM-009), which nothing in the UI had ever encoded — so `opencode` and other TUIs got neither clicks nor wheel. `TerminalModes` now carries the real granularity (`MouseTracking::{Off,Click,Drag,Motion}` plus `mouse_sgr`) from both the authoritative surface and the semantic projection, and the capture surface — the only surface an alternate-screen TUI is painted on — forwards press, release, per-cell motion and wheel as SGR 1006 reports, reusing `gpui_terminal::mouse` encoders. Every handler is gated twice (foreground ownership *and* a mode the program negotiated), so a plain running command and the timeline keep their Nexus semantics: an unclaimed wheel still scrolls history, and when the TUI exits Nexus input returns by itself.
- Regression tests for the three window-math states (saturated scrollback, stuck alternate screen, resize during the alternate screen) fail on the base commit and pass here; six encoder tests pin the SGR 1006 wire format (1-based cells, `M`/`m`, modifier bits 4/8/16, wheel 64/65, drag/hover bit 32/35, and silence when the program asked for no mouse input). The temporary probe `crates/nexus-session/examples/window_probe.rs` was folded into those tests and deleted. See ADR 0031.

# Iteration 137 — Windows command execution (Stage A): local shells launch, execute and stay contained

- Local command execution on Windows works for the first time. Root cause of the reported "commands are not implemented" behaviour: `ShellProfile::resolve` fell back to a hardcoded `/bin/zsh` when no shell was configured and on Windows `SHELL` is normally unset, so every local tab tried to spawn a non-existent POSIX shell and failed with `SpawnShell`. The "not implemented" strings in the tree belong to SSH askpass and the native file picker and are unrelated.
- Added a deterministic Windows resolver: a configured `shell.executable` wins and fails loudly when it does not resolve (never silently launching another shell), otherwise `pwsh.exe` (trusted install paths, then a validated `PATH` lookup) → Windows PowerShell 5.1 → `cmd.exe`, with a `PATH` lookup that ignores empty entries and the process directory so a project-local `pwsh.exe` cannot shadow a trusted shell. cwd precedence is explicit config → workspace → `NEXUS_INITIAL_CWD` → home → process cwd, with an invalid explicit cwd failing instead of being replaced.
- Default arguments and integration policy are per runtime (`-NoLogo`, `/d`); custom `shell.args` are preserved verbatim and disable integration. No PowerShell policy, profile or registry write exists.
- `ShellFamily::Cmd` plus case-insensitive, `.exe`-tolerant basename identity (`PWSH.EXE`, `POWERSHELL.EXE`, `CMD.EXE`) in `nexus-domain`, with `ShellRuntime` classification (`PowerShellCore`/`WindowsPowerShell51`/`Cmd`). Unknown Windows executables stay `Unknown` and receive no POSIX quoting or generated POSIX commands; `cmd` gets `cd /d` instead of a POSIX `cd`.
- Shell identity is resolved once and carried on `SessionIo` (`shell_family`, `shell_runtime`); the pane reads it and the previous Windows-wide `Zsh` guess is gone (Windows falls back to PowerShell for the pre-attach case).
- Added `nexus-process::ManagedJob` (`KILL_ON_JOB_CLOSE`, `TerminateJobObject`, single owned handle) and `windows_release()` (registry build/edition/architecture identity, which is what a preflight must use: Windows 11 still reports `ProductName = "Windows 10 Pro"`).
- Added the checksum-pinned `portable-pty 0.9.0` local patch: inbox `kernel32` ConPTY loader only (no bare-name `conpty.dll` sideload), `flags = 0`, atomic Job Object attachment through `PROC_THREAD_ATTRIBUTE_JOB_LIST`, and the corrected `TerminateProcess` result mapping that the published crate inverted (success reported as failure, failure swallowed as success). The canonical diff, its manifest, the prepare script's anchor/checksum/license gates and a patch-vs-generator drift guard live in `patches/` and `scripts/`.
- Session lifecycle: `SessionControl::drop` now only requests cancellation (no native teardown), every post-spawn worker is started fallibly (`StartWorker` with a worker name) so a failure terminates the job and leaks no half-built session, and `SessionSpawnError` exposes stable `stage()`/`code()` values (`NEXUS-WIN-RESOLVE-SHELL`, `…-JOB-ASSIGNMENT`, `…-WORKER-START`, …) for diagnostics that do not depend on wording.
- Fixed a real patch-hygiene defect found while producing the patch artifact: the Python generator read and wrote sources in text mode, so on Windows it rewrote every line as CRLF and turned a ~110-line semantic patch into a 2791-line whole-file rewrite that no other host could apply. It now preserves the upstream newline style (321-line patch, applied with `patch -p1`).
- Fixed a second, independent instance of the same `/bin/zsh` defect found by running the application on Windows: `nexus-ergonomics` queried the user's login shell for a PATH probe with the POSIX idiom `-l -i -c 'printf %s "$PATH"'`, falling back to `/bin/zsh`, so every Windows start logged a shell-spawn failure (`os error 3`) and command highlighting silently used the process PATH. The probe is now explicitly POSIX-only and Windows takes the documented process-PATH fallback without attempting a spawn.
- Verified end-to-end through the real application, not only through tests: launching `nexus-terminal.exe` on Windows 11 22621 logs `resolved Windows local shell shell=C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe family="powershell" runtime="windows_powershell_51" integration=ClassicOnly`, opens a `ConPTY` and spawns the shell (`pane_kind=LocalShell`, `spawn_ms=14`), and the tab reaches a ready Classic terminal. Hard-killing the application (`taskkill /F`, i.e. a crash) removes the managed shell with it: the host PowerShell process count returns to its pre-launch value and the spawned pid disappears, which is `KILL_ON_JOB_CLOSE` containment observed through the product.
- Tests: real Windows ConPTY integration tests (`windows_conpty.rs`) and fixture-driven acceptance tests (`windows_pty_fixture.rs` + `src/bin/nexus-pty-fixture.rs`) prove that cmd and Windows PowerShell 5.1 execute commands through ConPTY, that the zero-configuration resolver launches a working shell, that a footer and the exact exit code survive the drain, that the host answers a cursor-position query without deadlocking, that Unicode and metacharacters survive, and that force-stopping a session terminates a descendant grandchild through the Job Object. Stage B (PowerShell 7.6 + PSReadLine composer) remains unimplemented by design; `docs/qa/windows-terminal-acceptance.md` records the full W01–W25 matrix with every unexecuted row marked `NOT RUN`. See ADR 0028 and ADR 0029.

# Iteration 136 — shell integration survives OS temporary-directory purge

- Fixed the reported long-uptime hang where new tabs stalled forever on "Warming up terminal" until the whole application was restarted. Root cause: the shared shell-integration bootstrap directory (`ZDOTDIR`/`--rcfile` wrapper plus `nexus-integration.{zsh,bash}`) was cached for the process lifetime and returned without checking that it still existed, while macOS purges unreferenced entries under `$TMPDIR` after three days (`dirhelper`/`com.apple.periodic-daily`). Every session spawned after the purge loaded neither the user's rc files nor the Nexus integration, produced no OSC 633 markers, exhausted the 5 s warm-up budget and settled into `ClassicFallbackReady` permanently.
- The cached bootstrap directory is now a lease: each spawn verifies that the directory and every file the wrapper promises to the shell still exist and are non-empty, and rebuilds plus swaps the cache when they are not. Rebuilding warns with the directory path, which the previous capture could not reveal.
- Added regression tests covering a purged directory, a directory whose files were wiped, a truncated file and an absent directory, plus an intact-reuse test; the purge tests fail against the previous unconditional reuse and pass with the fix. See ADR 0027.
- Diagnostics evidence for this iteration: a 3.249-day-old process with all eight session channel gauges empty, new sessions logging no PTY reads while long-lived sessions kept running, and both captured reproduction attempts falling out of the 5 s integration budget at 5069 ms and 5019 ms.

# Iteration 127 — generated Warp fallback routing and stable one-cell presentation

- Replaced broad hand-written terminal symbol/emoji/Nerd Unicode buckets with generated exact ranges imported from the supplied Warp `font_fallback.rs` snapshot.
- Added a reproducible importer pinned to the reference source SHA-256; Nexus imports only Noto Sans Symbols 2, Hack Nerd Font and Noto Color Emoji ranges because those are the deterministic fallback families already present in the project.
- Corrected U+26A1 `⚡` to Warp's Hack Nerd Font role; plain mapped fallback scalars may use one semantic-block presentation cell without changing PTY/model width, Unicode scalars or glyph raster scale.
- Explicit VS16/ZWJ/keycap sequences and ordinary CJK/wide text remain model-width. Classic/alternate viewport remains literal model geometry.
- Added fallback-role sampled diagnostics plus iteration-127 fixture/validator and forward-compatible historical validators.

## 0.3.117 — 2026-08-13

- Coalesced already-queued PTY reads into bounded raw-byte projection bursts before the DEC2026 framer, increased the reader chunk to 64 KiB, and added a 2 ms ordinary-output settle window with a 17 ms force deadline so multi-row Rich redraws are less likely to be frozen at arbitrary kernel-read boundaries without becoming a 30 FPS throttle.
- Added projection-burst telemetry and unit contracts for lossless ordering/bounds while preserving the 16.667 ms presentation gate, immediate lifecycle paths and pre-projection synchronized-output semantics.
- Removed one per-live-row selection allocation and hoisted pane-level direct-paint geometry/content-mask sampling out of row-segment paint calls.
- Added deterministic terminal fallback-family resolution for text symbols/Braille, explicit emoji and Nerd/PUA glyphs while keeping terminal-model cell widths and cell-origin placement authoritative.
- Corrected the stale Hack manifest: the authoritative v116 archive contains four non-empty Hack 3.003 faces, now recorded with size/SHA-256 metadata.
- Added tiny-write ordinary/DEC2026 atomicity fixture, iteration-117 performance protocol, validator, architecture note and target-Mac acceptance gates.

## 0.3.116 — 2026-08-13

- Replaced transcript-size publication tiers with one 16.667 ms ordinary-output frame gate while preserving pre-projection DEC 2026 synchronization and immediate lifecycle safety boundaries.
- Made running terminal output row-stable: changed rows use independent content revisions, obsolete live-row cache revisions are retired, and completed output transitions back to immutable content-addressed chunks.
- Kept terminal text selection on the direct fixed-cell renderer and paints selection as a cell overlay, removing the geometry shift and rich-renderer fallback that dominated selection CPU.
- Added centralized one-cell symbol text-presentation retry for platform emoji fallback without changing terminal-owned cell widths, plus an exact glyph diagnostic fixture.
- Reworked terminal font discovery/picker to preload privately and publish atomically in a fixed overlay; symbol/icon families are filtered and discoverable Hack is pinned first without persisting runtime fallback.
- Added validated manual line-height entry with a 1.20 product default, 0.90–2.50 bounds, two-decimal normalization, Escape restore, and clean 0.05 step snapping.
- Suppressed mascot animation while the active pane is producing output and expanded renderer/session telemetry and matched Nexus-vs-Warp profiling fixtures.

## 0.3.115 — 2026-08-13

- Added terminal-domain `TerminalWidthPolicy` selected only from trusted shell-integration metadata; Zsh no longer widens a one-cell base solely because VS16 arrived, while standard Bash/unknown behavior and inherently-wide emoji remain intact.
- Normalized dynamic emoji/fallback glyph clusters to the first terminal-cell origin while preserving authoritative `StyledRun::cell_widths` through wrap, slice and hit-testing.
- Added bounded DEC 2026 raw-byte framing before projection work (150 ms / 2 MiB), including split/repeated marker handling, timeout/capacity/shutdown flushes and PTY-vs-model telemetry.
- Coalesced terminal UI wakeups to one pending request per GPUI frame and made static mascot states change-driven instead of periodic full-workspace repaint sources.
- Replaced per-chunk direct terminal paint canvases with one pane-level terminal viewport scene while keeping rich/interactive chunks on the existing typed GPUI fallback path.
- Reworked long-history source/paint caches around stable content identity, live output generations and bounded LRU/byte budgets; removed redundant virtual-index item caching/resident-window recentering and reduced overdraw.
- Added deterministic Rich redraw and 100k-line history fixtures plus a target-Mac Nexus-vs-Warp profiler protocol. The custom cumulative-height scroll owner remains profiler-gated rather than being introduced without Instruments evidence.

# Changelog

## 0.3.114 — 2026-08-13

- Repaired the target-macOS iteration-113 compile blockers in the terminal font picker/font-width probe and the reported `-D warnings` Clippy findings in updater/history/intelligence.
- Re-audited the research-plan boundaries: path-row highlighting is now contiguous like the provider, remote Next Command transition confidence is host-template scoped in both persistent/hot paths, and running-block selection guards also cover keyboard/context routes.
- Carried authoritative terminal grapheme cell widths through wrap-range calculation, styled slicing, hit testing and dynamic glyph-cache identity so renderer shaping cannot silently reintroduce a second terminal-width truth.
- Made system-font probing lazy/small-batch, kept persisted font choice separate from runtime fallback, exposed 5% window-zoom steps, and added updater byte-size verification before hash/signature/stage.
- Added iteration-114 dependency-free regression validation and a target-macOS acceptance plan; no Warp code was copied.

## 0.3.113 — 2026-08-13

- Replaced leaf-path subsequence matching with case-insensitive contiguous token matching and added an accent `TAB` affordance beside grouped in-file `n/N` search variants.
- Made Next Command transient prompt/draft suppressions retryable and added privacy/scope-aware persistent chronological `A → B` transition counts so statistical suggestions can survive restart without abusing deduplicated command frequency.
- Made transcript grapheme cell widths authoritative through `StyledRun`, covered VS16/right-edge emoji geometry, added opt-in glyph fallback diagnostics, and implemented DEC `?2026` synchronized snapshot publication with a 100 ms watchdog and frame-like cadence.
- Prevented whole-block selection of running programs while retaining live text selection.
- Replaced the hard-coded terminal-font list with an incremental cached GPUI font catalog, added searchable monospace selection and line-height reset, and made Hack the preferred uncustomized terminal family with safe empty-placeholder handling.
- Changed Cmd `+/-` to one coherent persisted UI zoom generation that scales terminal/UI typography and primary tab/chrome/icon geometry.
- Added the dependency-bounded `nexus-update` typed state/manifest/source/installer foundation with integrity/signature/install-mode contracts; no default endpoint, silent apply, or managed-package self-overwrite is enabled.

## 0.3.112 — 2026-08-12

- Fixed Combined Workspace Search path false positives by matching `PathWalk` only against the leaf file/directory name; parent directories are display context only.
- Replaced lossy path-key deduplication with grouped per-file content variants: one row stays visible while `n/total` preserves every content location and `Tab` cycles excerpts/locations in place.
- Added a dedicated Workspace Search Tab action/key context so the shared composer cannot route Tab into completion/input while the search picker owns it.
- Collapsed Search Review's two top toolbars into one compact 40 px header with concise search/location context and `Open`, `Folder`, `Full/Matches`, `Esc` controls.
- Preserved iteration-111 worker-precomputed highlights and `uniform_list` full-file virtualization; no render-time file read/query scan was added.


## 0.3.111 — 2026-08-12

- Fixed the target-macOS Workspace Search overlay compile mismatch by converting palette `Rgba` values at the `Hsla` render-helper boundary.
- Made `Cmd+Shift+F` results bottom-anchored above the shared composer, with matching keyboard/wheel navigation semantics.
- Search Review now starts with the result sidebar hidden and offers an explicit Match context / Full file toggle.
- Full-file preview reads and indexes the selected file off the UI thread, highlights all literal fixed-string matches, and virtualizes fixed-height rows through GPUI `uniform_list`.
- Reduced Search Review row/hunk spacing and added a bottom file-status strip with line count, character count, extension and active preview mode.

## 0.3.110 — 2026-08-12

- Applied the target-Mac compile fix for exhaustive SSH prompt-history matching: an SSH pane without a stable history template now yields no shared hot-history candidates instead of falling through or failing compilation.
- Recovered the Ubuntu/Debian-style Enhanced SSH welcome path by reading only the already-generated `/run/motd.dynamic` (fallback `/etc/motd`) during the bounded Bash capability probe, honoring `.hushlogin` and never executing update generators.
- Added payload-size diagnostics for pre-session SSH startup projection while keeping server welcome contents out of logs.
- Reworked `Cmd+Shift+F` result rows: content hits lead with a bounded matching excerpt and background-highlighted match, then show `path · line:column`; path hits lead with the leaf file/directory and show the parent path below.
- Removed the stale 220 px inner picker cap that clipped the final materialized Workspace Search rows while keyboard selection could still reach them.

## 0.3.109 — 2026-08-12

- Scoped fresh SSH history from pane construction onward with stable `ssh:<host-id>` identity; Up/Down now shares the same-host bounded Nexus hot cache across open tabs while persistent SQLite/remote shell history covers reopen/restart.
- Marked SSH projection remote context from pane identity before OSC 7, preventing early local-history/context fallback during asynchronous session attach.
- Preserved OpenSSH ControlMaster Banner and Enhanced Bash-probe greeting/MOTD bytes as bounded pre-session output and routed them into the existing separate `Remote server welcome` startup card.
- Added focus-aware desktop completion notifications for structured blocks: GPUI window focus is authoritative, dispatch is a bounded background service, macOS requests Notification Center sound, Linux/FreeBSD uses `notify-send`, and Windows uses a WinRT toast bridge.
- Kept notification payloads free of raw command/output text, added no Rust dependency, and preserved existing terminal/block/background-tab behavior.

## 0.3.108 — 2026-08-12

- Fixed stale fullscreen PTY dimensions by sharing the latest issued winsize between native/block measurement and `TerminalView` capture.
- Synchronized the hidden `TerminalView` grid to block-mode rows/columns before alternate-screen takeover so the capture resize callback cannot be suppressed by stale mirror geometry.
- Preserved `TerminalView` as the sole PTY geometry owner while classic/alternate-screen capture is visible; no Vim/tmux detection, second capture estimator or new dependency was added.
- True alternate-screen capture temporarily suppresses the persistent side-panel overlay without changing the user's panel state, so the full TUI surface is unobstructed and the panel returns after exit.
- Added focused static/Rust regression contracts plus a width-safe capture flex minimum for the supplied current-vs-Ghostty case.

## 0.3.106 — 2026-08-12

- Decoupled local draft interactivity from shell prompt readiness: the existing native composer can accept edits while PTY/user-zsh startup continues, while Enter remains strictly blocked until the verified prompt is `Ready`.
- Deferred nonessential prompt adornments during startup — path validation, history/context ghost suggestions, semantic shell paint and Cactus work — and reprocess the unchanged draft once the shell becomes ready.
- Clarified startup presentation (`PTY connected · starting shell…`) so millisecond PTY attachment is no longer presented as a frozen input period.
- Avoided replacing an identical global completion shell catalog under the write lock while retaining pane-local semantic recomputation for race correctness.
- `it105run.md` proves the remaining ~2.1–2.7 s is before first zsh `precmd`; catalog commit itself follows in <1 ms, so user-shell startup semantics were intentionally not bypassed.

## 0.3.105 — 2026-08-12

- Audited `it104run.md`: hot-path render/model timings remain sub-millisecond and `github-backup` is now consistently `KnownAlias -> CommandExact`; no new keypress-time work was added.
- Reduced shell-catalog startup presentation churn by batching aliases/functions/builtins/environment into one optional atomic catalog generation instead of four UI refresh generations; legacy unbatched protocol frames remain compatible.
- Skip semantic renderer publication when a catalog update arrives while the composer is empty/non-diagnostic, removing duplicate empty highlight publications during startup.
- Added one startup-only `bootstrap-precmd-ready` marker before catalog scheduling so target logs can distinguish user-shell startup from background Nexus catalog transport.
- Kept catalog limits, Warp semantic roles, AutoGrow/multiline history, UTF-8 handling and path-validation hot path unchanged.

## 0.3.104 — 2026-08-12

- Fixed the remaining zsh alias-catalog startup failure proven by `it103run.md`: the managed integration is sourced from `.zshenv` before user `.zshrc`, so later Oh My Zsh/plugin ZLE setup can replace `line-init`; catalog discovery now has a guarded `precmd` trigger that runs after user startup and sees final aliases/functions.
- Kept `line-init` as a harmless secondary trigger and preserved the existing global one-shot guard/background chunk transport, so no symbol enumeration or process lookup was added to the typing path.
- Added low-rate final-catalog diagnostics (`kind`, committed count, generation) on the semantic trace target so future logs distinguish “catalog never started” from transport/projection/classification failures without dumping alias names.
- Preserved iteration-100–103 AutoGrow, multiline history, UTF-8, complete TextRun coverage, Warp semantic roles and conservative path-validation performance invariants unchanged.

## 0.3.103 — 2026-08-12

- Restored exact shell-alias semantic recognition without adding any keypress-time process lookup: zsh/Bash startup catalogs now use bounded OSC chunks instead of silently truncating each symbol kind at 500 names, while the projection commits one catalog generation only on the final chunk and catalog frames no longer erase previously announced shell capabilities.
- Preserved the existing platform-neutral `ShellSymbolKind::Alias -> KnownAlias -> CommandExact` resolver, so macOS/Linux zsh/Bash share one path and future shell integrations can feed the same catalog rather than creating a parallel alias subsystem.
- Reduced avoidable composer hot-path work found in `it102run.md`: removed duplicate semantic publications after synchronous programmatic `set_value` paths and made semantic path discovery reject obvious shell/program bodies containing slash-like arithmetic/string text.
- Added change-driven shell-catalog count diagnostics and a real Bash >500-alias smoke/contract path while preserving AutoGrow, multiline history, complete semantic TextRun coverage and paint TRACE isolation.

## 0.3.102 — 2026-08-11

- Fixed the AutoGrow semantic renderer corruption exposed by accepting a long inline history suggestion or typing trailing neutral text: sparse custom semantic ranges are now expanded with default-style gaps so GPUI TextRuns cover the complete visible UTF-8 byte range exactly once.
- Kept Warp-like semantic roles unchanged while restoring text/wrap/caret geometry for multiline AutoGrow; CodeEditor syntax/diagnostic composition remains separate.
- Tightened programmatic history replacement ownership: intermediate synchronous `InputEvent::Change` no longer classifies or schedules tips before the frozen UTF-8 caret is restored, and suggestion acceptance no longer publishes a duplicate semantic snapshot.
- Applied the target-Mac compile correction for the Cyrillic shell-history regression fixture by using UTF-8 `str.as_bytes()` instead of an illegal non-ASCII Rust byte string.

## 0.3.101 — 2026-08-11

- Repaired one-row composer baseline alignment after AutoGrow: the native Input is now sized to its visible text rows and centered as a complete interaction element beside the prompt and inline history ghost.
- Reworked shell-history ingestion as a byte-oriented, source-aware pipeline. zsh metafied bytes are unmetafied before strict UTF-8 decoding; valid Bash UTF-8 stays byte-exact and genuinely invalid legacy records are skipped instead of being corrupted with replacement characters.
- Restored semantic foreground rendering in native AutoGrow/TextArea modes by making Nexus custom byte ranges mode-independent in the exact gpui-component 0.5.1 seam while preserving CodeEditor syntax/diagnostic composition.
- Removed duplicate semantic snapshot publication from history preview, prompt clear and Shift+Enter paths where InputState already emits InputEvent::Change.
- Re-established the multiline history-navigation state machine and AutoGrow shrink-to-one invariants on top of the user-supplied archive_v99 snapshot without replacing its other-developer changes.

## 0.3.99

- Repaired the `archive_v98` Cargo graph regression that produced nine `E0599` missing-method errors for Nexus `gpui-component::InputState` semantic/AutoGrow extensions.
- Restored checked-in exact `gpui-component 0.5.1` path resolution and restored the target-Mac-proven explicit generated `--config` path in `scripts/cargo-nexus.sh`.
- Added Cargo-metadata verification for both ordinary Cargo and wrapper graphs before native release gates.
- Preserved the formatted current Rust snapshot; no semantic-highlighting or composer behavior was replaced with compatibility stubs.

## 0.3.98 - 2026-08-11

- Repaired the target-Mac Rust 1.97.1 compile blockers from iteration 97: imported `PixelsExt` for viewport pixel conversion and restored explicit semantic/AutoGrow imports inside the pane test module.
- Cleared all reported Clippy `-D warnings` source findings without lint suppression: unused imports, similar local names, unnested or-patterns, and unreadable long hex literals.
- Unified ordinary Cargo and Nexus wrapper dependency resolution through checked-in Cargo config, so `cargo check/clippy/test/run/build` use the same prepared exact `gpui-component 0.5.1` source graph after bootstrap instead of silently falling back to the registry crate.
- Hardened first-run patch preparation and target-local lock reuse, added `just native-rust` / `scripts/native-rust-gates.sh`, and repaired the previously truncated/stale README run instructions.

## 0.3.97 - 2026-08-11

- Native composer AutoGrow now follows soft-wrapped and explicit lines, pushes the terminal timeline upward, caps the full composer at half the window, and delegates overflow wheel/cursor scrolling to the existing `InputState`.
- Prompt-history Up/Down no longer steals navigation from visually multiline soft-wrapped drafts.
- Repeated semantic validation of an unchanged existing path is short-term cached; per-frame paint logging is isolated on explicit TRACE and prepared gpui-component patches invalidate when the Nexus patcher changes.
- Added end-to-end UTF-8 regressions for Cyrillic/emoji through command preparation, PTY submission, terminal block projection and SQLite history.

## 0.3.96 — 2026-08-11

- Fixed semantic command flicker by separating cursor-oriented completion path discovery from strict semantic path extraction; ordinary command/argument tokens no longer trigger async filesystem validation on every keypress.
- Prevented path `NotFound` results from overriding command exact/prefix semantics unless the command token itself is path-shaped, while preserving direct executable-path truth and positive existing-path pale-green highlighting.
- Made command prefixes green only while the token is still live: `freeb` may match `freebuff`, but `freeb ` is a committed missing command; exact `freebuff` remains green with or without following whitespace.
- Cleared previous-generation path decorations before synchronous semantic tracing/merge and removed the redundant unconditional pane repaint after generation-matched path results.
- Moved per-frame gpui-component semantic paint diagnostics from DEBUG to TRACE; normal semantic DEBUG is now change-driven so tracing does not itself create high-rate input-path I/O.
- Added regression/source contracts for the target-Mac iteration-95 failures and documented the exact target acceptance matrix.

## 0.3.95 — 2026-08-11

- Replaced the semantic composer’s dynamic Tree-sitter literal/query bridge with direct UTF-8 byte-range `HighlightStyle` spans in the same native `InputState` text layout; duplicate literals retain independent positions/roles and semantic foreground no longer depends on reparsing literals.
- Added a narrow, reproducible exact-`gpui-component 0.5.1` source patch exposing presentation-only custom ranges. It does not mutate draft text, caret, selection, IME or undo state, and stale ranges are cleared on real edits.
- Switched the composer’s base code-editor language to neutral `text`, so ordinary args/options/values remain default foreground while exact/prefix commands are green, definitive misses red, known subcommands turquoise and positively validated paths pale green.
- Removed the iteration-94 `set_highlighter`/same-value `set_value` rebuild path and its synthetic-Change machinery from production semantic foreground.
- Added `NEXUS_SEMANTIC_TRACE=1` / `just run-semantic-trace` with end-to-end snapshot, classifier, published-range, InputState-setter and actual TextElement paint diagnostics; sensitive drafts remain redacted.
- Added repo-local Cargo patch preparation/wrapper scripts. The global registry source and repository `Cargo.lock` are not modified; Cargo 1.97.1 resolves the local path patch through a target-local lockfile.

## 0.3.94 — 2026-08-11

- Fixed the live semantic composer lifecycle in Rust: after a changed semantic-only Tree-sitter query is installed, the pinned `gpui-component 0.5.1` `InputState` is re-seeded with the identical draft so its pending highlighter rebuild is armed before paint instead of falling back to `editor.foreground`.
- Guarded that rebuild to focused, collapsed-selection, non-IME input and consume its synthetic same-text `InputEvent::Change` before editor-generation, completion, path, Cactus or AI work; desired and applied semantic token sets are tracked separately so deferred updates do not clear the current colors.
- Added DEBUG pipeline tracing under `nexus::composer_semantics` for input snapshot, command state (`KnownAlias`/prefix/missing/etc.), semantic byte ranges, path validation, Tree-sitter captures/query registration, rebuild/defer decisions and the actual Nexus semantic palette. Password/token-like drafts are redacted.
- Kept the iteration-91/92 semantic model unchanged: exact/prefix commands map green, definitive missing commands red, known subcommands turquoise, positive existing paths pale green and ordinary text neutral.
- Kept the exact-range renderer seam as the long-term cleanup path; iteration 94 is the narrow compatibility fix for the currently pinned framework rather than a GPUI dependency migration.

## 0.3.93 — 2026-08-11

- Traced the remaining mostly-white semantic composer to the renderer lifecycle boundary rather than command classification: the dynamic adapter calls `InputState::set_highlighter` after text-change highlighting, while pinned `gpui-component 0.5.1` clears the live highlighter without scheduling an immediate full rebuild.
- Added a reproducible dependency-source lifecycle audit and an iteration-93 safety contract that rejects text-mutation repaint tricks, mirrored editors and another round of literal Tree-sitter expansion.
- Preserved iteration-91/92 command/alias/prefix/path semantics unchanged; `github-backup` remains a domain-level exact alias and the unresolved bug is explicitly presentation-only.
- Defined the next production step as an exact-version GPUI-0.2.2-compatible backport of presentation-only UTF-8 byte-range text decorations, followed by removal of per-edit dynamic language/highlighter churn.
- Kept the candidate PARTIAL and did not promote `current` because the packaging host lacks the Rust toolchain and the dependency source required for a compile-verified renderer backport.

## 0.3.92 — 2026-08-11

- Stabilized semantic composer foreground ownership after live iteration-91 feedback: per-pane highlighting now uses a semantic-only Bash parser query instead of appending Nexus roles to the stock Bash syntax palette.
- Re-resolve the unchanged draft immediately when shell-integration catalog generation changes, so newly learned aliases/functions/builtins such as `github-backup` cannot remain stale until the next keystroke.
- Scope command exact/prefix/missing captures to the Bash AST `command_name` node, preventing an identical ordinary argument such as the second `echo` in `echo echo` from inheriting command color.
- Plain arguments/options no longer receive a semantic foreground capture; they consistently fall through to the editor foreground while valid/prefix commands remain green, definitive misses red, known subcommands turquoise and exact existing paths pale green.
- Preserve single-`InputState` ownership, generation-bound stale rejection, async path truth, ghost/Next Command, completion and Cactus state machines.

## 0.3.91 — 2026-08-11

- Added generation-bound semantic composer highlighting: exact/prefix-known commands are green, definitive local command misses are red, known subcommands are turquoise, exact existing paths are muted green, and ordinary arguments/options stay on the normal foreground.
- Added a shared shell command-segment model for wrappers/pipelines and reused the existing command catalog/completion specs instead of spawning shell probes per keypress; the initial acceptance corpus includes `uv run`.
- Kept asynchronous path validation generation-safe and made synchronous command/subcommand semantics repaint immediately while a path is pending.
- Preserved one `gpui-component::InputState` as the sole editor owner; ghost/next-command suggestions, completion and Cactus tips remain separate state/render paths.
- Isolated the pinned `gpui-component 0.5.1` rendering limitation behind an exact-leaf semantic adapter and documented its identical-literal limitation instead of introducing a mirrored editor or an unverified framework fork.

## 0.3.90 — 2026-08-10

- Fixed macOS tab/window gesture ownership without replacing the GPUI typed DnD model: session-tab hover pre-arms native `NSWindow` as non-movable before mouse-down, topbar capture reinforces that ownership on press, and the two explicit blank header regions pre-arm/confirm normal window dragging.
- Restored native window movability on normal mouse-up, mouse-up outside the strip and tab drop so simple tab clicks and cancelled drags cannot leave the window locked.
- Kept the Warp-style source placeholder/live reorder from iteration 89, `WindowOptions.is_movable = true`, and the workspace `unsafe_code = "forbid"` policy.
- Added a target-macOS-only safe `objc2`/`objc2-app-kit` bridge using versions already present transitively in the lockfile; no raw AppKit FFI or GPUI fork was introduced.

## 0.3.89 — 2026-08-10

- Reworked GPUI tab dragging to browser/Warp-style in-strip reordering: the drag preview now matches the source tab geometry, the dragged source becomes a transparent placeholder, adjacent tabs reflow around the insertion slot, and titlebar window-drag zones are disabled while a tab drag is active.
- Fixed all seven `nexus-mcp` Clippy diagnostics reported by the iteration-88 target run without weakening workspace lint policy.
- Fixed the two `nexus-local-intent` regressions where recognizable but incomplete SSH/traceroute requests could fall through to unrelated anchor-free command recipes; incomplete explicit intents now fail closed.
- Rewrote the iteration-87 and iteration-88 repository reports fully in Russian and added an iteration-89 Russian implementation/report contract.

## 0.3.88 — 2026-08-10

- Repaired the iteration-87 target-Mac GPUI compile blocker by explicitly typing the native tab `on_drop` payload as `&TabDragPayload`, matching GPUI 0.2.2's `on_drop<T>(Fn(&T, ...))` contract.
- Repaired every remaining Clippy finding present in `it87compile.md`: context redaction now reuses allocations with `clone_into`, workspace-id assignment uses `clone_from`, and the small `ContextLimits` policy snapshot derives `Copy`.
- Removed an adjacent unnecessary `PathBuf` clone in context path redaction and added repository-wide validation for the same nested generic GPUI listener inference hazard.
- Kept GPUI-native tab DnD, Cactus/LLM behavior, SSH semantics and workspace `clippy::all + clippy::pedantic` policy unchanged.

## 0.3.87 — 2026-08-10

- Repaired the iteration-86 target-Mac compile blocker in context path redaction: borrowed `Path` values are now explicitly materialized as `PathBuf` instead of using an invalid `.cloned()` call.
- Repaired the complete new Rust 1.97.1 Clippy inventory from `it86compile.md`: named the environment PATH cache type, borrowed the digest at the refresh boundary, and normalized SFTP octal mode literals with separators.
- Audited the same defect classes repository-wide and added an iteration-87 source contract so these exact compile/lint regressions are caught before native Cargo gates.
- Kept the prior Cactus/LLM pipeline, GPUI tab DnD behavior, SSH semantics, and strict workspace lint policy unchanged.

# Iteration 86 — 2026-08-10

- Repaired the iteration-85 target-Mac GPUI compile blocker by giving the typed tab `on_drag_move` listener the concrete `DragMoveEvent<TabDragPayload>` parameter required by GPUI 0.2.2.
- Addressed the complete Clippy inventory supplied in `it85compile.md` across context, ergonomics, project-workspace, AI and SSH without weakening workspace `clippy::all`/`clippy::pedantic`.
- Replaced unsafe/truncating timestamp and packet/index/port conversions with checked or bounded forms; repaired ownership, Option/map, duration, enum-size, stack-allocation and API-result lints.
- Preserved typed GPUI tab DnD, Cactus/provider behavior, encrypted local AI credentials and existing SSH/runtime architecture.
- Added iteration-86 source validation and target-Mac repair documentation; historical iteration-85 metadata validation is forward-compatible.

# Iteration 85 — 2026-08-10

- Optimized explicit Cactus fallback using target-Mac trace evidence: cold local model gets a 2 s explicit-only deadline, duplicate in-flight Ctrl+Y requests are suppressed, and the online structured output budget is reduced to 128–256 tokens.
- Updated Cactus online prompt to v4: direct command first, short pipeline second, simple one-line shell expression only when necessary; base OS/shell utilities preferred and complex scripts/package installation prohibited.
- Added bounded positive recipe-dependency availability hints and causal slow/fallback diagnostics.
- Removed padded thread-name trace column while keeping source/target/generation/turn correlation.
- Replaced manual tab-drag workaround with GPUI 0.2.2 native typed drag/drop, drag preview, live reorder and drag-over feedback.

## 0.3.84 — 2026-08-10

- Repaired the Cactus/OpenRouter non-stream fallback path exposed by `it83run.md`: repeated HTTP 200 responses used the full old 128-token output budget but produced no normalized assistant content, leaving the UI parser with `response_bytes=0`.
- The one-command OpenRouter fallback now disables reasoning, uses a still-bounded 512–1024 token output budget, requires structured-output parameter support, and uses explicit 10 s response-header / 20 s body deadlines.
- Added correlated end-to-end diagnostics for local routing/abstention, provider request shape, resolved response model, finish reason, content kind/bytes, reasoning/completion tokens, provider errors, bounded raw JSON in trace mode, TextDelta accumulation and exact strict-parser rejection reason.
- Structured provider responses with missing/null assistant content now fail causally instead of silently completing; OpenAI-compatible non-stream content arrays are normalized alongside ordinary string content.

## 0.3.83 — 2026-08-10

- Repaired the iteration-82 target-Mac compile blocker: `nexus-ai` now declares the direct workspace `tracing` dependency required by its Cactus/provider diagnostics, and the local package entry in `Cargo.lock` is synchronized.
- Strengthened dependency-free source-package validation so direct `tracing::` use without a crate dependency and local manifest/lock dependency drift fail before native Cargo gates.
- Added iteration-83 compile preflight documentation and validation wiring. The target-reported `block 0.1.6` / `proc-macro-error2 2.0.1` future-incompatibility warnings remain explicitly tracked transitive dependency debt rather than being hidden behind an unverified fork or opportunistic GPUI migration.

## 0.3.82 — 2026-08-10

- Repaired the target-Mac iteration-81 compile/test blockers in `nexus-ui` tests and every first-party Clippy diagnostic captured in `it81run.md`; the misleading shell-integration warm-up timeout INFO line is now emitted only on a real fallback transition.
- Made Cactus fallback diagnosable end to end: local rejection reasons, correlated generation/turn IDs, provider/model/endpoint, verified platform/shell/CWD, HTTP transport status, response size, parser outcome, timeout/failure/cancel and channel closure are logged; `just run-ai-trace` adds the exact safe prompt/request/structured response without credentials.
- Tightened the online command contract to one non-streamed JSON command, 5 s connect / 15 s total / 128-token bounds, literal macOS-vs-Linux guidance and strict OpenRouter JSON Schema where supported.
- Simplified AI provider routing with direct `Use for Main` / `Use for Cactus` actions, selected-state labels and explicit clear controls instead of cycling hidden selector state.
- Moved AI provider API keys out of macOS Keychain into an app-local AES-256-GCM credential store with atomic writes and private Unix permissions; config/logs remain secret-free. This intentionally provides basic at-rest protection rather than same-user isolation.
- Repaired tab interaction ownership: capture-phase left press selects the tab immediately while suppressing native titlebar drag, and reorder uses held-left-button plus tab drag state instead of GPUI's unreliable titlebar `dragging()` bit. Blank titlebar regions remain native drag surfaces.

## 0.3.81 — 2026-08-10

- Fixed command-composer polish from the iteration-80 screenshot: `Run command` is now an overlay that cannot overlap zero-state Next Command/Cactus text, a bounds-scoped GPUI capture listener prevents fitted CodeEditor wheel drift before Input consumes it, and the prompt marker uses the editor font/line-height geometry.
- Audited complex emoji width against the existing iteration-70 grapheme-cell model and kept exact multi-ZWJ/skin-tone regression coverage; no scalar-count terminal width path was introduced.
- Completed the tab/window drag ownership boundary: tab left-drag stops transparent-titlebar propagation for reorder, while blank header regions remain native `WindowControlArea::Drag` surfaces.
- Added an explicit-only local-first Cactus online fallback: `Ctrl+Y` tries local Cactus/Needle first, then an optional selected LLM provider; local result-channel closure is treated as model unavailability, waiting shows `Cactusing...`, failure/timeout/empty output fails closed, and `Tab` only inserts a valid returned command.
- Added a bounded structured command-generation contract with platform/shell/CWD context, one-command JSON parsing, OpenRouter JSON Schema mode, cancellation/stale-generation protection, 20 s maximum request timeout and 128-token output cap.
- Added named OpenRouter/OpenAI-compatible provider profiles backed by OS Keychain credentials plus independent optional selectors for main chat and Cactus fallback.
- Split settings into `Review & search` and `AI & Cactus`, added Git/search-preview controls, Cactus enable/hint/fallback toggles, provider list/add/remove UI and main/Cactus provider selectors.

## 0.3.80 — 2026-08-10

- Исправлены все warning/Clippy-проблемы, показанные target-Mac `it79check.md`: `nexus-local-intent`, `nexus-session`, `nexus-workspace-search`; смежные semantic tests сделаны устойчивыми к тому, на каком именно эшелоне precision-first pipeline происходит abstention.
- Ручной вызов Cactus Tip перенесён с `Cmd+Enter`/`Ctrl+Enter` на `Ctrl+Y` в активном Nexus input; modified Enter больше не принадлежит Cactus и остаётся multiline editor behavior.
- Исправлен intent-ML environment: `uv` теперь использует один project venv и pinned CPython 3.11 вместо одновременных 3.11/3.12/system 3.14 из target training log.
- External weak training сделан quality-safe: multilingual round-robin cap 24 на action/source, weight 0.10, отсутствие weak-data augmentation, external rows исключены из TipGate.
- Training pipeline стал transactional: candidate обучается/проверяется в staging и попадает в committed `assets/intent` только после всех quality gates; отклонённый external candidate не оставляет degraded `.bin` для последующих Rust tests.
- External accepted weights больше не требуют включать generated public-derived JSONL в source/result archive: продвигаются model/meta/provenance artifacts, curated Nexus corpora остаются audited source data.
- Добавлен exact model-bundle validator: текущие `router-v1.bin` 328006 B, `action-router-v1.bin` 770908 B, `tip-gate-v1.bin` 49211 B; весь pre-Cactus bundle с confidence policy ≈1.095 MiB при budget 4 MiB.

## 0.3.79 — 2026-08-10

- Added a dedicated three-way learned pre-Cactus TipGate (`AUTO_TIP` / `EXPLICIT_ONLY` / `NO_TIP`) that runs before family/action routing and makes automatic command tips substantially more selective; explicit Cmd+Enter/Ctrl+Enter remains the broader opt-in path.
- Added a complete offline/release intent-ML pipeline with reproducible model bundle hashing, optional pinned external source sync, conservative tldr/NL2Bash ingestion, Fig capability inventory and exact-commit reproduction.
- Kept tiny release model binaries committed and Rust-embedded for deterministic offline builds while ignoring raw third-party datasets, generated weak corpora and Python venvs.
- Added weak-data sample weighting so optional public corpora enrich semantic coverage without swamping curated Nexus examples or replacing stronger duplicates.
- Expanded language-neutral technical token/entity coverage and tightened external command-to-action mapping for SSH, systemd/journalctl, routes/interfaces, lsof/ss, JSON and media/document tooling.
- Extended Rust and dependency-free regression coverage so product-gate abstention is tested separately from explicit semantic routing, grounding and one-shot Cactus behavior.

## 0.3.78 — 2026-08-09

- Repaired the iteration-77 target-Mac compile blocker caused by importing unavailable `gpui_component::input::SelectRight`; composer double-click now uses the public `SelectToNextWordEnd` action and triple-click keeps native SelectAll.
- Addressed every Clippy finding captured in `it77compile.md` across `nexus-session`, `nexus-testkit` and `nexus-local-intent`, including raw strings, map-or patterns, char patterns, let-else, duration units, conversion safety and ownership signatures.
- Split Cactus usage into conservative automatic tips and explicit `Cmd+Enter`/`Ctrl+Enter` invocation. Automatic mode requires a high-margin exact learned action before Needle; explicit mode can inspect a broader bounded set but still fails closed on missing factual targets.
- Made Enhanced SSH command tips target-aware: verified remote platform/shell markers select renderers, local host PATH is never used as remote dependency authority, and unknown remote OS remains unsupported rather than guessed.
- Hardened the learned action router with technical-value canonicalization, honest train/eval phrase separation and a dedicated selective-tip policy evaluator; no production per-language keyword routing was reintroduced.
- Expanded/validated cross-platform DevOps utility coverage for traceroute, ffmpeg/ffprobe, ImageMagick and pandoc; output files are deterministic safe siblings when the user did not provide one.
- Kept Cactus/Needle as one local deterministic bounded function-call selector with mandatory `nexus_no_match`, Tool RAG disabled, cloud handoff disabled, typed grounding and late OS/shell rendering.

## 0.3.77 — 2026-08-09

- Repaired every remaining target-Mac issue shown after the iteration-76 targeted Cargo clean: Git review borrowing/timeout Clippy warnings, local-intent hash/pattern/default/or-pattern warnings, filesystem wire-flag lint and terminal ANSI test literals/conversions; the stale public `tool_rag_top_k` UI/config transport is absent.
- Added `just clean` / `clean-recent` as `cargo clean --workspace` for routine workspace-member cleanup and `just clean-full` as bare `cargo clean` for rare complete target/dependency rebuilds; no source/assets/config/model path is manually deleted.
- Added composer multi-click normalization: double-click selects a complete Unicode word and triple-click dispatches native SelectAll for the complete draft.
- Added a compact action-level multilingual router beside the advisory family router. Strong compatible action decisions now narrow the Cactus candidate set; incomplete high-confidence intents fail closed instead of falling through to unrelated commands.
- Added `net.trace_route` with HostLike grounding and macOS/Linux/Windows renderers; fixed target cases for complete/incomplete SSH and traceroute plus `docker`/`доккер` process listing without adding production per-language keyword branches.
- Made dependency capability filtering tri-state so an uninitialized completion/PATH cache is not treated as authoritative binary absence.
- Refined the known-command boundary using existing static CLI specs: real invocations such as `docker ps`, `git status` and `cargo check` keep shell authority, while product-prefixed natural language such as `docker процессы` may reach semantic routing.
- Kept Cactus/Needle as one deterministic, bounded function-call selector with mandatory `nexus_no_match`, Tool RAG disabled, typed grounding, application confidence/risk gating and late OS/shell rendering.
- Current quality gates: family-router held-out top-3 99.28% overall / 97.78% RU / 100% EN+multilingual; action-router reviewed top-1 95.89%, top-3 100%, critical target cases 8/8.

## 0.3.76 — 2026-08-09

- Repaired the iteration-75 target-Mac Rust 1.97.1 compile blocker in the learned family-router hash and addressed every `cargo clippy --workspace --all-targets --all-features -- -D warnings` finding captured in `it75run.md` across terminal, history, intelligence, picker and AI crates.
- Re-audited Cactus/Needle semantic-v2 against its architecture plan: replaced the unbounded intent job queue with one replaceable pending slot, made typed-entity rescue independent from language-family confidence, kept open-ended `other` abstention, and strengthened catalog semantic/renderer integrity validation.
- Upgraded the tiny router training artifact to multinomial logistic regression and changed generated eval splitting to hold out whole templates before augmentation; added hard-confusion training data while keeping runtime routing language-rule independent.
- Removed legacy RU/EN keyword/example fields from the Rust runtime recipe type; language examples remain release/training data only.
- Preserved the one-shot Needle/no-match/grounding/risk-calibration/late-platform-renderer architecture, Cactus local-only boundary, iteration-71 suggestion ownership and iteration-59/69 terminal rendering invariants.

## 0.3.75 — 2026-08-09

- Replaced the Cactus command-tip RU/EN lexical candidate router with a layered semantic engine: structural shell gating, language-neutral technical entities, runtime/platform possibility masks, a tiny learned multilingual intent-family router, bounded semantic action neighborhoods, one Needle function call, semantic grounding, risk-aware application confidence and deterministic OS/shell rendering.
- Made bare integers incompatible with SSH host actions, eliminating the observed `кто занимает порт 8080` → `ssh 8080` failure class without adding Russian-specific rules; dotted numeric hosts such as `8.8.8` remain supported.
- Added an explicit internal `nexus_no_match` function so forced Cactus tool-calling can abstain instead of selecting an unrelated command.
- Added semantic tool names/descriptions/entity contracts and expanded the safe/read-oriented DevOps catalog from 26 to 37+ actions while keeping command rendering typed and platform-owned.
- Stopped treating Cactus raw `confidence=1.0` as end-to-end correctness; added post-model argument grounding, semantic consistency, process-control family agreement and a risk-specific application confidence layer.
- Added an offline stdlib-only multilingual router training/eval toolchain, a compact checked-in router artifact, EN/RU/multilingual held-out data, reviewed end-to-end regression cases and safe Needle fine-tune/calibration tooling without adding Python to the shipped runtime.
- Wired Cactus Tool RAG as a bounded hidden experiment (`0` by default, max `4`) rather than making it a release-critical routing dependency.
- Preserved the existing Next Command/Tab/Escape ownership, one-inference worker, local-only/no-cloud Cactus boundary and iteration-59/69 terminal rendering invariants.

## 0.3.74 — 2026-08-09

- Repaired the iteration-73 target-Mac Cactus regression: normal `just run` now restores the already prepared pinned Needle/Cactus artifacts from a durable user cache instead of losing them when gitignored source-tree staging is replaced; runtime discovery also knows that cache and backend availability is retryable without restarting Nexus.
- Stopped treating optional-runtime absence as a model-health failure, so three missing-artifact requests no longer open the 60-second Cactus slow/error circuit breaker seen in the supplied run log.
- Added Escape ownership for command tips: Esc cancels a visible or pending tip and latches dismissal until the composer text actually changes; focus/semantic refresh cannot resurrect the same tip.
- Corrected the actual pinned running-command `Interrupt` control to use the existing soft danger helper.
- Installed a real GPUI native application menu (`Nexus Terminal`, Services, Quit) after activation and before first-window creation, matching GPUI 0.2.2's native-menu lifecycle so macOS can own/show/click the Nexus menu bar under `just run`.
- Made `just dev` / macOS packaging restore and bundle staged Cactus resources when available, while retaining explicit Cactus license consent for fresh acquisition/build.
- Preserved iteration-59 terminal virtualization/rendering, iteration-69 repaint coalescing, iteration-71 Right Arrow history ghost and iteration-73 Tab semantics.

## 0.3.73 — 2026-08-09

- Repaired the concrete iteration-72 `cargo check`/`cargo test` source failures and the `clippy -D warnings` findings captured in `it72cargo.md`, keeping intentional public/config capability shapes explicit with narrowly-scoped lint rationale where structural refactors would change stable contracts.
- Rejected accidental whole-command ghost duplication, including polluted-history candidates shaped like `draft + draft`, without mutating user history or changing Right Arrow acceptance semantics.
- Activated the GPUI application immediately after the first window opens so macOS owns the active menu bar from launch; the existing native AppKit traffic-light/titlebar path remains intact.
- Made the newest block's floating down control jump to GPUI's exact tail sentinel so subsequently appended live output keeps following; older block controls remain block-local.
- Styled the pinned-command `Interrupt` action with the existing soft danger palette.
- Polished Cactus tips: captured `Tab` now accepts a visible tip before file completion, the overlay shrinks to content with a viewport maximum, Russian ping/address phrasing is retained, numeric network hints no longer manufacture unrelated candidates, and a typed system-`ssh` DevOps recipe was added.
- Preserved iteration-59 24-line output chunks / 256-item viewport cache and iteration-69 lossless merge / repaint-coalescing invariants.

## 0.3.72 — 2026-08-08

- Added a separate local Cactus/Needle natural-language command-tip pipeline without changing iteration-71 contextual history ghost semantics.
- Added cheap eligibility/debounce/stale-generation gates, cache-only dependency checks, lexical top-8 recipe retrieval, one process-wide inference worker and a slow/error circuit breaker.
- Added a 25-action TOML command recipe catalog with typed arguments and deterministic macOS/Linux/PowerShell renderers; the model selects intent/arguments but never emits authoritative shell text.
- Added compact absolute composer tips accepted by Tab without submission; Right Arrow remains reserved for the existing inline ghost suggestion.
- Added an audited dynamically-loaded Cactus Engine FFI boundary, INFO/DEBUG tracing bridge, lazy Needle model initialization, `cactus_reset` between requests, Cactus telemetry shutdown before model initialization and `auto_handoff=false`.
- Added pinned Cactus v2.0.1 / Needle CQ4 acquisition, SHA-256 verification, macOS packaging hooks, third-party license notices and developer setup/eval tooling.
- Preserved iteration-59 virtual timeline and iteration-69 repaint-coalescing performance invariants.

## 0.3.71 — 2026-08-08

- Added a local contextual Next Command predictor that learns bounded command-transition patterns from existing history and projects high-confidence results through the existing non-executing ghost suggestion path.
- Added Warp-derived conservative local thresholds: 25 transition examples, two observations / 0.25 for empty-prompt predictions, one observation / 0.10 for cached prefix predictions, and at most five candidates passed through existing command validity caches.
- Added a bounded exact-invocation RAM transition cache while keeping persistent history as the existing SQLite store; Private/sensitive commands never enter prediction context and local/SSH contexts are separated.
- Added schema-v4 local/remote history scoping with conservative backfill for legacy `ssh:<host-id>` rows; deduplicated persistent rows count as one transition observation so command-level repeat counters cannot create false A → B confidence after restart.
- Private mode now suppresses the pre-existing ordinary history ghost path as well as contextual Next Command, closing a parallel suggestion leak while incognito.
- Added a redacted/bounded debug-only future-provider context preview containing recent blocks, bounded output, transition chains, system/completed-block context and prior feedback; iteration 71 performs no Next Command network request.
- Added a separate Contextual Next Command setting, stale-generation/session protection and content-free diagnostics while preserving iteration-59 virtualization and iteration-69 repaint-coalescing paths.

## 0.3.70 — 2026-08-08

- Made native-composer Enter perform a one-shot O(1) jump to GPUI's exact bottom sentinel, so submitting a new command always returns the history timeline to the newest tail without measuring the full variable-height list.
- Kept ordinary live-tail reveal behavior separate, preserving existing bottom-follow and iteration-59 virtualization semantics.
- Normalized terminal width around grapheme clusters rather than Unicode scalar count: complex emoji/modifier/ZWJ sequences are capped to the terminal-grid invariant of two cells in transcript projection, wrapping, direct-scene placement and pointer column mapping.
- Added complex-emoji regression coverage while keeping 24-row chunks, 256-item bounded caches, direct rendering and iteration-69 repaint coalescing unchanged.

## 0.3.69 — 2026-08-08

- Reduced redundant GPUI work for animated Rich/tqdm-style output by merging every ordered projection delta but skipping pane repaint when iteration-68 live-row coalescing leaves the visible presentation unchanged.
- Made `sync_timeline_virtual_model` return a presentation-change signal and skip variable-list item-start recalculation on true no-op publications.
- Preserved immediate repaint for lifecycle/semantic changes, explicit tail navigation, selection and active block search; the existing adaptive snapshot cadence is unchanged, so meaningful animation FPS is not capped lower.
- Added `snapshot_unchanged_presentation_updates` telemetry for target-Mac CPU attribution.
- Audited the supplied Warp source for the transferable lossless-model/coalesced-wakeup principle while preserving Nexus iteration-59 24-row chunks, 256-item bounded caches, GPUI `ListState` and direct renderer.

## 0.3.68 — 2026-08-07

- Coalesced shrink-only live-row rewrites across erase/partial-redraw transport boundaries until a stable shorter row repeats or a non-shrinking redraw arrives, preventing individual Python/Rich rows from flashing between widths while preserving exact completion output.
- Made the per-block scroll-to-bottom control own its hover state, consume pointer motion/down events and use measured visible-range fallback rather than overdraw/materialization for visibility.
- Added bounded variable-height footer navigation: stage the final output chunk with `ListOffset`, then reveal the footer after GPUI prepaint measurement without `measure_all` or a second scroll model.
- Explicitly cancel deferred block-click state from the floating control so clicking it cannot select the block underneath.
- Preserved the iteration-59 24-line chunking, 256-item viewport cache and display-first direct renderer and added iteration-68 regression/source contracts.

## 0.3.67 — 2026-08-07

- Fixed the target-macOS `E0277` in composer-copy selection by slicing `str` with the explicit `ByteRange.start..ByteRange.end` standard range after UTF-16 conversion.
- Analyzed the supplied animated Python-output capture and traced the visible jump to transient erase/redraw snapshots shrinking the running block's virtual row set between PTY chunks, rather than to the authoritative terminal core losing scrollback.
- Made live virtual output keep a bounded materialized high-water row extent while a block is running, so intermediate clear frames patch cells without structurally collapsing the `ListState`; completion still replaces the cache with the exact final retained output.
- Preserved iteration-59 24-line chunking, 256-item viewport caching and display-first direct rendering, and extended regression/source contracts for erase/redraw stability.

## 0.3.66 — 2026-08-07

- Made whole-block click selection cover metadata, command text, output and footer while deferring transcript text selection until a real pointer drag.
- Prevented filter/syntax/menu and scroll-to-bottom chrome from clicking through into block selection.
- Unified keyboard copy priority as composer selection → transcript selection → selected blocks, with PC foreground `Ctrl+C` copying an explicit selection before interrupting.
- Made bulk tab-close actions include SSH session tabs while retaining local running/unsaved safety.
- Removed the post-59 mouse-down rich-render regression and added reasoned logs for actual semantic/rich-mode transitions without changing the 24-line/256-item virtual-render architecture.

## 0.3.65 — 2026-08-07

- Fixed the four target-macOS `nexus-ui` compiler errors in `TimelineScrollbarHandle` by matching `ScrollbarHandle`'s `Point<Pixels>` signatures and using `Size<Pixels>::width/height`.
- Re-audited the iteration-64 exact-tail approach and removed render-time rewriting of GPUI's native bottom sentinel; an already tail-pinned `ListState` now keeps its own follow-tail semantics.
- Replaced stale cached `bounds_for_item` fallback geometry with frame-local bounds captured from each materialized timeline item's actual GPUI prepaint pass, keeping selection/hover/menu hit testing available when `bounds_for_item` is unavailable at the exact tail.
- Kept the position scrollbar derived from the same `ListState` and clamped only its exposed pixel offset to the measured maximum.
- Preserved iteration-64 independent text/block selection, multi-select, simplified copy and block-filter behavior, and rechecked the Private palette usage so no dead-code workaround is required.
- Amended the iteration-62/64 dependency-free contracts to validate the corrected mechanism and added iteration-65 compile/architecture contracts.

## 0.3.64 — 2026-08-07

- Repaired the shared GPUI exact-tail failure by normalizing the item-count `ListState` sentinel back to the final real item, retaining layout-proven hit-test bounds across the transition, and clamping the existing ListState-backed scrollbar offset so the position thumb cannot disappear past the measured range.
- Separated transcript text selection from whole-block selection: plain click selects one block, Command toggles blocks, Shift selects ranges and Command+Shift adds ranges without text drags tinting whole blocks.
- Preserved multi-block selection when right-clicking or opening the three-dot menu on a selected block, and isolated three-dot mouse-down from timeline root dismissal.
- Simplified block copy actions to `Copy` and `Copy commands`; `Copy` prioritizes an explicit text selection, otherwise selected blocks are serialized in timeline order.
- Reduced block-filter geometry again, kept valid applied filters accent-filled independent of popup visibility, and removed the retained-filter footer sentence entirely.
- Added iteration-64 source contracts for exact-tail scroll/hit-test invariants, block-selection semantics, simplified copy and filter polish.

## 0.3.63 — 2026-08-07

- Repaired all three target-macOS `E0599` failures caused by `String::trim` in block-filter query normalization, preserving borrowed `str` semantics with closure-based trimming.
- Reduced block-filter popover geometry to compact terminal-scale controls, shortened the placeholder, and explicitly sized filter input text.
- Made the funnel a durable filter-state indicator: valid non-empty filters keep the button filled with the theme accent even after the popup is dismissed.
- Added outside-click dismissal without clearing per-block in-memory filter state or stealing focus from another explicit text input.
- Added per-block `.*` regex filtering using the repository's existing workspace `regex` dependency, with case sensitivity, invalid-regex warning state, and non-destructive fallback to unfiltered output.
- Added iteration-63 regression/source contracts for compile repair, compact filter geometry, dismissal ownership, persistent RAM-only state and regex semantics.

## 0.3.62 — 2026-08-07

- Made Private mode a submission-time policy: private blocks remain visible in the tab but are excluded from Nexus history, session-local Up/Down and fallback history suggestions, while PTY transport receives a leading-space history suppression marker without mutating semantic command text.
- Activated the dedicated Private surface color on the Private control, eliminating the reported dead-code warning and making the enabled state explicit.
- Restored native composer focus after ordinary timeline interaction without destroying transcript selection or stealing focus from explicit popup/mini-app text owners.
- Hardened exact-tail transcript hit-testing with layout-proven visible-item bounds for GPUI's item-count tail sentinel.
- Tightened composer left inset and running-block bottom reserve so the Warp-style input-to-running transition keeps a substantially stable command baseline.
- Added a Warp-style funnel filter per block with an absolute popup, live line filtering, match counts, case sensitivity, clear action, filtered selection/copy and modal wheel isolation.
- Added iteration-62 regression/source contracts covering privacy propagation, shell-history suppression, focus ownership, tail hit-testing, running geometry and block filtering.

## 0.3.61 — 2026-08-07

- Fixed target-macOS `E0599` by importing `gpui_component::scroll::ScrollbarHandle`, enabling `UniformListScrollHandle::offset`/`set_offset` used by split Git Review vertical routing.
- Isolated popup wheel input from the terminal timeline: native pickers consume wheel gestures and move their selected window, while mini-app panels, block menus, Search Review and Git Review stop bubbled wheel events.
- Added clamped wheel navigation that respects the newest-at-bottom History layout without cyclic edge jumps, plus regression/source contracts for modal scroll ownership.

## 0.3.60 — 2026-08-07

- Reworked terminal chrome toward the supplied Warp reference: inactive tabs are darker than selected tabs, custom tab colors follow the same contrast rule, restored-session context is centered and cardless, and the composer input no longer owns a rounded bordered surface.
- Restored an always-visible `ListState`-backed timeline position scrollbar and added logical-tail hit-test fallback so selection/hover remain available at the exact bottom of long block histories.
- Preserved bounded SSH tab history, draft and lineage across remote reconnect while still creating an honest new session instance.
- Preserved terminal underline decoration in rich semantic output so Command-hover/open behavior does not erase `eza`/OSC-style visual state.
- Integrated shell `clear` through PTY full-display erase signals (`CSI 2J`/`3J`) outside alternate screen, clearing live and restored semantic history without command-string parsing.
- Disabled local workspace file search in SSH panes until a true remote search implementation exists, preventing misleading local results.
- Added iteration-60 projection/hit-test regression tests and dependency-free source contracts for the complete UX/session-continuity scope.

## 0.3.59 — 2026-08-05

- Corrected the iteration-58 `Rgba`/`Hsla` boundary that caused both reported `E0308` compiler errors: palette and opacity work remain RGBA, with one conversion when constructing direct-paint color tables.
- Increased GPUI variable-list overdraw from two terminal rows to one complete 24-row output chunk, premeasuring the next chunk before fast trackpad motion reaches it.
- Made fixed font variants lazy per visible chunk: normal establishes cell geometry, while bold/italic combinations are shaped only when referenced.
- Added iteration-59 source contracts covering color types, paint-boundary conversion, chunk-aware overdraw and lazy glyph preparation.
- Re-audited the renderer against GPUI 0.2.2 documentation and the supplied Warp source; retained variable-height `ListState`, viewport clipping and direct scene paint, and deferred a custom sum-tree element until target profiling proves it necessary.

## 0.3.58 — 2026-08-05

- Replaced the iteration-57 ASCII-oriented source compiler with a universal viewport-lazy terminal scene supporting hard wrapping, tabs, printable Unicode, backgrounds, inverse, underline and strikethrough.
- Removed one GPUI paint layer per output chunk; direct cells, merged background spans and decorations now paint into the current scene while clipping to visible rows.
- Added a bounded typography-scoped dynamic glyph cache alongside the four fixed ASCII font variants.
- Added typed source rejection telemetry and independent source-build, fallback-build, rich-build and direct-paint timing/work counters plus direct-frame ratio.
- Preserved block-scoped rich semantics for selection, search, syntax/styled mode and Command-hover.
- Added adaptive workspace topology polling (500 ms after changes, 2 s while stable) and ten-second topology/mascot cost telemetry to expose idle CPU sources.

## 0.3.57 — 2026-08-05

- Replaced iteration 56's effectively dead chunk fast path with a display-first three-mode timeline: direct cell canvas, visual-only ANSI fallback and interaction-scoped rich semantics.
- Removed eager whole-history ASCII source compilation; source and paint chunks are prepared only for GPUI-requested viewport items and share the bounded 256-item resident window.
- Stopped hyperlink metadata and small-block semantic enrichment from ejecting normal output into the rich renderer; Command-hover opts only the hovered block into URL/path semantics.
- Added a visual-only Unicode/decorated-output fallback that preserves terminal styling without URL/path/IP/syntax/selection segmentation during ordinary scrolling.
- Cached resolved direct-paint colors with each paint chunk, removing a per-chunk vector allocation from every frame, and added path-specific direct/interaction/source/display telemetry.
- Removed the unused `TimelineOutputMerge::old_len` and `new_len` fields reported by the iteration-56 build.

## 0.3.56 — 2026-08-05

- Fixed the six iteration-55 typography-field compiler errors by separating model layout signatures from render-state glyph-atlas signatures and added a source contract covering every ownership/use site.
- Replaced one-output-row-per-list-item rendering with 24-line virtual output chunks, reducing large plain histories to roughly one twenty-fourth as many GPUI list items, canvases and paint layers.
- Adapted architecture-level findings from the supplied full Warp source: viewport-only block iteration, visible-row clipping, direct scene cell rendering, compact glyph caching and dependency-driven invalidation; no Warp code was copied.
- Flattened eligible ASCII chunks into compact direct-index paint buffers, fixed 128-slot glyph tables and four font-variant slots, eliminating per-cell hash lookup and per-row paint-plan allocations.
- Added bounded chunk-cache/fallback/layer telemetry, preserved rich rendering for interactive/complex content and retained the existing 32/64 ms terminal publication cadence.

## 0.3.55 — 2026-08-05

- Replaced the ineffective viewport-scoped complete-line `ShapedLine` cache with a typography-scoped four-variant printable-ASCII glyph atlas, making eligible scroll shaping independent of transcript length.
- Added bounded fixed-cell row paint plans and direct GPUI `paint_layer`/`paint_glyph` rendering while preserving the rich renderer for Unicode, wrapping, selection, search, links and decorated output.
- Kept the 32 ms terminal publication budget and gated history, workspace bootstrap, shell catalog, Git and clipboard services off pure running-output snapshots.
- Added glyph-atlas, terminal-cell and semantic-vs-output snapshot telemetry; removed the unused `terminal_text_fits_row` warning.

## 0.3.54 — 2026-08-05

- Replaced the ordinary one-row ANSI timeline path with a bounded GPUI `ShapedLine` cache and direct canvas paint, avoiding repeated per-run text element layout during warmed scrolling.
- Consolidated hard-wrap range generation and one-row eligibility into one grapheme/width pass, preserving tabs, newlines, exact-width rows and extended emoji clusters.
- Coupled shaped-row pruning to the existing 256-item viewport window for recenter, shrink, structural invalidation and typography reset, including same-window programmatic outliers.
- Added shaping cache occupancy/hit/miss/eviction and average/max shaping latency to pane performance samples for post-render hot-path diagnosis.
- Cut non-terminal periodic workspace work by capping decorative mascot refresh to 2 FPS and relaxing the full topology/persistence scan from 5 Hz to 2 Hz.
- Added cold-scroll architecture contracts, Unicode/cache regression tests, target-macOS acceptance metrics and profiling instructions.

## 0.3.53 — 2026-08-05

- Removed the redundant prepared-row viewport cache that caused thousands of first-pass preparations/evictions while GPUI already virtualized the same 20–30 visible rows.
- Added stable `Arc` line references plus one-time grapheme-aware terminal-width metadata, so ordinary scroll callbacks do not clone lines, concatenate ANSI runs or compute wrap ranges.
- Moved ordinary foreground/bold/faint terminal rows to one GPUI canvas node using the window text system and direct shaped-line paint; rich ANSI decorations and transcript features retain their established renderer.

## 0.3.52 — 2026-08-04

- Removed the per-session 8 ms snapshot cadence thread; semantic projection now blocks on PTY/control channels and wakes only for real integration, submit-confirmation or dirty-snapshot deadlines.
- Replaced iteration 50/51's transcript-sized 4,096-row resident cache with a strict 256-item viewport window using 64-item margin and 24-item guard-band hysteresis, plus reduced list overdraw from four rows to two.
- Restored native Bash composer colors by falling back to the built-in Bash highlighter when no semantic paths exist and by targeting only `word`, `raw_string` and `string` path leaves instead of wildcard Tree-sitter nodes.
- Fixed the reported moved-`window` and mixed-string compiler errors and gated three test-only helpers to remove production dead-code warnings.
- Added projection-deadline, bounded-scroll-cache, guard-window and semantic-query regression tests plus iteration-52 dependency-free validation.

## 0.3.51 — 2026-08-04

- Moved prepared-row cache pruning off the render-frame hot path: stable item counts now perform O(1) frame bookkeeping, while shrink and structural invalidation remain event-driven and explicitly measured.
- Added `viewport_cache_maintenance_passes` telemetry and regression tests proving stable frames do not scan the resident cache.
- Replaced iteration 50's unconditional aggregate `StyledText` fast row with an adaptive renderer: ordinary foreground/bold/faint log rows stay segmented and avoid rebuilding one shaped payload every scroll frame, while inverse/background/italic/underline/strike rows keep the rich `TextRun` fallback.
- Removed the indefinite running-command spinner and periodic elapsed-time wakeup; long-running idle commands now use a static status dot and lifecycle-driven updates.
- Replaced valid-path diagnostics with per-pane Bash Tree-sitter semantic captures, giving asynchronously validated existing paths a muted green foreground without wavy underlines or a duplicate editor layer; pending validation retains the last exact query to avoid parser churn on every keystroke.

## 0.3.50 — 2026-08-04

- Replaced viewport-window pruning with a bounded 4,096-item resident recency cache, eliminating repeated row preparation during warmed back-and-forth scrolling while keeping GPUI element materialization viewport-bounded.
- Collapsed ordinary one-row ANSI output into a single GPUI `StyledText` with `TextRun` styles instead of one child element per ANSI run, preserving foreground/background/inverse and font decorations.
- Added per-sample viewport preparation/eviction telemetry for target-Mac diagnosis of the remaining scroll hot path.
- Added changed-file and added/deleted-line Git statistics; Git chrome is hidden without an actual branch, clean state is faint `±0`, and dirty state uses segmented gray/green/red counts.
- Brightened normal ANSI green, remapped normal cyan to muted green, removed the path-summary chip and installed an explicit Bash/Zsh Tree-sitter highlight theme over a neutral composer foreground.

## 0.3.49 — 2026-08-04

- Added a bounded viewport-aware preparation cache over the GPUI variable-height timeline, tracking requested/materialized/visible ranges and invalidating only from the first changed virtual item.
- Replaced the fixed 480 px list overdraw with a typography-derived 48–96 px budget and added materialized/visible/cache hit-miss telemetry for target-Mac CPU diagnosis.
- Added a hover-only block-local down-arrow that reveals the hovered block footer at the bottom of the timeline without enabling global tail follow.
- Replaced the persistent last-exit tab dot with a one-shot background-completion state machine that is acknowledged on first opening and can only reappear for a later command.
- Made transcript cells, wrapping and terminal-column hit testing extended-grapheme-aware, including wide emoji, modifiers, ZWJ sequences, flags and combining marks.

## 0.3.48 — 2026-08-04

- Reduced small live-output publication from a 16 ms to a 32 ms frame budget (medium output 64 ms), retaining immediate critical lifecycle snapshots and the full ordered PTY/transcript stream.
- Merged running-output deltas while suppressing redundant pane notifications when the live tail is outside the viewport; added `snapshot_updates`/`snapshot_repaints` telemetry for target-Mac verification.
- Added a capability-gated fast renderer for large one-row ANSI log lines, bypassing transcript/wrap/semantic breakpoint reconstruction during ordinary scrolling while preserving the rich path for selection, search, links/IPs, syntax modes and real wrapping.
- Hid the left tab result dot while a foreground command is running, so a previous red/green result is not presented as the current process state.
- Removed the stale production dead-code helper and aligned normal ANSI blue/cyan with the Warp/Loguru bright-turquoise `#17e1dc` reference in both terminal-grid and semantic-transcript palettes.

## 0.3.47 — 2026-08-04

- Added an activity-gated, lossless terminal-mirror reader: hidden `TerminalView` input is coalesced into bounded 250 ms/2 MiB batches with a 16 ms activity poll, while visible classic/alternate-screen capture remains immediate. This removes per-PTY-chunk GPUI wakeups without reducing transcript retention or dropping bytes.
- Aligned PTY measurement with the virtual block's actual 40 px horizontal inset and removed the extra four-column display deficit, preventing already terminal-formatted `top`/TUI/report lines from wrapping twice.
- Made ordinary blocks use the session background, removed inter-block margins and retained balanced internal header/footer padding.
- Normalized the exact one-line completed-output metadata race to the shared materialized extent, removing the false `newer lines` notice while preserving diagnostics for larger gaps and the real final row.
- Retuned the synchronized terminal-grid/transcript ANSI palette toward the supplied Warp reference and reduced CWD/Git chip border/text emphasis.
- Made settings rows width-safe and removed both tab unread-output state/dot and the separate running-circle marker.

## 0.3.46 — 2026-08-04

- Repaired the GPUI 0.2.2 virtual-header compiler failure by giving the clickable focus surface a stable stateful ID, and restricted the test-only IPv4 segment adapter to test builds to remove the production dead-code warning.
- Reworked virtual block chrome into one aligned borderless command/output surface and removed the empty outlined footer strip; focus, selection and failure states now use restrained surface tints.
- Removed the inline collapse chevron that could reorder a command relative to its output; collapse/expand remains in the block context menu.
- Added a persisted Settings → Terminal switch for the per-block text/Bash/Python selector, disabled by default; the disabled virtual path does not clone syntax state or construct selector listeners.
- Converted the 320 px right panel from flex-reserved geometry to a fixed right overlay, preserving block/PTY width and keeping the panel on the right when no session is open.
- Deferred block context-menu layers with explicit priorities so menus can paint above the right panel, while retaining the iteration-45 virtualized high-throughput render path unchanged.

## 0.3.45 — 2026-08-03

- Replaced the capped materialized block tail with a GPUI variable-height timeline list, so normal rendering creates elements only for viewport rows while retaining all output allowed by the configured transcript budget.
- Added lossless ordered running-output deltas with absolute dirty ranges for appended rows, carriage-return/cursor-up rewrites and screen erases; completed transcripts are materialized once and shared through `Arc` across later snapshots.
- Removed latest-wins snapshot dropping for incremental output while preserving adaptive 16–250 ms publication cadence and bounded transcript retention.
- Derived native/block PTY rows, columns and pixel dimensions from the measured timeline viewport and shaped monospace cell advance, including a post-layout window-resize observer for idle panes, while leaving classic/alternate-screen geometry exclusively to `TerminalView`.
- Unified semantic ANSI base colors with the terminal-grid palette and added five-second projection plus pane telemetry for parser/snapshot/render/model timing, retained rows, virtual item count and PTY geometry.
- Retained the previous materialized timeline only behind `NEXUS_LEGACY_TIMELINE` for controlled performance A/B diagnosis.

## 0.3.44 — 2026-08-03

- Fixed the iteration-43 compiler/test regressions reported by the target macOS build: restored the `CommandSource` import, initialized block syntax state, made terminal dimensions copyable/comparable, routed notification-copy feedback through the notification feed, and aligned bootstrap/OSC tests with the implemented trust model.
- Removed the dominant large-output snapshot cost: live projection snapshots now materialize only the newest bounded transcript rows while the bounded transcript retains its full logical history; the IPv4 reader also reuses its input buffer instead of allocating 32 KiB per read.
- Reduced live repaint work with stricter adaptive block/row materialization and slower coalesced publication at medium/large output volumes, while preserving immediate lifecycle-state snapshots.
- Replaced flex/word chunk wrapping with deterministic terminal-column hard wrapping for block output and fixed Search Review rows to reserve the full preview width instead of collapsing into one-character columns.
- Added compact typography defaults, a one-time migration from the old 12 px default, separate monospace/UI font controls, live size steppers and Ctrl/Cmd `+`/`-`/`0` text zoom actions.
- Replaced the emoji notification bell with a native drawn icon and a small accent unread marker.

## 0.3.43 — 2026-08-03

- Reduced large-output UI work by avoiding normal-path transcript/block cloning, bounding semantic enrichment and coalescing projection snapshots according to retained output size while preserving immediate prompt/command lifecycle updates.
- Preserved ANSI foreground/background/inverse/faint/bold runs, added UTF-8-safe wrapping and reduced the default terminal typography to a denser Warp-like 12 px presentation.
- Retained the PTY resize handle and synchronized rows/columns with pane geometry; restored active-tab blocks/CWD/integration metadata before the first tab switch.
- Added host-scoped Nexus SSH history plus bounded SFTP import of Bash/Zsh history, and platform-aware remote completion including the Ubuntu/Debian apt family.
- Added a bounded title-bar notification feed, routed SSH connection/transfer/forward/edit events into it, and replaced verbose SSH cards with compact status rows and staged progress.
- Made new local tabs inherit the active local CWD and appear directly to its right, added sequential whole-window process-close confirmation, and supported empty Enter as an explicit zero-content block.
- Added a block-local bounded text/Bash/Python presentation selector and raised bounded terminal/block retention defaults to 100,000 logical lines.

## 0.3.42 — 2026-08-02

- Replaced the overlapping tab scrollbar wrapper with a direct sequential flex row, keeping tabs, Settings, the plus button and the double-click gap independently clickable and reorderable.
- Kept ordinary Enhanced SSH commands in the native pinned/Warp-style block presentation while reserving full terminal capture for Classic SSH, explicit expansion and alternate-screen programs.
- Added bounded remote platform reporting, remote prompt labels, a server-welcome startup card and remote Bash `HISTCONTROL=ignorespace` support for private submissions.
- Made mascot activity follow trusted running command blocks instead of the lifetime of an SSH client process.
- Corrected SSH host-card actions and status: neutral disconnected state, New versus Open semantics, live-only Files/Disconnect, and a hover/copy diagnostic info control.
- Clamped block menus to the terminal area when the side panel is open, switched adjacent folder navigation to compact quoted relative `cd` commands, and fixed positive coloring for ordinary known command names.

## 0.3.41 — 2026-08-02

- Fixed the tab-strip GPUI builder order so tabs, Settings, the plus button and the free gap remain direct horizontal flex children before scrollbar conversion; this removes left-edge stacking and restores `scroll_to_item`.
- Added resilient tab management: context-menu New/Close/Close others/Close right actions, confirmation-safe batch closing, and mouse drag reordering with active-tab preservation and topology persistence.
- Made Enhanced SSH activation directly accessible through per-host `Blocks on/off` controls and prevented a saved Enhanced host from reopening a stale Classic pane.
- Replaced missing-command underlining with a quiet positive color signal for known commands and existing paths; missing commands remain normal foreground and do not create hover diagnostics.
- Carried forward the target-machine iteration-40 compiler fixes for `clear_input`, `ScrollbarHandle` and `UniformListScrollHandle`, repaired the ellipsis test import and removed a duplicate SSH stderr parameter.

## 0.3.40 — 2026-08-02

- Repaired Enhanced SSH native-composer activation: remote Bash now emits the same session-bound versioned OSC 633 + OSC 133 lifecycle accepted by the projection, mode changes restart stale ControlMaster instances, and the host/log surfaces explain Classic versus Enhanced behavior.
- Made Search Review wrap every context/match line, preserve file-list scroll, use a compact fixed sidebar without plus/minus controls, and render path/name matches as centered Nexus-blue badges.
- Restored non-overlapping tab-strip geometry, placed the new-tab button after the rightmost tab, added double-click creation in the free title-bar gap, and routed AI Settings through the persistent Settings tab.
- Replaced black SSH/Workspace toolbar buttons with native themed icon-and-label controls and made ended SSH channels display disconnected even while the reusable master remains available.
- Removed command-validation hover popovers while retaining an underline, reserved Tab for native completion with file-picker fallback, kept ghost acceptance on Right Arrow, and added prefix-aware Up/Down session history with draft restoration.
- Added a folder-only current-directory browser from the CWD chip; directory selection submits a visible shell-quoted `cd`/`Set-Location` command through the normal terminal flow.

## 0.3.39 — 2026-08-02

- Replaced click-to-activate restored local/project tabs with automatic new-session startup for the active tab and lazy automatic startup when another restored tab is selected.
- Preserved Search Review file-list scroll position, narrowed its sidebar with temporary width controls, removed diagonal content scrolling and enabled wrapped source lines.
- Added wrapped variable-height Unified Git Review while retaining deterministic fixed-row Split mode and separating vertical from horizontal wheel ownership.
- Added opt-in ephemeral Bash SSH integration with a bounded ControlMaster probe, fixed inner-Bash rcfile launcher, OSC 7/133 markers, Classic fallback and local diagnostics without modifying remote dotfiles.
- Expanded the native static completion pack and added bounded package.json, Justfile and conservative Makefile project-task providers without runtime TypeScript or per-keystroke shell completion.
- Extended Mini-App `[[args]]` with enum values, canonical flags and explicitly declared compact aliases, normalized before permission/runtime execution.
- Added per-pane line/estimated-byte scrollback budgets, shell-quoted local/project path drops and an OpenRouter preset over the existing OpenAI-compatible adapter.

## 0.3.38 — 2026-08-02

- Repaired iteration-37 Rust/GPUI compiler regressions in composer input clearing, scroll APIs and moved-string diagnostics.
- Hardened Skills package IDs, staged dev/init/install transactions, catalog artifact verification and upgrade permission-change review.
- Added bounded package-local `require`, safe Lua file seek/lines support and stricter environment/path handling.
- Made path-like external-process arguments fail closed, strengthened binary identity with a bounded content fingerprint and made host overwrite/copy/move operations rollback-safe.
- Expanded declarative Mini-App launcher labels/instructions while retaining host-owned GPUI and action-scoped permissions.

## 0.3.37 — input routing, search deduplication and persistent Settings (2026-08-02)

- Restricted command/path diagnostics to ordinary shell drafts; internal slash commands, skill selection, Ctrl+R, Workspace Search and Quick Open no longer receive false executable errors.
- Stopped picker-row click propagation and preserved ranked overlay state across GPUI/IME Enter fallback, so `/skill` inserts correctly and Workspace Search Enter opens Search Review instead of refiltering the query.
- Deduplicated Workspace Search and Search Review by file while retaining every match for preview hunks and restoring the same file selection on return.
- Added visible vertical scrolling to long Search Review previews without removing horizontal no-wrap navigation.
- Replaced the always-visible mini-app argument field with an Add argument editor and removable tags, and kept wheel input inside overflowing mini-app path lists.
- Bounded and ellipsized prompt status text, darkened the private composer surface, and made the archived composer/input click target activate the existing new-process restore path.
- Made Settings a persistent closable tab inside the shared scroll budget, removed layered tab gradients, reserved fixed title controls, and extended Settings search to concrete right-pane items.

## 0.3.36 — internal commands, split Git review and search review (2026-08-02)

- Added a dedicated internal-command picker: typing `/` opens the bounded command list, `/skill` is inserted through picker acceptance, and internal commands bypass shell executable validation while remaining subject to their own parser and runtime checks.
- Corrected the Workspace Inventory budget model so bounded `print` output consumes the output-byte budget rather than privileged Host API call budget; full failures stay in the mini-app panel and prompt chrome receives only compact state.
- Made mini-app completion blocks discoverable in General settings and in the active mini-app panel, while retaining the bounded synthetic block implementation behind the existing configuration flag.
- Added Unified/Split Git Review layout switching, paired deletion/addition rows, changed-span emphasis, no-wrap horizontal scrolling and collapsible file navigation.
- Added a full-pane Search Review opened from Workspace Search/Quick Open without losing result ordering or selection. It preserves the picker model for return, renders three-line-context hunks with line numbers and blue match emphasis, supports keyboard navigation, and provides Open/Reveal actions.
- Reused the same review-surface geometry, file-sidebar behavior, action controls and bounded no-wrap content strategy across Git and Search while keeping their domain data models separate.

## 0.3.34 — indexed skill resolution and local package-manager scaffold (2026-08-02)

- Fixed all direct `compile2.md` regressions: restored `OverlayKind::Skills`, applied GPUI scroll tracking before the scrollbar wrapper, and removed obsolete compatibility aliases that produced dead-code warnings.
- Added the canonical `/skill <name-or-directory>` resolver with deterministic precedence: explicit path, same-named CWD folder, indexed installed/bundled/workspace packages, local catalog mirror, then fuzzy suggestions.
- Added an in-memory B-tree alias/index keyed by manifest ID, folder name, display name and trigger; package roots are rescanned only when the active workspace changes or package/catalog operations mutate state.
- Added `/skill-dev`, `/skill-dev-init` and `/skill-dev-hash`; initialization creates a complete directory package and hashing updates only the entrypoint digest while preserving the rest of `skill.toml`.
- Added local-directory install/uninstall, local-mirror update and local-artifact upgrade, persistent tap registration, catalog configuration and explicit structured logging for deferred HTTP/Git transport.
- Added catalog package kinds and prevented `agent_skill` metadata from being executed as Luau; Agent Runtime activation remains a separate deferred integration.
- Added file-based `index.json` catalog support, exact indexed lookup, bounded fuzzy suggestions with install commands and local-path artifacts for dogfooding.

## 0.3.33 — generic manifest-driven Luau permissions and binary compatibility (2026-08-02)

- Removed Rust-owned FFmpeg/ImageMagick/ExifTool command profiles and all executable-specific policy from the `nexus-skills` runtime; packages now invoke only binary IDs declared in their own `skill.toml`.
- Made the manifest the authority for binary program names, read/write effect class, network ceiling, fixed version/capability probes, minimum/tested/optional maximum versions, installation hints and failure help.
- Added mandatory SHA-256 verification of `main.lua`, package re-hashing before every action, exact PATH resolution, workspace-shadow rejection and executable identity rechecks immediately before spawn.
- Added Android-style action prompts: read access starts inside the active CWD, the first write asks once, outside paths show the exact target and network access shows the detected endpoint; no prompt can exceed the manifest `fs_scope`, `max_level` or `network` ceiling.
- Added Lua 5.1-compatible `io`, `os`, `lfs`, `json` shims plus generic `host.process.run`, while retaining `host.*` as the canonical product-neutral namespace and `nexus.*` as a compatibility alias.
- Added generic minimum-version hard blocking, tested-version soft warnings, optional maximum-version blocking, capability probing, process-lifetime cache invalidation by executable identity and optional `compat.json` guidance.
- Fixed the iteration-32 picker compile regressions by adding `OverlayKind::Skills`, using the supported GPUI scroll extension and removing the unused process error variant.

## 0.3.32 — trusted-local Luau mini-app foundation and terminal bootstrap diagnostics (2026-08-01)

- Added the `nexus-skills` crate with typed TOML manifests, deterministic package hashing, validation-before-load and trusted-local package discovery.
- Added a fresh bounded Luau VM per action through `mlua`, memory/instruction/wall-time/output budgets, removed ambient OS/module APIs and a product-neutral `host.*` namespace with a `nexus.*` compatibility alias.
- Added workspace-confined read/write/move/delete Host API operations, exact binary resolution and identity rechecks, bounded process output and an initial process bridge; iteration 33 replaces its executable-specific profiles with manifest-driven generic binary invocation.
- Added the `/` mini-app picker, run-once capability review, background preparation/execution and compact result/progress rendering.
- Added first-party Workspace Inventory and Media Batch Converter dogfood packages (`skill.toml`, `main.lua`, `README.md`, optional `compat.json`).
- Removed the two direct dead-code warnings from the SFTP workspace surface.
- Kept managed shell startup out of false classic fallback for five seconds, deferred zsh catalog enumeration until the first native prompt and added private bootstrap-stage logs without treating diagnostics as semantic authorization.

# Changelog

## 0.3.113 — 2026-08-13

- Replaced leaf-path subsequence matching with case-insensitive contiguous token matching and added an accent `TAB` affordance beside grouped in-file `n/N` search variants.
- Made Next Command transient prompt/draft suppressions retryable and added privacy/scope-aware persistent chronological `A → B` transition counts so statistical suggestions can survive restart without abusing deduplicated command frequency.
- Made transcript grapheme cell widths authoritative through `StyledRun`, covered VS16/right-edge emoji geometry, added opt-in glyph fallback diagnostics, and implemented DEC `?2026` synchronized snapshot publication with a 100 ms watchdog and frame-like cadence.
- Prevented whole-block selection of running programs while retaining live text selection.
- Replaced the hard-coded terminal-font list with an incremental cached GPUI font catalog, added searchable monospace selection and line-height reset, and made Hack the preferred uncustomized terminal family with safe empty-placeholder handling.
- Changed Cmd `+/-` to one coherent persisted UI zoom generation that scales terminal/UI typography and primary tab/chrome/icon geometry.
- Added the dependency-bounded `nexus-update` typed state/manifest/source/installer foundation with integrity/signature/install-mode contracts; no default endpoint, silent apply, or managed-package self-overwrite is enabled.

## 0.3.31 — actionable search, private transport and side-panel polish (2026-08-01)

- Replaced the right-panel section controls with compact Nexus-blue icon-and-label tabs for SSH, Workspaces and AI, while retaining fixed panel geometry.
- Pre-filled a new Project Workspace folder from the active local terminal pane CWD and kept remote/project panes from supplying an ambiguous root.
- Made Workspace Search and Quick Open use the operating system association for selected files and directories, freeze the search root and current result viewport during activation, and leave the overlay intact when the opener fails.
- Added Backspace exit from Workspace Search at either an empty query or the leftmost cursor boundary, matching Escape without losing the separate Shell draft.
- Percent-decoded OSC 7 file paths before presenting the CWD and added Unicode-safe middle ellipsis plus a bounded path chip so long or Cyrillic paths no longer corrupt the composer layout.
- Hid host-list search/folder/import controls inside the SFTP browser and added an explicit Hosts return action that resets browser-only navigation state.
- Removed the unconfigured Assistant text warning and moved its state to a red exclamation badge and border on the settings control.
- Preserved native GPUI/AppKit fullscreen transitions and the explicit Exit fullscreen fallback, while adding transition diagnostics for target-macOS investigation of menu-bar/titlebar reveal.
- Added private submission transport: Nexus history remains incognito, the PTY payload receives a leading space, bundled zsh enables `HIST_IGNORE_SPACE`, bundled Bash preserves `HISTCONTROL` while ensuring `ignorespace`, and the composer uses a distinct gray private surface.
- Renamed bootstrap UX to Connecting to terminal and Warming up terminal, and added phase, worker, PTY and shell-integration timing logs to isolate slow startup on the target Mac.
- Added dependency-free iteration-31 acceptance checks covering the search, encoding, privacy, side-panel and startup contracts.

## 0.3.30 — lifecycle-correct SSH, semantic IP output and compact resource panels (2026-08-01)

- Made Workspace Search/Quick Open activation cancel the streaming query, retain the selected row and scroll position while the platform opener is checked, and close the overlay only after a successful file or directory handoff.
- Added Backspace/Delete escape from Workspace Search at either an empty draft or the leftmost cursor position, preserving the independent Shell draft.
- Replaced generation/hash-based tab unread detection with output and terminal-state transitions only; background completion, interruption, failure and disconnect mark unread, while repaint-only snapshots do not.
- Made PTY EOF, child exit and fatal lifecycle events non-droppable between session workers and the UI, so SSH panes move to exited/disconnected state after `exit` or transport loss and host cards stop reporting a live session.
- Added an ANSI-aware, bounded IPv4 presentation adapter for the terminal surface. It ignores control payloads, preserves the original projection stream, restores application foreground colors and uses the Nexus bright-magenta semantic target token in live output and completed blocks.
- Made terminal transfer completion events authoritative and non-droppable so successful drag-and-drop uploads refresh the currently visible SFTP directory.
- Added transactional-style host deletion with same-directory tombstones and rollback across host TOML, device-local credential bindings and runtime SQLite metadata; Project Workspace edit/delete now preserves unrelated project files and removes only the Nexus definition plus local registry record.
- Reworked SSH, Workspaces and AI into one fixed 320 px side-panel contract, compacted the AI surface, replaced ambiguous toolbar actions with tooltip-backed icon buttons and removed the redundant bottom Import/Upload actions from the SSH host list.
- Added full-width red two-step Delete controls to SSH host and Project Workspace edit forms, and slowed the reviewable idle mascot asset to the established animation budget.

## 0.3.29 — fixed title controls, actionable search and truthful SSH presence (2026-08-01)

- Reserved the complete fixed-control footprint in the title bar so a long scrollable tab strip can no longer displace fullscreen, mascot, side-panel or profile/settings controls.
- Changed tab activity to a selected-state-aware contract: output marks a tab unread only while it is inactive, the active tab clears the marker, and the blue dot is never rendered on the selected tab.
- Made Workspace Search and Quick Open target activation asynchronous and checked. The picker remains open with its selected result on immediate launcher failure, and closes only after the system/editor opener accepts the request.
- Added empty-or-left-edge Backspace escape from Search/Quick Open while retaining the separate search draft and restoring the exact Shell draft.
- Separated OpenSSH ControlMaster availability from live terminal-channel presence. Host cards now show connected only for a live SSH pane, session ended after `exit`, archived for dormant tabs and ready for a reusable master without a live shell.
- Added explicit Open/New SSH actions, retained Files/Disconnect for a ready managed connection and made host-card activation prefer an existing tab before creating a session.
- Refreshed the visible SFTP directory after completed uploads and successful Remote Edit save-back.
- Added typed, allocation-light IP highlighting to structured SSH host addresses without scanning terminal output or running regex during paint.
- Moved SSH folder/search/import and Workspace search/refresh actions into compact top-right icon groups, centered full-width add cards and exposed the existing safe local Workspace forget pipeline.
- Slowed the reviewable idle mascot breathing asset to the established animation budget.

## 0.3.28 — durable tabs, actionable search and remote workflow repair (2026-08-01)

- Made Workspace Search and Quick Open rows open files/directories on click or Enter through one platform-aware target adapter, including source-location handoff to common macOS editors.
- Added empty-field Backspace/Delete escape for Search/Quick Open while preserving the exact Shell draft.
- Added bounded, atomic and user-private persistence of open local, Project Workspace and SSH tabs, including drafts, tab metadata and completed block history; restored tabs stay dormant until explicitly activated and never impersonate old processes.
- Hardened SFTP Remote Edit save-back for atomic editor saves with file-identity stamps, SHA-256 change confirmation, transient rename tolerance and remote conflict checks.
- Expanded Finder drag-and-drop to the entire active remote-browser card and retained the explicit Upload fallback.
- Added periodic off-UI OpenSSH ControlMaster health probes and live Offline events for host cards.
- Reworked SSH and Project Workspace panels around hidden-on-demand search, full-width cards, inline edit controls and back/check add flows.
- Reduced the AI side panel to conversation, preset and context controls; provider/model/key and optional preset system prompt now live in Settings.

## 0.3.27 — context omnibox, session identity and read-only MCP foundation (2026-08-01)

- Added explicit Workspace Search and Quick Open composer modes with separate drafts, debounced/cancelable live search and no heuristic shell/search intent guessing.
- Added a bounded workspace search service using system `rg --json`, an `ignore`-based path provider and Rust fallback, with workspace scoping, sensitive-path policy and partial-result limits.
- Added `TabLineageId`, history schema v3 and strict current-session arrow navigation; broader history remains an explicit `Ctrl+R` workflow.
- Added bounded recent-closed-tab metadata and `Cmd+Shift+T` recreation for local, Project Workspace and SSH tabs as new processes with a read-only restored-context marker.
- Added reference-based activity contracts and a shared bounded `ContextGateway` for UI, AI, MCP and future platform integrations.
- Added actor-neutral `nexus-policy` capability classes, access levels, resource scopes and approval semantics shared by AI, MCP and future platform plugins.
- Added a disabled-by-default local read-only MCP server, authenticated Unix-socket application bridge and `nexus-mcp-stdio` helper for MCP `2025-11-25`; mutating tools and network transports are intentionally absent.
- Added Settings controls for Context Omnibox, Workspace Search, session reopen and granular MCP read classes.

## 0.3.26 — pane-owned foreground input and true Warp block flow (2026-08-01)

- Added a dedicated pane-level GPUI focus target for foreground PTY ownership so running commands receive ordinary text, arrows, navigation, function keys and control combinations in both pinned and Warp-style presentations.
- Made foreground ownership depend on the active submitted/running block as well as `InlinePassthrough`, closing the shell-integration transition window where the projected mode could still read `NativePrompt`.
- Added xterm modifier encoding for modified arrows, navigation and F-keys, retained application-cursor mode, explicit `Ctrl+C` interruption, and bounded bracketed clipboard paste.
- Removed transcript selection key contexts while a foreground command owns stdin and reasserted the foreground focus after output clicks.
- Reworked Warp-style execution so the entire CWD/Git/input footer disappears, the running block takes an equivalent initial vertical budget at the bottom, and output grows the block upward; the completed block remains above the restored footer.
- Kept alternate-screen protocol state authoritative: Vim, Neovim, tmux and other fullscreen programs still render and receive input through the existing `TerminalView` capture surface.
- Added unit and static contracts for terminal key bytes, paste normalization, focus ordering, Warp geometry and the absence of any timed fullscreen handoff.

## 0.3.25 — dual running-command layouts and prompt-fast shell bootstrap (2026-08-01)

- Removed the one-second automatic handoff to the full terminal surface; non-alternate-screen commands now remain in the block timeline for their complete lifetime.
- Added two persisted General settings modes: a pinned locked command bar with elapsed time, and a Warp-style block flow that hides only the editor while preserving CWD/Git chrome.
- Routed ordinary text, navigation, function and control keys through `gpui-terminal`'s terminal encoder while either block presentation is active; `Ctrl+C` retains the session interrupt path.
- Kept true alternate-screen programs on the authoritative terminal capture surface rather than allowing a presentation preference to override PTY protocol state.
- Removed the UI-owned six-second bootstrap fallback timer and made the session snapshot plus one-second integration timeout the only readiness authority.
- Moved expensive alias/function/builtin/environment catalog enumeration into a one-shot disowned shell task so OSC 133/OSC 7 and prompt readiness are no longer blocked by large shell frameworks.
- Replaced the misleading transient shell-unavailable text with neutral classic-terminal readiness and added migration from the iteration 24 boolean setting.
- Added source contracts and unit-test cases for layout migration, timed status text and authoritative bootstrap transitions.

## 0.3.24 — scrollable Git Review and PTY-safe running-command handoff (2026-08-01)

- Restored wheel/trackpad scrolling in the virtualized Git Review by keeping `UniformList` as the scroll owner and moving clipping responsibility to the fixed-height surrounding detail pane.
- Replaced the experimental permanently disabled composer with a bounded hybrid: short commands keep the stable command bar, while commands still running after one second automatically open and focus the genuine terminal capture surface.
- Added direct busy-surface handling for `Ctrl+C`, `Ctrl+Z` and `Ctrl+\` during the short grace period; after handoff, all keyboard input uses the existing terminal encoder and PTY path.
- Added a persisted General setting, “Keep command bar for short commands”; disabling it enters terminal capture immediately for every running local command.
- Made the command editor genuinely non-editable while the PTY/session bootstrap is incomplete and displays `Terminal is loading…` instead of accepting drafts that cannot be submitted safely.
- Removed the transient six-second blank-pane switch: an integration timeout now keeps the stable bootstrap surface and offers an explicit “Open terminal” action until a verified native prompt arrives.
- Added static contracts for Git Review scroll ownership, busy-prompt control routing, loading/fallback states and the new configuration field.

## 0.3.23 — virtualized Git Review and stable running composer (2026-08-01)

- Replaced full diff-tree materialization with GPUI `uniform_list`, a stable `UniformListScrollHandle`, immutable `Arc<GitReviewSnapshot>` sharing and compact hunk/line row indices; only visible fixed-height diff rows now allocate and shape text.
- Removed the per-render deep clone of the complete Git snapshot, selected file and thousands of diff lines; word-level spans are expanded only for visible rows.
- Added a deterministic system-Git stress fixture that produces exactly 2,000 additions and 400 deletions for release-build FPS and Instruments checks.
- Cleared command/path decorations and Input diagnostics immediately for empty or whitespace-only drafts, including the post-submit transition.
- Kept the normal CWD/Git/composer layout mounted during local non-fullscreen command execution, replacing only the editable Input with a disabled `Command is running…` surface and retaining Terminal input/Interrupt controls.
- Removed the variable-width mascot status label, fixed both mascot control and face slots, and slowed idle breathing while preserving the shared state-projection clock.

## 0.3.22 — actionable Git Review, animated mascot and window/settings polish (2026-08-01)

- Made the `+−` Git changes chip an explicit clickable entry point in every state: valid repositories open the bounded full-pane review, while disabled, remote and non-repository states now show an exact diagnostic instead of appearing inert.
- Added a reviewable TOML mascot asset with idle breathing plus listening, thinking, working, approval, success, warning, error and offline animations; the top-bar mascot now shows a compact face and status label and remains a pure projection of application activity.
- Added a real General settings section and clickable settings navigation, persisted iOS-style toggles for mascot, mascot animation, Reduced Motion and Git Review, and made the Settings tab visually match normal tabs with an explicit close control.
- Changed Git branch context to green and local CWD plus standard ANSI blue output to the Nexus pastel-teal token, so ordinary `ls` files keep the default foreground while directory output uses the muted turquoise palette.
- Improved tab identity: SSH tabs prefer the saved host label/address, active commands temporarily use the executable/first token, and local idle tabs continue to show their directory.
- Adopted normal macOS window lifecycle semantics: closing the last window keeps Nexus available in the Dock, and activating the Dock icon recreates and focuses a main window.
- Replaced the command-editor placeholder with `Run command` and pinned placeholder/muted text to a neutral gray.

## 0.3.21 — Git Review, projected mascot and native AI foundation (2026-07-31)

- Added a read-only Git Review service over system Git with bounded worker queues, timeout/output limits, staged/unstaged/all-local modes, untracked text synthesis, rename/copy/binary parsing and Unicode-safe word-level emphasis.
- Made the existing Git changes chip open a full-pane review surface with file navigation, line numbers, colored additions/removals, binary cards, refresh/mode controls, file opening and Escape close.
- Added an optional top-bar console mascot as a pure projection of terminal/AI activity, with one shared bounded animation clock and reduced-motion/static behavior.
- Added an opt-in native Rust AI Ask/Analyze foundation with OpenAI Responses, OpenAI-compatible and Anthropic Messages adapters, normalized streaming events, cancellation, bounded queues, request limits and OS Keychain API keys.
- Added bounded context composition, assignment-secret redaction, prompt-injection trust wording, no automatic remote scrollback, explicitly opt-in latest-block context, and an explicit MVP boundary that excludes hidden shell execution and file writes.
- Added configuration, settings, source specifications, architecture notes and unit-test contracts for the three subsystems.

## 0.3.20 — focus-scoped selection, bounded multiline composer and sidebar overflow (2026-07-31)

- Made the complete SSH and Project Workspace panel bodies true full-height vertical scroll areas with native scrollbars, including forms, notices, remote browser content and long inventories.
- Routed Cmd/Ctrl+A to the focused composer `InputState`; pane-wide transcript selection now runs only after the user leaves the composer and interacts with the terminal timeline.
- Prevented stale transcript selection from stealing copy actions while the composer owns focus.
- Cleared transient whole-block focus when the user clicks the composer, empty terminal space, the top bar, side panel or another application control; clicking a block header still focuses that block normally.
- Preserved CRLF-normalized multiline commands when recalling Ctrl+R, shell-history and Up/Down entries instead of flattening them into a different one-line command.
- Reworked composer sizing around one to three explicit rows, with a fixed three-row viewport and internal editor scrolling for longer drafts.
- Kept history-list rows compact through a separate display projection so preserving multiline draft semantics does not inflate the Ctrl+R result list.

## 0.3.19 — output targets, command validity and Remote Edit Phase A (2026-07-31)

- Reordered the unified side panel so SSH is the default first section, replaced emoji tab glyphs with GPUI-drawn plug/workspace icons and made both long inventories vertically scrollable.
- Added conservative command-position analysis for pipelines, control operators, assignments and common wrappers while keeping dynamic or unsupported shell constructs neutral.
- Added asynchronous, environment-digest-scoped PATH catalogs for Project Workspace command validity and retained the existing async path validator for direct executable paths.
- Retained exact OSC 8 metadata and added bounded URL plus file/line/column recognition for completed and running block output.
- Added selection-safe Cmd+Hover/Cmd+Click activation and target-specific Open/Copy actions in the existing block context menu; relative paths resolve from the command block's recorded CWD.
- Added Remote Edit Phase A over the existing SFTP service: private temporary copies, binary/size policy, external-editor launch, stable-save watching, remote fingerprint conflict protection and duplicate-session focus.
- Kept Workspaces free of file-drop handlers and retained SFTP drops only on the visible SSH remote-directory surface.
- Explicitly deferred the native editor Phase B and Windows/PowerShell/WSL product track.

## 0.3.18 — unified Workspaces/SSH side panel and SFTP drop isolation (2026-07-31)

- Replaced the separate Project Workspace modal and SSH-only drawer with one persistent side panel containing explicit Workspaces and SSH section tabs.
- Changed the top-bar trigger to a neutral sidebar glyph and moved the lightning identity to the SSH section; `Cmd+Shift+S` now toggles the generic panel while `Cmd+Shift+N` opens and focuses Workspaces for compatibility.
- Added sidebar-native Project Workspace search, explicit open/create, existing-tab focus, authoritative config editing and local-registry Forget semantics that never delete `.nexus/workspace.toml`.
- Prevented forgetting an actively open workspace and retained the trust dialog as the explicit execution-security boundary.
- Added file-backed SSH host editing that starts from the existing model and preserves authentication, tags, proxy, remote and UI fields not exposed by the compact form.
- Added external file drag-and-drop only to the visible SFTP directory target, with section revalidation, bounded file count, folder rejection and transfer-queue reporting; the Workspaces section has no drop behavior.
- Added regression contracts for the unified panel, modal removal, local-only workspace forget, file-backed host edit and scoped SFTP drop.

## 0.3.17 — file-backed SSH inventory and Project Workspace foundation (2026-07-31)

- Replaced SQLite-owned SSH host definitions with one `*.host.toml` file per host under a user-owned Infrastructure Workspace; runtime SQLite now retains usage/migration metadata only.
- Added atomic file writes, recursive folder discovery, merge-conflict/path-traversal rejection, bounded external-edit refresh and one-time non-destructive migration from the legacy host database.
- Moved SSH credential references into device-local workspace bindings so synchronized host files contain no credential or keychain reference.
- Added the `nexus-project-workspace` crate with `.nexus/workspace.toml`, stable IDs, a rebuildable local registry, execution-digest trust, bounded environment expansion/unset semantics and passive direnv/mise/asdf detection.
- Added trusted and restricted workspace session planning; executable startup waits for a verified prompt and uses the normal submitted-command/block lifecycle instead of hidden `eval` or synthetic key input.
- Scoped history records and Ctrl+R searches by stable project workspace ID, excluding bootstrap commands by default.
- Added a unified `Cmd+Shift+N` launcher for registered Project Workspaces and SSH hosts, plus source examples and regression tests for workspace trust, environment isolation, credential locality and history scoping.

## 0.3.16 — crash-safe transcript selection, stable local bootstrap and actionable tab colors (2026-07-31)

- Reproduced the cross-block selection crash from `backtrace15.txt` and replaced the eager disjoint-range subtraction with an explicit checked intersection before converting global transcript offsets to line-local offsets.
- Added regression coverage for selections entirely before and after a rendered line, partial overlaps, and the original unsigned-underflow path.
- Kept the native composer visible while local startup scripts transiently enter inline or alternate-screen modes; only a verified native prompt or the bounded classic fallback now completes bootstrap.
- Latched bootstrap readiness after the first accepted user command so real inline/alternate-screen applications are not hidden by startup protection.
- Rendered the tab color submenu as an independent top-level overlay instead of an absolutely positioned child outside the main menu hitbox.
- Applied tab colors on mouse-down with propagation stopped, retained the model-backed checkmark on reopen, and displayed the current swatch in the parent Color row.
- Removed the two compiler warnings reported with the crash log: the unused block-render window parameter and the dead path-state visual helper.

## 0.3.15 — exact transcript drag, non-blank local bootstrap and applied tab colors (2026-07-31)

- Rebased the UI fixes on `archive_v14.zip`, retaining its GPUI gradient/import and lockfile corrections.
- Replaced whole-block drag state with one UTF-8-safe transcript byte range so selection continues through command and output text across block boundaries.
- Routed pane-level Ctrl/Cmd+A, Ctrl/Cmd+C and the block context action to the same exact transcript clipboard payload.
- Kept the native composer authoritative during the bounded local-shell handshake, suppressed local startup cards and delayed classic fallback until a fresh post-grace snapshot.
- Switched tab context-menu identity from a mutable index to stable `TabId`, fixed the outside-dismiss layer so submenu clicks reach color options, and retained the selected color marker when reopening the menu.
- Extended long directory titles to a 32-character right tail, right-aligned them beneath the existing edge fade and kept tab controls overlaid.

## 0.3.14 — continuous transcript selection, stable bootstrap and compact tabs (2026-07-31)

- Replaced block-ID range selection with one UTF-8-safe logical transcript range, enabling exact mouse drag selection across completed blocks and exact clipboard extraction.
- Routed Ctrl/Cmd+A and Ctrl/Cmd+C through the pane transcript, including virtualized blocks, and added the same exact-copy operation to the block context menu.
- Kept the lightweight native composer visible through the bounded local shell handshake, deferred startup output until a stable state and preserved drafts submitted before prompt readiness.
- Rebuilt the tab strip around equal adaptive widths, minimum-width horizontal scrolling, directory-only titles, right-tail truncation and edge fades beneath overlaid status controls.
- Added a secondary-click tab menu with Close plus a hover Color submenu, seven theme-compatible swatches and in-process color preservation for duplicate/reopened tabs.
- Reused the workspace-pinned `unicode-width` crate and added regression tests for UTF-8/wide-cell mapping, cross-block selection membership and local bootstrap state transitions.

## 0.3.13 — instant session bootstrap and transcript clipboard routing (2026-07-31)

- Rendered a lightweight native composer immediately for new local tabs while PTY and shell startup continue on the existing background bootstrap thread.
- Added explicit spawning, attaching, waiting, ready, and failed phases with an animated startup indicator instead of a blank classic-terminal frame.
- Deferred Tree-sitter composer enhancement until a verified native prompt, preserving draft text, cursor position, focus, and Bash/Zsh-common highlighting.
- Reused immutable zsh/bash wrapper files across local sessions with race-safe `std::sync::OnceLock`, removing duplicate temporary-directory writes from repeated tab creation.
- Added structured startup timing for profile resolution, PTY open, shell spawn, runtime attachment, and the first projection snapshot.
- Strengthened pane-owned select-all/copy routing across focused `Input` and `TextView` descendants and retained the right-click transcript-copy path.
- Re-audited the GPUI/terminal dependency family; no dependency was added or upgraded without native compatibility gates.

## 0.3.12 — GPUI action routing, composer baseline and transcript copy (2026-07-31)

- Fixed the GPUI 0.2.2 compile failures reported for untyped mouse events and the unavailable `items_stretch()` helper.
- Captured `gpui-component` input actions so Tab/Right suggestions, prompt history and Ctrl+R navigation are not swallowed by the focused CodeEditor.
- Centered the intrinsic editor line box inside the composer field so typed text, placeholder, caret and paint-only ghost share one vertical contract.
- Pinned shell syntax highlighting to the built-in dark Bash Tree-sitter palette without adding a parser or executing shell code.
- Routed Select All and Copy through the pane transcript while preserving exact native selection inside an individual completed block.
- Audited the stable GPUI/terminal dependency family and retained the compatible pinned versions rather than mixing `alacritty_terminal` core revisions.

## 0.3.11 — shell-aware composer and stable block execution (2026-07-30)

- Enabled the bundled Bash Tree-sitter CodeEditor mode for conservative Bash/Zsh syntax highlighting without changing command ownership or execution.
- Aligned inline ghost text by shaping the actual draft with the configured terminal font and gave the native editor the complete available width.
- Stabilized prompt Up/Down and end-of-line Right Arrow routing across GPUI key spellings.
- Kept ordinary local commands in the block timeline while they run; direct PTY capture is now an explicit action, while SSH and alternate-screen applications retain full capture.
- Anchored follow-tail behavior to the tracked scroll surface's actual bottom.
- Added transcript select-all/copy routing, stronger selected-range feedback and persistent soft red tinting for completed nonzero exits.
- Added regression tests for key aliases and failed-exit classification.

## 0.3.8 — composer routing, inverted history and anchored menus (2026-07-30)

- Captured plain Enter before the AutoGrow input so Enter submits while Shift+Enter remains the explicit newline action; retained a precise IME/platform recovery path.
- Unified outer composer, editor surface, prompt marker, native input and overlay offsets under one bounded one-to-six-row height calculation.
- Routed Up/Down between multiline caret movement, ordinary history and Ctrl+R only at logical-line boundaries.
- Rendered Ctrl+R history newest-at-bottom directly above the composer while preserving cyclic selection, stable rank semantics and selected-row visibility.
- Restored conservative command-state coloring and expanded ghost fallback to the bounded in-memory Nexus history cache; Tab resolves picker/ghost/completion before native indentation.
- Kept the last successful Git branch/dirty chips visible during refresh to remove focus-triggered width pulses.
- Recomputed block-menu side, height and viewport clamping from the pointer and actual action count.
- Expanded the fullscreen recovery control and retained Escape/standard macOS fullscreen exit paths without drawing fake traffic lights.

## 0.3.7 — prompt state machine, zsh bootstrap and small-screen geometry (2026-07-30)

- Reduced the default macOS window to 960×600 with a 640×420 minimum and added an in-app fullscreen exit control while retaining OS-owned traffic lights and edge resize.
- Replaced the padded code-editor composer with a one-to-six-row AutoGrow input so draft text, border, scrolling and muted suggestion share one surface.
- Routed plain Enter through `SubmitPrompt`, retained Shift+Enter for a newline, and made Tab/Right/Alt+Right resolve suggestion/completion before native fallback movement.
- Reworked Ctrl+R to filter through the main composer, restore the original draft on second Ctrl+R/Escape/Ctrl+C/Ctrl+Z, and retain cyclic visible picker navigation.
- Added bounded `.zsh_history`/Bash history prefetch for ordinary Up/Down navigation and normalized recalled multiline events to a single-line draft.
- Made Git refresh use the session launch CWD before OSC 7, and fixed the zsh bootstrap so the temporary `ZDOTDIR` cannot suppress user `.zprofile`/`.zshrc`, plugins or HISTFILE.
- Clamped a shared right-click/three-dot block menu to the live viewport and closed it on Escape, action or outside click; completed block text remains natively selectable.
- Kept executable discovery asynchronous/cache-based and documented the pinned input component's AutoGrow diagnostic-underline limitation.

## 0.3.6 — input, picker, pointer menu and launch-context corrections (2026-07-30)

- Reduced the idle composer to one row and unified its one-to-six-row height with overlay positioning.
- Added an explicit Shift+Enter secondary-enter binding for multiline drafts.
- Bound Escape inside the focused native overlay query and preserved original-draft restoration.
- Kept the selected Ctrl+R row visible with fixed row geometry and added a final-row regression test.
- Extended Up/Down prompt history from current blocks into the bounded in-memory history cache while preserving multiline cursor ownership.
- Rendered bounded inline ghost text and made Right/Alt+Right fall back to native cursor/word movement when no suggestion is accepted.
- Prevented right-click from starting text selection, focused the target block and anchored its context menu beside the pointer.
- Anchored `just dev` shell startup to the repository through `NEXUS_INITIAL_CWD`, while retaining explicit configuration precedence.

## 0.3.5 — fullscreen recovery, stable pickers and multiline composer (2026-07-30)

- Returned macOS traffic-light placement entirely to the native titlebar and added `Ctrl+Cmd+F` as an explicit fullscreen exit path.
- Kept Ctrl+R selection inside a bounded visible window while preserving cyclic Up/Down navigation.
- Made Git context retry transient failures and distinguish an actual missing `.git` directory from Git-service failure.
- Moved block menus to a pane-level overlay so opening the three-dot menu no longer shifts blocks or lets block borders paint over the menu; right-click now has an independent origin.
- Made completed command/output text natively selectable by mouse and `Cmd+C`, with an explicit opt-in styled renderer for ANSI/IP colors.
- Added a one-to-six-row growing composer with bounded internal scrolling and dynamic overlay positioning.
- Restricted Up/Down command history to single-line drafts so multiline cursor movement remains editor-owned.
- Added a current-pane fallback ghost suggestion and retained typed Tab completion when no suggestion can be accepted.
- Audited the command dictionary path: executable discovery remains asynchronous and cached, with no per-keystroke `man` or shell process.

## 0.3.4 — native macOS window, history navigation, Git correction and selectable blocks (2026-07-30)

- Restored the native transparent macOS titlebar so the real traffic-light controls, edge resize, minimize and zoom remain OS-owned while the custom tab strip stays visually integrated.
- Reduced the centered default window to 1180×720 and the minimum to 760×480 for smaller displays.
- Made Ctrl+R selection visible, scroll-aware and cyclic; expanded read-only bash/zsh history discovery and preserved intentional multiline zsh events.
- Added shell-style Up/Down navigation over current-session commands with draft restoration.
- Fixed local OSC 7 hostnames being misclassified as remote, which had disabled local Git context; added stable Git executable discovery.
- Moved block actions above the composer, corrected command/status width allocation and added right-click access to the same menu.
- Added an explicit selectable plain-text block mode for mouse selection and Cmd+C without replacing the styled high-performance renderer.
- Made ghost suggestions visible as a muted inline Tab hint and retained typed Tab completion when no current ghost exists.
- Added a visible multiline-command badge and warning so an embedded newline cannot masquerade as visual wrapping.
- Moved PATH executable catalog construction off the startup path and kept completion providers cache-based rather than invoking `man` or the shell per keystroke.

## 0.3.3 — bottom-anchored blocks, SFTP navigation and Git/path feedback (2026-07-29)

- Anchored short block histories above the bottom composer while preserving normal scrolling for long timelines.
- Rebuilt the remote SFTP browser as a nested host-aware surface with middle path ellipsis, Back/Forward/Up/Refresh controls, bounded navigation history, stale-response protection, file sizes and explicit downloads.
- Fixed Git refresh retry/CWD generation behavior, added a visible detecting state, raised the background timeout budget and added a safe GUI-launch PATH fallback.
- Added exact-range existing-path diagnostics in the native command editor without executing shell expansion.
- Made each tab a single hover group so its close control is hidden at rest and appears inside the tab; expanded the plus target to the full bar height.
- Documented and statically guarded the existing authoritative `gpui-terminal`/`alacritty_terminal` core; `vte` remains semantic projection only.
- Added regression tests for middle ellipsis, byte-size rendering, UTF-8 path ranges and Git status summaries.

## 0.3.2 — bottom composer, native history sheet and SSH lifecycle hardening (2026-07-29)

- Made the workspace, pane and native timeline explicitly own the full available height; the block list consumes remaining space and the composer is non-shrinking at the bottom edge.
- Applied the configured terminal monospace family and size to the global `gpui-component` mono theme so the native command editor and picker query no longer fall back to proportional UI typography.
- Reworked history/completion/file results into a compact bottom-anchored sheet above the composer while preserving native draft ownership and insert-without-execution semantics.
- Marked Classic SSH panes ready immediately in direct terminal capture mode instead of waiting for a local shell-integration timeout.
- Added deterministic askpass broker shutdown, prompt-wait cancellation and socket cleanup to prevent worker/socket leaks across failed or repeated SSH connection attempts.
- Added regression coverage for immediate history acceptance, Classic SSH startup mode and askpass teardown.
- Restored `just dev` as an alias of the normal application run recipe used by the existing workflow.

## 0.3.1 — current-3/current-4 runtime correction (2026-07-29)

- Fixed full-height pane ownership so the native composer is pinned to the bottom of the window.
- Compacted the composer and reduced its editor height while retaining multiline input.
- Replaced the unreliable `SF Mono` default with validated `Menlo` and added terminal padding.
- Fixed Enter acceptance in history/completion/file overlays.
- Moved OpenSSH control and askpass sockets to short private `/tmp` paths with explicit length validation.
- Reduced OpenSSH master readiness process churn and added visible Disconnect actions in both the SSH Manager and active managed-SSH capture header.
- Made Ctrl+C delivery explicit in terminal capture without prematurely completing nested SSH blocks.
- Set `EscapeChar=none` for Nexus-managed SSH channels so disconnect is an explicit application action.

## 0.3.0 — corrective UI/SSH reliability pass (2026-07-29)

- Moved the SSH Manager to the right and converted the timeline to Warp-like block cards.
- Structured startup output and applied the configured monospace font across terminal content.
- Added click-to-refocus for interactive/SSH capture while preserving bounded PTY queues.
- Added typed `PreparedCommand` validation, warnings, block diagnostics, signal/desync metadata, and a configurable submit watchdog.
- Enabled unwind-based release panic isolation and added pane-local projection/SSH worker crash events.
- Hardened the OpenSSH master/client path, immediate bounded stderr draining, executable discovery, non-default port propagation, and per-host failure diagnostics.

## 0.3.0 — source implementation

- Completed the bounded PTY/session control architecture and command-submit watchdog.
- Added trusted OSC 633 integration identity and shell catalog projection.
- Added per-pane ergonomics controller, typed completion broker and shared picker model.
- Added SQLite/WAL/FTS5 history, redaction, incognito mode and scoped clearing.
- Added history, filesystem and completion overlays; ghost suggestions; syntax/path/Git intelligence.
- Added tab isolation, metadata, reorder, duplicate, pin and recently-closed recovery.
- Added inline capture header, block search/copy variants, visual-history clearing and interruption.
- Added preview-before-write shell integration, uninstall support and live validated settings.
- Added accessibility roles, documentation, fuzz/stress fixtures and release validation assets.

## 0.1.0 — baseline alpha

- Initial GPUI UI, PTY runtime, semantic projection, native composer and block timeline.

## 0.3.35 — explicit skill launcher and host mini-GUI (2026-08-02)

- Made `/skill ` the only automatic package-picker trigger; Escape closes the picker and Enter inserts the selected package name without executing it.
- Added manifest-declared positional arguments, type/default validation, argument-count badges, Lua `arg`/`host.context.arguments()` delivery and bare trigger aliases.
- Added a host-owned mini-app launch surface with manifest customization, native file/folder selection, drag-and-drop, a scrollable path list, mixed scalar/path argument binding and an explicit Run action.
- Added optional bounded mini-app completion blocks through `[skills].emit_completion_block`, including a fallback completion message for output-free actions.
- Kept agent skills visible but excluded them from the Luau GUI action until Agent Runtime activation is implemented.
- Restored the single-owner terminal scroll layout with a shrinking flex spacer so short block histories remain anchored above the composer.

## 0.3.118 — 2026-08-14

- Live terminal output переведён на один authoritative `alacritty_terminal::Term`; hidden `TerminalView` mirror и running transcript framebuffer удалены из session/UI hot path.
- Добавлен bounded latest-wins terminal wakeup + единый ~60 Hz presentation gate; удалены 2 ms settle и shrink-only live rewrite quarantine.
- Завершение блока теперь один раз freeze/materialize текущий terminal range в immutable history output.
- Добавлен deterministic Warp-compatible fallback policy и минимальный font pack contract: Hack Nerd Font 4 faces, Noto Color Emoji, Noto Sans Symbols 2.
- Добавлены Rich coherence/glyph fixtures, revision/damage/wakeup/batch telemetry и iteration-118 dependency-free validator.
- Native macOS compile/performance acceptance остаётся обязательным до SUCCESS.
