#!/usr/bin/env python3
"""Apply Nexus' narrow semantic composer seam to gpui-base 1.2.0.

Starting with gpui-component 1.2.0 the input engine lives in gpui-base 1.2.0. The upstream
`Textarea`/`Input` state already publishes text decorations (`set_decorations`), so Nexus maps its
semantic highlight ranges onto that public API. This patcher only adds the pieces upstream does
not expose:

* `NexusCaretShape` / `set_nexus_caret_shape` and block/underline caret painting;
* `nexus_use_unpadded_surface` (host opt-out of component editor padding);
* read-only AutoGrow/caret/selection helpers used by the composer layout;
* `set_custom_highlights` kept as a thin alias over `set_decorations` for the host API.

The patch is source-based and idempotent. It operates on a repo-local copy of the exact crates.io
source and never mutates Cargo's global registry cache.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

PATCH_MARKER = "NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1"
TARGET_VERSION = "1.2.0"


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

NEXUS_METHODS = f"""    /// Number of visible rows derived from the current wrapper and native layout mode.
    ///
    /// {PATCH_MARKER}. AutoGrow must shrink as eagerly as it grows. Reading the current wrapped-row count here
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

NEXUS_SET_HIGHLIGHTS = f"""impl<M: InputModeKind<Extras = super::kind::TextareaExtras>> InputBaseState<M> {{
    /// Set presentation-only custom highlight ranges without mutating editor text or interaction state.
    ///
    /// {PATCH_MARKER}. Ranges are UTF-8 byte offsets in the current input buffer. In gpui-base 1.2
    /// this maps onto the upstream text-decoration layer, which follows edits and is cleared with
    /// the text; the host publishes a fresh semantic snapshot after every change.
    pub fn set_custom_highlights(
        &mut self,
        highlights: Vec<(Range<usize>, gpui::HighlightStyle)>,
        cx: &mut Context<Self>,
    ) {{
        let decorations = highlights
            .into_iter()
            .map(|(range, style)| crate::input::TextDecoration::new(range, style))
            .collect();
        self.set_decorations(decorations, cx);
    }}
}}

"""


def patch_state(path: Path) -> bool:
    text = path.read_text()
    if PATCH_MARKER in text:
        return False

    text = replace_once(
        text,
        "pub struct InputBaseState<M: InputModeKind> {\n",
        NEXUS_CARET_SHAPE + "pub struct InputBaseState<M: InputModeKind> {\n",
        "state caret shape enum",
    )
    text = replace_once(
        text,
        "    /// State only this mode needs. See [`InputModeKind::Extras`].\n    pub(crate) extras: M::Extras,\n",
        f"    /// Presentation-only caret shape selected by the host composer.\n"
        f"    /// {PATCH_MARKER}\n"
        "    pub(super) nexus_caret_shape: NexusCaretShape,\n"
        f"    /// Host opt-out of the component's inner editor padding.\n"
        f"    /// {PATCH_MARKER}\n"
        "    pub(super) nexus_unpadded_surface: bool,\n"
        "    /// State only this mode needs. See [`InputModeKind::Extras`].\n    pub(crate) extras: M::Extras,\n",
        "state nexus fields",
    )
    text = replace_once(
        text,
        "            display_map: DisplayMap::new(text_style.font(), window.rem_size(), None),\n",
        "            display_map: DisplayMap::new(text_style.font(), window.rem_size(), None),\n"
        "            nexus_caret_shape: NexusCaretShape::Beam,\n"
        "            nexus_unpadded_surface: false,\n",
        "state nexus init",
    )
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

    tests_anchor = "#[cfg(test)]\nmod tests {\n"
    text = replace_once(
        text,
        tests_anchor,
        NEXUS_SET_HIGHLIGHTS + tests_anchor,
        "state custom highlights alias",
    )

    path.write_text(text)
    return True


def patch_element(path: Path) -> bool:
    text = path.read_text()
    if PATCH_MARKER in text:
        return False

    text = replace_once(
        text,
        "use super::{\n    GutterColumn, InputBaseState, PrepaintCaretGeometry, RangeDecorationStyle, TextDecoration,\n",
        "use super::state::NexusCaretShape;\nuse super::{\n    GutterColumn, InputBaseState, PrepaintCaretGeometry, RangeDecorationStyle, TextDecoration,\n",
        "element NexusCaretShape import",
    )
    text = replace_once(
        text,
        """        let (focus_handle, show_cursor, disabled, editor_style, editor_paddings) = {
            let state = self.state.read(cx);
            (
                state.focus_handle.clone(),
                state.show_cursor(window, cx),
                state.disabled,
                state.editor_style.clone(),
                state.editor_paddings,
            )
        };
""",
        """        let (focus_handle, show_cursor, disabled, editor_style, editor_paddings, caret_shape) = {
            let state = self.state.read(cx);
            (
                state.focus_handle.clone(),
                state.show_cursor(window, cx),
                state.disabled,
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
        """            // Paint blinking cursors (shared blink state for all carets)
            if focused && show_cursor {
                for cursor_info in prepaint.cursor_infos_with_scroll() {
                    window.paint_quad(fill(
                        snap_caret_to_device_pixels(cursor_info.bounds, window.scale_factor()),
                        editor_style.caret,
                    ));
                }
            }
""",
        """            // Paint blinking cursors (shared blink state for all carets); block/underline are
            // host-selected shapes painted after the text so the cursor stays visible.
            // NEXUS_SEMANTIC_INPUT_RANGE_PATCH_V1
            if focused && show_cursor {
                for cursor_info in prepaint.cursor_infos_with_scroll() {
                    let caret_width = prepaint.last_layout.space_width.max(px(2.));
                    let bounds = snap_caret_to_device_pixels(cursor_info.bounds, window.scale_factor());
                    match caret_shape {
                        NexusCaretShape::Beam => {
                            window.paint_quad(fill(bounds, editor_style.caret));
                        }
                        NexusCaretShape::Underline => {
                            let underline = Bounds::new(
                                point(
                                    bounds.origin.x,
                                    bounds.origin.y + bounds.size.height - px(2.),
                                ),
                                size(caret_width, px(2.)),
                            );
                            window.paint_quad(fill(underline, editor_style.caret));
                        }
                        NexusCaretShape::Block => {
                            let block = Bounds::new(
                                bounds.origin,
                                size(caret_width, bounds.size.height),
                            );
                            window.paint_quad(fill(block, editor_style.caret));
                        }
                    }
                }
            }
""",
        "element caret shape paint",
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
