//! Turn two workspace layouts into the explicit commands that transform one into the other.
//!
//! The GUI keeps its own entity graph for rendering and animation, but it no longer owns the
//! persisted topology. Whenever the local graph changes, this diff is sent to the daemon as one
//! atomic command batch. Stable session/tab/pane ids make the translation lossless: a pane move
//! never becomes a close/recreate, and a GUI-created id is preserved instead of replaced.

use crate::layout::{
    LayoutAxis, LayoutCommand, LayoutPane, LayoutSession, LayoutSplit, LayoutTab, WorkspaceLayout,
};
use crate::{SessionId, TabId};
use std::collections::{HashMap, HashSet};

/// Commands that turn `base` into `current`. Revisions and schema versions are ignored.
#[must_use]
pub fn diff_layouts(base: &WorkspaceLayout, current: &WorkspaceLayout) -> Vec<LayoutCommand> {
    let mut commands = Vec::new();
    let base_sessions: HashMap<SessionId, &LayoutSession> = base
        .sessions
        .iter()
        .map(|session| (session.id, session))
        .collect();
    let current_sessions: HashSet<SessionId> =
        current.sessions.iter().map(|session| session.id).collect();

    for session in &current.sessions {
        if !base_sessions.contains_key(&session.id) {
            commands.push(LayoutCommand::CreateSession {
                id: Some(session.id),
                label: session.label.clone(),
                endpoint: session.endpoint.clone(),
                root_cwd: session.root_cwd.clone(),
                project_workspace_id: session.project_workspace_id.clone(),
                focus: false,
            });
        } else if let Some(previous) = base_sessions.get(&session.id)
            && previous.label != session.label
        {
            commands.push(LayoutCommand::RenameSession {
                session_id: session.id,
                label: session.label.clone(),
            });
        }
    }

    for session in &base.sessions {
        if !current_sessions.contains(&session.id) {
            commands.push(LayoutCommand::CloseSession {
                session_id: session.id,
            });
        }
    }

    for session in &current.sessions {
        let previous_session = base_sessions.get(&session.id).copied();
        let previous_tabs: HashMap<TabId, &LayoutTab> = previous_session
            .map_or_default(|session| session.tabs.iter().map(|tab| (tab.id, tab)).collect());
        let current_tabs: HashSet<TabId> = session.tabs.iter().map(|tab| tab.id).collect();

        for tab in &session.tabs {
            if !previous_tabs.contains_key(&tab.id) {
                commands.push(LayoutCommand::CreateTab {
                    id: Some(tab.id),
                    session_id: session.id,
                    title: tab.title.clone(),
                    tab_lineage_id: tab.tab_lineage_id,
                    focus: false,
                });
            }
            let previous = previous_tabs.get(&tab.id).copied();
            let title_changed = previous.is_some_and(|previous| previous.title != tab.title);
            let pinned_changed = previous.is_some_and(|previous| previous.pinned != tab.pinned);
            let color_changed = previous.is_some_and(|previous| previous.color != tab.color);
            if title_changed || pinned_changed || color_changed {
                commands.push(LayoutCommand::UpdateTab {
                    session_id: session.id,
                    tab_id: tab.id,
                    title: title_changed.then(|| tab.title.clone()),
                    pinned: pinned_changed.then_some(tab.pinned),
                    color: color_changed.then(|| tab.color.clone()),
                });
            }
            let custom_title_changed =
                previous.is_some_and(|previous| previous.custom_title != tab.custom_title);
            if custom_title_changed {
                commands.push(LayoutCommand::SetTabCustomTitle {
                    session_id: session.id,
                    tab_id: tab.id,
                    title: tab.custom_title.clone(),
                });
            }
            let floating_changed = previous.map_or(tab.floating.is_some(), |previous| {
                previous.floating != tab.floating
            });
            if floating_changed {
                commands.push(LayoutCommand::SetFloatingPane {
                    session_id: session.id,
                    tab_id: tab.id,
                    floating: tab.floating.clone(),
                });
            }

            diff_panes(
                session.id,
                tab,
                previous,
                current_sessions.contains(&session.id),
                &mut commands,
            );
        }

        for tab in previous_session.map_or(&[][..], |session| &session.tabs) {
            if !current_tabs.contains(&tab.id) {
                commands.push(LayoutCommand::CloseTab {
                    session_id: session.id,
                    tab_id: tab.id,
                });
            }
        }

        let previous_active = previous_session.and_then(|session| session.active_tab);
        if session.active_tab != previous_active
            && let Some(tab_id) = session.active_tab
        {
            commands.push(LayoutCommand::SetSessionActiveTab {
                session_id: session.id,
                tab_id,
            });
        }
    }

    reorder_sessions(base, current, &mut commands);
    reorder_tabs(base, current, &mut commands);

    if base.active_session != current.active_session
        && let Some(session_id) = current.active_session
    {
        commands.push(LayoutCommand::SetActiveSession { session_id });
    }
    commands
}

