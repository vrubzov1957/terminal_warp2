//! Immutable IDs first, labels second. Resolution never mutates server state; ambiguity is
//! reported before the command reaches the daemon.

use crate::error::{CliError, Result};
use nexus_client::DaemonClient;
use nexus_ipc::{PaneInfo, SessionInfo};
use std::collections::BTreeMap;

pub const SUFFIX_MIN_LEN: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub session: Option<String>,
    pub tab: Option<String>,
    pub pane: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub panes: Vec<PaneInfo>,
    pub sessions: Vec<SessionInfo>,
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // PaneInfo is a wire value; boxing would obscure the API.
pub enum Positional {
    Pane(PaneInfo),
    Session {
        session: SessionInfo,
        panes: Vec<PaneInfo>,
    },
}

impl Catalog {
    pub fn load(client: &DaemonClient) -> Result<Self> {
        let mut panes = client.list_panes()?;
        let mut sessions = client.list_sessions()?;
        panes.sort_by(|left, right| left.pane_key.cmp(&right.pane_key));
        sessions.sort_by(|left, right| left.label.cmp(&right.label));
        Ok(Self { panes, sessions })
    }

    /// Resolve the `-s/-t/-p` triplet to the panes it selects. `-s` groups by the daemon's
    /// workspace session id (falling back to the process session id for panes whose GUI has not
    /// published presentation metadata), `-t` by the tab lineage id, and `-p` by pane key.
    pub fn resolve_panes(&self, selection: &Selection) -> Result<Vec<PaneInfo>> {
        let mut panes = self.panes.clone();
        if let Some(value) = selection.session.as_deref() {
            let session = self.match_session(value)?;
            panes.retain(|pane| {
                pane.meta.workspace_session_id == session.workspace_session_id
                    || pane.process_session_id.to_string() == session.workspace_session_id
            });
        }
        if let Some(value) = selection.tab.as_deref() {
            let tab = match_tab(&panes, value)?;
            panes.retain(|pane| pane.meta.tab_id == tab);
        }
        if let Some(value) = selection.pane.as_deref() {
            return Ok(vec![match_pane(&panes, value)?]);
        }
        Ok(panes)
    }

    /// One pane for commands that type/capture/wait. No flags means "the pane this shell runs in"
    /// (`NEXUS_PANE_KEY`), then "the only pane" as a convenience for single-pane sessions.
    pub fn resolve_one(&self, selection: &Selection) -> Result<PaneInfo> {
        let panes =
            if selection.session.is_none() && selection.tab.is_none() && selection.pane.is_none() {
                if let Some(key) = std::env::var("NEXUS_PANE_KEY")
                    .ok()
                    .filter(|value| !value.is_empty())
                    && let Some(pane) = self.panes.iter().find(|pane| pane.pane_key == key)
                {
                    return Ok(pane.clone());
                }
                if self.panes.len() == 1 {
                    return Ok(self.panes[0].clone());
                }
                return Err(CliError::Target(
                    "no target selected; pass --pane/--tab/--session or run inside a Nexus shell"
                        .to_owned(),
                ));
            } else {
                self.resolve_panes(selection)?
            };
        match panes.as_slice() {
            [] => Err(CliError::Target(
                "the selected target has no live panes".to_owned(),
            )),
            [pane] => Ok(pane.clone()),
            many => Err(CliError::Target(format!(
                "the selected target contains {} panes; narrow it with --tab or --pane",
                many.len()
            ))),
        }
    }

    /// `inspect`/`wait` accept a single positional id or label for either a session or a pane.
    /// Exact pane keys win, then exact session ids, then unique labels/suffixes.
    pub fn resolve_positional(&self, value: &str) -> Result<Positional> {
        if let Some(pane) = self.panes.iter().find(|pane| pane.pane_key == value) {
            return Ok(Positional::Pane(pane.clone()));
        }
        if let Some(session) = self
            .sessions
            .iter()
            .find(|session| session.workspace_session_id == value)
        {
            return Ok(Positional::Session {
                session: session.clone(),
                panes: self.panes_in_session(&session.workspace_session_id),
            });
        }
        let pane_matches = label_matches(&self.panes, value, pane_label);
        match pane_matches.as_slice() {
            [pane] => return Ok(Positional::Pane((*pane).clone())),
            [] => {}
            many => {
                return Err(ambiguous(
                    "pane",
                    value,
                    many.iter()
                        .map(|pane| (&pane.pane_key, pane_label(pane)))
                        .collect(),
                ));
            }
        }
        let session_matches = matching_sessions(&self.sessions, value);
        match session_matches.as_slice() {
            [session] => Ok(Positional::Session {
                session: (*session).clone(),
                panes: self.panes_in_session(&session.workspace_session_id),
            }),
            [] => Err(CliError::Target(format!(
                "nothing matches target {value:?}; run `nexus ls --panes`"
            ))),
            many => Err(ambiguous(
                "session",
                value,
                many.iter()
                    .map(|session| (&session.workspace_session_id, session.label.as_str()))
                    .collect(),
            )),
        }
    }

