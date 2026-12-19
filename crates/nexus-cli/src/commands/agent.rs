//! `nexus agent report` — push agent state into a pane's projection snapshot.
//!
//! Agent plugins and hooks call this; it is fail-open from their side. The daemon forwards the
//! status to the pane's projection worker, so the same snapshot field and lifecycle as `OSC
//! 7501` reports from the PTY are used.

use crate::context::Context;
use crate::error::{CliError, Result};
use crate::target::{Catalog, Selection};
use clap::ValueEnum;
use nexus_domain::{AgentState, AgentStatus};
use serde_json::json;

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum ReportState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
    Clear,
}

impl ReportState {
    const fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Done => "done",
            Self::Blocked => "blocked",
            Self::Error => "error",
            Self::Clear => "clear",
        }
    }

    fn agent_state(self) -> Option<AgentState> {
        match self {
            Self::Idle => Some(AgentState::Idle),
            Self::Working => Some(AgentState::Working),
            Self::Done => Some(AgentState::Done),
            Self::Blocked => Some(AgentState::Blocked),
            Self::Error => Some(AgentState::Error),
            Self::Clear => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct ReportOptions {
    pub state: Option<ReportState>,
    pub agent: Option<String>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub kind: Option<String>,
    pub progress: Option<u8>,
    pub session_id: Option<String>,
    pub selection: Selection,
}

pub fn report(context: &Context, options: &ReportOptions) -> Result<i32> {
    let Some(state) = options.state else {
        return Err(CliError::Usage(
            "agent report needs --state (idle, working, done, blocked, error or clear)".to_owned(),
        ));
    };
    let client = context.connect()?;
    let catalog = Catalog::load(&client)?;
    let pane = catalog
        .resolve_one(&options.selection)
        .map_err(|error| match error {
            CliError::Target(message) => CliError::Target(message),
            other => other,
        })?;
    let status = state.agent_state().map(|agent_state| AgentStatus {
        state: agent_state,
        app: clean(options.agent.as_deref(), 64),
        title: clean(options.title.as_deref(), 256),
        message: clean(options.message.as_deref(), 512),
        kind: clean(options.kind.as_deref(), 32),
        progress: options.progress.map(|value| value.min(100)),
        session_id: clean(options.session_id.as_deref(), 128),
    });
    client.report_agent_status(&pane.pane_key, status)?;
    if context.json {
        context.write_json(&json!({
            "reported": true,
            "pane_key": pane.pane_key,
            "state": state.name(),
        }))?;
    } else {
        context.write_text(&format!(
            "reported {} for {}\n",
            state.name(),
            pane.pane_key
        ))?;
    }
    Ok(0)
}

fn clean(value: Option<&str>, limit: usize) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() {
        None
    } else {
        Some(
            value
                .chars()
                .filter(|character| !character.is_control())
                .take(limit)
                .collect(),
        )
    }
}
