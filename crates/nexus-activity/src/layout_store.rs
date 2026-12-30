//! Daemon-owned layout persistence.
//!
//! The layout file is deliberately separate from `open-sessions.json`: that archive carries pane
//! output, drafts and snapshots for the GUI, while this store carries only the lean session/tab/
//! split model from `nexus-domain::layout`. The first daemon start imports the schema-4 GUI
//! topology once; afterwards the daemon is the only writer.
//!
//! The store is synchronous and atomic. The daemon serialises mutations behind its own mutex, so
//! there is no second writer to reconcile here.

use crate::{
    PersistedPaneKind, PersistedSessionEndpoint, PersistedSessionState, PersistedSplitAxis,
    PersistedSplitNode, PersistedTabState, PersistedWorkspaceState, SessionTopologyStore,
};
use nexus_domain::{
    LAYOUT_SCHEMA_VERSION, LayoutAxis, LayoutError, LayoutPane, LayoutPaneKind, LayoutSession,
    LayoutSplit, LayoutTab, SessionEndpoint, SessionId, TabId, WorkspaceLayout,
};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use thiserror::Error;
use uuid::Uuid;

const MAX_LAYOUT_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum LayoutStoreError {
    #[error("layout I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("layout is invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("layout schema {0} is newer than this daemon supports ({LAYOUT_SCHEMA_VERSION})")]
    UnsupportedSchema(u32),
    #[error(transparent)]
    Invalid(#[from] LayoutError),
}

#[derive(Clone, Debug)]
pub struct LayoutStore {
    path: PathBuf,
}

impl LayoutStore {
    #[must_use]
    pub fn open_default() -> Self {
        Self {
            path: nexus_domain::paths::data_dir().map_or_else(
                || PathBuf::from("layout.json"),
                |dir| dir.join("layout.json"),
            ),
        }
    }

    /// The daemon gets its data directory from `--data-dir`; using the same explicit path keeps
    /// isolated test HOMEs and the production directory independent of launchd's `HOME`.
    #[must_use]
    pub fn at_data_dir(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("layout.json"),
        }
    }

    #[must_use]
    pub fn at_path(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn load(&self) -> Result<WorkspaceLayout, LayoutStoreError> {
        if !self.path.exists() {
            return Ok(WorkspaceLayout::default());
        }
        if fs::metadata(&self.path)?.len() > MAX_LAYOUT_FILE_BYTES {
            return Err(LayoutStoreError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "layout exceeds the 8 MiB safety limit",
            )));
        }
        let bytes = fs::read(&self.path)?;
        let mut layout: WorkspaceLayout = serde_json::from_slice(&bytes)?;
        if layout.schema_version > LAYOUT_SCHEMA_VERSION {
            return Err(LayoutStoreError::UnsupportedSchema(layout.schema_version));
        }
        layout.normalize();
        layout.validate()?;
        Ok(layout)
    }

    pub fn save(&self, layout: &WorkspaceLayout) -> Result<(), LayoutStoreError> {
        layout.validate()?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_vec_pretty(layout).map_err(LayoutStoreError::Json)?;
        let temporary = self.path.with_extension("json.tmp");
        let mut file = fs::File::create(&temporary)?;
        file.write_all(&payload)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(temporary, &self.path)?;
        Ok(())
    }

    /// Load the daemon layout, or import the GUI topology once when the layout file is absent.
    ///
    /// A topology with no tabs produces the empty layout and does not create a file; a fresh
    /// install should not leave a misleading layout behind.
    pub fn load_or_import(
        &self,
        topology: &SessionTopologyStore,
    ) -> Result<WorkspaceLayout, LayoutStoreError> {
        if self.exists() {
            return self.load();
        }
        let persisted = topology.load().map_err(|error| {
            LayoutStoreError::Io(io::Error::other(format!(
                "cannot read the GUI topology for the one-time layout import: {error}"
            )))
        })?;
        let layout = layout_from_persisted(&persisted);
        if !layout.sessions.is_empty() {
            self.save(&layout)?;
        }
        Ok(layout)
    }
}