fn diff_panes(
    session_id: SessionId,
    tab: &LayoutTab,
    previous: Option<&LayoutTab>,
    session_exists: bool,
    commands: &mut Vec<LayoutCommand>,
) {
    if !session_exists {
        return;
    }
    let previous_panes: HashMap<&str, &LayoutPane> = previous.map_or_default(|tab| {
        tab.panes
            .iter()
            .map(|pane| (pane.pane_key.as_str(), pane))
            .collect()
    });
    let current_keys: HashSet<&str> = tab
        .panes
        .iter()
        .map(|pane| pane.pane_key.as_str())
        .collect();

    let mut removed = false;
    for pane_key in previous_panes.keys() {
        if !current_keys.contains(pane_key) {
            commands.push(LayoutCommand::ClosePane {
                pane_key: (*pane_key).to_owned(),
            });
            removed = true;
        }
    }

    let mut known: Vec<String> = previous.map_or_default(|tab| {
        tab.panes
            .iter()
            .filter(|pane| current_keys.contains(pane.pane_key.as_str()))
            .map(|pane| pane.pane_key.clone())
            .collect()
    });
    let axis = tab
        .split
        .as_ref()
        .and_then(first_axis)
        .unwrap_or(LayoutAxis::Horizontal);
    let mut added = false;
    for pane in &tab.panes {
        if previous_panes.contains_key(pane.pane_key.as_str()) {
            continue;
        }
        added = true;
        if let Some(target) = known.first() {
            commands.push(LayoutCommand::SplitPane {
                target_pane: target.clone(),
                axis,
                pane: pane.clone(),
                ratio: None,
                focus: false,
            });
        } else {
            commands.push(LayoutCommand::AddPane {
                session_id,
                tab_id: tab.id,
                pane: pane.clone(),
                focus: false,
            });
        }
        known.push(pane.pane_key.clone());
    }

    if !tab.panes.is_empty() {
        let split_changed = previous.is_none_or(|previous| previous.split != tab.split);
        if added || removed || split_changed {
            commands.push(LayoutCommand::SetTabSplit {
                session_id,
                tab_id: tab.id,
                split: tab.split.clone(),
            });
        }
    }

    for pane in &tab.panes {
        if let Some(previous) = previous_panes.get(pane.pane_key.as_str()) {
            if previous.title != pane.title {
                commands.push(LayoutCommand::RenamePane {
                    pane_key: pane.pane_key.clone(),
                    title: pane.title.clone(),
                });
            }
            if previous.cwd != pane.cwd {
                commands.push(LayoutCommand::SetPaneCwd {
                    pane_key: pane.pane_key.clone(),
                    cwd: pane.cwd.clone(),
                });
            }
            if previous.git_review_root != pane.git_review_root {
                commands.push(LayoutCommand::SetPaneGitReview {
                    pane_key: pane.pane_key.clone(),
                    repository_root: pane.git_review_root.clone(),
                });
            }
        }
    }

    let previous_focus = previous.and_then(|tab| tab.focused_pane.as_deref());
    if tab.focused_pane.as_deref() != previous_focus
        && let Some(pane_key) = &tab.focused_pane
    {
        commands.push(LayoutCommand::SetTabFocus {
            session_id,
            tab_id: tab.id,
            pane_key: pane_key.clone(),
        });
    }
}

fn first_axis(split: &LayoutSplit) -> Option<LayoutAxis> {
    match split {
        LayoutSplit::Leaf { .. } => None,
        LayoutSplit::Axis { axis, .. } => Some(*axis),
    }
}

