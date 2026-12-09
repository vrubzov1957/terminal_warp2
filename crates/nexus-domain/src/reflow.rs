//! Width-aware re-wrapping of frozen terminal block output.
//!
//! Completed blocks freeze one [`StyledLine`] per physical terminal row together with the
//! grid width they were captured at ([`crate::BlockRecord::output_terminal_columns`]). Real
//! terminals — and Warp — re-wrap that history when the window is resized: rows chained by
//! the wrap flag join back into their logical line and re-wrap at the new width. This module
//! implements that transform as a pure function over the frozen rows.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

use crate::style::{StyledLine, StyledRun};

/// One grapheme cluster of a merged logical unit, with its terminal cell footprint.
struct ClusterSpan {
    /// Index into the merged run list, so emitted rows can slice runs back out.
    run: usize,
    start: usize,
    end: usize,
    /// Authoritative terminal columns occupied by this cluster.
    cells: usize,
    /// Offset into the owning run's `cell_widths` where this cluster's entries begin.
    entry_start: usize,
    /// How many authoritative `cell_widths` entries this cluster consumed (zero once a run
    /// ran out of metadata and fell back to emulator accounting).
    entry_count: usize,
}

/// Re-wrap frozen physical terminal rows to `target_columns`, the way Warp reflows finished
/// blocks on window resize.
///
/// Rows chained by [`StyledLine::wrapped`] are joined into their logical line and greedily
/// re-wrapped at `target_columns` using per-cluster terminal cell widths
/// ([`StyledRun::cell_widths`], falling back to emulator accounting for synthetic
/// metadata-less runs). Styles and hyperlinks survive the new wrap boundaries; adjacent
/// same-style runs are merged while joining. A cluster never splits across rows, matching
/// the emulator's own wrap contract.
///
/// Returns `None` when no row would change — the common case for short prompt-sized output
/// and for widening windows whose history holds no wrapped chains — so callers can skip
/// publishing new state entirely. The scan allocates nothing.
#[must_use]
pub fn reflow_styled_lines(lines: &[StyledLine], target_columns: u16) -> Option<Vec<StyledLine>> {
    let target = usize::from(target_columns.max(1));
    if reflow_is_noop(lines, target) {
        return None;
    }
    let mut output = Vec::with_capacity(lines.len());
    for unit in logical_unit_ranges(lines) {
        let rows = &lines[unit];
        let joins_wrapped_rows = rows.iter().any(|row| row.wrapped);
        if !joins_wrapped_rows && unit_cell_width(rows) <= target {
            // Already laid out correctly for the target: keep the rows verbatim, wrap flags
            // included (they are all `false` by the unit construction above).
            output.extend(rows.iter().cloned());
            continue;
        }
        wrap_unit_into(&mut output, rows, target);
    }
    Some(output)
}

/// Cheap allocation-free check that every row already matches `target`: no row chains into
/// its successor and no logical line exceeds the target width.
fn reflow_is_noop(lines: &[StyledLine], target: usize) -> bool {
    // A wrapped row forces a rebuild regardless of widths (widening must merge it).
    if lines.iter().any(|line| line.wrapped) {
        return false;
    }
    lines.iter().all(|line| line_cell_width(line) <= target)
}

/// Total terminal columns a unit occupies when its rows are joined end-to-end.
fn unit_cell_width(rows: &[StyledLine]) -> usize {
    rows.iter()
        .flat_map(|row| row.runs.iter())
        .map(run_cell_width)
        .sum()
}

/// Terminal columns a single row occupies.
fn line_cell_width(line: &StyledLine) -> usize {
    line.runs.iter().map(run_cell_width).sum()
}