/// One-time import of the schema-4 GUI topology.
///
/// Panes without a stored `pane_key` get a fresh key: the old archive predates daemon identity,
/// so there is no PTY to reattach and a new shell is the only honest result. All other keys
/// survive verbatim, which is what lets the GUI adopt the daemon layout without duplicating a
/// live pane.
#[must_use]
pub fn layout_from_persisted(state: &PersistedWorkspaceState) -> WorkspaceLayout {
    if state.tabs.is_empty() && state.sessions.is_empty() {
        return WorkspaceLayout::default();
    }
    let mut layout = WorkspaceLayout {
        schema_version: LAYOUT_SCHEMA_VERSION,
        revision: u64::from(!state.tabs.is_empty()),
        active_session: None,
        sessions: Vec::new(),
    };
    let sessions = if state.sessions.is_empty() {
        vec![PersistedSessionState::legacy(
            state.tabs.iter().map(|tab| tab.tab_id).collect(),
        )]
    } else {
        state.sessions.clone()
    };
    for session in &sessions {
        let id = parse_session_id(&session.id);
        let tabs: Vec<LayoutTab> = state
            .tabs
            .iter()
            .filter(|tab| session_tab_matches(tab, session, id))
            .map(layout_tab_from_persisted)
            .collect();
        let active_tab = session
            .active_tab
            .filter(|active| tabs.iter().any(|tab| tab.id == *active))
            .or_else(|| tabs.first().map(|tab| tab.id));
        layout.sessions.push(LayoutSession {
            id,
            label: session.label.clone(),
            endpoint: match session.endpoint {
                PersistedSessionEndpoint::Local => SessionEndpoint::Local,
                PersistedSessionEndpoint::RemoteDaemon { ref host_id } => {
                    SessionEndpoint::RemoteDaemon {
                        host_id: host_id.clone(),
                    }
                }
            },
            root_cwd: session
                .root_cwd
                .as_ref()
                .map(|path| path.display().to_string()),
            project_workspace_id: session.project_workspace_id.clone(),
            active_tab,
            tabs,
        });
    }
    layout.active_session = state
        .active_session
        .as_deref()
        .and_then(|id| Uuid::parse_str(id).ok())
        .map(SessionId)
        .filter(|id| layout.sessions.iter().any(|session| session.id == *id))
        .or_else(|| layout.sessions.first().map(|session| session.id));
    layout.normalize();
    layout
}

fn session_tab_matches(
    tab: &PersistedTabState,
    session: &PersistedSessionState,
    session_id: SessionId,
) -> bool {
    match tab.session_id.as_deref() {
        Some(value) => Uuid::parse_str(value).ok().map(SessionId) == Some(session_id),
        // Schema ≤3 tabs predate `session_id` and belong to the synthesized Main record.
        None => session.id == crate::LEGACY_SESSION_ID,
    }
}

fn layout_tab_from_persisted(tab: &PersistedTabState) -> LayoutTab {
    let mut panes: Vec<LayoutPane> = tab
        .panes
        .iter()
        .enumerate()
        .map(|(index, pane)| LayoutPane {
            pane_key: if pane.pane_key.trim().is_empty() {
                Uuid::new_v4().to_string()
            } else {
                pane.pane_key.clone()
            },
            title: if pane.title.is_empty() {
                format!("pane {}", index + 1)
            } else {
                pane.title.clone()
            },
            kind: match &pane.pane_kind {
                PersistedPaneKind::Local { .. } => LayoutPaneKind::Shell,
                PersistedPaneKind::Project { .. } => LayoutPaneKind::Project {
                    workspace_id: String::new(),
                },
                PersistedPaneKind::Ssh { host_id } => LayoutPaneKind::Ssh {
                    host_id: host_id.clone(),
                },
            },
            cwd: match &pane.pane_kind {
                PersistedPaneKind::Local { cwd } | PersistedPaneKind::Project { root: cwd } => {
                    Some(cwd.display().to_string())
                }
                PersistedPaneKind::Ssh { .. } => None,
            },
            git_review_root: pane
                .git_review_root
                .as_ref()
                .map(|root| root.display().to_string()),
        })
        .collect();
    if panes.is_empty() && !tab.pane_key.is_empty() {
        panes.push(LayoutPane {
            pane_key: tab.pane_key.clone(),
            title: tab.title.clone(),
            kind: LayoutPaneKind::Shell,
            cwd: None,
            git_review_root: None,
        });
    }
    let split = tab
        .split
        .as_ref()
        .and_then(|node| layout_split_from_persisted(node, &panes));
    let split = split.or_else(|| build_linear_split(&panes));
    let focused_pane = panes
        .get(tab.focused_pane)
        .map(|pane| pane.pane_key.clone())
        .or_else(|| split.as_ref().and_then(first_leaf));
    LayoutTab {
        id: tab.tab_id,
        title: tab.title.clone(),
        custom_title: tab.custom_title.clone(),
        pinned: tab.pinned,
        color: tab.color.clone(),
        tab_lineage_id: Some(tab.tab_lineage_id),
        focused_pane,
        panes,
        split,
        floating: tab.floating.clone(),
    }
}

