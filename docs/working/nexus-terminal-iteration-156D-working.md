# Working document: iteration 156D — client-resolved terminal colors

> **Document status: IMPLEMENTED — 2026-12-09.**
> Written after 156C-1 and the 157 remote transport. The finding was real: the daemon resolved
> ANSI/256 colors to RGB before they crossed the socket, so the *daemon's* theme, not each
> client's, decided terminal colors. 156D now moves color resolution to the client. 156C-2 (GUI
> layout adoption and `nexus new|run|split`) remains separate and incomplete.

## 1. The finding

The early client/server note was right: do not carry resolved colors from the daemon. The
neutral engine contract already models colors correctly, but the IPC/archive layer flattens them.

| Layer | Current behaviour | Evidence |
|---|---|---|
| Neutral VT contract | `VtColor::{Default, Palette(u8), Rgb}` is intentionally unresolved | `crates/nexus-vt-engine/src/lib.rs:19` |
| Alacritty adapter | `Color::Indexed`/`Named` are resolved through `TerminalPalette::ansi` to `RgbColor` | `crates/nexus-session/src/terminal_surface.rs:2157` |
| Ghostty adapter | A palette style is resolved to RGB before it reaches the neutral adapter | `crates/nexus-vt-ghostty/src/lib.rs:1302` |
| Ghostty surface | `rgb()` only accepts `VtColor::Rgb`; a `Palette` never reaches `TextStyle` | `crates/nexus-session/src/ghostty_surface.rs:1000` |
| Transcript parser | SGR 30–37/90–97 and 38;5 resolve to RGB at parse time | `crates/nexus-terminal/src/transcript.rs:555` |
| Domain style | `TextStyle.foreground/background: Option<RgbColor>` | `crates/nexus-domain/src/style.rs:80` |
| Theme source | `TerminalPalette` reads the *process-global* `active_theme()` | `crates/nexus-domain/src/style.rs:39`, `theme.rs:343` |

Consequences:

- A remote daemon uses its own account's theme (usually the default). The GUI's dark/light choice
  does not affect ANSI output from that daemon.
- Two clients attached to one daemon cannot show different themes for the same pane.
- Switching the GUI theme does not recolor existing daemon frames until the daemon changes theme or
  the pane is re-rendered from a theme-aware source.
- Archived/completed output freezes the palette that was active when it was parsed.
- A truecolor/semantic sixel-style design cannot reuse the same path cleanly.

The 41 Rex themes already shipped in `assets/themes/nexus-themes.json` each carry 16 ANSI colors
(`terminal.ansi`), so the client has everything it needs to resolve indices. The extended 256-color
theme palette is not shipped yet.

## 2. User direction (2026-12-09)

No forced compatibility with old clients is required. We do not need to keep a dual RGB+index wire
or parallel `foreground`/`foreground_index` fields just so a hypothetical old peer still works.
The clean model may replace the old one directly.

Old *archives* are data, not clients, and the user accepts a **manual local migration** as the
priority. There will be no in-app migrator and no runtime legacy-style read shim on the new path.
A one-off migration script rewrites `open-sessions.json` and the SQLite output store on this
machine before the new build first opens them. If the archive is disposable, deleting it is also
acceptable; the product must not silently drop history, so an unmigrated store fails with a clear
"run the migration" message instead of loading half the colors wrong.

## 3. Target model

```rust
// nexus-domain
pub enum TerminalColor {
    /// SGR 30–37/90–97, 40–47/100–107, 38;5/48;5 (0–255).
    Indexed { index: u8 },
    /// SGR 38;2 / 48;2.
    Rgb { r: u8, g: u8, b: u8 },
}

pub struct TextStyle {
    /// None = the terminal default foreground/background.
    pub foreground: Option<TerminalColor>,
    pub background: Option<TerminalColor>,
    // bold/faint/italic/underline/inverse/strikethrough unchanged
}
```

- `0..=15` resolves through the client's active theme `ansi[16]`.
- `16..=255` resolves through the xterm 256 algorithm for now. A later theme field can replace it
  with Rex's extended palette without changing the wire type.
- `Rgb` is always truecolor and theme-independent.
- Resolution happens in the GUI renderer (`nexus-ui`), at paint time, against `active_theme()`.
- The daemon keeps its engine's internal resolved colors for its own rendering, but never puts
  them into `TextStyle` unless the source really was truecolor.

Serialized form (compact, tagged):

```json
{"kind":"indexed","index":1}
{"kind":"rgb","r":233,"g":86,"b":120}
```

New serialization emits only the tagged shape. The migration script converts the old
`{"r":233,"g":86,"b":120}` object to `{"kind":"rgb","r":233,"g":86,"b":120}`; it does not keep a
dual representation or a runtime fallback. No dual fields.