fn reorder_sessions(
    base: &WorkspaceLayout,
    current: &WorkspaceLayout,
    commands: &mut Vec<LayoutCommand>,
) {
    let current_ids: HashSet<SessionId> =
        current.sessions.iter().map(|session| session.id).collect();
    let mut order: Vec<SessionId> = base
        .sessions
        .iter()
        .map(|session| session.id)
        .filter(|id| current_ids.contains(id))
        .collect();
    for session in &current.sessions {
        if !order.contains(&session.id) {
            order.push(session.id);
        }
    }
    for (index, session) in current.sessions.iter().enumerate() {
        let Some(position) = order.iter().position(|id| *id == session.id) else {
            continue;
        };
        if position != index {
            commands.push(LayoutCommand::MoveSession {
                session_id: session.id,
                index,
            });
            order.remove(position);
            order.insert(index.min(order.len()), session.id);
        }
    }
}

fn reorder_tabs(
    base: &WorkspaceLayout,
    current: &WorkspaceLayout,
    commands: &mut Vec<LayoutCommand>,
) {
    let base_sessions: HashMap<SessionId, &LayoutSession> = base
        .sessions
        .iter()
        .map(|session| (session.id, session))
        .collect();
    for session in &current.sessions {
        let current_ids: HashSet<TabId> = session.tabs.iter().map(|tab| tab.id).collect();
        let mut order: Vec<TabId> = base_sessions.get(&session.id).map_or_default(|session| {
            session
                .tabs
                .iter()
                .map(|tab| tab.id)
                .filter(|id| current_ids.contains(id))
                .collect()
        });
        for tab in &session.tabs {
            if !order.contains(&tab.id) {
                order.push(tab.id);
            }
        }
        for (index, tab) in session.tabs.iter().enumerate() {
            let Some(position) = order.iter().position(|id| *id == tab.id) else {
                continue;
            };
            if position != index {
                commands.push(LayoutCommand::MoveTab {
                    session_id: session.id,
                    tab_id: tab.id,
                    index,
                });
                order.remove(position);
                order.insert(index.min(order.len()), tab.id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionEndpoint;
    use crate::layout::{LayoutPaneKind, LayoutTab};

    fn pane(key: &str) -> LayoutPane {
        LayoutPane {
            pane_key: key.to_owned(),
            title: key.to_owned(),
            kind: LayoutPaneKind::Shell,
            cwd: None,
            git_review_root: None,
        }
    }

    fn layout_with_two_panes() -> WorkspaceLayout {
        let mut layout = WorkspaceLayout::default();
        let session = layout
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
                session_id: session,
                title: "one".to_owned(),
                tab_lineage_id: None,
                focus: true,
            })
            .unwrap()
            .tab_id
            .unwrap();
        layout
            .apply(LayoutCommand::AddPane {
                session_id: session,
                tab_id: tab,
                pane: pane("left"),
                focus: true,
            })
            .unwrap();
        layout
            .apply(LayoutCommand::SplitPane {
                target_pane: "left".to_owned(),
                axis: LayoutAxis::Horizontal,
                pane: pane("right"),
                ratio: None,
                focus: true,
            })
            .unwrap();
        layout
    }

    #[test]
    fn identical_layouts_produce_no_commands() {
        let layout = layout_with_two_panes();
        assert!(diff_layouts(&layout, &layout).is_empty());
    }

    #[test]
    fn diff_recreates_a_renamed_tab_added_pane_and_focus() {
        let base = layout_with_two_panes();
        let mut current = base.clone();
        let session = current.sessions[0].id;
        let tab = current.sessions[0].tabs[0].id;
        current
            .apply(LayoutCommand::UpdateTab {
                session_id: session,
                tab_id: tab,
                title: Some("renamed".to_owned()),
                pinned: Some(true),
                color: Some("ocean".to_owned()),
            })
            .unwrap();
        current
            .apply(LayoutCommand::SplitPane {
                target_pane: "right".to_owned(),
                axis: LayoutAxis::Vertical,
                pane: pane("third"),
                ratio: None,
                focus: true,
            })
            .unwrap();
        let commands = diff_layouts(&base, &current);
        assert!(commands.iter().any(|command| matches!(
            command,
            LayoutCommand::UpdateTab { title: Some(title), .. } if title == "renamed"
        )));
        assert!(commands.iter().any(|command| matches!(
            command,
            LayoutCommand::SplitPane { pane: LayoutPane { pane_key, .. }, .. } if pane_key == "third"
        )));
        let mut applied = base;
        for command in commands {
            applied.apply(command).unwrap();
        }
        assert_eq!(applied.sessions, current.sessions);
    }

    #[test]
    fn diff_updates_git_review_root_with_set_pane_git_review() {
        let base = layout_with_two_panes();
        let mut current = base.clone();
        current
            .apply(LayoutCommand::SetPaneGitReview {
                pane_key: "right".to_owned(),
                repository_root: Some("/tmp/review-repo".to_owned()),
            })
            .unwrap();
        let commands = diff_layouts(&base, &current);
        assert!(commands.iter().any(|command| matches!(
            command,
            LayoutCommand::SetPaneGitReview { pane_key, repository_root }
                if pane_key == "right"
                    && repository_root.as_deref() == Some("/tmp/review-repo")
        )));
        let mut applied = base;
        for command in commands {
            applied.apply(command).unwrap();
        }
        assert_eq!(applied.sessions, current.sessions);
    }

    #[test]
    fn diff_updates_pane_cwd_with_set_pane_cwd() {
        let base = layout_with_two_panes();
        let mut current = base.clone();
        let session = current.sessions[0].id;
        let tab = current.sessions[0].tabs[0].id;
        current
            .apply(LayoutCommand::SetPaneCwd {
                pane_key: "left".to_owned(),
                cwd: Some("/tmp/next".to_owned()),
            })
            .unwrap();
        let commands = diff_layouts(&base, &current);
        assert!(commands.iter().any(|command| matches!(
            command,
            LayoutCommand::SetPaneCwd { pane_key, cwd }
                if pane_key == "left" && cwd.as_deref() == Some("/tmp/next")
        )));
        let mut applied = base;
        for command in commands {
            applied.apply(command).unwrap();
        }
        assert_eq!(applied.sessions, current.sessions);
        // The session/tab ids stay stable in the applied layout.
        assert_eq!(applied.sessions[0].id, session);
        assert_eq!(applied.sessions[0].tabs[0].id, tab);
    }

    #[test]
    fn diff_closes_a_removed_pane_and_reorders_tabs() {
        let mut base = layout_with_two_panes();
        let session = base.sessions[0].id;
        let second = base
            .apply(LayoutCommand::CreateTab {
                id: Some(TabId::new()),
                session_id: session,
                title: "two".to_owned(),
                tab_lineage_id: None,
                focus: false,
            })
            .unwrap()
            .tab_id
            .unwrap();
        base.apply(LayoutCommand::AddPane {
            session_id: session,
            tab_id: second,
            pane: pane("two-pane"),
            focus: false,
        })
        .unwrap();
        let mut current = base.clone();
        current
            .apply(LayoutCommand::ClosePane {
                pane_key: "right".to_owned(),
            })
            .unwrap();
        current
            .apply(LayoutCommand::MoveTab {
                session_id: session,
                tab_id: second,
                index: 0,
            })
            .unwrap();
        let commands = diff_layouts(&base, &current);
        let mut applied = base;
        for command in commands {
            applied.apply(command).unwrap();
        }
        assert_eq!(applied.sessions, current.sessions);
        assert!(
            applied.sessions[0].tabs[0]
                .panes
                .iter()
                .all(|pane| pane.pane_key != "right")
        );
    }

    #[test]
    fn diff_keeps_gui_created_ids() {
        let base = WorkspaceLayout::default();
        let mut current = WorkspaceLayout::default();
        let session = SessionId::new();
        let tab = TabId::new();
        current.sessions.push(LayoutSession {
            id: session,
            label: "gui".to_owned(),
            endpoint: SessionEndpoint::Local,
            root_cwd: None,
            project_workspace_id: None,
            active_tab: Some(tab),
            tabs: vec![LayoutTab {
                id: tab,
                title: "tab".to_owned(),
                custom_title: None,
                pinned: false,
                color: "standard".to_owned(),
                tab_lineage_id: None,
                focused_pane: Some("p1".to_owned()),
                panes: vec![pane("p1")],
                split: Some(LayoutSplit::Leaf {
                    pane_key: "p1".to_owned(),
                }),
                floating: None,
            }],
        });
        let commands = diff_layouts(&base, &current);
        let mut applied = base;
        for command in commands {
            applied.apply(command).unwrap();
        }
        assert_eq!(applied.sessions[0].id, session);
        assert_eq!(applied.sessions[0].tabs[0].id, tab);
        assert_eq!(applied.sessions[0].tabs[0].panes[0].pane_key, "p1");
    }

    #[test]
    fn diff_carries_the_floating_card_and_normalize_drops_a_stale_key() {
        let base = layout_with_two_panes();
        let session = base.sessions[0].id;
        let tab = base.sessions[0].tabs[0].id;
        let mut current = base.clone();
        current
            .apply(LayoutCommand::SetFloatingPane {
                session_id: session,
                tab_id: tab,
                floating: Some(crate::layout::LayoutFloatingPane {
                    pane_key: "right".to_owned(),
                    x: 40.0,
                    y: 24.0,
                    width: 520.0,
                    height: 340.0,
                }),
            })
            .unwrap();
        let commands = diff_layouts(&base, &current);
        assert!(commands.iter().any(|command| matches!(
            command,
            LayoutCommand::SetFloatingPane { floating: Some(card), .. }
                if card.pane_key == "right" && (card.width - 520.0).abs() < f32::EPSILON
        )));
        let mut applied = base;
        for command in commands {
            applied.apply(command).unwrap();
        }
        assert_eq!(applied.sessions, current.sessions);

        current.sessions[0].tabs[0].floating = Some(crate::layout::LayoutFloatingPane {
            pane_key: "missing".to_owned(),
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 300.0,
        });
        current.normalize();
        assert_eq!(current.sessions[0].tabs[0].floating, None);
    }

    #[test]
    fn diff_closes_a_removed_session_and_repoints_the_active_one() {
        let mut base = layout_with_two_panes();
        let first_session = base.sessions[0].id;
        let second_session = base
            .apply(LayoutCommand::CreateSession {
                id: Some(SessionId::new()),
                label: "second".to_owned(),
                endpoint: SessionEndpoint::Local,
                root_cwd: None,
                project_workspace_id: None,
                focus: true,
            })
            .unwrap()
            .session_id
            .unwrap();
        let tab = base
            .apply(LayoutCommand::CreateTab {
                id: Some(TabId::new()),
                session_id: second_session,
                title: "second".to_owned(),
                tab_lineage_id: None,
                focus: true,
            })
            .unwrap()
            .tab_id
            .unwrap();
        base.apply(LayoutCommand::AddPane {
            session_id: second_session,
            tab_id: tab,
            pane: pane("second-pane"),
            focus: true,
        })
        .unwrap();
        assert_eq!(base.active_session, Some(second_session));

        let mut current = base.clone();
        current
            .apply(LayoutCommand::CloseSession {
                session_id: second_session,
            })
            .unwrap();
        current
            .apply(LayoutCommand::SetActiveSession {
                session_id: first_session,
            })
            .unwrap();
        let commands = diff_layouts(&base, &current);
        let mut applied = base;
        for command in commands {
            applied.apply(command).unwrap();
        }
        assert_eq!(applied.sessions, current.sessions);
        assert_eq!(applied.active_session, Some(first_session));
    }

    #[test]
    fn diff_closes_a_tab_and_moves_the_focused_pane() {
        let mut base = layout_with_two_panes();
        let session = base.sessions[0].id;
        let tab = base
            .apply(LayoutCommand::CreateTab {
                id: Some(TabId::new()),
                session_id: session,
                title: "two".to_owned(),
                tab_lineage_id: None,
                focus: true,
            })
            .unwrap()
            .tab_id
            .unwrap();
        base.apply(LayoutCommand::AddPane {
            session_id: session,
            tab_id: tab,
            pane: pane("two-pane"),
            focus: true,
        })
        .unwrap();

        let mut current = base.clone();
        let first_tab = current.sessions[0].tabs[0].id;
        current
            .apply(LayoutCommand::CloseTab {
                session_id: session,
                tab_id: tab,
            })
            .unwrap();
        current
            .apply(LayoutCommand::SetSessionActiveTab {
                session_id: session,
                tab_id: first_tab,
            })
            .unwrap();
        current
            .apply(LayoutCommand::SetTabFocus {
                session_id: session,
                tab_id: first_tab,
                pane_key: "right".to_owned(),
            })
            .unwrap();
        let commands = diff_layouts(&base, &current);
        let mut applied = base;
        for command in commands {
            applied.apply(command).unwrap();
        }
        assert_eq!(applied.sessions, current.sessions);
        assert_eq!(
            applied.sessions[0].tabs[0].focused_pane.as_deref(),
            Some("right")
        );
    }
}
