#!/usr/bin/env python3
"""Apply Nexus' narrow semantic-range seam to gpui-base 0.7.3.

Up to gpui-component 0.5.1 the composer's `InputState` lived in gpui-component's own
`src/input/{state,element}.rs`. From 0.6 on, the editing engine (and therefore `InputState`, its
`LayoutMode` and the element that paints it) moved to the `gpui-base` crate, which
gpui-component 0.7.3 depends on. The seam follows the state: this patcher targets
`gpui-base-0.7.3/src/input/base/{state,element}.rs`.

What it adds, and why it cannot be done from the host crate:

* `InputBaseState::custom_highlights` plus `set_custom_highlights` — presentation-only foreground
  ranges published by the Nexus composer's semantic classifier. The field lives next to the state
  that owns the text, so the ranges are cleared by the same edit that invalidates them.* `nexus_*` read-only helpers — the composer needs wrapped-row counts, the caret's visual row
  and the current selection to route shell history; those come from `LayoutMode`/`DisplayMap`, which are
  crate-private.
* `nexus_use_unpadded_surface` — the composer lays out its prompt, placeholder and completion
  ghost from one row box, so gpui-component's inner `editor_paddings` (applied to the edited text
  only) would shift the text and its caret away from those siblings.
* An AutoGrow paint path in `TextElement::highlight_lines`. Upstream only returns highlight styles
  for `LayoutMode::CodeEditor`; Nexus composes in native AutoGrow mode, so without this the
  classified ranges would simply not be painted.

The patch is intentionally source-based and idempotent. It operates on a repo-local copy of the
exact crates.io source; it never mutates Cargo's global registry cache.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import sys

PATCH_MARKER = "NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1"
TARGET_VERSION = "0.7.3"


def replace_once(text: str, old: str, new: str, label: str) -> str:
    count = text.count(old)
    if count != 1:
        raise RuntimeError(f"{label}: expected exactly one source match, found {count}")
    return text.replace(old, new, 1)


NEXUS_CARET_SHAPE = f"""/// Caret shape requested by the host composer.
///
/// {PATCH_MARKER}. gpui-base only paints a beam; the host selects block/underline and the element
/// paints it under the text so the glyph at the caret stays readable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NexusCaretShape {{
    #[default]
    Beam,
    Block,
    Underline,
}}

"""

NEXUS_CARET_METHOD = f"""    /// Select the caret shape painted by this input.
    ///
    /// {PATCH_MARKER}. Only the host composer sets this; settings, filters and search fields keep
    /// the default beam.
    pub fn set_nexus_caret_shape(&mut self, shape: NexusCaretShape, cx: &mut Context<Self>) {{
        if self.nexus_caret_shape == shape {{
            return;
        }}
        self.nexus_caret_shape = shape;
        cx.notify();
    }}