## 4. Stages

| Stage | Work | Exit gate |
|---|---|---|
| D0 | Reproduce the leak and inventory every producer/consumer of `TextStyle.foreground/background` and `TerminalPalette`. | ✅ Complete call-site list; the compile-time type change below surfaced every remaining site. |
| D1 | `TerminalColor` in `nexus-domain`: enum, `resolve`, tagged serde, `TextStyle.foreground/background` changed, `foreground_rgb`/`background_rgb`, `indexed_color`. Tests for 0–15, 16–255 and truecolor. No legacy variant. | ✅ `crates/nexus-domain/src/style.rs`; 93 domain tests pass. |
| D2 | Alacritty maps `Color::Spec` → `Rgb`, `Color::Indexed`/`Named` → `Indexed`; transcript emits `Indexed` for 30–37/90–97/38;5 and `Rgb` for 38;2; no automatic brightening. | ✅ `terminal_surface.rs`, `transcript.rs`; adapter/transcript tests assert indices. |
| D3 | Ghostty returns `VtColor::Palette(index)` and maps it through `ghostty_surface`; parity compares color references. | ✅ `nexus-vt-ghostty` + `ghostty_surface.rs`; the C API's `palette` tag exposes the index, so no limitation is needed. |
| D4 | UI resolves `TerminalColor` at paint through `theme::terminal_color`; all pane render sites use it; the scene cache mixes in the active theme key. | ✅ `crates/nexus-ui/src/pane.rs`, `theme.rs`. |
| D5 | Protocol 4; output codec `nexus-binary-deflate/2` with a color tag; unmigrated stores refused with a hint; one-off migration tool. | ✅ `PROTOCOL_VERSION = 4`, codec v2, `tools/migrate-terminal-colors` + `scripts/migrate-terminal-colors`. |
| D6 | Tests and evidence: domain serde, adapters, transcript, both engines, migration fixture, workspace gates. | ✅ 877 tests / 77 suites; see §10. |
| D7 | Docs: ADR-0054, roadmap, working doc/report/checker. | ✅ ADR and 156D report added; checker clean. |

## 5. Archive migration (manual, local)

No in-app migrator. The priority is a one-off local operation with a backup, not a compatibility
layer that every future launch carries.

Two stores contain old colors:

1. **`open-sessions.json`** — the GUI topology embeds `ProjectionSnapshot` → `StyledLine` →
   `StyledRun.style.foreground/background` as `{"r":..,"g":..,"b":..}` objects. Rewrite each one to
   `{"kind":"rgb","r":..,"g":..,"b":..}`. The Rust migration tool parses the JSON tree and
   rewrites only objects that are exactly `{r,g,b}` with integer channels; tagged objects are
   untouched.
2. **Output store SQLite** — each chunk body is `nexus-binary-deflate/1`: a 1-byte present flag and
   three RGB bytes per color. Codec 2 replaces that with a tag (`0` none, `1` indexed + `u8`,
   `2` RGB + three bytes). Migration decodes every chunk, rewrites the color records, re-encodes,
   recomputes the stored CRC, and updates the encoding string to `/2`. The tool lives in
   `tools/migrate-terminal-colors` and reuses `nexus-output-store::{decode_legacy_v1, encode}` so
   the format stays single-sourced. `scripts/migrate-terminal-colors` is the user-facing wrapper.

Rules:

- Back up both files (or copy the data directory) before running the script.
- Run the migration **before** the new build opens the stores. If it is skipped, the app reports
  "this archive uses the old color encoding; run `scripts/migrate-terminal-colors`" and refuses to
  load it rather than showing partially wrong colors.
- If saved history is not needed, deleting the output store / `open-sessions.json` is an accepted
  alternative; document it in the release notes.
- The script is not shipped as a daemon command or an automatic startup step. It is a developer/
  user operation on the local machine, matching the priority stated on 2026-12-09.

## 6. Scope decisions

- **Do not port the extended 256-color theme palette in 156D.** The wire type supports it; the
  shipped themes only define 16 ANSI colors. Extended palette and contrast correction are a later
  theme-quality iteration.
- **Do not add "force theme palette for text" or contrast correction here.** Rex has both; they
  change nearest-color mapping, not the storage model. Record them as follow-ups.
- **Do not change the layout work.** 156C-1's `WorkspaceLayout` has no color fields; 156D is
  orthogonal to 156C-2's GUI adapter.
- **Keep `TerminalPalette` as the resolver**, but call it from the client at paint time. The daemon
  may still use it for Ghostty's internal palette/theme reapply; that is engine state, not IPC.
- **One protocol bump, not two.** If 156C-2 and 156D ship together, bump 3 → 4 once and rebuild the
  helpers. If 156C-2 ships first, it can carry 3; 156D then carries 4.

