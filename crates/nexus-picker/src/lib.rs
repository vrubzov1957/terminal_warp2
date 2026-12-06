//! Shared, UI-framework-independent picker state used by history, completion
//! and filesystem overlays.

use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::{cmp::Ordering, collections::HashSet, hash::Hash};
use unicode_normalization::UnicodeNormalization;

pub const MAX_MATERIALIZED_ROWS: usize = 500;

pub trait PickerItem: Clone + Send + Sync + 'static {
    type Id: Clone + Eq + Hash + Send + Sync + 'static;

    fn stable_id(&self) -> Self::Id;
    fn search_text(&self) -> &str;

    /// Optional cross-source identity.
    ///
    /// `stable_id` must stay unique per source row (a Nexus history UUID and a `.zsh_history`
    /// line are different records). Two records can still be *the same suggestion* to the user.
    /// Returning the same key for both makes the picker show it once while keeping the source
    /// metadata on the first, highest-ranked row. Items that are legitimately distinct (files,
    /// navigation targets) return `None`.
    fn dedupe_key(&self) -> Option<String> {
        None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayKind {
    Completion,
    History,
    Files,
    WorkspaceSearch,
    Commands,
    Skills,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PickerMatchMode {
    #[default]
    Fuzzy,
    Prefix,
}

#[derive(Clone, Debug)]
pub struct RankedItem<T: PickerItem> {
    pub item: T,
    pub score: i64,
    pub matched_positions: SmallVec<[u32; 16]>,
    pub ordinal: usize,
}

#[derive(Clone, Debug)]
pub struct PickerState<T: PickerItem> {
    pub kind: OverlayKind,
    pub query: String,
    pub original_draft: String,
    pub original_cursor_byte: usize,
    pub selected_id: Option<T::Id>,
    pub ranked: Vec<RankedItem<T>>,
    pub loading: bool,
    pub truncated: bool,
    pub progress: Option<(usize, usize)>,
    match_mode: PickerMatchMode,
    source_items: Vec<T>,
    /// Canonical keys of the deduped items, for sources that opt into `dedupe_key`.
    source_keys: HashSet<String>,
}

impl<T: PickerItem> PickerState<T> {
    #[must_use]
    pub fn new(kind: OverlayKind, original_draft: String, original_cursor_byte: usize) -> Self {
        Self {
            kind,
            query: String::new(),
            original_draft,
            original_cursor_byte,
            selected_id: None,
            ranked: Vec::new(),
            loading: false,
            truncated: false,
            progress: None,
            match_mode: PickerMatchMode::Fuzzy,
            source_items: Vec::new(),
            source_keys: HashSet::new(),
        }
    }

    pub fn set_match_mode(&mut self, match_mode: PickerMatchMode) {
        if self.match_mode == match_mode {
            return;
        }
        self.match_mode = match_mode;
        self.refilter();
    }

    pub fn replace_items(&mut self, items: Vec<T>) {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        self.source_items = items
            .into_iter()
            .filter(|item| {
                let id_is_new = seen_ids.insert(item.stable_id());
                let key_is_new = item.dedupe_key().is_none_or(|key| seen_keys.insert(key));
                id_is_new && key_is_new
            })
            .collect();
        self.source_keys = seen_keys;
        self.refilter();
    }

    pub fn append_items(&mut self, items: impl IntoIterator<Item = T>) {
        let selected = self.selected_id.clone();
        let mut known: HashSet<T::Id> = self
            .source_items
            .iter()
            .map(PickerItem::stable_id)
            .collect();
        for item in items {
            let key_is_new = item
                .dedupe_key()
                .is_none_or(|key| self.source_keys.insert(key));
            if known.insert(item.stable_id()) && key_is_new {
                self.source_items.push(item);
            }
        }
        self.refilter();
        if let Some(selected) = selected
            && self
                .ranked
                .iter()
                .any(|row| row.item.stable_id() == selected)
        {
            self.selected_id = Some(selected);
        }
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.refilter();
    }

    pub fn select_next(&mut self) {
        if self.ranked.is_empty() {
            self.selected_id = None;
            return;
        }
        let current = self.selected_index().unwrap_or(usize::MAX);
        let next = if current == usize::MAX {
            0
        } else {
            (current + 1) % self.ranked.len()
        };
        self.selected_id = Some(self.ranked[next].item.stable_id());
    }

    pub fn select_previous(&mut self) {
        if self.ranked.is_empty() {
            self.selected_id = None;
            return;
        }
        let current = self.selected_index().unwrap_or(0);
        let previous = current.checked_sub(1).unwrap_or(self.ranked.len() - 1);
        self.selected_id = Some(self.ranked[previous].item.stable_id());
    }

    #[must_use]
    pub fn selected(&self) -> Option<&T> {
        let id = self.selected_id.as_ref()?;
        self.ranked
            .iter()
            .find(|row| row.item.stable_id() == *id)
            .map(|row| &row.item)
    }

    #[must_use]
    pub fn selected_index(&self) -> Option<usize> {
        let selected = self.selected_id.as_ref()?;
        self.ranked
            .iter()
            .position(|row| row.item.stable_id() == *selected)
    }

    /// Returns a stable visible window that always includes the selected row.
    /// The start index is useful for row IDs and the `n / total` indicator.
    #[must_use]
    pub fn visible_window(&self, max_rows: usize) -> (usize, &[RankedItem<T>]) {
        let row_count = max_rows.max(1).min(self.ranked.len());
        if row_count == 0 {
            return (0, &[]);
        }
        let selected = self.selected_index().unwrap_or(0);
        let half = row_count / 2;
        let max_start = self.ranked.len().saturating_sub(row_count);
        let start = selected.saturating_sub(half).min(max_start);
        (start, &self.ranked[start..start + row_count])
    }

    #[must_use]
    pub fn visible_rows(&self, max_rows: usize) -> &[RankedItem<T>] {
        self.visible_window(max_rows).1
    }

    fn refilter(&mut self) {
        let old_selected = self.selected_id.clone();
        let query = normalize(&self.query);
        let mut ranked = self
            .source_items
            .iter()
            .cloned()
            .enumerate()
            .filter_map(|(ordinal, item)| {
                picker_match(self.match_mode, &query, item.search_text()).map(
                    |(score, positions)| RankedItem {
                        item,
                        score,
                        matched_positions: positions,
                        ordinal,
                    },
                )
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.ordinal.cmp(&right.ordinal))
                .then_with(|| {
                    normalize(left.item.search_text()).cmp(&normalize(right.item.search_text()))
                })
        });
        ranked.truncate(MAX_MATERIALIZED_ROWS);
        self.ranked = ranked;
        self.selected_id =
            old_selected.filter(|id| self.ranked.iter().any(|row| row.item.stable_id() == *id));
        if self.selected_id.is_none() {
            self.selected_id = self.ranked.first().map(|row| row.item.stable_id());
        }
    }
}

fn picker_match(
    match_mode: PickerMatchMode,
    query: &str,
    candidate: &str,
) -> Option<(i64, SmallVec<[u32; 16]>)> {
    match match_mode {
        PickerMatchMode::Fuzzy => fuzzy_match(query, candidate),
        PickerMatchMode::Prefix => prefix_match(query, candidate),
    }
}

fn prefix_match(query: &str, candidate: &str) -> Option<(i64, SmallVec<[u32; 16]>)> {
    let query = normalize(query);
    let candidate_normalized = normalize(candidate);
    if query.is_empty() {
        return Some((0, SmallVec::new()));
    }
    if !candidate_normalized.starts_with(&query) {
        return None;
    }
    let query_len = u32::try_from(query.chars().count()).ok()?;
    let positions = (0..query_len).collect();
    if candidate_normalized == query {
        return Some((20_000, positions));
    }
    let candidate_len = i64::try_from(candidate_normalized.len()).unwrap_or(i64::MAX);
    Some((15_000_i64.saturating_sub(candidate_len), positions))
}

#[must_use]
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<(i64, SmallVec<[u32; 16]>)> {
    let query = normalize(query);
    let candidate_normalized = normalize(candidate);
    if query.is_empty() {
        return Some((0, SmallVec::new()));
    }
    let query_len = u32::try_from(query.chars().count()).ok()?;
    if candidate_normalized == query {
        return Some((20_000, (0..query_len).collect()));
    }
    if candidate_normalized.starts_with(&query) {
        let positions = (0..query_len).collect();
        let candidate_len = i64::try_from(candidate_normalized.len()).unwrap_or(i64::MAX);
        return Some((15_000_i64.saturating_sub(candidate_len), positions));
    }

    let query_chars = query.chars().collect::<Vec<_>>();
    let candidate_chars = candidate_normalized.chars().collect::<Vec<_>>();
    let mut positions = SmallVec::<[u32; 16]>::new();
    let mut query_index = 0;
    let mut score = 0_i64;
    let mut previous_match = None;
    for (candidate_index, ch) in candidate_chars.iter().enumerate() {
        if query_index >= query_chars.len() {
            break;
        }
        if *ch != query_chars[query_index] {
            continue;
        }
        positions.push(u32::try_from(candidate_index).ok()?);
        score += 100;
        if candidate_index == 0
            || candidate_chars
                .get(candidate_index.wrapping_sub(1))
                .is_some_and(|previous| matches!(previous, '/' | '-' | '_' | ' ' | '.'))
        {
            score += 80;
        }
        if previous_match.is_some_and(|previous| previous + 1 == candidate_index) {
            score += 120;
        }
        previous_match = Some(candidate_index);
        query_index += 1;
    }
    if query_index != query_chars.len() {
        return None;
    }
    let candidate_len = i64::try_from(candidate_chars.len()).unwrap_or(i64::MAX);
    score = score.saturating_sub(candidate_len);
    Some((score, positions))
}

fn normalize(value: &str) -> String {
    value.nfkc().flat_map(char::to_lowercase).collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickerAction {
    Next,
    Previous,
    Accept,
    Cancel,
}

impl Ord for PickerAction {
    fn cmp(&self, other: &Self) -> Ordering {
        (*self as u8).cmp(&(*other as u8))
    }
}

impl PartialOrd for PickerAction {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug)]
    struct Item(&'static str);

    impl PickerItem for Item {
        type Id = &'static str;

        fn stable_id(&self) -> Self::Id {
            self.0
        }

        fn search_text(&self) -> &str {
            self.0
        }
    }

    /// Two rows from different sources that describe the same command.
    #[derive(Clone, Debug)]
    struct KeyedItem(&'static str, &'static str);

    impl PickerItem for KeyedItem {
        type Id = &'static str;

        fn stable_id(&self) -> Self::Id {
            self.0
        }

        fn search_text(&self) -> &str {
            self.1
        }

        fn dedupe_key(&self) -> Option<String> {
            Some(self.1.to_owned())
        }
    }

    #[test]
    fn cross_source_duplicates_collapse_without_dropping_the_first_row() {
        let mut picker = PickerState::new(OverlayKind::History, String::new(), 0);
        picker.replace_items(vec![
            KeyedItem("nexus-uuid", "brew upgrade"),
            KeyedItem("shell-history-9", "brew upgrade"),
            KeyedItem("nexus-uuid-2", "git status"),
        ]);
        assert_eq!(picker.source_items.len(), 2);
        assert_eq!(picker.source_items[0].0, "nexus-uuid");
        assert!(
            picker
                .source_items
                .iter()
                .all(|item| item.0 != "shell-history-9")
        );

        picker.append_items(vec![
            KeyedItem("completion-3", "brew upgrade"),
            KeyedItem("completion-4", "cargo test"),
        ]);
        assert_eq!(picker.source_items.len(), 3);
        assert!(
            picker
                .source_items
                .iter()
                .any(|item| item.0 == "completion-4")
        );
    }

    #[test]
    fn prefix_is_ranked_above_sparse_match() {
        let mut picker = PickerState::new(OverlayKind::Completion, String::new(), 0);
        picker.replace_items(vec![Item("git checkout"), Item("grep integration test")]);
        picker.set_query("git");
        assert_eq!(picker.ranked[0].item.0, "git checkout");
    }

    #[test]
    fn prefix_mode_rejects_sparse_matches_without_changing_default_fuzzy_mode() {
        let mut fuzzy = PickerState::new(OverlayKind::Completion, String::new(), 0);
        fuzzy.replace_items(vec![Item("checkout"), Item("feature-checkout")]);
        fuzzy.set_query("che");
        assert_eq!(fuzzy.ranked.len(), 2);

        let mut prefix = PickerState::new(OverlayKind::Completion, String::new(), 0);
        prefix.set_match_mode(PickerMatchMode::Prefix);
        prefix.replace_items(vec![Item("checkout"), Item("feature-checkout")]);
        prefix.set_query("che");
        assert_eq!(
            prefix
                .ranked
                .iter()
                .map(|row| row.item.0)
                .collect::<Vec<_>>(),
            vec!["checkout"]
        );
    }

    #[test]
    fn first_result_is_selected_for_immediate_enter_acceptance() {
        let mut picker = PickerState::new(OverlayKind::History, "git ".to_owned(), 4);
        picker.replace_items(vec![Item("git status"), Item("git log")]);
        assert_eq!(picker.selected().map(|item| item.0), Some("git status"));
    }

    #[test]
    fn selection_is_stable_when_late_batches_arrive() {
        let mut picker = PickerState::new(OverlayKind::Completion, String::new(), 0);
        picker.replace_items(vec![Item("alpha"), Item("beta")]);
        picker.select_next();
        let selected = picker.selected_id;
        picker.append_items([Item("aardvark")]);
        assert_eq!(picker.selected_id, selected);
    }

    #[test]
    fn visible_window_tracks_cyclic_selection() {
        let mut picker = PickerState::new(OverlayKind::History, String::new(), 0);
        picker.replace_items(vec![Item("a"), Item("b"), Item("c"), Item("d"), Item("e")]);
        picker.select_previous();
        assert_eq!(picker.selected().map(|item| item.0), Some("e"));
        let (start, rows) = picker.visible_window(3);
        assert_eq!(start, 2);
        assert_eq!(
            rows.iter().map(|row| row.item.0).collect::<Vec<_>>(),
            vec!["c", "d", "e"]
        );
        picker.select_next();
        assert_eq!(picker.selected().map(|item| item.0), Some("a"));
        assert_eq!(picker.visible_window(3).0, 0);
    }

    #[test]
    fn visible_window_keeps_the_last_row_visible_for_short_overlays() {
        let mut picker = PickerState::new(OverlayKind::History, String::new(), 0);
        picker.replace_items(vec![
            Item("a"),
            Item("b"),
            Item("c"),
            Item("d"),
            Item("e"),
            Item("f"),
            Item("g"),
        ]);
        for _ in 0..6 {
            picker.select_next();
        }
        let (start, rows) = picker.visible_window(4);
        assert_eq!(picker.selected().map(|item| item.0), Some("g"));
        assert_eq!(start, 3);
        assert_eq!(
            rows.iter().map(|row| row.item.0).collect::<Vec<_>>(),
            vec!["d", "e", "f", "g"]
        );
    }
}