"""

NEXUS_METHODS = f"""    /// Set presentation-only custom highlight ranges without mutating editor text or interaction state.
    ///
    /// Ranges are UTF-8 byte offsets in the current input buffer. They are clipped to valid
    /// character boundaries and empty ranges are discarded. These highlights are cleared on a
    /// text edit; the host is expected to publish a fresh semantic snapshot for the new buffer.
    /// {PATCH_MARKER}
    pub fn set_custom_highlights(
        &mut self,
        highlights: Vec<(Range<usize>, HighlightStyle)>,
        cx: &mut Context<Self>,
    ) {{
        let text_len = self.text.len();
        let mut normalized = highlights
            .into_iter()
            .filter_map(|(range, style)| {{
                let start = self
                    .text
                    .clip_offset(range.start.min(text_len), Bias::Left);
                let end = self
                    .text
                    .clip_offset(range.end.min(text_len), Bias::Right);
                (start < end).then_some((start..end, style))
            }})
            .collect::<Vec<_>>();
        normalized.sort_by(|(left_range, _), (right_range, _)| {{
            left_range
                .start
                .cmp(&right_range.start)
                .then(left_range.end.cmp(&right_range.end))
        }});

        if self.custom_highlights == normalized {{
            return;
        }}

        self.custom_highlights = normalized;
        cx.notify();
    }}

    /// Number of visible rows derived from the current wrapper and native layout mode.
    ///
    /// AutoGrow must shrink as eagerly as it grows. Reading the current wrapped-row count here
    /// prevents host layout from being pinned by a stale cached `rows` value after clearing text.
    pub fn nexus_visual_rows(&self) -> usize {{
        if self.mode.is_auto_grow() {{
            return self
                .mode
                .rows()
                .max(1)
                .clamp(self.mode.min_rows(), self.mode.max_rows());
        }}
        self.mode.rows()
    }}

    /// Total wrapped visual rows before the AutoGrow maximum is applied.
    pub fn nexus_wrapped_visual_rows(&self) -> usize {{
        self.display_map.wrap_row_count().max(1)
    }}

    /// Whether the native editor currently owns a non-empty selection.
    ///
    /// History must not steal Up from selection/caret navigation at the first visual row.
    pub fn nexus_has_selection(&self) -> bool {{
        !self.selected_range().is_empty()
    }}

    /// Exact soft-wrapped visual row containing the caret.
    ///
    /// Shell-history routing needs the visual boundary, not the hard-newline line number.
    pub fn nexus_cursor_visual_row(&self) -> usize {{
        let wrapped_rows = self.display_map.wrap_row_count().max(1);
        if self.text.len() == 0 {{
            return 0;
        }}
        self.display_map
            .offset_to_wrap_display_point(self.cursor().min(self.text.len()))
            .row
            .min(wrapped_rows.saturating_sub(1))
    }}

    /// Reconcile AutoGrow rows from the current display map without replacing editor state.
    ///
    /// This is intentionally idempotent and notifies only when the native visible row count
    /// changes, so shrink-to-one does not add a repaint loop on ordinary edits.
    pub fn nexus_reconcile_auto_grow_rows(&mut self, cx: &mut Context<Self>) {{
        let before = self.mode.rows();
        self.mode.update_auto_grow(&self.display_map);
        if self.mode.rows() != before {{
            cx.notify();
        }}
    }}

    /// Update only AutoGrow's maximum visible rows without replacing editor state.
    ///
    /// The host uses this when the window height changes. Keeping the cap inside `LayoutMode`
    /// makes gpui-base's own scroll_size/cursor-scroll logic authoritative once content overflows.
    pub fn nexus_set_auto_grow_max_rows(&mut self, max_rows: usize, cx: &mut Context<Self>) {{
        let mut changed = false;
        if let LayoutMode::AutoGrow {{
            rows,
            min_rows,
            max_rows: current_max_rows,
        }} = &mut self.mode
        {{
            let next_max_rows = max_rows.max(*min_rows).max(1);
            if *current_max_rows != next_max_rows {{
                *current_max_rows = next_max_rows;
                *rows = (*rows).clamp(*min_rows, next_max_rows);
                changed = true;
            }}
        }}
        if changed {{
            self.mode.update_auto_grow(&self.display_map);
            cx.notify();
        }}
    }}

    /// Render this input as an unpadded surface.
    ///
    /// gpui-component frames every multi-line field with its own `Size::input_px`/`input_py`
    /// insets: `Input::render` publishes them to this state as `editor_paddings` on every frame.
    /// The Nexus composer owns its own spacing — prompt column, placeholder, completion ghost and
    /// hit-testing are laid out from one row box — so those insets would shift only the edited
    /// text and its caret, away from every host-painted sibling. After this call the published
    /// padding is a no-op, and paint, caret and hit-testing keep sharing the element's origin.
    pub fn nexus_use_unpadded_surface(&mut self, cx: &mut Context<Self>) {{
        if self.nexus_unpadded_surface {{
            return;
        }}
        self.nexus_unpadded_surface = true;
        if self.editor_paddings != Edges::default() {{
            self.editor_paddings = Edges::default();
            cx.notify();
        }}
    }}

    /// The inner editor padding currently applied; the host asserts the unpadded contract with it.
    pub fn nexus_editor_paddings(&self) -> Edges<Pixels> {{
        self.editor_paddings
    }}

