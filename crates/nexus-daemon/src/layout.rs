//! Daemon-side owner of the workspace layout.
//!
//! One `LayoutService` lives in `DaemonState` behind a mutex. It loads the lean layout from disk
//! (importing the GUI topology once), applies one command at a time, persists atomically, and
//! caches idempotent replies. No handler in `main.rs` mutates the layout directly.

use nexus_activity::{LayoutStore, SessionTopologyStore};
use nexus_domain::{LayoutCommand, LayoutError, LayoutResult, WorkspaceLayout};
use nexus_ipc::ErrorCode;
use std::{collections::VecDeque, path::Path, sync::Arc};
use tracing::{info, warn};

/// A retried `nexus new`/`split` should return the first reply without applying twice. The cache
/// is bounded because keys are client-chosen and must not grow memory without limit.
const IDEMPOTENCY_CACHE: usize = 64;

pub struct LayoutService {
    store: LayoutStore,
    layout: WorkspaceLayout,
    replies: VecDeque<(String, LayoutResult)>,
    /// A corrupt or unreadable store disables mutations instead of silently replacing the user's
    /// layout with an empty one. Reads and status still work.
    load_error: Option<String>,
}

impl LayoutService {
    pub fn open(data_dir: &Path) -> Arc<parking_lot::Mutex<Self>> {
        let store = LayoutStore::at_data_dir(data_dir);
        let topology = SessionTopologyStore::at_data_dir(data_dir);
        let (layout, load_error) = match store.load_or_import(&topology) {
            Ok(layout) => {
                info!(
                    path = %store.path().display(),
                    revision = layout.revision,
                    sessions = layout.sessions.len(),
                    "workspace layout loaded"
                );
                (layout, None)
            }
            Err(error) => {
                warn!(%error, path = %store.path().display(), "workspace layout is unavailable");
                (
                    WorkspaceLayout::default(),
                    Some(format!(
                        "the workspace layout at {} could not be read: {error}",
                        store.path().display()
                    )),
                )
            }
        };
        Arc::new(parking_lot::Mutex::new(Self {
            store,
            layout,
            replies: VecDeque::new(),
            load_error,
        }))
    }

    pub fn snapshot(&self) -> Result<LayoutResult, (ErrorCode, String)> {
        self.ready()?;
        Ok(LayoutResult {
            revision: self.layout.revision,
            layout: self.layout.clone(),
            created: nexus_domain::LayoutCreated::default(),
        })
    }

    pub fn mutate(
        &mut self,
        expected_revision: Option<u64>,
        idempotency_key: Option<&str>,
        command: LayoutCommand,
    ) -> Result<LayoutResult, (ErrorCode, String)> {
        self.mutate_batch(expected_revision, idempotency_key, vec![command])
    }

    /// Apply several explicit commands as one revision boundary. The GUI mirror uses this for an
    /// optimistic local change; `nexus new` uses it to create session + tab + pane without an
    /// observable empty intermediate layout. A single failing command leaves the stored layout
    /// untouched.
    pub fn mutate_batch(
        &mut self,
        expected_revision: Option<u64>,
        idempotency_key: Option<&str>,
        commands: Vec<LayoutCommand>,
    ) -> Result<LayoutResult, (ErrorCode, String)> {
        self.ready()?;
        let key = idempotency_key.map(str::trim).filter(|key| !key.is_empty());
        if let Some(key) = key
            && let Some((_, reply)) = self.replies.iter().find(|(cached, _)| cached == key)
        {
            return Ok(reply.clone());
        }
        if let Some(expected) = expected_revision
            && expected != self.layout.revision
        {
            return Err((
                ErrorCode::Conflict,
                format!(
                    "layout revision is {}, not {expected}; read it again before mutating",
                    self.layout.revision
                ),
            ));
        }
        if commands.is_empty() {
            return Err((ErrorCode::BadRequest, "no layout commands".to_owned()));
        }
        let mut next = self.layout.clone();
        let mut created = nexus_domain::LayoutCreated::default();
        for command in commands {
            let command_created = next
                .apply(command)
                .map_err(|error| map_layout_error(&error))?;
            merge_created(&mut created, command_created);
        }
        // A batch is one observable layout change, so it owns exactly one revision even though
        // each command bumps the working copy. One revision means one `LayoutChanged` event.
        next.revision = self.layout.revision.saturating_add(1);
        self.store.save(&next).map_err(|error| {
            (
                ErrorCode::Internal,
                format!("cannot save the layout: {error}"),
            )
        })?;
        let result = LayoutResult {
            revision: next.revision,
            layout: next.clone(),
            created,
        };
        self.layout = next;
        if let Some(key) = key {
            self.replies.push_front((key.to_owned(), result.clone()));
            self.replies.truncate(IDEMPOTENCY_CACHE);
        }
        Ok(result)
    }