/// Terminal columns one run occupies. Grid-backed runs carry one `cell_widths` entry per
/// cell, so the sum needs no segmentation; synthetic runs fall back to per-cluster
/// emulator accounting.
fn run_cell_width(run: &StyledRun) -> usize {
    if run.cell_widths.is_empty() {
        run.text
            .graphemes(true)
            .map(terminal_grapheme_cell_width)
            .sum()
    } else {
        run.cell_widths
            .iter()
            .map(|entry| usize::from(*entry))
            .sum()
    }
}

/// Ranges of rows forming one logical line: a maximal run of rows chained by the wrap flag.
/// A trailing chain whose final row still claims continuation stays one unit; its rebuilt
/// rows end un-wrapped because the captured content genuinely stops there.
fn logical_unit_ranges(lines: &[StyledLine]) -> Vec<std::ops::Range<usize>> {
    let mut units = Vec::new();
    let mut start = 0usize;
    for (index, line) in lines.iter().enumerate() {
        if !line.wrapped {
            units.push(start..index.saturating_add(1));
            start = index.saturating_add(1);
        }
    }
    if start < lines.len() {
        units.push(start..lines.len());
    }
    units
}

/// Wrap one logical unit into physical rows of at most `target` columns, appending them to
/// `output`. Every produced row except the last chains into its successor.
fn wrap_unit_into(output: &mut Vec<StyledLine>, rows: &[StyledLine], target: usize) {
    let runs = merged_runs(rows);
    let spans = merged_cluster_spans(&runs);
    let mut row_start = 0usize;
    let mut columns = 0usize;
    for span in &spans {
        if columns > 0 && columns.saturating_add(span.cells) > target {
            emit_row(output, &runs, &spans, row_start..span.start, true);
            row_start = span.start;
            columns = 0;
        }
        columns = columns.saturating_add(span.cells);
    }
    emit_row(
        output,
        &runs,
        &spans,
        row_start..spans.last().map_or(0, |span| span.end),
        false,
    );
}

/// Slice the merged runs to one row's byte range and append it with the requested wrap flag.
fn emit_row(
    output: &mut Vec<StyledLine>,
    runs: &[StyledRun],
    spans: &[ClusterSpan],
    range: std::ops::Range<usize>,
    wrapped: bool,
) {
    output.push(StyledLine {
        runs: slice_runs(runs, spans, range),
        wrapped,
    });
}

/// Concatenate a unit's rows into runs, merging neighbours that share style and hyperlink so
/// re-wrapping cannot fragment styling at old row seams.
fn merged_runs(rows: &[StyledLine]) -> Vec<StyledRun> {
    let mut merged: Vec<StyledRun> = Vec::new();
    for row in rows {
        for run in &row.runs {
            if run.text.is_empty() {
                continue;
            }
            if let Some(last) = merged.last_mut()
                && last.style == run.style
                && last.hyperlink == run.hyperlink
            {
                last.text.push_str(&run.text);
                last.cell_widths.extend_from_slice(&run.cell_widths);
            } else {
                merged.push(StyledRun {
                    text: run.text.clone(),
                    style: run.style,
                    hyperlink: run.hyperlink.clone(),
                    cell_widths: run.cell_widths.clone(),
                });
            }
        }
    }
    merged
}

