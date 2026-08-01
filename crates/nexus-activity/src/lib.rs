//! Reference-based activity timeline contracts.
//!
//! Terminal blocks, searches, Git reviews, AI messages and jobs retain their
//! own authoritative domain models. This crate only orders lightweight typed
//! references for a shared, virtualized timeline.

use nexus_domain::{
    ActivityItemId, BlockId, ClosedSessionArchiveId, SearchActivityId, SessionId, TabLineageId,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum ActivityItemRef {
    TerminalBlock(BlockId),
    Search(SearchActivityId),
    GitReview(String),
    AiMessage(String),
    BackgroundJob(String),
    SessionMarker(String),
    ArchivedSession(ClosedSessionArchiveId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityState {
    Draft,
    Running,
    Partial,
    Completed,
    Failed,
    Canceled,
    Stale,
    Archived,
    PermissionRequired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityPersistence {
    MemoryOnly,
    Metadata,
    BoundedContent,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActivityItemRecord {
    pub id: ActivityItemId,
    pub workspace_context_id: Option<String>,
    pub session_instance_id: Option<SessionId>,
    pub tab_lineage_id: Option<TabLineageId>,
    pub sequence_no: u64,
    pub created_at_ms: i64,
    pub state: ActivityState,
    pub persistence: ActivityPersistence,
    pub item: ActivityItemRef,
}

#[derive(Clone, Debug)]
pub struct ActivityTimeline {
    max_items: usize,
    next_sequence: u64,
    items: VecDeque<ActivityItemRecord>,
}

impl ActivityTimeline {
    #[must_use]
    pub fn new(max_items: usize) -> Self {
        Self {
            max_items: max_items.clamp(1, 100_000),
            next_sequence: 1,
            items: VecDeque::new(),
        }
    }

    pub fn push(&mut self, mut item: ActivityItemRecord) {
        item.sequence_no = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.items.push_back(item);
        while self.items.len() > self.max_items {
            self.items.pop_front();
        }
    }

    #[must_use]
    pub fn items(&self) -> &VecDeque<ActivityItemRecord> {
        &self.items
    }

    #[must_use]
    pub fn visible_window(&self, start: usize, count: usize) -> Vec<&ActivityItemRecord> {
        self.items.iter().skip(start).take(count).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(label: &str) -> ActivityItemRecord {
        ActivityItemRecord {
            id: ActivityItemId::new(),
            workspace_context_id: None,
            session_instance_id: None,
            tab_lineage_id: None,
            sequence_no: 0,
            created_at_ms: 0,
            state: ActivityState::Completed,
            persistence: ActivityPersistence::Metadata,
            item: ActivityItemRef::SessionMarker(label.to_owned()),
        }
    }

    #[test]
    fn timeline_assigns_monotonic_sequence_and_stays_bounded() {
        let mut timeline = ActivityTimeline::new(2);
        timeline.push(record("one"));
        timeline.push(record("two"));
        timeline.push(record("three"));
        let sequences = timeline
            .items()
            .iter()
            .map(|item| item.sequence_no)
            .collect::<Vec<_>>();
        assert_eq!(sequences, vec![2, 3]);
    }
}