fn layout_split_from_persisted(
    node: &PersistedSplitNode,
    panes: &[LayoutPane],
) -> Option<LayoutSplit> {
    match node {
        PersistedSplitNode::Leaf { pane_index } => {
            panes.get(*pane_index).map(|pane| LayoutSplit::Leaf {
                pane_key: pane.pane_key.clone(),
            })
        }
        PersistedSplitNode::Axis {
            axis,
            flexes,
            children,
        } => {
            let mut kept = Vec::new();
            let mut kept_flexes = Vec::new();
            for (index, child) in children.iter().enumerate() {
                if let Some(child) = layout_split_from_persisted(child, panes) {
                    kept.push(child);
                    kept_flexes.push(flexes.get(index).copied().unwrap_or(1.0));
                }
            }
            match kept.len() {
                0 => None,
                1 => kept.pop(),
                _ => Some(LayoutSplit::Axis {
                    axis: match axis {
                        PersistedSplitAxis::Horizontal => LayoutAxis::Horizontal,
                        PersistedSplitAxis::Vertical => LayoutAxis::Vertical,
                    },
                    flexes: kept_flexes,
                    children: kept,
                }),
            }
        }
    }
}

fn build_linear_split(panes: &[LayoutPane]) -> Option<LayoutSplit> {
    let mut iter = panes.iter();
    let mut split = LayoutSplit::Leaf {
        pane_key: iter.next()?.pane_key.clone(),
    };
    for pane in iter {
        split = LayoutSplit::Axis {
            axis: LayoutAxis::Horizontal,
            flexes: vec![1.0, 1.0],
            children: vec![
                split,
                LayoutSplit::Leaf {
                    pane_key: pane.pane_key.clone(),
                },
            ],
        };
    }
    Some(split)
}

fn first_leaf(node: &LayoutSplit) -> Option<String> {
    match node {
        LayoutSplit::Leaf { pane_key } => Some(pane_key.clone()),
        LayoutSplit::Axis { children, .. } => children.iter().find_map(first_leaf),
    }
}

fn parse_session_id(value: &str) -> SessionId {
    Uuid::parse_str(value).map_or_else(|_| SessionId::new(), SessionId)
}

/// A tab id parser used when a caller only has the string form.
#[must_use]
pub fn parse_tab_id(value: &str) -> Option<TabId> {
    Uuid::parse_str(value).ok().map(TabId)
}