/// Per-cluster column footprints across all merged runs, aligned with byte offsets into the
/// concatenation. Mirrors the renderer's `styled_run_grapheme_spans` accounting: grid-backed
/// runs store ONE `cell_widths` entry per CELL and a cluster may span several cells (ZWJ
/// sequences), so entries are consumed in per-cluster cell groups; runs without usable
/// metadata fall back to emulator accounting.
fn merged_cluster_spans(runs: &[StyledRun]) -> Vec<ClusterSpan> {
    let mut spans = Vec::new();
    // Offsets are global across the joined unit so row ranges can be cut directly out of
    // the concatenation.
    let mut offset = 0usize;
    for (run_index, run) in runs.iter().enumerate() {
        let mut widths = run.cell_widths.iter().copied();
        let mut authoritative = !run.cell_widths.is_empty();
        let mut entry_start = 0usize;
        for grapheme in run.text.graphemes(true) {
            let end = offset + grapheme.len();
            let cell_group = grapheme
                .chars()
                .filter(|ch| UnicodeWidthChar::width(*ch) != Some(0))
                .count();
            let mut width = 0usize;
            let mut entry_count = 0usize;
            if authoritative {
                for _ in 0..cell_group.max(1) {
                    let Some(entry) = widths.next() else {
                        // Metadata ran out mid-run: the rest of this run falls back to
                        // emulator accounting, exactly like the renderer's own walk.
                        authoritative = false;
                        width = 0;
                        entry_count = 0;
                        break;
                    };
                    width += usize::from(entry);
                    entry_count += 1;
                }
            }
            if !authoritative || width == 0 {
                width = terminal_grapheme_cell_width(grapheme);
                entry_count = 0;
            }
            spans.push(ClusterSpan {
                run: run_index,
                start: offset,
                end,
                cells: width,
                entry_start,
                entry_count,
            });
            entry_start += entry_count;
            offset = end;
        }
    }
    spans
}

/// Fallback footprint replicating the emulator's own accounting: one grid cell per
/// non-zero-width char, zero-width chars attached to their lead cell, minimum one cell.
fn terminal_grapheme_cell_width(grapheme: &str) -> usize {
    grapheme
        .chars()
        .map(|ch| UnicodeWidthChar::width(ch).unwrap_or(0))
        .sum::<usize>()
        .max(1)
}

