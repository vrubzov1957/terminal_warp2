# Working document: iteration 156D — client-resolved terminal colors

> **Document status: PLANNED — not started.**
> Written 2026-12-09 after 156C-1 and the 157 remote transport. The finding is real: the daemon
> currently resolves ANSI/256 colors to RGB before they cross the socket, so the *daemon's* theme,
> not each client's, decides terminal colors. 156D moves color resolution to the client.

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
    Indexed(u8),
    /// SGR 38;2 / 48;2.
    Rgb(RgbColor),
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
| D0 | Reproduce the leak: same indexed cell under two themes; assert the daemon snapshot currently carries the first theme's RGB. Inventory every producer/consumer of `TextStyle.foreground/background` and every `TerminalPalette` use. | A failing/red test or a measured before/after note; complete call-site list. |
| D1 | `TerminalColor` in `nexus-domain`: enum, resolver (`resolve_fg`/`resolve_bg`), tagged serde, `TextStyle` fields changed. Unit tests for 0–15, 16–255 and truecolor. No legacy variant. | Domain tests pass; no parallel index fields and no legacy serde arm. |
| D2 | Alacritty adapter maps `Color::Spec` → `Rgb`, `Color::Indexed`/`Named` → `Indexed`; transcript ANSI parser emits `Indexed` for 30–37/90–97/38;5, `Rgb` for 38;2; keep bold semantics (no automatic brightening). | Adapter/transcript tests assert indices, not theme RGB. |
| D3 | Ghostty: return `VtColor::Palette(index)` from the palette style tag, map it through `ghostty_surface::text_style`; update the parity corpus to compare color *references* (`Default`/`Palette`/`Rgb`) rather than resolved RGB. Verify the Ghostty C API really exposes the index; if it only exposes RGB, keep the alacritty path exact and record a Ghostty limitation. | Engine parity passes for both engines; ADR-0043 updated where its "resolved RGB" wording is superseded. |
| D4 | UI: resolve `TerminalColor` via `Palette/active_theme()` at paint; replace every `run.style.foreground.map(domain_color)` with a resolver; theme change repaints the pane and re-resolves history and live rows without a daemon round-trip. Selection/cursor colors continue to use theme tokens. | A visual theme switch changes ANSI text in place; light/dark clients show their own colors for one pane. |
| D5 | Wire/archive: bump `PROTOCOL_VERSION` to 4 (a 3 peer cannot decode the new style), bump the output codec to `nexus-binary-deflate/2` with a color tag, and write only the new model. Rebuild/reinstall remote helpers. Add the one-off local migration script described in §5; no in-app migrator. | New archives: 4↔4 works and a 3 peer is rejected clearly. Old local data: the script rewrites both stores; an unmigrated store is detected and refused with an actionable message. |
| D6 | Tests and visual evidence: domain serde, alacritty frame, transcript, both engines, remote daemon with a deliberately different theme, theme toggle on a live pane, 16/256/truecolor, migration fixture. | Evidence in the working doc; no daemon restart needed for a GUI theme switch. |
| D7 | Docs: ADR-0054, CHANGELOG, roadmap, report/checker. | Report checker clean. |

## 5. Archive migration (manual, local)

No in-app migrator. The priority is a one-off local operation with a backup, not a compatibility
layer that every future launch carries.

Two stores contain old colors:

1. **`open-sessions.json`** — the GUI topology embeds `ProjectionSnapshot` → `StyledLine` →
   `StyledRun.style.foreground/background` as `{"r":..,"g":..,"b":..}` objects. Rewrite each one to
   `{"kind":"rgb","r":..,"g":..,"b":..}`. A small Python/jq script with a backup copy is enough.
2. **Output store SQLite** — each chunk body is `nexus-binary-deflate/1`: a 1-byte present flag and
   three RGB bytes per color. Codec 2 replaces that with a tag (`0` none, `1` indexed + `u8`,
   `2` RGB + three bytes). Migration decodes every chunk, rewrites the color records, re-encodes,
   recomputes the stored CRC, and updates the encoding string to `/2`. A Rust one-off tool under
   `scripts/` can reuse `nexus-output-store::codec`; a standalone Python tool would reimplement the
   small format. Prefer the Rust tool so encode/decode stay single-sourced.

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
| Theme switch leaves stale glyph colors | Resolution is per paint, not cached in the model. Invalidate the surface row memo on theme change (already done for Ghostty; extend to alacritty if needed). |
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

- [ ] The same pane shown by two clients with different themes renders ANSI 1 as each client's
      theme red.
- [ ] A remote daemon with its own theme does not tint the GUI's ANSI output.
- [ ] A GUI theme switch recolors live and archived ANSI text without restarting the daemon.
- [ ] Truecolor output is identical under every theme.
- [ ] 16-color, 256-color and truecolor frames round-trip through the daemon.
- [ ] `scripts/migrate-terminal-colors` rewrites a copied schema-4 archive and output store; the new build restores the same colors; an unmigrated store is refused with the migration hint.
- [ ] Both VT engines pass the parity corpus with color references, not resolved RGB.
- [ ] Protocol 3 peers are rejected with a clear message after the bump to 4.