/// Build the GUI restore state from the daemon-owned layout.
///
/// `archive` is the old `open-sessions.json` payload. It is no longer authoritative for topology;
/// it only contributes the snapshots, drafts and shell lineage that layout deliberately does not
/// store. Missing archive entries simply restore a fresh screen over the same `pane_key`.
#[must_use]
pub fn persisted_from_layout(
    layout: &WorkspaceLayout,
    archive: &PersistedWorkspaceState,
) -> PersistedWorkspaceState {
    let archive_panes: std::collections::HashMap<&str, &crate::PersistedPaneState> = archive
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.iter())
        .map(|pane| (pane.pane_key.as_str(), pane))
        .collect();
    let archive_sessions: std::collections::HashMap<&str, &crate::PersistedSessionState> = archive
        .sessions
        .iter()
        .map(|session| (session.id.as_str(), session))
        .collect();

    let mut tabs = Vec::new();
    let mut session_tabs: std::collections::HashMap<SessionId, Vec<TabId>> =
        std::collections::HashMap::new();
    for session in &layout.sessions {
        for tab in &session.tabs {
            let focused_key = tab
                .focused_pane
                .as_deref()
                .or_else(|| tab.panes.first().map(|pane| pane.pane_key.as_str()));
            let focused_archive = focused_key.and_then(|key| archive_panes.get(key).copied());
            let tab_lineage_id = tab.tab_lineage_id.unwrap_or_else(|| {
                focused_archive
                    .map_or_else(nexus_domain::TabLineageId::new, |pane| pane.tab_lineage_id)
            });
            let mut pane_index = std::collections::HashMap::new();
            let panes = tab
                .panes
                .iter()
                .enumerate()
                .map(|(index, pane)| {
                    pane_index.insert(pane.pane_key.as_str(), index);
                    let archived = archive_panes.get(pane.pane_key.as_str()).copied();
                    let snapshot = archived.map_or_else(
                        || nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
                        |pane| pane.snapshot.clone(),
                    );
                    crate::PersistedPaneState {
                        pane_kind: persisted_kind(pane, archived),
                        pane_key: pane.pane_key.clone(),
                        title: if pane.title.is_empty() {
                            archived
                                .map_or_else(|| pane.pane_key.clone(), |pane| pane.title.clone())
                        } else {
                            pane.title.clone()
                        },
                        // One tab lineage is shared by every split leaf so Up/Down history in a
                        // sibling pane covers the whole tab, including old archives whose split
                        // leaves accidentally received separate lineages.
                        tab_lineage_id,
                        draft: archived.map_or_else(String::new, |pane| pane.draft.clone()),
                        snapshot,
                        git_review_root: pane
                            .git_review_root
                            .as_deref()
                            .map(PathBuf::from)
                            .or_else(|| archived.and_then(|pane| pane.git_review_root.clone())),
                    }
                })
                .collect::<Vec<_>>();
            let focused_pane = focused_key
                .and_then(|key| pane_index.get(key).copied())
                .unwrap_or(0);
            let split = tab
                .split
                .as_ref()
                .and_then(|split| persisted_split_from_layout(split, &pane_index));
            let primary = panes.get(focused_pane);
            session_tabs.entry(session.id).or_default().push(tab.id);
            tabs.push(PersistedTabState {
                tab_id: tab.id,
                tab_lineage_id,
                pane_key: primary.map_or_else(String::new, |pane| pane.pane_key.clone()),
                title: tab.title.clone(),
                custom_title: tab.custom_title.clone(),
                pinned: tab.pinned,
                color: tab.color.clone(),
                pane_kind: primary.map_or_else(
                    || crate::PersistedPaneKind::Local {
                        cwd: PathBuf::new(),
                    },
                    |pane| pane.pane_kind.clone(),
                ),
                draft: primary.map_or_else(String::new, |pane| pane.draft.clone()),
                snapshot: primary.map_or_else(
                    || nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
                    |pane| pane.snapshot.clone(),
                ),
                panes,
                split,
                focused_pane,
                session_id: Some(session.id.to_string()),
                floating: tab.floating.clone(),
            });
        }
    }

    let sessions = layout
        .sessions
        .iter()
        .map(|session| {
            let archived = archive_sessions
                .get(session.id.to_string().as_str())
                .copied();
            crate::PersistedSessionState {
                id: session.id.to_string(),
                label: session.label.clone(),
                endpoint: match &session.endpoint {
                    SessionEndpoint::Local => PersistedSessionEndpoint::Local,
                    SessionEndpoint::RemoteDaemon { host_id } => {
                        PersistedSessionEndpoint::RemoteDaemon {
                            host_id: host_id.clone(),
                        }
                    }
                },
                root_cwd: session.root_cwd.as_ref().map(PathBuf::from),
                project_workspace_id: session.project_workspace_id.clone(),
                tabs: session_tabs.remove(&session.id).unwrap_or_default(),
                active_tab: session.active_tab,
                created_at_ms: archived.map_or(0, |session| session.created_at_ms),
                updated_at_ms: archived.map_or(0, |session| session.updated_at_ms),
            }
        })
        .collect();

    let active_index = layout
        .active_session
        .and_then(|id| layout.session(id))
        .and_then(|session| session.active_tab)
        .and_then(|tab_id| tabs.iter().position(|tab| tab.tab_id == tab_id))
        .unwrap_or(0);
    PersistedWorkspaceState {
        schema_version: crate::TOPOLOGY_SCHEMA_VERSION,
        active_index,
        tabs,
        sessions,
        active_session: layout.active_session.map(|id| id.to_string()),
    }
}

