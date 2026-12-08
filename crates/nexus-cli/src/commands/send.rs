use crate::context::Context;
use crate::error::{CliError, Result};
use crate::keymap;
use crate::target::{Catalog, Selection};
use serde_json::json;
use std::io::Read;

pub fn run(
    context: &Context,
    text: Option<&str>,
    stdin: bool,
    submit: bool,
    selection: &Selection,
) -> Result<i32> {
    if text.is_some() && stdin {
        return Err(CliError::Usage(
            "pass either TEXT or --stdin, not both".to_owned(),
        ));
    }
    let payload = if stdin {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|error| CliError::Command(format!("cannot read stdin: {error}")))?;
        buffer
    } else if let Some(text) = text {
        text.to_owned()
    } else {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|error| CliError::Command(format!("cannot read stdin: {error}")))?;
        buffer
    };

    let client = context.connect()?;
    let catalog = Catalog::load(&client)?;
    let pane = catalog.resolve_one(selection)?;

    if submit {
        let command = payload.trim_end_matches(['\r', '\n']).to_owned();
        if command.is_empty() {
            return Err(CliError::Usage(
                "refusing to submit an empty command".to_owned(),
            ));
        }
        let block_id = client.submit(&pane.pane_key, &command)?;
        if context.json {
            context.write_json(&json!({
                "pane_key": pane.pane_key,
                "submitted": true,
                "block_id": block_id.to_string(),
                "command": command,
            }))?;
        }
        return Ok(0);
    }

    let bytes = payload.into_bytes();
    let count = bytes.len();
    client.write_raw(&pane.pane_key, bytes)?;
    if context.json {
        context.write_json(&json!({
            "pane_key": pane.pane_key,
            "submitted": false,
            "bytes": count,
        }))?;
    }
    Ok(0)
}

pub fn send_keys(context: &Context, keys: &[String], selection: &Selection) -> Result<i32> {
    let bytes = keymap::encode_keys(keys)?;
    let client = context.connect()?;
    let catalog = Catalog::load(&client)?;
    let pane = catalog.resolve_one(selection)?;
    client.write_raw(&pane.pane_key, bytes)?;
    if context.json {
        context.write_json(&json!({
            "pane_key": pane.pane_key,
            "keys": keys,
        }))?;
    }
    Ok(0)
}