/// Cut one row out of the merged runs for the byte `range`, preserving style, hyperlink, and
/// the one-entry-per-cell `cell_widths` invariant.
fn slice_runs(
    runs: &[StyledRun],
    spans: &[ClusterSpan],
    range: std::ops::Range<usize>,
) -> Vec<StyledRun> {
    // Cluster offsets are global across the joined unit; translate them back into each
    // run's own coordinates before slicing text and width metadata.
    let mut run_bases = Vec::with_capacity(runs.len());
    let mut base = 0usize;
    for run in runs {
        run_bases.push(base);
        base += run.text.len();
    }
    let mut sliced: Vec<StyledRun> = Vec::new();
    let mut index = 0usize;
    while index < spans.len() {
        let span = &spans[index];
        if span.end <= range.start || span.start >= range.end {
            index += 1;
            continue;
        }
        // Gather the maximal stretch of clusters inside the range that share one run.
        let run_index = span.run;
        let first = index;
        let mut last = index;
        while last + 1 < spans.len()
            && spans[last + 1].run == run_index
            && spans[last + 1].start < range.end
            && spans[last + 1].end > range.start
        {
            last += 1;
        }
        let group = &spans[first..=last];
        let run_base = run_bases[run_index];
        let local_start = group[0].start - run_base;
        let local_end = group[group.len() - 1].end - run_base;
        let text = runs[run_index].text[local_start..local_end].to_owned();
        let fully_authoritative = group.iter().all(|cluster| cluster.entry_count > 0);
        let cell_widths = if fully_authoritative {
            let first_entry = group[0].entry_start;
            let last_entry =
                group[group.len() - 1].entry_start + group[group.len() - 1].entry_count;
            runs[run_index].cell_widths[first_entry..last_entry].to_vec()
        } else {
            // Partially authoritative fragments hand the whole fragment to the renderer's
            // fallback rather than shipping a misleading partial width table.
            Vec::new()
        };
        if let Some(target) = sliced.last_mut()
            && target.style == runs[run_index].style
            && target.hyperlink == runs[run_index].hyperlink
        {
            target.text.push_str(&text);
            target.cell_widths.extend_from_slice(&cell_widths);
        } else {
            sliced.push(StyledRun {
                text,
                style: runs[run_index].style,
                hyperlink: runs[run_index].hyperlink.clone(),
                cell_widths,
            });
        }
        index = last + 1;
    }
    sliced
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{RgbColor, TerminalColor, TextStyle};

    fn run(text: &str) -> StyledRun {
        StyledRun {
            text: text.to_owned(),
            style: TextStyle::default(),
            hyperlink: None,
            cell_widths: vec![1; text.chars().count()],
        }
    }

    fn styled_run(text: &str, style: TextStyle, hyperlink: Option<&str>) -> StyledRun {
        StyledRun {
            text: text.to_owned(),
            style,
            hyperlink: hyperlink.map(str::to_owned),
            cell_widths: vec![1; text.chars().count()],
        }
    }

    fn line(text: &str) -> StyledLine {
        StyledLine {
            runs: vec![run(text)],
            wrapped: false,
        }
    }

    /// A logical line split into `parts` physical rows chained by the wrap flag.
    fn chained(parts: &[&str]) -> Vec<StyledLine> {
        parts
            .iter()
            .enumerate()
            .map(|(index, part)| StyledLine {
                wrapped: index + 1 < parts.len(),
                runs: vec![run(part)],
            })
            .collect()
    }

    fn texts(lines: &[StyledLine]) -> Vec<String> {
        lines.iter().map(StyledLine::plain_text).collect()
    }

    #[test]
    fn unwrapped_rows_within_target_are_a_no_op() {
        let lines = vec![line("short"), line("also fits")];
        assert_eq!(reflow_styled_lines(&lines, 80), None);
        assert_eq!(reflow_styled_lines(&lines, 120), None);
    }

    #[test]
    fn narrowing_splits_unwrapped_overlong_row_into_chained_rows() {
        let lines = vec![line("0123456789012345678901234567890123456789")];
        let Some(reflowed) = reflow_styled_lines(&lines, 12) else {
            panic!("narrowing an overlong row must rebuild it");
        };
        assert!(
            reflowed
                .iter()
                .all(|row| row.plain_text().chars().count() <= 12)
        );
        assert!(
            reflowed[..reflowed.len() - 1].iter().all(|row| row.wrapped),
            "every produced row except the last chains into its successor"
        );
        assert!(!reflowed[reflowed.len() - 1].wrapped);
        let joined: String = reflowed.iter().map(StyledLine::plain_text).collect();
        assert_eq!(joined, "0123456789012345678901234567890123456789");
    }

    #[test]
    fn widening_merges_wrapped_chain_into_one_row() {
        let lines = chained(&["one ", "two ", "three"]);
        let Some(reflowed) = reflow_styled_lines(&lines, 80) else {
            panic!("widening a wrapped chain must merge it");
        };
        assert_eq!(reflowed.len(), 1);
        assert!(!reflowed[0].wrapped);
        assert_eq!(reflowed[0].plain_text(), "one two three");
    }

    #[test]
    fn trailing_wrapped_chain_keeps_last_produced_row_unwrapped() {
        // The captured content stops mid-chain: the final row still claims continuation.
        let lines = vec![
            StyledLine {
                runs: vec![run("aaaa")],
                wrapped: true,
            },
            StyledLine {
                runs: vec![run("bbbb")],
                wrapped: true,
            },
        ];
        let Some(reflowed) = reflow_styled_lines(&lines, 80) else {
            panic!("a truncated chain must still be normalized");
        };
        assert_eq!(texts(&reflowed), ["aaaabbbb".to_owned()]);
        assert!(!reflowed[0].wrapped);
    }

    #[test]
    fn runs_styles_hyperlinks_and_cell_widths_survive_the_wrap_boundary() {
        let accent = TextStyle {
            foreground: Some(TerminalColor::rgb(RgbColor::new(1, 2, 3))),
            bold: true,
            ..TextStyle::default()
        };
        let linked = TextStyle {
            underline: true,
            ..TextStyle::default()
        };
        let lines = vec![StyledLine {
            runs: vec![
                styled_run("plain-", TextStyle::default(), None),
                styled_run("accent", accent, None),
                styled_run("linked", linked, Some("https://example.test")),
            ],
            wrapped: false,
        }];
        let Some(reflowed) = reflow_styled_lines(&lines, 8) else {
            panic!("an overlong styled row must be rebuilt");
        };
        assert!(reflowed.len() > 1);
        let joined_text: String = reflowed.iter().map(StyledLine::plain_text).collect();
        assert_eq!(joined_text, "plain-accentlinked");
        let joined_widths: usize = reflowed
            .iter()
            .flat_map(|row| row.runs.iter())
            .map(|run| {
                run.cell_widths
                    .iter()
                    .map(|entry| usize::from(*entry))
                    .sum::<usize>()
            })
            .sum();
        assert_eq!(joined_widths, 18);
        let hyperlinks: Vec<_> = reflowed
            .iter()
            .flat_map(|row| row.runs.iter().filter_map(|run| run.hyperlink.clone()))
            .collect();
        // The wrap boundary falls inside the linked run, so both fragments carry the link.
        assert_eq!(hyperlinks, ["https://example.test", "https://example.test"]);
        for row in &reflowed {
            for window in row.runs.windows(2) {
                let [left, right] = window else {
                    continue;
                };
                assert!(
                    !(left.style == right.style && left.hyperlink == right.hyperlink),
                    "adjacent same-style runs must be merged"
                );
            }
        }
    }

    #[test]
    fn wide_graphemes_move_whole_to_the_next_row() {
        // One ZWJ emoji cluster whose cell-width metadata spans several entries, so the
        // wrapper must move it to the next row whole instead of splitting mid-cluster.
        let cluster = "\u{1F468}\u{200D}\u{1F4BB}";
        let lines = vec![StyledLine {
            runs: vec![StyledRun {
                text: format!("ab{cluster}c"),
                style: TextStyle::default(),
                hyperlink: None,
                cell_widths: vec![1, 1, 2, 1, 1],
            }],
            wrapped: false,
        }];
        let Some(reflowed) = reflow_styled_lines(&lines, 4) else {
            panic!("the row exceeds the target width");
        };
        assert_eq!(reflowed.len(), 2);
        assert_eq!(reflowed[0].plain_text(), "ab");
        assert_eq!(reflowed[1].plain_text(), format!("{cluster}c"));
        assert_eq!(reflowed[1].runs[0].cell_widths, vec![2, 1, 1]);
    }

    #[test]
    fn blank_rows_outside_chains_are_preserved() {
        let lines = vec![line(""), line("a"), line(""), line("")];
        assert_eq!(reflow_styled_lines(&lines, 80), None);
        let mut mixed = vec![line("")];
        mixed.extend(chained(&["xxxxx", "yyyyy"]));
        mixed.push(line(""));
        let Some(reflowed) = reflow_styled_lines(&mixed, 3) else {
            panic!("the chain exceeds the target width");
        };
        // The chain is ONE logical line "xxxxxyyyyy"; wrapping it at 3 must not respect the
        // old physical row seam.
        assert_eq!(
            texts(&reflowed),
            [
                String::new(),
                "xxx".to_owned(),
                "xxy".to_owned(),
                "yyy".to_owned(),
                "y".to_owned(),
                String::new(),
            ]
        );
    }

    #[test]
    fn plain_text_round_trip_is_stable() {
        let original = vec![line(&"x".repeat(100)), line("tail")];
        let narrowed = reflow_styled_lines(&original, 40).expect("narrowing splits");
        let widened = reflow_styled_lines(&narrowed, 100).expect("widening rebuilds");
        let original_text: Vec<String> = texts(&original);
        assert_eq!(texts(&widened), original_text);
    }

    #[test]
    fn zero_target_columns_returns_none_for_fitting_rows() {
        let lines = vec![line("")];
        assert_eq!(reflow_styled_lines(&lines, 0), None);
    }
}