fn archived_local_cwd(archived: Option<&crate::PersistedPaneState>) -> Option<PathBuf> {
    let archived = archived?;
    match &archived.pane_kind {
        PersistedPaneKind::Local { cwd } | PersistedPaneKind::Project { root: cwd }
            if !cwd.as_os_str().is_empty() =>
        {
            Some(cwd.clone())
        }
        _ => archived
            .snapshot
            .cwd
            .clone()
            .filter(|cwd| !cwd.as_os_str().is_empty()),
    }
}

fn persisted_kind(
    pane: &LayoutPane,
    archived: Option<&crate::PersistedPaneState>,
) -> PersistedPaneKind {
    match &pane.kind {
        LayoutPaneKind::Shell => PersistedPaneKind::Local {
            // The archive snapshot is saved on every cwd change; a daemon layout written by an
            // older build may still carry the folder the tab was created in. Prefer the archive
            // cwd when it has one; new builds also mirror cwd through `SetPaneCwd`.
            cwd: archived_local_cwd(archived)
                .or_else(|| pane.cwd.as_ref().map(PathBuf::from))
                .unwrap_or_default(),
        },
        LayoutPaneKind::Ssh { host_id } => PersistedPaneKind::Ssh {
            host_id: host_id.clone(),
        },
        LayoutPaneKind::Project { .. } => PersistedPaneKind::Project {
            root: match archived.map(|pane| &pane.pane_kind) {
                Some(PersistedPaneKind::Project { root }) if !root.as_os_str().is_empty() => {
                    root.clone()
                }
                _ => pane
                    .cwd
                    .as_ref()
                    .map_or_else(|| PathBuf::from("/"), PathBuf::from),
            },
        },
    }
}

