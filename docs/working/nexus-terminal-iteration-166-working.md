# Working document: iteration 166 — Rex tab chrome, icon colours, session selector and remote-host routing

> Started 2026-12-12 after iteration 165 landed on `main` (`e9125bf`). Written in English per the
> project documentation rule; the user-facing reply stays in Russian.

## Goal

Bring the horizontal tab strip and the workspace-session selector closer to Rex, replace the
tab-outline colour with an icon tint that reflects connection state, remove the tab-switch pixel
shift, and close two remote-host gaps: hosts opened from a remote-daemon session should be reached
through that session's machine, and the app should tell the user when the system OpenSSH client is
missing or too old.

## Scope and state map

| # | Request | State before 166 | Result in 166 | Evidence |
|---|---|---|---|---|
| 1 | Switching tabs with no custom colour shifts the icon/close by a pixel | selected tab added a border, inactive had none | every tab has a 1 px border with a transparent inactive colour; only the selected colour changes, so the content box is identical | code + visual A/B |
| 2 | Custom colour should tint the tab icon, not the outline; defaults: local + disconnected SSH grey, connected SSH accent; custom colour: local always tinted, disconnected SSH grey, connected SSH tinted | `TabColor::strip()` painted a 1 px outline; `tab_kind_icon` hard-coded SSH accent | `tab_icon_color(tab_color, is_ssh, connected)` pure helper used by horizontal and vertical tabs; no outline colour | unit test `custom_tab_colours_tint_the_icon_not_the_outline` |
| 3 | Close cross is white; Rex is a theme grey | selected cross was near-white | `Palette::muted()` at rest, `foreground` on hover; draft pencil also `muted` | visual capture |
| 4 | Rex-like tabs: rounder corners, less vertical padding, more width, session selector larger with a workspace icon | bordered tray, 30 pt pills with 5 pt margins; 158–286 pt session pill with a terminal glyph | capsule pills on the bare titlebar, 34 pt with 3 pt margins, always-visible backing, no icon chip; compact session pill with a workspace glyph | visual captures |
| 5 | Tab minimum width 64 pt; 100 tabs must not shrink below it; overflow scrolls horizontally; trackpad/Magic Mouse scroll over the tabs; auto-scroll keeps the opened/active tab fully visible, including middle insertion | native scroll container, no wheel handler, slot width could shrink | preferred 192 pt, max 244 pt, hard min 64 pt; custom `SpringValue` offset with wheel handling and animated auto-scroll | visual captures, wheel run |
| 6 | In a remote-daemon session, hosts should connect from the remote machine, not the local one | `AppServices::remote_client` always ran `ssh` locally | `ssh -J <active remote session host>` when opening another daemon host; per-proxy cache key | opt-in e2e through a jump host |
| 7 | Check system OpenSSH, advise install/update in a corner alert on the hosts screen | capability probe existed but was only used when connecting | one async probe when the Hosts screen opens; error toast when missing, warning toast below 8.0 | unit test + host screen check |
| 8 | Session pill and switcher: no backing unless hovered/open, larger picker, workspace glyph, no chevron, compact width, aligned left edge, click toggles closed | pill always drew a backing and a chevron; the picker was anchored to the click point | pill is transparent at rest, compact `(chars*8.2+64).clamp(96,200)`, no chevron; picker is 268 pt with 36 pt rows, anchored to the pill's left edge; overlay stops propagation so a second click closes it | visual captures |
| 9 | Rounder corners: session selector, cmd+p panel, every input field, Settings cards and flat switches | switcher `rounded_xl`, palette `rounded_lg`, theme radius 6, segments 6 pt | switcher/palette/Settings cards `rounded_2xl` (16 pt), capsules for the Settings search and segmented controls, value chips/nav rows 12 pt, component theme radius 10 / large 14 | settings + palette captures |
| 10 | Custom tab icon colours look washed out | six swatches mixed for a 1 px outline | swatches re-mixed with glyph-level chroma; Ocean is visibly blue at 14 pt | `tmp/visual-166-color2` |