    fn panes_in_session(&self, session_id: &str) -> Vec<PaneInfo> {
        self.panes
            .iter()
            .filter(|pane| {
                pane.meta.workspace_session_id == session_id
                    || pane.meta.tab_id == session_id
                    || pane.process_session_id.to_string() == session_id
            })
            .cloned()
            .collect()
    }

    fn match_session(&self, value: &str) -> Result<SessionInfo> {
        if let Some(session) = self
            .sessions
            .iter()
            .find(|session| session.workspace_session_id == value)
        {
            return Ok(session.clone());
        }
        let matches = matching_sessions(&self.sessions, value);
        match matches.as_slice() {
            [session] => Ok((*session).clone()),
            [] => Err(CliError::Target(format!(
                "no session matches {value:?}; run `nexus ls`"
            ))),
            many => Err(ambiguous(
                "session",
                value,
                many.iter()
                    .map(|session| (&session.workspace_session_id, session.label.as_str()))
                    .collect(),
            )),
        }
    }
}

/// At least four trailing characters are required, matching the documented contract.
pub fn short_id(id: &str) -> &str {
    let length = id.chars().count();
    if length <= 8 {
        id
    } else {
        let skip = length - 8;
        id.char_indices()
            .nth(skip)
            .map_or(id, |(index, _)| &id[index..])
    }
}

fn pane_label(pane: &PaneInfo) -> &str {
    if !pane.meta.pane_label.trim().is_empty() {
        &pane.meta.pane_label
    } else if let Some(title) = pane.title.as_deref()
        && !title.trim().is_empty()
    {
        title
    } else {
        "shell"
    }
}

fn label_matches<'a>(
    panes: &'a [PaneInfo],
    value: &str,
    label: impl Fn(&'a PaneInfo) -> &'a str,
) -> Vec<&'a PaneInfo> {
    panes
        .iter()
        .filter(|pane| label(pane).eq_ignore_ascii_case(value))
        .collect()
}

fn matching_sessions<'a>(sessions: &'a [SessionInfo], value: &str) -> Vec<&'a SessionInfo> {
    let mut label_matches: Vec<&SessionInfo> = sessions
        .iter()
        .filter(|session| session.label.eq_ignore_ascii_case(value))
        .collect();
    label_matches.sort_by(|left, right| left.workspace_session_id.cmp(&right.workspace_session_id));
    if !label_matches.is_empty() {
        return label_matches;
    }
    let mut matches: Vec<&SessionInfo> = if value.chars().count() >= SUFFIX_MIN_LEN {
        sessions
            .iter()
            .filter(|session| session.workspace_session_id.ends_with(value))
            .collect()
    } else {
        Vec::new()
    };
    if matches.is_empty()
        && let Ok(position) = value.parse::<usize>()
        && position >= 1
        && position <= sessions.len()
    {
        matches.push(&sessions[position - 1]);
    }
    matches.sort_by(|left, right| left.workspace_session_id.cmp(&right.workspace_session_id));
    matches
}

fn match_pane(panes: &[PaneInfo], value: &str) -> Result<PaneInfo> {
    if let Some(pane) = panes.iter().find(|pane| pane.pane_key == value) {
        return Ok(pane.clone());
    }
    let mut matches = label_matches(panes, value, pane_label);
    if matches.is_empty() && value.chars().count() >= SUFFIX_MIN_LEN {
        matches = panes
            .iter()
            .filter(|pane| pane.pane_key.ends_with(value))
            .collect();
    }
    if matches.is_empty()
        && let Ok(position) = value.parse::<usize>()
        && position >= 1
        && position <= panes.len()
    {
        return Ok(panes[position - 1].clone());
    }
    match matches.as_slice() {
        [pane] => Ok((*pane).clone()),
        [] => Err(CliError::Target(format!(
            "no pane matches {value:?}; run `nexus ls --panes`"
        ))),
        many => Err(ambiguous(
            "pane",
            value,
            many.iter()
                .map(|pane| (&pane.pane_key, pane_label(pane)))
                .collect(),
        )),
    }
}

fn match_tab(panes: &[PaneInfo], value: &str) -> Result<String> {
    let mut tabs: BTreeMap<String, String> = BTreeMap::new();
    for pane in panes {
        if pane.meta.tab_id.is_empty() {
            continue;
        }
        let label = if pane.meta.tab_label.trim().is_empty() {
            pane.meta.tab_id.clone()
        } else {
            pane.meta.tab_label.clone()
        };
        tabs.entry(pane.meta.tab_id.clone()).or_insert(label);
    }
    if let Some((id, _)) = tabs.iter().find(|(id, _)| id.as_str() == value) {
        return Ok(id.clone());
    }
    let mut matches: Vec<(&String, &String)> = tabs
        .iter()
        .filter(|(_, label)| label.eq_ignore_ascii_case(value))
        .collect();
    if matches.is_empty() && value.chars().count() >= SUFFIX_MIN_LEN {
        matches = tabs.iter().filter(|(id, _)| id.ends_with(value)).collect();
    }
    if matches.is_empty()
        && let Ok(position) = value.parse::<usize>()
        && position >= 1
        && position <= tabs.len()
    {
        return Ok(tabs.keys().nth(position - 1).cloned().unwrap_or_default());
    }
    match matches.as_slice() {
        [(id, _)] => Ok((*id).clone()),
        [] => Err(CliError::Target(format!(
            "no tab matches {value:?}; run `nexus ls --panes`"
        ))),
        many => Err(ambiguous(
            "tab",
            value,
            many.iter()
                .map(|(id, label)| (*id, label.as_str()))
                .collect(),
        )),
    }
}