fn persisted_split_from_layout(
    split: &LayoutSplit,
    pane_index: &std::collections::HashMap<&str, usize>,
) -> Option<PersistedSplitNode> {
    match split {
        LayoutSplit::Leaf { pane_key } => pane_index
            .get(pane_key.as_str())
            .map(|index| PersistedSplitNode::Leaf { pane_index: *index }),
        LayoutSplit::Axis {
            axis,
            flexes,
            children,
        } => {
            let children = children
                .iter()
                .filter_map(|child| persisted_split_from_layout(child, pane_index))
                .collect::<Vec<_>>();
            if children.len() < 2 {
                return children.into_iter().next();
            }
            Some(PersistedSplitNode::Axis {
                axis: match axis {
                    LayoutAxis::Horizontal => PersistedSplitAxis::Horizontal,
                    LayoutAxis::Vertical => PersistedSplitAxis::Vertical,
                },
                flexes: flexes.clone(),
                children,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{LayoutCommand, LayoutPane};

    fn seed_layout() -> WorkspaceLayout {
        let mut layout = WorkspaceLayout::new();
        let session_id = layout
            .apply(LayoutCommand::CreateSession {
                id: None,
                label: "main".to_owned(),
                endpoint: SessionEndpoint::Local,
                root_cwd: None,
                project_workspace_id: None,
                focus: true,
            })
            .unwrap()
            .session_id
            .unwrap();
        let tab = layout
            .apply(LayoutCommand::CreateTab {
                id: None,

                session_id,
                title: "shell".to_owned(),
                tab_lineage_id: None,
                focus: true,
            })
            .unwrap()
            .tab_id
            .unwrap();
        layout
            .apply(LayoutCommand::AddPane {
                session_id,
                tab_id: tab,
                pane: LayoutPane {
                    pane_key: "pane-1".to_owned(),
                    title: "shell".to_owned(),
                    kind: LayoutPaneKind::Shell,
                    cwd: Some("/tmp".to_owned()),
                    git_review_root: None,
                },
                focus: true,
            })
            .unwrap();
        layout
    }

    #[test]
    fn store_round_trips_and_reports_missing_as_empty() {
        let directory = tempfile::tempdir().unwrap();
        let store = LayoutStore::at_data_dir(directory.path());
        assert_eq!(store.load().unwrap(), WorkspaceLayout::default());
        let layout = seed_layout();
        store.save(&layout).unwrap();
        assert!(store.exists());
        let loaded = store.load().unwrap();
        assert_eq!(loaded, layout);
        loaded.validate().unwrap();
    }

    #[test]
    fn newer_schema_is_rejected_without_touching_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("layout.json");
        fs::write(
            &path,
            format!(
                "{{\"schema_version\":{},\"revision\":0,\"sessions\":[]}}",
                LAYOUT_SCHEMA_VERSION + 1
            ),
        )
        .unwrap();
        let store = LayoutStore::at_path(&path);
        assert!(matches!(
            store.load(),
            Err(LayoutStoreError::UnsupportedSchema(_))
        ));
        assert!(store.exists());
    }

    #[test]
    fn imports_persisted_topology_and_generates_missing_pane_keys() {
        let directory = tempfile::tempdir().unwrap();
        let topology = SessionTopologyStore::at_data_dir(directory.path());
        let mut state = PersistedWorkspaceState::default();
        let session = PersistedSessionState::legacy(Vec::new());
        let mut tab = PersistedTabState {
            tab_id: TabId::new(),
            tab_lineage_id: nexus_domain::TabLineageId::new(),
            pane_key: String::new(),
            title: "shell".to_owned(),
            custom_title: None,
            pinned: false,
            color: "standard".to_owned(),
            pane_kind: PersistedPaneKind::Local {
                cwd: PathBuf::from("/tmp"),
            },
            draft: String::new(),
            snapshot: nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
            panes: Vec::new(),
            split: Some(PersistedSplitNode::Axis {
                axis: PersistedSplitAxis::Horizontal,
                flexes: vec![0.5, 0.5],
                children: vec![
                    PersistedSplitNode::Leaf { pane_index: 0 },
                    PersistedSplitNode::Leaf { pane_index: 1 },
                ],
            }),
            focused_pane: 1,
            session_id: Some(session.id.clone()),
            floating: None,
        };
        for index in 0..2 {
            tab.panes.push(crate::PersistedPaneState {
                pane_kind: PersistedPaneKind::Local {
                    cwd: PathBuf::from("/tmp"),
                },
                pane_key: String::new(),
                title: format!("pane {index}"),
                tab_lineage_id: tab.tab_lineage_id,
                draft: String::new(),
                snapshot: nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
                git_review_root: None,
            });
        }
        state.tabs.push(tab);
        state.sessions.push(session);
        topology.save(&state).unwrap();

        let store = LayoutStore::at_data_dir(directory.path());
        let layout = store.load_or_import(&topology).unwrap();
        layout.validate().unwrap();
        assert!(store.exists(), "a non-empty import is persisted");
        let tab = &layout.sessions[0].tabs[0];
        assert_eq!(tab.panes.len(), 2);
        assert_ne!(tab.panes[0].pane_key, tab.panes[1].pane_key);
        assert!(tab.panes.iter().all(|pane| !pane.pane_key.is_empty()));
        assert_eq!(
            tab.focused_pane.as_deref(),
            Some(tab.panes[1].pane_key.as_str())
        );
        assert!(matches!(tab.split, Some(LayoutSplit::Axis { .. })));
    }

    #[test]
    fn second_open_does_not_reimport_a_changed_topology() {
        let directory = tempfile::tempdir().unwrap();
        let topology = SessionTopologyStore::at_data_dir(directory.path());
        let store = LayoutStore::at_data_dir(directory.path());
        let layout = seed_layout();
        store.save(&layout).unwrap();
        // A topology that would map to another layout must be ignored once layout.json exists.
        let changed = PersistedWorkspaceState::default();
        topology.save(&changed).unwrap();
        let loaded = store.load_or_import(&topology).unwrap();
        assert_eq!(loaded, layout);
    }

    #[test]
    fn archive_cwd_wins_over_a_legacy_layout_cwd_on_restore() {
        let mut layout = seed_layout();
        // Simulate a layout written before iteration 175: its pane cwd stayed at the creation
        // folder while the archive tracked the user's later `cd`.
        layout.sessions[0].tabs[0].panes[0].cwd = Some("/old".to_owned());
        let pane = &layout.sessions[0].tabs[0].panes[0];
        let mut archived_pane = crate::PersistedPaneState {
            pane_kind: crate::PersistedPaneKind::Local {
                cwd: PathBuf::from("/tmp/current"),
            },
            pane_key: pane.pane_key.clone(),
            title: "shell".to_owned(),
            tab_lineage_id: nexus_domain::TabLineageId::new(),
            draft: String::new(),
            snapshot: nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
            git_review_root: None,
        };
        archived_pane.snapshot.cwd = Some(PathBuf::from("/tmp/current"));
        archived_pane.snapshot.cwd_is_remote = false;
        let mut archive = crate::PersistedWorkspaceState::default();
        archive
            .sessions
            .push(crate::PersistedSessionState::legacy(vec![
                layout.sessions[0].tabs[0].id,
            ]));
        archive.sessions[0].id = layout.sessions[0].id.to_string();
        archive.tabs.push(crate::PersistedTabState {
            tab_id: layout.sessions[0].tabs[0].id,
            tab_lineage_id: nexus_domain::TabLineageId::new(),
            pane_key: pane.pane_key.clone(),
            title: "shell".to_owned(),
            custom_title: None,
            pinned: false,
            color: "standard".to_owned(),
            pane_kind: crate::PersistedPaneKind::Local {
                cwd: PathBuf::from("/tmp/current"),
            },
            draft: String::new(),
            snapshot: nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
            panes: vec![archived_pane],
            split: None,
            focused_pane: 0,
            session_id: Some(layout.sessions[0].id.to_string()),
            floating: None,
        });
        let merged = persisted_from_layout(&layout, &archive);
        let restored = &merged.tabs[0].panes[0];
        assert_eq!(
            restored.snapshot.cwd.as_deref(),
            Some(Path::new("/tmp/current"))
        );
        assert!(!restored.snapshot.cwd_is_remote);
        assert!(matches!(
            &restored.pane_kind,
            crate::PersistedPaneKind::Local { cwd } if cwd == Path::new("/tmp/current")
        ));
    }

    #[test]
    fn persisted_layout_unifies_tab_lineage_and_keeps_git_review_root() {
        let mut layout = seed_layout();
        let session_id = layout.sessions[0].id;
        let tab = &mut layout.sessions[0].tabs[0];
        let lineage = nexus_domain::TabLineageId::new();
        tab.tab_lineage_id = Some(lineage);
        tab.custom_title = Some("Build".to_owned());
        tab.panes[0].git_review_root = Some("/tmp/review-repo".to_owned());
        let archived_a = nexus_domain::TabLineageId::new();
        let mut archive = PersistedWorkspaceState::default();
        archive
            .sessions
            .push(crate::PersistedSessionState::legacy(vec![tab.id]));
        archive.sessions[0].id = session_id.to_string();
        let panes = tab
            .panes
            .iter()
            .enumerate()
            .map(|(index, pane)| crate::PersistedPaneState {
                pane_kind: PersistedPaneKind::Local {
                    cwd: PathBuf::from("/tmp"),
                },
                pane_key: pane.pane_key.clone(),
                title: pane.title.clone(),
                tab_lineage_id: {
                    let _ = index;
                    archived_a
                },
                draft: String::new(),
                snapshot: nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
                git_review_root: None,
            })
            .collect();
        archive.tabs.push(crate::PersistedTabState {
            tab_id: tab.id,
            tab_lineage_id: lineage,
            pane_key: tab.panes[0].pane_key.clone(),
            title: tab.title.clone(),
            custom_title: None,
            pinned: false,
            color: tab.color.clone(),
            pane_kind: PersistedPaneKind::Local {
                cwd: PathBuf::from("/tmp"),
            },
            draft: String::new(),
            snapshot: nexus_domain::ProjectionSnapshot::empty(nexus_domain::PaneId::new()),
            panes,
            split: None,
            focused_pane: 0,
            session_id: Some(session_id.to_string()),
            floating: None,
        });
        let merged = persisted_from_layout(&layout, &archive);
        assert!(
            merged.tabs[0]
                .panes
                .iter()
                .all(|pane| pane.tab_lineage_id == lineage)
        );
        assert_eq!(
            merged.tabs[0].panes[0].git_review_root.as_deref(),
            Some(Path::new("/tmp/review-repo"))
        );
        let round_trip = layout_from_persisted(&merged);
        assert_eq!(
            round_trip.sessions[0].tabs[0].custom_title.as_deref(),
            Some("Build")
        );
        assert_eq!(
            round_trip.sessions[0].tabs[0].panes[0]
                .git_review_root
                .as_deref(),
            Some("/tmp/review-repo")
        );
    }
}