"""


def patch_state(path: Path) -> bool:
    text = path.read_text()
    if PATCH_MARKER in text:
        return False

    text = replace_once(
        text,
        "    EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyBinding,\n",
        "    EventEmitter, FocusHandle, Focusable, HighlightStyle, InteractiveElement as _,\n"
        "    IntoElement, KeyBinding,\n",
        "state import HighlightStyle",
    )
    text = replace_once(
        text,
        "pub struct InputBaseState<M: InputModeKind> {\n",
        NEXUS_CARET_SHAPE + "pub struct InputBaseState<M: InputModeKind> {\n",
        "state caret shape enum",
    )
    text = replace_once(
        text,
        "    /// The start offset of a pressed token, with the document revision and\n"
        "    /// pointer position at the press.\n",
        f"    /// Presentation-only foreground/style ranges supplied by the host application.\n"
        f"    /// {PATCH_MARKER}\n"
        "    pub(super) custom_highlights: Vec<(Range<usize>, HighlightStyle)>,\n"
        f"    /// Host opt-out of the component's inner editor padding.\n"
        f"    /// {PATCH_MARKER}\n"
        "    pub(super) nexus_unpadded_surface: bool,\n"
        f"    /// Host-selected caret shape.\n"
        f"    /// {PATCH_MARKER}\n"
        "    pub(super) nexus_caret_shape: NexusCaretShape,\n"
        "    /// The start offset of a pressed token, with the document revision and\n"
        "    /// pointer position at the press.\n",
        "state custom_highlights field",
    )
    text = replace_once(
        text,
        "            display_map: DisplayMap::new(text_style.font(), window.rem_size(), None),\n",
        "            display_map: DisplayMap::new(text_style.font(), window.rem_size(), None),\n"
        "            custom_highlights: Vec::new(),\n",
        "state custom_highlights init",
    )
    text = replace_once(
        text,
        "            display_map: DisplayMap::new(text_style.font(), window.rem_size(), None),\n"
        "            custom_highlights: Vec::new(),\n",
        "            display_map: DisplayMap::new(text_style.font(), window.rem_size(), None),\n"
        "            custom_highlights: Vec::new(),\n"
        "            nexus_unpadded_surface: false,\n"
        "            nexus_caret_shape: NexusCaretShape::Beam,\n",
        "state nexus_unpadded_surface init",
    )
    # The component republishes its own frame padding on every render; the host opt-out has to
    # outrank it, not race it.
    text = replace_once(
        text,
        """    pub fn set_editor_paddings(&mut self, paddings: Edges<Pixels>) {
        self.editor_paddings = paddings;
    }
""",
        """    pub fn set_editor_paddings(&mut self, paddings: Edges<Pixels>) {
        if self.nexus_unpadded_surface {
            return;
        }
        self.editor_paddings = paddings;
    }