fn ambiguous(kind: &str, value: &str, matches: Vec<(&String, &str)>) -> CliError {
    let list = matches
        .into_iter()
        .map(|(id, label)| format!("{label} ({id})"))
        .collect::<Vec<_>>()
        .join(", ");
    CliError::Target(format!(
        "{kind} target {value:?} is ambiguous: {list}; use a full id"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{
        PaneId, PaneKind, SessionId, ShellFamily, ShellRuntime, TerminalDimensions,
    };
    use nexus_ipc::PaneMeta;

    fn pane(key: &str, label: &str, session: &str, tab: &str) -> PaneInfo {
        PaneInfo {
            pane_key: key.to_owned(),
            process_session_id: SessionId::new(),
            process_pane_id: PaneId::new(),
            meta: PaneMeta {
                workspace_session_id: session.to_owned(),
                workspace_session_label: session.to_owned(),
                tab_id: tab.to_owned(),
                tab_label: format!("tab-{tab}"),
                pane_label: label.to_owned(),
            },
            pane_kind: PaneKind::LocalShell,
            cwd: None,
            title: Some(label.to_owned()),
            agent_status: None,
            running_command: None,
            shell_family: ShellFamily::default(),
            shell_runtime: ShellRuntime::Other,
            dimensions: TerminalDimensions::default(),
            alive: true,
            attached_clients: 0,
        }
    }

    fn catalog() -> Catalog {
        Catalog {
            panes: vec![
                pane("pane-aaaaaaaa-1111", "build", "session-one", "tab-a"),
                pane("pane-bbbbbbbb-2222", "logs", "session-one", "tab-b"),
                pane("pane-cccccccc-3333", "shell", "session-two", "tab-c"),
            ],
            sessions: vec![
                SessionInfo {
                    workspace_session_id: "session-one".to_owned(),
                    label: "Main".to_owned(),
                    panes: 2,
                    alive_panes: 2,
                },
                SessionInfo {
                    workspace_session_id: "session-two".to_owned(),
                    label: "Scratch".to_owned(),
                    panes: 1,
                    alive_panes: 1,
                },
            ],
        }
    }

    #[test]
    fn exact_id_then_label_then_suffix() {
        let catalog = catalog();
        assert_eq!(
            catalog
                .resolve_one(&Selection {
                    pane: Some("pane-bbbbbbbb-2222".to_owned()),
                    ..Selection::default()
                })
                .expect("exact")
                .pane_key,
            "pane-bbbbbbbb-2222"
        );
        assert_eq!(
            catalog
                .resolve_one(&Selection {
                    pane: Some("LOGS".to_owned()),
                    ..Selection::default()
                })
                .expect("label")
                .pane_key,
            "pane-bbbbbbbb-2222"
        );
        assert_eq!(
            catalog
                .resolve_one(&Selection {
                    pane: Some("3333".to_owned()),
                    ..Selection::default()
                })
                .expect("suffix")
                .pane_key,
            "pane-cccccccc-3333"
        );
    }

    #[test]
    fn ambiguous_label_changes_nothing() {
        let mut catalog = catalog();
        catalog.panes[1].meta.pane_label = "build".to_owned();
        let error = catalog
            .resolve_one(&Selection {
                pane: Some("build".to_owned()),
                ..Selection::default()
            })
            .expect_err("ambiguous");
        assert!(matches!(error, CliError::Target(_)));
        assert!(error.to_string().contains("ambiguous"));
    }

    #[test]
    fn session_and_tab_narrow_the_set() {
        let catalog = catalog();
        let panes = catalog
            .resolve_panes(&Selection {
                session: Some("MAIN".to_owned()),
                tab: Some("tab-b".to_owned()),
                ..Selection::default()
            })
            .expect("session and tab");
        assert_eq!(panes.len(), 1);
        assert_eq!(panes[0].pane_key, "pane-bbbbbbbb-2222");
    }

    #[test]
    fn positional_prefers_exact_ids() {
        let catalog = catalog();
        assert!(matches!(
            catalog.resolve_positional("session-one").expect("session"),
            Positional::Session { panes, .. } if panes.len() == 2
        ));
        assert!(matches!(
            catalog.resolve_positional("pane-cccccccc-3333").expect("pane"),
            Positional::Pane(pane) if pane.pane_key == "pane-cccccccc-3333"
        ));
    }

    #[test]
    fn short_id_is_a_suffix() {
        assert_eq!(short_id("pane-bbbbbbbb-2222"), "bbb-2222");
        assert_eq!(short_id("short"), "short");
    }
}
