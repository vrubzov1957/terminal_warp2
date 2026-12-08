use crate::capture::{CaptureFormat, render};
use crate::context::Context;
use crate::error::Result;
use crate::target::{Catalog, Selection};
use serde_json::json;

pub fn run(
    context: &Context,
    format: CaptureFormat,
    trim: bool,
    selection: &Selection,
) -> Result<i32> {
    let client = context.connect()?;
    let catalog = Catalog::load(&client)?;
    let pane = catalog.resolve_one(selection)?;
    let capture = client.capture_pane(&pane.pane_key)?;
    let rendered = render(&capture, format, trim);
    if context.json {
        context.write_json(&json!({
            "pane_key": pane.pane_key,
            "format": format_name(format),
            "text": rendered,
        }))?;
    } else {
        context.write_text(&rendered)?;
    }
    Ok(0)
}

const fn format_name(format: CaptureFormat) -> &'static str {
    match format {
        CaptureFormat::Text => "text",
        CaptureFormat::Html => "html",
        CaptureFormat::Vt => "vt",
    }
}