## 7. Risks

| Risk | Handling |
|---|---|
| Ghostty's API exposes only RGB for some style tags | Verify in D0/D3. If an index is unavailable, mark Ghostty as truecolor for that source and keep alacritty exact; never guess a theme index from RGB. |
| Old archive colors look different after migration | The script maps old RGB to `Rgb`, preserving exact appearance; test it on a copied schema-4 archive and an output-store fixture. Back up before running; unmigrated data is refused, not guessed. |
| Theme switch leaves stale glyph colors | Resolution is per paint and the scene cache mixes the active theme key into each row signature, so a switch rebuilds cached rows. |
| 256-color output changes between xterm and a future extended palette | 156D pins 16–255 to xterm; extended palette is an explicit later theme option. |
| UI has ~30 `foreground` call sites; a missed one keeps daemon colors | D0 inventory plus a compile-time type change (no `.map(domain_color)` on `RgbColor` anymore) forces every site to choose a resolver. |
| Bold/dim double-brightening | Preserve SGR semantics; indices 0–7 stay normal, 8–15 stay bright, no implicit swap. Covered by adapter tests. |

## 8. Effort and order

- **Effort: 2–3 focused days** now that old-client compatibility is dropped. D1/D2 are mechanical;
  D3 is the only unknown (Ghostty API); D4 is the visual gate.
- Recommended order: 156D before 156C-2's GUI adapter if remote/theme correctness is the priority;
  otherwise 156C-2 first and 156D immediately after. Both touch `pane.rs` but different concerns.
- 156D is not folded into 156C: it changes the frame/archive color contract, while 156C changes
  layout ownership. Separate reports and gates keep both reviewable.

## 9. Acceptance checklist

- [x] The same pane shown by two clients with different themes renders ANSI 1 as each client's
      theme red. (`TerminalColor::resolve` + `theme::terminal_color`; domain test maps 0–15 through
      the active theme.)
- [x] A remote daemon with its own theme does not tint the GUI's ANSI output. (The daemon serializes
      indices; only the client resolves them.)
- [x] A GUI theme switch recolors live and archived ANSI text without restarting the daemon.
      (Resolution is per paint and the scene signature includes the active theme key.)
- [x] Truecolor output is identical under every theme. (`TerminalColor::Rgb` is absolute.)
- [x] 16-color, 256-color and truecolor frames round-trip through the daemon. (Domain, alacritty,
      transcript, Ghostty and output-codec tests.)
- [x] `scripts/migrate-terminal-colors` rewrites a copied schema-4 archive and output store; the new
      build restores the same colors; an unmigrated store is refused with the migration hint.
- [x] Both VT engines pass the parity corpus with color references, not resolved RGB.
- [x] Protocol 3 peers are rejected with a clear message after the bump to 4.

## 10. Verification (2026-12-09)

| Check | Result |
|---|---|
| `cargo test --workspace` | 878 passed / 77 suites / 0 failed |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo fmt --all -- --check` | clean |
| Domain color model | tagged serde; old untagged RGB rejected; 0–15 theme, 16–255 xterm, truecolor tests |
| Alacritty adapter | SGR 31 → `Indexed(1)`; SGR 44 → `Indexed(4)`; truecolor stays RGB |
| Transcript parser | SGR 31/94/38;5/38;2 keep indices and truecolor |
| Ghostty parity | palette 196/244 stay `VtColor::Palette`, not resolved RGB |
| Output codec | v2 round-trips indexed + truecolor; v1 decodes only through `decode_legacy_v1` |
| Migration fixture (real local copy) | 2 524 `nexus-binary-deflate/1` chunks → `/2`; SQLite `integrity_check` ok; backup written |
| Migration JSON | old `{r,g,b}` objects are detected and rewritten; tagged objects untouched; real local `open-sessions.json` had no old objects (already default-compacted) |
| Protocol-4 remote helper | built 6.9 MB x86_64 musl (`00b31af5…`), installed on `root@203.0.113.10`; `-S nexus-remote status` reports `protocol: 4`; remote pane detach/reattach e2e passed |
| Unmigrated store | `OutputStore::open` disables the store with a message naming `scripts/migrate-terminal-colors`; topology load returns `LegacyColorEncoding` |
| Theme registry | 41/41 Rex themes ported; 0 ANSI mismatches; 3 local legacy extras (`nexus-eva-dim`, `horizon`, `horizon-bright`) |
| Visual theme switch (`scripts/visual-test.sh` with `printf` 16/256/truecolor) | Horizon run: background `#1C1E26`, ANSI 1 `#E95678`; Legacy run: background `#2A3B4D`, ANSI 1 `#D97D8B`; xterm 196 `#FF0000` and truecolor `#0CC85A` unchanged in both. This is the paint-time repaint gate. |