## Constraints

- No new library patch. All visual changes use existing GPUI/Taffy properties (`rounded_*`,
  spacing, background, text colour).
- Do not regress iteration 154/162/158 contracts: partial-row clipping, first-row anchoring,
  remote reattach by `pane_key`, Settings window identity by handle id.
- Do not add a second palette or action registry. Tab colour remains the existing `TabColor`.
- Remote proxy routing is transport-only: the daemon protocol, pane identity and `pane_key`
  reattach semantics stay unchanged.
- The OpenSSH check is advisory and once per window/process; it must never block paint or the host
  screen.
- Colours come from `Palette`, not pixel-matched values, so every bundled theme (including the Rex
  import) keeps working.

## Decisions

- **Icon tint is a pure function.** `tab_icon_color(tab_color, is_ssh_host, connected)` keeps the
  colour rule testable and identical for horizontal and vertical tabs. `connected` is derived from
  the live pane status (`Starting`/`Ready`) and `is_dormant`, so remote-daemon tabs and classic SSH
  tabs use one rule.
- **The border is kept, not removed.** The earlier plan was to delete it, but a 1 px border on
  every tab with a transparent inactive colour gives the same content box *and* the faint active
  outline Rex shows. The border is never conditional, so switching tabs cannot move the icon or the
  close cross.
- **The strip container is gone.** Rex draws independent pills on the titlebar, not a bordered
  tray. The scroll wrapper keeps clipping and drag handling but has no background, border or
  padding.
- **One width budget, no double count.** `fixed_width` is traffic lights + session pill + its
  right margin + Hosts + palette + the 8 pt gap floor + caption buttons. `available_width` is the
  whole tab plane (tabs + trailing `+`); `strip_max` subtracts the 38 pt `+` once. The previous
  code subtracted it twice, which left a 38 pt hole between the `+` and the right icons.
- **The `+` trails the active tab, not the corner cluster.** Rex keeps it next to the pills; the
  tab plane simply runs close to the corner controls (8 pt floor).
- **Custom scroll is a spring, not a native scroller.** The offset is a `SpringValue`; the wheel
  handler calls `set_position` for direct manipulation, while `scroll_active_tab_into_view` sets a
  target. `step` integrates the real frame gap in 1/60 s chunks so a slow frame (or the visual
  harness sampling every 600 ms) reaches the same position as a 120 Hz window.
- **The workspace glyph is a local SVG asset.** `workspace.svg` matches the Rex session selector:
  a rounded screen with two short lines above it. It is used by the session pill, the local session
  rows, the `This Mac` heading and the vertical session launcher. Terminal tabs keep `session.svg`.
- **Proxy jump, not a daemon-side SSH service.** When the active session endpoint is
  `RemoteDaemon { host_id }`, opening a different daemon host builds the tunnel with
  `ssh -J <session-host>`, so the second hop originates on the remote machine. This keeps the
  protocol and helper untouched and reuses the system OpenSSH configuration.
- **One advisory OpenSSH probe.** `SshService::capabilities()` already discovers the executable
  and version off the UI thread. The Hosts screen triggers it once; a missing client is an error
  toast, a version below 8.0 is a warning toast. No modal, no retry loop, no new dependency.
- **The switcher is anchored to the pill, not the pointer.** Both the pill click and `Cmd+K` pass
  `traffic_light_inset + 14` as the anchor; the panel subtracts 14, so its left edge equals the
  pill's left edge. The full-window dismiss overlay stops propagation, otherwise the same press
  reached the pill after closing and reopened the picker.
- **Theme radius, not per-field overrides.** `gpui-component` inputs read `theme.radius`, so the
  product theme sets 10 pt (and 14 pt for large surfaces). Custom containers that wrap
  `appearance(false)` inputs use `rounded_xl` explicitly.
