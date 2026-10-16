#!/usr/bin/env python3
"""Apply Nexus' narrow semantic-range seam to gpui-component 0.5.1.

The patch is intentionally source-based and idempotent. It operates on a repo-local
copy of the exact crates.io source; it never mutates Cargo's global registry cache.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import sys

PATCH_MARKER = "NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1"


def replace_once(text: str, old: str, new: str, label: str) -> str:
    count = text.count(old)
    if count != 1:
        raise RuntimeError(f"{label}: expected exactly one source match, found {count}")
    return text.replace(old, new, 1)


def patch_state(path: Path) -> bool:
    text = path.read_text()
    if PATCH_MARKER in text:
        return False

    text = replace_once(
        text,
        "    EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyBinding,\n",
        "    EventEmitter, FocusHandle, Focusable, HighlightStyle, InteractiveElement as _, IntoElement, KeyBinding,\n",
        "state import HighlightStyle",
    )
    text = replace_once(
        text,
        "    pub(super) inline_completion: InlineCompletion,\n}",
        "    pub(super) inline_completion: InlineCompletion,\n"
        "    /// Presentation-only foreground/style ranges supplied by the host application.\n"
        f"    /// {PATCH_MARKER}\n"
        "    pub(super) custom_highlights: Vec<(Range<usize>, HighlightStyle)>,\n} ",
        "state custom_highlights field",
    )
    # Remove the harmless trailing space introduced above to keep rustfmt output conventional.
    text = text.replace("\n} \n\nimpl EventEmitter<InputEvent>", "\n}\n\nimpl EventEmitter<InputEvent>", 1)
    text = replace_once(
        text,
        "            inline_completion: InlineCompletion::default(),\n        }",
        "            inline_completion: InlineCompletion::default(),\n"
        "            custom_highlights: Vec::new(),\n"
        "        }",
        "state custom_highlights init",
    )

    setter_anchor = """    fn reset_highlighter(&mut self, cx: &mut Context<Self>) {
"""
    setter = """    /// Set presentation-only custom highlight ranges without mutating editor text or interaction state.
    ///
    /// Ranges are UTF-8 byte offsets in the current input buffer. They are clipped to valid
    /// character boundaries and empty ranges are discarded. These highlights are cleared on a
    /// text edit; the host is expected to publish a fresh semantic snapshot for the new buffer.
    pub fn set_custom_highlights(
        &mut self,
        highlights: Vec<(Range<usize>, HighlightStyle)>,
        cx: &mut Context<Self>,
    ) {
        let text_len = self.text.len();
        let mut normalized = highlights
            .into_iter()
            .filter_map(|(range, style)| {
                let start = self
                    .text
                    .clip_offset(range.start.min(text_len), Bias::Left);
                let end = self
                    .text
                    .clip_offset(range.end.min(text_len), Bias::Right);
                (start < end).then_some((start..end, style))
            })
            .collect::<Vec<_>>();
        normalized.sort_by(|(left_range, _), (right_range, _)| {
            left_range
                .start
                .cmp(&right_range.start)
                .then(left_range.end.cmp(&right_range.end))
        });

        if self.custom_highlights == normalized {
            return;
        }

        tracing::debug!(
            target: "nexus::composer_semantics",
            range_count = normalized.len(),
            text_len,
            "gpui input accepted custom semantic highlight ranges"
        );
        for (range, style) in &normalized {
            tracing::debug!(
                target: "nexus::composer_semantics",
                range_start = range.start,
                range_end = range.end,
                color = ?style.color,
                "gpui input accepted semantic highlight range"
            );
        }
        self.custom_highlights = normalized;
        cx.notify();
    }

    /// Number of visible rows derived from the current wrapper and native input mode.
    ///
    /// AutoGrow must shrink as eagerly as it grows. Reading the current wrapped-row count here
    /// prevents host layout from being pinned by a stale cached `rows` value after clearing text.
    pub fn nexus_visual_rows(&self) -> usize {
        if self.mode.is_auto_grow() {
            return self
                .text_wrapper
                .len()
                .max(1)
                .clamp(self.mode.min_rows(), self.mode.max_rows());
        }
        self.mode.rows()
    }

    /// Total wrapped visual rows before the AutoGrow maximum is applied.
    pub fn nexus_wrapped_visual_rows(&self) -> usize {
        self.text_wrapper.len().max(1)
    }

    /// Whether the native editor currently owns a non-empty selection.
    ///
    /// History must not steal Up from selection/caret navigation at the first visual row.
    pub fn nexus_has_selection(&self) -> bool {
        self.selected_range.start != self.selected_range.end
    }

    /// Exact soft-wrapped visual row containing the caret.
    ///
    /// Shell-history routing needs the visual boundary, not the hard-newline line number.
    pub fn nexus_cursor_visual_row(&self) -> usize {
        let wrapped_rows = self.text_wrapper.len().max(1);
        if self.text_wrapper.len() == 0 {
            return 0;
        }
        self.text_wrapper
            .offset_to_display_point(self.cursor().min(self.text.len()))
            .row
            .min(wrapped_rows.saturating_sub(1))
    }

    /// Reconcile AutoGrow rows from the current TextWrapper without replacing editor state.
    ///
    /// This is intentionally idempotent and notifies only when the native visible row count
    /// changes, so shrink-to-one does not add a repaint loop on ordinary edits.
    pub fn nexus_reconcile_auto_grow_rows(&mut self, cx: &mut Context<Self>) {
        let before = self.mode.rows();
        self.mode.update_auto_grow(&self.text_wrapper);
        if self.mode.rows() != before {
            cx.notify();
        }
    }

    /// Update only AutoGrow's maximum visible rows without replacing editor state.
    ///
    /// The host uses this when the window height changes. Keeping the cap inside InputMode makes
    /// gpui-component's own scroll_size/cursor-scroll logic authoritative once content overflows.
    pub fn nexus_set_auto_grow_max_rows(
        &mut self,
        max_rows: usize,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        if let InputMode::AutoGrow {
            rows,
            min_rows,
            max_rows: current_max_rows,
        } = &mut self.mode
        {
            let next_max_rows = max_rows.max(*min_rows).max(1);
            if *current_max_rows != next_max_rows {
                *current_max_rows = next_max_rows;
                *rows = (*rows).clamp(*min_rows, next_max_rows);
                changed = true;
            }
        }
        if changed {
            self.mode.update_auto_grow(&self.text_wrapper);
            cx.notify();
        }
    }

"""
    text = replace_once(text, setter_anchor, setter + setter_anchor, "state custom highlight setter")

    # Clear stale ranges only after a normal edit has passed validation and before downstream
    # highlighter/LSP/completion work. The InputEvent::Change subscriber will republish ranges.
    normal_anchor = """        self.push_history(&old_text, &range, &new_text);
"""
    text = replace_once(
        text,
        normal_anchor,
        "        self.custom_highlights.clear();\n" + normal_anchor,
        "state clear custom highlights on edit",
    )
    ime_anchor = """        if let Some(diagnostics) = self.mode.diagnostics_mut() {
            diagnostics.reset(&self.text)
        }
        self.text_wrapper
            .update(&self.text, &range, &Rope::from(new_text), cx);
"""
    # This exact block occurs in both edit methods; after normal edit was modified above, both still
    # have it. Patch the second occurrence only by splitting around replace_and_mark_text_in_range.
    marker = "    fn replace_and_mark_text_in_range("
    head, sep, tail = text.partition(marker)
    if not sep:
        raise RuntimeError("state IME method anchor not found")
    tail = replace_once(
        tail,
        ime_anchor,
        "        self.custom_highlights.clear();\n" + ime_anchor,
        "state clear custom highlights on IME edit",
    )
    text = head + sep + tail

    path.write_text(text)
    return True


def patch_element(path: Path) -> bool:
    text = path.read_text()
    if PATCH_MARKER in text:
        return False

    old = """        let (highlighter, diagnostics) = match &state.mode {
            InputMode::CodeEditor {
                highlighter,
                diagnostics,
                ..
            } => (highlighter.borrow(), diagnostics),
            _ => return None,
        };
        let highlighter = highlighter.as_ref()?;

        let mut offset = visible_byte_range.start;
        let mut styles = vec![];

        for line in text
            .iter_lines()
            .skip(visible_range.start)
            .take(visible_range.len())
        {
            let line_len = if is_multi_line {
                // +1 for `\\n`
                line.len() + 1
            } else {
                line.len()
            };

            let range = offset..offset + line_len;
            let line_styles = highlighter.styles(&range, &cx.theme().highlight_theme);
            styles = gpui::combine_highlights(styles, line_styles).collect();

            offset = range.end;
        }

        let diagnostic_styles = diagnostics.styles_for_range(&visible_byte_range, cx);
"""
    new = """        // NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1: host semantic foreground ranges are mode
        // independent. In gpui-component 0.5.1 highlight_lines historically returned None for
        // every non-CodeEditor mode; Nexus uses native AutoGrow, so that early return would make
        // correctly classified ranges disappear as soon as multiline AutoGrow was enabled.
        let custom_styles = state
            .custom_highlights
            .iter()
            .filter_map(|(range, style)| {
                let start = range.start.max(visible_byte_range.start);
                let end = range.end.min(visible_byte_range.end);
                (start < end).then_some((start..end, style.clone()))
            })
            .collect::<Vec<_>>();

        // Per-frame renderer logging is TRACE-only. DEBUG remains change-driven in InputState's
        // idempotent setter so diagnostics cannot create typing latency by themselves.
        tracing::trace!(
            target: "nexus::composer_semantic_paint",
            visible_start = visible_byte_range.start,
            visible_end = visible_byte_range.end,
            custom_range_count = custom_styles.len(),
            "gpui input semantic paint pass"
        );
        for (range, style) in &custom_styles {
            tracing::trace!(
                target: "nexus::composer_semantic_paint",
                range_start = range.start,
                range_end = range.end,
                color = ?style.color,
                "gpui input semantic paint range"
            );
        }

        let (highlighter, diagnostics) = match &state.mode {
            InputMode::CodeEditor {
                highlighter,
                diagnostics,
                ..
            } => (highlighter.borrow(), diagnostics),
            // AutoGrow/TextArea have no syntax/diagnostic layer in 0.5.1. The renderer does not
            // treat highlight ranges as independent overlays: when highlight_styles is Some,
            // TextElement builds every TextRun from those range lengths. Returning only sparse
            // semantic islands therefore shortens the shaped line and desynchronizes wrapping,
            // caret hit-testing and scrolling from the real buffer. Fill every neutral gap with a
            // default style so the returned ranges cover the visible byte range exactly once.
            _ => {
                if custom_styles.is_empty() {
                    return None;
                }
                let mut complete_styles = Vec::with_capacity(custom_styles.len() * 2 + 1);
                let mut covered_until = visible_byte_range.start;
                for (range, style) in custom_styles {
                    if covered_until < range.start {
                        complete_styles.push((
                            covered_until..range.start,
                            HighlightStyle::default(),
                        ));
                    }
                    let styled_start = covered_until.max(range.start);
                    if styled_start < range.end {
                        complete_styles.push((styled_start..range.end, style));
                        covered_until = range.end;
                    }
                }
                if covered_until < visible_byte_range.end {
                    complete_styles.push((
                        covered_until..visible_byte_range.end,
                        HighlightStyle::default(),
                    ));
                }
                debug_assert_eq!(
                    complete_styles.iter().map(|(range, _)| range.len()).sum::<usize>(),
                    visible_byte_range.len(),
                    "Nexus AutoGrow semantic TextRuns must cover the complete visible buffer",
                );
                return Some(complete_styles);
            }
        };
        let highlighter = highlighter.as_ref();
        if highlighter.is_none() && custom_styles.is_empty() {
            return None;
        }

        let mut offset = visible_byte_range.start;
        let mut styles = vec![];

        if let Some(highlighter) = highlighter {
            for line in text
                .iter_lines()
                .skip(visible_range.start)
                .take(visible_range.len())
            {
                let line_len = if is_multi_line {
                    // +1 for `\\n`
                    line.len() + 1
                } else {
                    line.len()
                };

                let range = offset..offset + line_len;
                let line_styles = highlighter.styles(&range, &cx.theme().highlight_theme);
                styles = gpui::combine_highlights(styles, line_styles).collect();

                offset = range.end;
            }
        }

        // Custom semantic foreground wins over syntax color, while diagnostics/hover below
        // remain the final presentation layer for CodeEditor mode.
        styles = gpui::combine_highlights(custom_styles, styles).collect();
        let diagnostic_styles = diagnostics.styles_for_range(&visible_byte_range, cx);
"""
    text = replace_once(text, old, new, "element custom highlight merge")
    path.write_text(text)
    return True


def patch_highlighter_deprecated_usize_import(path: Path) -> bool:
    """Drop the deprecated `std::usize` module import from a highlighter file.

    Rust deprecated the `std::usize`/`std::u32`-style numeric modules, so upstream's
    `use std::{..., usize}` makes every `usize::MIN`/`usize::MAX` in the file resolve to the
    deprecated module constants and emits 8 warnings per build. Removing the import line makes
    the same paths resolve to the primitive type's associated constants — a no-op semantically.
    Idempotent: when the line is already absent the file is left untouched.
    """
    text = path.read_text()
    if "\n    usize,\n" not in text:
        return False
    if text.count("\n    usize,\n") != 1:
        raise RuntimeError(f"{path.name}: expected exactly one standalone usize import line")
    path.write_text(text.replace("\n    usize,\n", "\n", 1))
    return True


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("source_root", type=Path)
    args = parser.parse_args()
    root = args.source_root.resolve()

    cargo_toml = root / "Cargo.toml"
    if not cargo_toml.is_file():
        raise RuntimeError(f"missing gpui-component Cargo.toml: {cargo_toml}")
    cargo_text = cargo_toml.read_text()
    if 'name = "gpui-component"' not in cargo_text or 'version = "0.5.1"' not in cargo_text:
        raise RuntimeError("refusing to patch anything except exact gpui-component 0.5.1 source")

    input_roots = [root / "src/input", root / "crates/ui/src/input"]
    input_root = next(
        (candidate for candidate in input_roots if (candidate / "state.rs").is_file() and (candidate / "element.rs").is_file()),
        None,
    )
    if input_root is None:
        raise RuntimeError("gpui-component 0.5.1 input sources not found in crates.io or GitHub layout")
    state = input_root / "state.rs"
    element = input_root / "element.rs"

    state_changed = patch_state(state)
    element_changed = patch_element(element)
    highlighter_roots = [root / "src/highlighter", root / "crates/ui/src/highlighter"]
    highlighter_root = next(
        (candidate for candidate in highlighter_roots if (candidate / "highlighter.rs").is_file()),
        None,
    )
    if highlighter_root is None:
        raise RuntimeError("gpui-component 0.5.1 highlighter sources not found")
    highlighter_files = [
        highlighter_root / "highlighter.rs",
        highlighter_root / "diagnostics.rs",
    ]
    deprecation_changed = [
        path.name for path in highlighter_files if patch_highlighter_deprecated_usize_import(path)
    ]
    print(
        f"[nexus-semantic-input] gpui-component 0.5.1 patch ready "
        f"(state={'patched' if state_changed else 'already'}, "
        f"element={'patched' if element_changed else 'already'}, "
        f"usize-import={'patched' if deprecation_changed else 'already'})"
    )
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as exc:
        print(f"[nexus-semantic-input] error: {exc}", file=sys.stderr)
        raise SystemExit(2)
