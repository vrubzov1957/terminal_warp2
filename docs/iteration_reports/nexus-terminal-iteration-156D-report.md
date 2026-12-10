# Iteration 156D report: client-resolved terminal colors

**Project:** Nexus Terminal · **Date:** 2026-12-09 · **Working document:** `docs/working/nexus-terminal-iteration-156D-working.md`

## Status

**SUCCESS**

The daemon now serializes ANSI/256-color cells as unresolved `TerminalColor` references and the
client resolves them through its own theme at paint time. Both VT adapters, the transcript parser,
the IPC protocol and the output archive preserve the distinction between indexed and truecolor.
The 41 Rex themes were already ported and are used as the client palette. Old data is handled by a
one-off local migration tool; the app refuses an unmigrated store instead of guessing colors.

156C-2 is not part of this iteration and remains incomplete: the GUI still does not adopt the
daemon-owned layout and there is no `nexus new|run|split`.

## What was done

1. **Domain color model** — **done**. `TerminalColor::{Indexed { index }, Rgb { r, g, b }}` with
   tagged serde, `resolve`, `indexed_color`, `TextStyle::foreground_rgb/background_rgb`. Old
   untagged `{r,g,b}` is rejected; the migration tool rewrites it. Evidence:
   `crates/nexus-domain/src/style.rs`, domain tests for 0–15, 16–255 and truecolor.
2. **Alacritty adapter** — **done**. `Color::Spec` → `Rgb`; `Color::Indexed`/`Named` → `Indexed`.
   No theme resolution at capture. Evidence: `crates/nexus-session/src/terminal_surface.rs`.
3. **Transcript parser** — **done**. SGR 30–37/90–97 and 38;5 keep palette indices; 38;2 stays
   truecolor; bold semantics are unchanged. Evidence: `crates/nexus-terminal/src/transcript.rs`.
4. **Ghostty adapter** — **done**. The palette style tag returns `VtColor::Palette(index)`; the
   surface maps `Palette`/`Rgb`/`Default` into `TerminalColor` without resolving RGB. The parity
   test now expects palette references. Evidence: `crates/nexus-vt-ghostty/src/lib.rs`,
   `crates/nexus-session/src/ghostty_surface.rs`, `vt_engine.rs`.
5. **UI paint-time resolution** — **done**. `theme::terminal_color` resolves through the active
   theme. Every pane render site uses it; `TerminalColorToken` carries the reference; the scene
   cache signature mixes in the active theme key so a theme switch repaints cached rows. Evidence:
   `crates/nexus-ui/src/pane.rs`, `crates/nexus-ui/src/theme.rs`.
6. **Wire protocol** — **done**. `PROTOCOL_VERSION = 4`; a protocol-3 peer cannot decode the tagged
   style and is rejected by the existing handshake.
7. **Output archive** — **done**. `nexus-binary-deflate/2` adds a color tag (`0` none, `1` indexed
   + `u8`, `2` RGB + three bytes). Runtime reads accept only v2; v1 is reachable only through
   `decode_legacy_v1` for migration. Evidence: `crates/nexus-output-store/src/codec.rs`.
8. **Unmigrated-store refusal** — **done**. `OutputStore::open` disables a legacy store with a
   message naming `scripts/migrate-terminal-colors`; the topology store returns
   `LegacyColorEncoding` with the same hint. Evidence: `nexus-output-store`,
   `crates/nexus-activity/src/lib.rs`.
9. **Local migration tool** — **done**. `tools/migrate-terminal-colors` (wrapped by
   `scripts/migrate-terminal-colors`) backs up both stores, rewrites `open-sessions.json` color
   objects, decodes/re-encodes every v1 chunk, recomputes CRC and updates the encoding. It supports
   `--dry-run`, `--data-dir`, `--topology` and `--store`.
10. **Rex theme coverage** — **verified**. 41/41 Rex themes are already present with 0 ANSI
    mismatches; the three local extras are `nexus-eva-dim`, `horizon` and `horizon-bright`. No
    import was needed.

## Changed and new files

| Path | Type | What changed and why |
|---|---|---|
| `crates/nexus-domain/src/style.rs` | modified | `TerminalColor`, resolver, tagged serde, `TextStyle` fields and tests. |
| `crates/nexus-domain/src/reflow.rs` | modified | Test style uses `TerminalColor`. |
| `crates/nexus-session/src/terminal_surface.rs` | modified | Alacritty cell colors preserve indices. |
| `crates/nexus-session/src/ghostty_surface.rs` | modified | `Palette`/`Rgb`/`Default` → `TerminalColor`. |
| `crates/nexus-session/src/vt_engine.rs` | modified | Domain style → `VtColor` mapping. |
| `crates/nexus-vt-ghostty/src/lib.rs` | modified | Ghostty palette tag returns `VtColor::Palette`. |
| `crates/nexus-terminal/src/transcript.rs` | modified | SGR parser stores indices/truecolor. |
| `crates/nexus-output-store/src/codec.rs` | modified | Codec v2 color tag; v1 decoder for migration. |
| `crates/nexus-output-store/src/lib.rs` | modified | `ENCODING` v2, exports, legacy-store refusal. |
| `crates/nexus-output-store/src/tests.rs` | modified | Fixture uses `TerminalColor`. |
| `crates/nexus-activity/src/lib.rs` | modified | Detect old RGB topology and return a migration hint. |
| `crates/nexus-ui/src/theme.rs` | modified | `terminal_color` resolves at paint time. |
| `crates/nexus-ui/src/pane.rs` | modified | Render sites, token, scene signature and tests use `TerminalColor`. |
| `crates/nexus-cli/src/capture.rs` | modified | HTML resolves via theme; VT emits `38;5`/`48;5`/`38;2`. |
| `crates/nexus-cli/tests/cli_daemon.rs` | modified | Protocol assertion follows `PROTOCOL_VERSION`. |
| `crates/nexus-ipc/src/lib.rs` | modified | `PROTOCOL_VERSION = 4` and the break note. |
| `tools/migrate-terminal-colors/` | new | One-off migration binary with unit tests. |
| `scripts/migrate-terminal-colors` | new | User-facing wrapper around the tool. |
| `Cargo.toml` | modified | Workspace member for the migration tool. |
| `docs/adr/0054-client-resolved-terminal-colors.md` | new | Color ownership, protocol and archive decision. |
| `docs/working/nexus-terminal-iteration-156D-working.md` | modified | Implemented status, stages, migration and evidence. |