- **Segmented controls are capsules.** The Language and Running-command pickers were the only flat
  switches left after the input-radius change; both the tray and the selected segment are
  `rounded_full`, matching Rex. Settings cards use 16 pt, nav rows and value chips 12 pt, and the
  search field is a capsule.
- **Icon swatches carry chroma, not outline values.** The six `TabColor` RGB values were originally
  mixed for a hairline outline. At 14 pt the dark values read as muddy, so they were re-mixed to
  saturated blue, teal, violet, rose, amber and moss. They remain fixed RGB (there are no per-colour
  theme tokens), which is the same contract the outline used.

## Implementation log

| Step | Files | Result |
|---|---|---|
| Working document | `docs/working/nexus-terminal-iteration-166-working.md` | updated with the final decisions |
| Icon colour + no-shift tabs | `crates/nexus-ui/src/workspace.rs` | done |
| Session selector glyph, compact pill, alignment, toggle | `crates/nexus-ui/assets/icons/workspace.svg`, `workspace.rs` | done |
| Tab width budget and animated scroll | `workspace.rs`, `crates/nexus-ui/src/motion.rs` | done |
| Rounder panels and inputs | `workspace.rs`, `crates/nexus-ui/src/theme.rs` | done |
| Remote proxy jump | `crates/nexus-client/src/remote.rs`, `lib.rs`, `crates/nexus-ui/src/services.rs`, `workspace.rs` | done |
| OpenSSH advisory | `crates/nexus-ui/src/workspace.rs` | done |
| Static contracts | `scripts/static-validate.py` | 151 `fn strip` → `fn tint`; 165 outline comment → `fn tab_icon_color` |
| Verification | `scripts/check.sh`, visual harness, package scripts | in progress |

## Verification log

| Time | Command | Result | Notes |
|---|---|---|---|
| 2026-12-12 | `cargo test -p nexus-ui --lib --features lua-config` | 307 passed | includes the tint matrix and tab-width tests |
| 2026-12-12 | `cargo test -p nexus-client --lib` | 20 passed | proxy destination parsing included |
| 2026-12-12 | `NEXUS_REMOTE_PROXY_TEST_ENDPOINT=ssh://root@95.182.114.99 NEXUS_REMOTE_PROXY_TEST_TARGET=ssh://root@127.0.0.2 cargo test -p nexus-client --test remote_ssh remote_pane_reaches_a_host_through_the_ssh_jump` | passed | `127.0.0.2` is only reachable from the jump host's loopback; the pane opened through `ssh -J` and printed its marker |
| 2026-12-12 | `scripts/static-validate.py` | passed | 190270 files |
| 2026-12-12 | visual `tmp/visual-166-many15` | pass | 12 tabs, active tab fully visible, `+` next to the right icons |
| 2026-12-12 | visual `tmp/visual-166-wheel3` | pass | `+500` scrolls to the start, `-500` returns to the end with the active tab visible |
| 2026-12-12 | visual `tmp/visual-166-middle` | pass | middle insertion after clicking an early tab scrolls the new active tab fully into view |
| 2026-12-12 | visual `tmp/visual-166-pill` | pass | compact pill without chevron, switcher toggles closed on a second pill click, rounded 16 pt panel |
| 2026-12-12 | visual `tmp/visual-166-palette3` | pass | rounded inset search field in the command palette |
| 2026-12-12 | visual `tmp/visual-166-polish` | pass | settings search and value fields are visibly rounder |
| 2026-12-12 | visual `tmp/visual-166-settings2` | pass | Settings search capsule, capsule segmented controls, 16 pt cards and 12 pt nav rows |
| 2026-12-12 | visual `tmp/visual-166-color2` | pass | Ocean tab icon is a saturated blue at 14 pt |

## Open questions

- None that block implementation. The exact grey for the close cross follows `Palette::muted()` so
  it tracks every bundled theme instead of a hard-coded value.