""",
        "state unpadded setter guard",
    )

    cursor_anchor = """    /// Get byte offset of the cursor.
    ///
    /// The offset is the UTF-8 offset.
    pub fn cursor(&self) -> usize {
"""
    text = replace_once(
        text,
        cursor_anchor,
        NEXUS_METHODS + NEXUS_CARET_METHOD + cursor_anchor,
        "state nexus helpers",
    )

    # Clear stale ranges on the same edit that invalidates them, before any downstream
    # highlighter/completion work: the InputEvent::Change subscriber republishes fresh ranges.
    text = replace_once(
        text,
        """        if !self.is_editable() || edits.is_empty() {
            return;
        }

        // Every edit invalidates provider responses for the previous document,
""",
        """        if !self.is_editable() || edits.is_empty() {
            return;
        }

        self.custom_highlights.clear();

        // Every edit invalidates provider responses for the previous document,
""",
        "state clear custom highlights on edit",
    )
    text = replace_once(
        text,
        """        let selection_before = *self.active_selection();

        let starts_composition = self.ime_marked_range.is_none();
""",
        """        let selection_before = *self.active_selection();
        self.custom_highlights.clear();

        let starts_composition = self.ime_marked_range.is_none();
""",
        "state clear custom highlights on IME edit",
    )

    path.write_text(text)
    return True


NEXUS_STYLE_HELPER = f"""/// Complete, ordered presentation ranges for the host's semantic highlights.
///
/// {PATCH_MARKER}. `TextElement` builds one `TextRun` per returned range, so a sparse list would
/// shorten the shaped line and desynchronize wrapping, caret hit-testing and scrolling from the real
/// buffer. This fills every neutral gap with [`HighlightStyle::default`] and clips overlaps, so the
/// result covers `visible_byte_range` exactly once. `None` means "paint the plain text run".
fn nexus_semantic_styles<M: super::kind::InputModeKind>(
    state: &super::state::InputBaseState<M>,
    visible_byte_range: &Range<usize>,
) -> Option<Vec<(Range<usize>, HighlightStyle)>> {{
    if state.custom_highlights.is_empty() || visible_byte_range.is_empty() {{
        return None;
    }}

    let mut complete_styles: Vec<(Range<usize>, HighlightStyle)> =
        Vec::with_capacity(state.custom_highlights.len() * 2 + 1);
    let mut covered_until = visible_byte_range.start;
    for (range, style) in &state.custom_highlights {{
        let start = range.start.max(visible_byte_range.start);
        let end = range.end.min(visible_byte_range.end);
        if start >= end {{
            continue;
        }}
        let start = start.max(covered_until);
        if start >= end {{
            continue;
        }}
        if covered_until < start {{
            complete_styles.push((covered_until..start, HighlightStyle::default()));
        }}
        complete_styles.push((start..end, style.clone()));
        covered_until = end;
    }}
    if covered_until < visible_byte_range.end {{
        complete_styles.push((covered_until..visible_byte_range.end, HighlightStyle::default()));
    }}

    debug_assert_eq!(
        complete_styles.iter().map(|(range, _)| range.len()).sum::<usize>(),
        visible_byte_range.len(),
        "Nexus AutoGrow semantic TextRuns must cover the complete visible buffer",
    );
    (!complete_styles.is_empty()).then_some(complete_styles)
}}

"""


def patch_element(path: Path) -> bool:
    text = path.read_text()
    if PATCH_MARKER in text:
        return False

    # 1. Insert the coverage helper in front of the decoration composer, so both the AutoGrow path
    #    and the CodeEditor path can call it.
    decoration_anchor = "fn compose_decoration_collections<'a>(\n"
    text = replace_once(
        text,
        "use super::{\n    InputBaseState, PrepaintCaretGeometry, RangeDecorationStyle, TextDecoration,\n",
        "use super::state::NexusCaretShape;\n"
        "use super::{\n    InputBaseState, PrepaintCaretGeometry, RangeDecorationStyle, TextDecoration,\n",
        "element caret shape import",
    )
    text = replace_once(text, decoration_anchor, NEXUS_STYLE_HELPER + decoration_anchor,
                        "element semantic helper")

    # 2. Non-CodeEditor modes: upstream returns decorations or nothing. Compose the host's semantic
    #    ranges into a complete run list instead, keeping decoration precedence.
    text = replace_once(
        text,
        """            _ => {
                return (!state.masked)
                    .then(|| {
                        compose_decoration_collections(
                            Vec::new(),
                            state.extras.decoration_layers().into_iter(),
                            visible_byte_range,
                        )
                    })
                    .flatten();
            }
        };
        let Some(highlighter) = highlighter.as_mut() else {
            return (!state.masked)
                .then(|| {
                    compose_decoration_collections(
                        Vec::new(),
                        state.extras.decoration_layers().into_iter(),
                        visible_byte_range,
                    )
                })
                .flatten();
        };