    fn ready(&self) -> Result<(), (ErrorCode, String)> {
        match &self.load_error {
            Some(error) => Err((ErrorCode::Internal, error.clone())),
            None => Ok(()),
        }
    }
}

fn merge_created(target: &mut nexus_domain::LayoutCreated, source: nexus_domain::LayoutCreated) {
    if target.session_id.is_none() {
        target.session_id = source.session_id;
    }
    if target.tab_id.is_none() {
        target.tab_id = source.tab_id;
    }
    if target.pane_key.is_none() {
        target.pane_key = source.pane_key;
    }
}

fn map_layout_error(error: &LayoutError) -> (ErrorCode, String) {
    let code = match &error {
        LayoutError::UnknownSession(_)
        | LayoutError::UnknownTab(_, _)
        | LayoutError::UnknownPane(_) => ErrorCode::NotFound,
        LayoutError::DuplicateSession(_)
        | LayoutError::DuplicateTab(_, _)
        | LayoutError::DuplicatePane(_)
        | LayoutError::EmptyPaneKey
        | LayoutError::TabNotEmpty(_)
        | LayoutError::SelfTarget(_)
        | LayoutError::Invalid(_) => ErrorCode::BadRequest,
    };
    (code, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_domain::{LayoutAxis, LayoutPane, LayoutPaneKind, SessionEndpoint, SessionId};

    fn pane(key: &str) -> LayoutPane {
        LayoutPane {
            pane_key: key.to_owned(),
            title: key.to_owned(),
            kind: LayoutPaneKind::Shell,
            cwd: None,
            git_review_root: None,
        }
    }

    fn new_session(service: &mut LayoutService) -> (SessionId, nexus_domain::TabId) {
        let session = service
            .mutate(
                None,
                None,
                LayoutCommand::CreateSession {
                    id: None,
                    label: "main".to_owned(),
                    endpoint: SessionEndpoint::Local,
                    root_cwd: None,
                    project_workspace_id: None,
                    focus: true,
                },
            )
            .unwrap()
            .created
            .session_id
            .unwrap();
        let tab = service
            .mutate(
                None,
                None,
                LayoutCommand::CreateTab {
                    id: None,
                    session_id: session,
                    title: "shell".to_owned(),
                    tab_lineage_id: None,
                    focus: true,
                },
            )
            .unwrap()
            .created
            .tab_id
            .unwrap();
        (session, tab)
    }

    #[test]
    fn mutations_persist_and_reload() {
        let directory = tempfile::tempdir().unwrap();
        {
            let service = LayoutService::open(directory.path());
            let mut service = service.lock();
            let (session, tab) = new_session(&mut service);
            let reply = service
                .mutate(
                    Some(2),
                    None,
                    LayoutCommand::AddPane {
                        session_id: session,
                        tab_id: tab,
                        pane: pane("pane-1"),
                        focus: true,
                    },
                )
                .unwrap();
            assert_eq!(reply.revision, 3);
            assert_eq!(reply.created.pane_key.as_deref(), Some("pane-1"));
            reply.layout.validate().unwrap();
        }
        let service = LayoutService::open(directory.path());
        let snapshot = service.lock().snapshot().unwrap();
        assert_eq!(snapshot.revision, 3);
        assert_eq!(snapshot.layout.sessions[0].tabs[0].panes.len(), 1);
    }

    #[test]
    fn stale_revision_is_a_conflict_not_an_overwrite() {
        let directory = tempfile::tempdir().unwrap();
        let service = LayoutService::open(directory.path());
        let mut service = service.lock();
        let (session, tab) = new_session(&mut service);
        assert_eq!(service.snapshot().unwrap().revision, 2);
        let error = service
            .mutate(
                Some(0),
                None,
                LayoutCommand::AddPane {
                    session_id: session,
                    tab_id: tab,
                    pane: pane("pane-1"),
                    focus: true,
                },
            )
            .unwrap_err();
        assert_eq!(error.0, ErrorCode::Conflict);
        assert_eq!(service.snapshot().unwrap().revision, 2);
    }

    #[test]
    fn idempotency_key_replays_the_first_reply() {
        let directory = tempfile::tempdir().unwrap();
        let service = LayoutService::open(directory.path());
        let mut service = service.lock();
        let (session, tab) = new_session(&mut service);
        let command = || LayoutCommand::AddPane {
            session_id: session,
            tab_id: tab,
            pane: pane("pane-1"),
            focus: true,
        };
        let first = service.mutate(Some(2), Some("new-1"), command()).unwrap();
        let second = service.mutate(Some(2), Some("new-1"), command()).unwrap();
        assert_eq!(first, second);
        assert_eq!(
            service.snapshot().unwrap().layout.sessions[0].tabs[0]
                .panes
                .len(),
            1
        );
    }

    #[test]
    fn split_and_close_round_trip_through_the_service() {
        let directory = tempfile::tempdir().unwrap();
        let service = LayoutService::open(directory.path());
        let mut service = service.lock();
        let (session, tab) = new_session(&mut service);
        service
            .mutate(
                None,
                None,
                LayoutCommand::AddPane {
                    session_id: session,
                    tab_id: tab,
                    pane: pane("left"),
                    focus: true,
                },
            )
            .unwrap();
        service
            .mutate(
                None,
                None,
                LayoutCommand::SplitPane {
                    target_pane: "left".to_owned(),
                    axis: LayoutAxis::Horizontal,
                    pane: pane("right"),
                    ratio: Some(0.3),
                    focus: true,
                },
            )
            .unwrap();
        let snapshot = service.snapshot().unwrap();
        assert_eq!(snapshot.layout.sessions[0].tabs[0].panes.len(), 2);
        service
            .mutate(
                None,
                None,
                LayoutCommand::ClosePane {
                    pane_key: "right".to_owned(),
                },
            )
            .unwrap();
        let snapshot = service.snapshot().unwrap();
        assert_eq!(snapshot.layout.sessions[0].tabs[0].panes.len(), 1);
        snapshot.layout.validate().unwrap();
    }

    #[test]
    fn batch_applies_atomically_as_one_revision() {
        let directory = tempfile::tempdir().unwrap();
        let service = LayoutService::open(directory.path());
        let mut service = service.lock();
        let (session, tab) = new_session(&mut service);
        let revision = service.snapshot().unwrap().revision;

        // The second command targets a non-empty tab, so the whole batch must roll back.
        let error = service
            .mutate_batch(
                Some(revision),
                Some("batch-atomic"),
                vec![
                    LayoutCommand::AddPane {
                        session_id: session,
                        tab_id: tab,
                        pane: pane("left"),
                        focus: true,
                    },
                    LayoutCommand::AddPane {
                        session_id: session,
                        tab_id: tab,
                        pane: pane("right"),
                        focus: true,
                    },
                ],
            )
            .unwrap_err();
        assert_eq!(error.0, ErrorCode::BadRequest);
        let snapshot = service.snapshot().unwrap();
        assert_eq!(snapshot.revision, revision);
        assert!(snapshot.layout.sessions[0].tabs[0].panes.is_empty());

        let reply = service
            .mutate_batch(
                Some(revision),
                Some("batch-ok"),
                vec![
                    LayoutCommand::AddPane {
                        session_id: session,
                        tab_id: tab,
                        pane: pane("left"),
                        focus: true,
                    },
                    LayoutCommand::SplitPane {
                        target_pane: "left".to_owned(),
                        axis: LayoutAxis::Horizontal,
                        pane: pane("right"),
                        ratio: Some(0.5),
                        focus: true,
                    },
                ],
            )
            .unwrap();
        assert_eq!(reply.revision, revision + 1);
        assert_eq!(reply.layout.sessions[0].tabs[0].panes.len(), 2);
        reply.layout.validate().unwrap();

        // A retried batch with the same key must replay instead of adding the panes again.
        let retried = service
            .mutate_batch(
                Some(revision),
                Some("batch-ok"),
                vec![LayoutCommand::AddPane {
                    session_id: session,
                    tab_id: tab,
                    pane: pane("left"),
                    focus: true,
                }],
            )
            .unwrap();
        assert_eq!(retried, reply);
        assert_eq!(
            service.snapshot().unwrap().layout.sessions[0].tabs[0]
                .panes
                .len(),
            2
        );
    }

    #[test]
    fn unfocused_creation_does_not_steal_the_active_session() {
        let directory = tempfile::tempdir().unwrap();
        let service = LayoutService::open(directory.path());
        let mut service = service.lock();
        let (first_session, first_tab) = new_session(&mut service);
        service
            .mutate(
                None,
                None,
                LayoutCommand::AddPane {
                    session_id: first_session,
                    tab_id: first_tab,
                    pane: pane("first"),
                    focus: true,
                },
            )
            .unwrap();

        let second_session = service
            .mutate(
                None,
                None,
                LayoutCommand::CreateSession {
                    id: None,
                    label: "background".to_owned(),
                    endpoint: SessionEndpoint::Local,
                    root_cwd: None,
                    project_workspace_id: None,
                    focus: false,
                },
            )
            .unwrap()
            .created
            .session_id
            .unwrap();
        let second_tab = service
            .mutate(
                None,
                None,
                LayoutCommand::CreateTab {
                    id: None,
                    session_id: second_session,
                    title: "shell".to_owned(),
                    tab_lineage_id: None,
                    focus: true,
                },
            )
            .unwrap()
            .created
            .tab_id
            .unwrap();
        service
            .mutate(
                None,
                None,
                LayoutCommand::AddPane {
                    session_id: second_session,
                    tab_id: second_tab,
                    pane: pane("second"),
                    focus: false,
                },
            )
            .unwrap();

        let snapshot = service.snapshot().unwrap();
        assert_eq!(snapshot.layout.active_session, Some(first_session));
        let second = snapshot.layout.session(second_session).unwrap();
        assert_eq!(second.active_tab, Some(second_tab));
        assert!(
            second.tabs[0]
                .panes
                .iter()
                .any(|pane| pane.pane_key == "second"),
            "the unfocused pane still belongs to the new tab"
        );
    }

    #[test]
    fn corrupt_layout_disables_mutations() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("layout.json"), b"{not json").unwrap();
        let service = LayoutService::open(directory.path());
        let mut service = service.lock();
        assert_eq!(service.snapshot().unwrap_err().0, ErrorCode::Internal);
        let error = service
            .mutate(
                None,
                None,
                LayoutCommand::CreateSession {
                    id: None,
                    label: "main".to_owned(),
                    endpoint: SessionEndpoint::Local,
                    root_cwd: None,
                    project_workspace_id: None,
                    focus: true,
                },
            )
            .unwrap_err();
        assert_eq!(error.0, ErrorCode::Internal);
    }
}