## Key decisions

- **The daemon stores references, the client resolves them** — ADR-0054. This is the only model
  that makes one daemon serve clients with different themes and keeps remote output correct.
- **No legacy color variant or dual fields** — ADR-0054. Old clients are not required; a second
  representation would preserve the wrong-daemon tint and complicate every reader.
- **Hard protocol/archive break with a manual migration** — ADR-0054. The user chose a local
  one-off tool (or deleting the archive) over an in-app migrator. An unmigrated store is refused
  with an actionable message rather than loading partially wrong colors.
- **Pin 16–255 to xterm for 156D** — ADR-0054. The wire type already supports an extended palette;
  adding it now would mix a storage change with a theme-quality change.
- **156D stays separate from 156C-2** — ADR-0050/0054. Layout ownership and color ownership are
  independent changes; bundling them would make both harder to review and verify.

## Verification

| Command | Result | Reason or details |
|---|---|---|
| `cargo test --workspace` | passed | 878 tests / 77 suites, 0 failed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | passed | No warnings. |
| `cargo fmt --all -- --check` | passed | Formatting clean. |
| `cargo test -p nexus-domain` | passed | 93 tests; tagged serde, legacy rejection, palette/xterm/truecolor resolution. |
| `cargo test -p nexus-terminal` | passed | 58 tests; SGR indices and truecolor preserved. |
| `cargo test -p nexus-vt-ghostty -p nexus-session` | passed | 73 tests; Ghostty palette references. |
| `cargo test -p nexus-output-store` | passed | Codec v2 round-trip and v1 migration decode. |
| `cargo test -p migrate-terminal-colors` | passed | JSON rewrite and v1→v2 SQLite fixture. |
| Migration dry run on a copied real archive (`scripts/migrate-terminal-colors --dry-run`) | passed | 2 524 v1 chunks detected; topology had no old objects. |
| `scripts/migrate-terminal-colors --topology … --store …` on the copy | passed | All 2 524 chunks rewritten to `/2`; backup written; `PRAGMA integrity_check` → `ok`. |
| Theme registry comparison against `tmp/rex-color-themes.json` | passed | 41/41 Rex themes present, 0 ANSI mismatches, 3 local legacy extras. |
| `scripts/visual-test.sh --action set-theme-horizon` / `set-theme-legacy` with 16/256/truecolor output | passed | Horizon: ANSI 1 `#E95678`; Legacy: ANSI 1 `#D97D8B`; xterm 196 `#FF0000` and truecolor `#0CC85A` unchanged. The pane repainted without a daemon round-trip. |
| `scripts/build-linux-helper.sh` + `nexus server install ssh://root@203.0.113.10` | passed | 6.9 MB `x86_64` musl helper (`00b31af5…`), `protocol: 4`, linger on, remote status reports protocol 4. |
| `NEXUS_REMOTE_TEST_ENDPOINT=ssh://root@203.0.113.10 cargo test -p nexus-client --test remote_ssh` | passed | Remote detach/reattach/capture over a protocol-4 helper. |

## Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 scripts/static-validate.py
python3 "$HOME/.config/opencode/skills/iterative-development/scripts/check_report.py" \
  docs/iteration_reports/nexus-terminal-iteration-156D-report.md
scripts/migrate-terminal-colors --dry-run
scripts/migrate-terminal-colors --topology <copy>/open-sessions.json --store <copy>/output.sqlite3
```

## Not done and limitations

None.

## Notes for the next iteration

- Rebuild and reinstall remote helpers for protocol 4. Only the local protocol-3 test helper was
  exercised during 156C-1; a protocol-4 client needs the new helper.
- The extended 256-color theme palette and Rex-style contrast correction are theme-quality
  follow-ups; 156D pins 16–255 to xterm deliberately.
- 156C-2 GUI layout adoption and `nexus new|run|split` remain the next layout step; 156D is
  orthogonal and does not change them.
- The migration tool was verified on a copy of the real local archive (2 524 chunks). Run it on
  the live stores before opening a protocol-4 build, or delete the archive if history is
  disposable.