""",
        """            _ => {
                let semantic_styles = nexus_semantic_styles(state, &visible_byte_range);
                return (!state.masked)
                    .then(|| {
                        compose_decoration_collections(
                            semantic_styles.unwrap_or_default(),
                            state.extras.decoration_layers().into_iter(),
                            visible_byte_range,
                        )
                    })
                    .flatten();
            }
        };
        let Some(highlighter) = highlighter.as_mut() else {
            let semantic_styles = nexus_semantic_styles(state, &visible_byte_range);
            return (!state.masked)
                .then(|| {
                    compose_decoration_collections(
                        semantic_styles.unwrap_or_default(),
                        state.extras.decoration_layers().into_iter(),
                        visible_byte_range,
                    )
                })
                .flatten();
        };
""",
        "element autogrow semantic styles",
    )

    text = replace_once(
        text,
        """struct CursorRenderInfo {
    bounds: Bounds<Pixels>,
    is_active: bool,
}""",
        """struct CursorRenderInfo {
    bounds: Bounds<Pixels>,
    is_active: bool,
    /// The single glyph under a block caret, shaped in the editor background colour so a lit block
    /// inverts it like a classic terminal cursor. `None` for beam/underline or an empty cell.
    inverted_glyph: Option<ShapedLine>,
}""",
        "element cursor render info field",
    )
    text = replace_once(
        text,
        """                CursorRenderInfo {
                    bounds,
                    is_active: info.is_active,
                }""",
        """                CursorRenderInfo {
                    bounds,
                    is_active: info.is_active,
                    inverted_glyph: info.inverted_glyph.clone(),
                }""",
        "element cursor render info clone",
    )
    text = replace_once(
        text,
        """        scroll_size: Size<Pixels>,
        _: &mut Window,
        cx: &mut App,
    ) -> (Vec<CursorRenderInfo>, Point<Pixels>, Option<usize>) {""",
        """        scroll_size: Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> (Vec<CursorRenderInfo>, Point<Pixels>, Option<usize>) {""",
        "element layout cursors window",
    )
    text = replace_once(
        text,
        """            cursor_infos.push(CursorRenderInfo {
                bounds: Bounds::new(
""",
        """            let inverted_glyph = (is_active
                && state.nexus_caret_shape == NexusCaretShape::Block)
                .then(|| {
                    let grapheme = state
                        .text
                        .slice(cursor.min(state.text.len())..)
                        .chars()
                        .next()?;
                    if grapheme.is_control() {
                        return None;
                    }
                    let text = grapheme.to_string();
                    let run = TextRun {
                        len: text.len(),
                        font: window.text_style().font(),
                        color: state.editor_style.background,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    Some(window.text_system().shape_line(
                        SharedString::from(text),
                        window.text_style().font_size.to_pixels(window.rem_size()),
                        &[run],
                        None,
                    ))
                })
                .flatten();
            cursor_infos.push(CursorRenderInfo {
                bounds: Bounds::new(
""",
        "element block caret glyph",
    )
    text = replace_once(
        text,
        """                    size(CURSOR_WIDTH, cursor_height),
                ),
                is_active,
            });""",
        """                    size(CURSOR_WIDTH, cursor_height),
                ),
                is_active,
                inverted_glyph,
            });""",
        "element block caret glyph push",
    )

    # 2b. Host-selected caret geometry and the inverted glyph for a block caret. The block and
    #     underline paint after the text, so a lit block covers its cell and then repaints that one
    #     glyph in the editor background colour (classic terminal inversion); underline and beam
    #     never touch the glyph.
    text = replace_once(
        text,
        """        let (focus_handle, show_cursor, disabled, selected_range, editor_style, editor_paddings) = {
            let state = self.state.read(cx);
            (
                state.focus_handle.clone(),
                state.show_cursor(window, cx),
                state.disabled,
                *state.active_selection(),
                state.editor_style.clone(),
                state.editor_paddings,
            )
        };
""",
        """        let (
            focus_handle,
            show_cursor,
            disabled,
            selected_range,
            editor_style,
            editor_paddings,
            caret_shape,
        ) = {
            let state = self.state.read(cx);
            (
                state.focus_handle.clone(),
                state.show_cursor(window, cx),
                state.disabled,
                *state.active_selection(),
                state.editor_style.clone(),
                state.editor_paddings,
                state.nexus_caret_shape,
            )
        };
""",
        "element caret shape state",
    )
    text = replace_once(
        text,
        """        // Paint blinking cursors (shared blink state for all carets)
        if focused && show_cursor {
            for cursor_info in prepaint.cursor_infos_with_scroll() {
                window.paint_quad(fill(cursor_info.bounds, editor_style.caret));
            }
        }
""",
        """        // Paint blinking cursors (shared blink state for all carets); block/underline are host
        // shapes, a lit block also repaints the covered glyph in the editor background colour.
        if focused && show_cursor {
            for cursor_info in prepaint.cursor_infos_with_scroll() {
                let caret = prepaint.last_layout.space_width.max(px(2.));
                match caret_shape {
                    NexusCaretShape::Beam => {
                        window.paint_quad(fill(cursor_info.bounds, editor_style.caret));
                    }
                    NexusCaretShape::Underline => {
                        let bounds = Bounds::new(
                            point(
                                cursor_info.bounds.origin.x,
                                cursor_info.bounds.origin.y + cursor_info.bounds.size.height
                                    - px(2.),
                            ),
                            size(caret, px(2.)),
                        );
                        window.paint_quad(fill(bounds, editor_style.caret));
                    }
                    NexusCaretShape::Block => {
                        let bounds = Bounds::new(
                            cursor_info.bounds.origin,
                            size(caret, cursor_info.bounds.size.height),
                        );
                        window.paint_quad(fill(bounds, editor_style.caret));
                        if let Some(glyph) = cursor_info.inverted_glyph.as_ref() {
                            let top = cursor_info.bounds.origin.y
                                - (prepaint.last_layout.line_height
                                    - cursor_info.bounds.size.height)
                                    / 2.;
                            _ = glyph.paint(
                                point(cursor_info.bounds.origin.x, top),
                                prepaint.last_layout.line_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                }
            }
        }
""",
        "element caret shape paint",
    )

    # 3. CodeEditor: the host's semantic foreground wins over syntax colour, while diagnostics and
    #    hover remain the final presentation layer.
    text = replace_once(
        text,
        """        // Compose tree-sitter, semantic, application, then diagnostic styles.
        styles = gpui::combine_highlights(custom_styles, styles).collect();
""",
        """        // Compose tree-sitter, semantic, application, then diagnostic styles.
        styles = gpui::combine_highlights(custom_styles, styles).collect();
        // NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1: the host's classified ranges win over syntax colour.
        if let Some(semantic_styles) = nexus_semantic_styles(state, &visible_byte_range) {
            styles = gpui::combine_highlights(semantic_styles, styles).collect();
        }
""",
        "element code-editor semantic merge",
    )

    path.write_text(text)
    return True


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("source_root", type=Path)
    args = parser.parse_args()
    root = args.source_root.resolve()

    cargo_toml = root / "Cargo.toml"
    if not cargo_toml.is_file():
        raise RuntimeError(f"missing gpui-base Cargo.toml: {cargo_toml}")
    cargo_text = cargo_toml.read_text()
    if (
        'name = "gpui-base"' not in cargo_text
        or f'version = "{TARGET_VERSION}"' not in cargo_text
    ):
        raise RuntimeError(
            f"refusing to patch anything except exact gpui-base {TARGET_VERSION} source"
        )

    state = root / "src/input/base/state.rs"
    element = root / "src/input/base/element.rs"
    for path in (state, element):
        if not path.is_file():
            raise RuntimeError(f"gpui-base {TARGET_VERSION} input source not found: {path}")

    state_changed = patch_state(state)
    element_changed = patch_element(element)

    print(
        f"[nexus-semantic-input] gpui-base {TARGET_VERSION} patch ready "
        f"(state={'patched' if state_changed else 'already'}, "
        f"element={'patched' if element_changed else 'already'})"
    )
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as exc:
        print(f"[nexus-semantic-input] error: {exc}", file=sys.stderr)
        raise SystemExit(2)
