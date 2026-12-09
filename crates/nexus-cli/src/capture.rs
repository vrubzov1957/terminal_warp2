//! Render a `PaneCapture` without re-parsing terminal escape sequences. The daemon already owns
//! the VT model; the CLI only chooses a presentation format.

use nexus_domain::{StyledLine, TerminalColor, TextStyle};
use nexus_ipc::PaneCapture;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, Eq, PartialEq, clap::ValueEnum)]
pub enum CaptureFormat {
    Text,
    Html,
    Vt,
}

/// Completed blocks carry frozen scrollback; the active block (or the viewport when the shell is
/// idle) carries the current screen. This is the same split the GUI timeline renders.
#[must_use]
pub fn capture_lines(capture: &PaneCapture, trim: bool) -> Vec<StyledLine> {
    let mut lines = Vec::new();
    for block in &capture.snapshot.blocks {
        lines.extend(block.output.iter().cloned());
    }
    if let Some(frame) = capture.active_block.as_ref().or(capture.viewport.as_ref()) {
        lines.extend(frame.lines.iter().cloned());
    }
    if trim {
        while lines
            .last()
            .is_some_and(|line| line.plain_text().trim().is_empty())
        {
            lines.pop();
        }
    }
    lines
}

#[must_use]
pub fn render(capture: &PaneCapture, format: CaptureFormat, trim: bool) -> String {
    let lines = capture_lines(capture, trim);
    match format {
        CaptureFormat::Text => render_text(&lines),
        CaptureFormat::Html => render_html(&lines),
        CaptureFormat::Vt => render_vt(&lines),
    }
}

fn render_text(lines: &[StyledLine]) -> String {
    let mut output = String::new();
    for line in lines {
        output.push_str(&line.plain_text());
        output.push('\n');
    }
    output
}

fn render_html(lines: &[StyledLine]) -> String {
    let mut output = String::from("<pre class=\"nexus-capture\">");
    for line in lines {
        for run in &line.runs {
            let text = escape_html(&run.text);
            let style = style_attribute(&run.style);
            let link_open = run.hyperlink.as_deref().map_or(String::new(), |url| {
                format!("<a href=\"{}\">", escape_html(url))
            });
            let link_close = if run.hyperlink.is_some() { "</a>" } else { "" };
            if style.is_empty() {
                let _ = write!(output, "{link_open}{text}{link_close}");
            } else {
                let _ = write!(
                    output,
                    "<span style=\"{style}\">{link_open}{text}{link_close}</span>"
                );
            }
        }
        output.push('\n');
    }
    output.push_str("</pre>\n");
    output
}

fn render_vt(lines: &[StyledLine]) -> String {
    let mut output = String::new();
    for line in lines {
        for run in &line.runs {
            let codes = sgr_codes(&run.style);
            if codes.is_empty() {
                output.push_str(&run.text);
            } else {
                let _ = write!(output, "\x1b[0;{codes}m{}\x1b[0m", run.text);
            }
        }
        output.push_str("\r\n");
    }
    output
}

fn style_attribute(style: &TextStyle) -> String {
    let mut declarations = Vec::new();
    if let Some(color) = style.foreground_rgb() {
        declarations.push(format!("color:#{:06x}", color.to_hex()));
    }
    if let Some(color) = style.background_rgb() {
        declarations.push(format!("background-color:#{:06x}", color.to_hex()));
    }
    if style.bold {
        declarations.push("font-weight:bold".to_owned());
    }
    if style.italic {
        declarations.push("font-style:italic".to_owned());
    }
    if style.underline {
        declarations.push("text-decoration:underline".to_owned());
    }
    if style.strikethrough {
        declarations.push("text-decoration:line-through".to_owned());
    }
    if style.inverse {
        declarations.push("filter:invert(1)".to_owned());
    }
    declarations.join(";")
}

fn sgr_codes(style: &TextStyle) -> String {
    let mut codes = Vec::new();
    if style.bold {
        codes.push("1".to_owned());
    }
    if style.faint {
        codes.push("2".to_owned());
    }
    if style.italic {
        codes.push("3".to_owned());
    }
    if style.underline {
        codes.push("4".to_owned());
    }
    if style.inverse {
        codes.push("7".to_owned());
    }
    if style.strikethrough {
        codes.push("9".to_owned());
    }
    if let Some(code) = sgr_color(38, style.foreground) {
        codes.push(code);
    }
    if let Some(code) = sgr_color(48, style.background) {
        codes.push(code);
    }
    codes.join(";")
}

/// Preserve the original encoding: palette entries stay `38;5;n` / `48;5;n`, truecolor stays
/// `38;2;r;g;b` / `48;2;r;g;b`. A VT consumer with its own theme should see the same palette
/// index the program emitted.
fn sgr_color(base: u8, color: Option<TerminalColor>) -> Option<String> {
    match color {
        Some(TerminalColor::Indexed { index }) => Some(format!("{base};5;{index}")),
        Some(TerminalColor::Rgb { r, g, b }) => Some(format!("{base};2;{r};{g};{b}")),
        None => None,
    }
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{RgbColor, StyledRun, TerminalColor};
    use nexus_ipc::PaneCapture;
    use std::sync::Arc;

    fn capture_with(lines: Vec<StyledLine>) -> PaneCapture {
        let mut snapshot = nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new());
        snapshot.blocks.clear();
        let frame = nexus_session::TerminalSurfaceFrame {
            revision: 1,
            block_id: None,
            lines: Arc::new(lines),
            columns: 80,
            output_start_line: 0,
            output_total_lines: 1,
            modes: nexus_domain::TerminalModes::default(),
            cursor: nexus_session::TerminalCursorPosition::default(),
            damage: nexus_session::TerminalDamageSnapshot::default(),
            truncated_before: false,
            changed_rows: None,
            parent_revision: 0,
            previous_line_count: 0,
        };
        PaneCapture {
            pane_key: "pane".to_owned(),
            dimensions: nexus_domain::TerminalDimensions::default(),
            viewport: Some(frame.clone()),
            active_block: Some(frame),
            snapshot,
            stats: nexus_session::TerminalGridStats::default(),
        }
    }

    #[test]
    fn plain_text_is_exact() {
        let capture = capture_with(vec![StyledLine {
            runs: vec![StyledRun {
                text: "hello".to_owned(),
                style: TextStyle::default(),
                hyperlink: None,
                cell_widths: Vec::new(),
            }],
            wrapped: false,
        }]);
        assert_eq!(render(&capture, CaptureFormat::Text, false), "hello\n");
    }

    #[test]
    fn html_escapes_and_paints_colors() {
        let capture = capture_with(vec![StyledLine {
            runs: vec![StyledRun {
                text: "<b>".to_owned(),
                style: TextStyle {
                    foreground: Some(TerminalColor::rgb(RgbColor::new(0xff, 0x00, 0x00))),
                    ..TextStyle::default()
                },
                hyperlink: Some("https://example.com?a=1&b=2".to_owned()),
                cell_widths: Vec::new(),
            }],
            wrapped: false,
        }]);
        let html = render(&capture, CaptureFormat::Html, true);
        assert!(html.contains("color:#ff0000"));
        assert!(html.contains("&lt;b&gt;"));
        assert!(html.contains("a=1&amp;b=2"));
    }

    #[test]
    fn vt_keeps_palette_indices_and_truecolor() {
        let capture = capture_with(vec![StyledLine {
            runs: vec![
                StyledRun {
                    text: "indexed".to_owned(),
                    style: TextStyle {
                        foreground: Some(TerminalColor::indexed(196)),
                        ..TextStyle::default()
                    },
                    hyperlink: None,
                    cell_widths: Vec::new(),
                },
                StyledRun {
                    text: "rgb".to_owned(),
                    style: TextStyle {
                        background: Some(TerminalColor::rgb(RgbColor::new(1, 2, 3))),
                        ..TextStyle::default()
                    },
                    hyperlink: None,
                    cell_widths: Vec::new(),
                },
            ],
            wrapped: false,
        }]);
        let vt = render(&capture, CaptureFormat::Vt, false);
        assert!(vt.contains("38;5;196"));
        assert!(vt.contains("48;2;1;2;3"));
    }

    #[test]
    fn vt_uses_sgr_and_crlf() {
        let capture = capture_with(vec![StyledLine {
            runs: vec![StyledRun {
                text: "ok".to_owned(),
                style: TextStyle {
                    bold: true,
                    ..TextStyle::default()
                },
                hyperlink: None,
                cell_widths: Vec::new(),
            }],
            wrapped: false,
        }]);
        let vt = render(&capture, CaptureFormat::Vt, false);
        assert!(vt.contains("\x1b[0;1mok\x1b[0m"));
        assert!(vt.ends_with("\r\n"));
    }
}
