//! Session records: a named group of tabs bound to one execution endpoint.
//!
//! Iteration 155 keeps execution in-process, so every record produced by the app is
//! [`SessionEndpoint::Local`]. The endpoint field is the seam the local daemon (156) and the remote
//! daemon (157) populate; nothing in the UI assumes a process boundary yet.

use crate::{SessionId, TabId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

/// Where a session's PTYs live.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum SessionEndpoint {
    /// A local shell owned by this process (155) or the local daemon (156).
    #[default]
    Local,
    /// A session owned by `nexus-daemon` on a remote host over the SSH tunnel (157).
    RemoteDaemon {
        /// Stable host identifier from the user's host inventory.
        host_id: String,
    },
}

impl SessionEndpoint {
    /// Short label used by the switcher group heading and the pill tooltip.
    #[must_use]
    pub fn group_label(&self) -> &'static str {
        match self {
            Self::Local => "This Mac",
            Self::RemoteDaemon { .. } => "Remote",
        }
    }

    /// Whether the endpoint uses the local process. Shadowing is intentional: `is_local` reads
    /// better at call sites than `matches!(...)`.
    #[must_use]
    pub const fn is_local(&self) -> bool {
        matches!(self, Self::Local)
    }
}

/// One named workspace: a tab group plus the endpoint its panes live on.
///
/// `tabs` is authoritative on disk and for the future daemon. The in-process UI treats
/// `Tab::session_id` as the live ownership edge and rebuilds this list when it persists, so the two
/// cannot drift while a tab is being dragged or closed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: SessionId,
    pub label: String,
    #[serde(default)]
    pub endpoint: SessionEndpoint,
    #[serde(default)]
    pub root_cwd: Option<PathBuf>,
    #[serde(default)]
    pub project_workspace_id: Option<String>,
    #[serde(default)]
    pub tabs: Vec<TabId>,
    #[serde(default)]
    pub active_tab: Option<TabId>,
    #[serde(default)]
    pub created_at_ms: i64,
    #[serde(default)]
    pub updated_at_ms: i64,
}

impl SessionRecord {
    /// A fresh local session. `label` is used verbatim; callers pick a generated or user-typed one.
    #[must_use]
    pub fn new_local(label: impl Into<String>) -> Self {
        let now = now_ms();
        Self {
            id: SessionId::new(),
            label: label.into(),
            endpoint: SessionEndpoint::Local,
            root_cwd: None,
            project_workspace_id: None,
            tabs: Vec::new(),
            active_tab: None,
            created_at_ms: now,
            updated_at_ms: now,
        }
    }

    /// The implicit session every pre-155 tab migrates into.
    #[must_use]
    pub fn main() -> Self {
        let mut session = Self::new_local(DEFAULT_SESSION_LABEL);
        session.id = SessionId(Uuid::from_u128(1));
        session
    }

    /// Touch the modification stamp after a rename, reorder or tab change.
    pub fn touch(&mut self) {
        self.updated_at_ms = now_ms();
    }
}

pub const DEFAULT_SESSION_LABEL: &str = "Main";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Memorable `adjective-noun` labels, matching the Rex session switcher (`electric-oasis`).
///
/// The lists are intentionally local: a 64 × 64 space gives 4096 combinations, enough for a
/// window full of sessions, and avoids a new dependency for a cosmetic generator. Collisions are
/// checked against the labels already in use, then resolved with a numeric suffix.
const ADJECTIVES: &[&str] = &[
    "amber", "ancient", "autumn", "azure", "bold", "brave", "breezy", "bright", "brisk", "calm",
    "clever", "cobalt", "copper", "coral", "cosmic", "crimson", "crystal", "dapper", "dawn",
    "deep", "drifting", "dusty", "eager", "early", "electric", "ember", "emerald", "faint",
    "fleet", "foggy", "gentle", "golden", "grand", "green", "hidden", "hollow", "humble", "icy",
    "indigo", "ivory", "jade", "keen", "lively", "lunar", "mellow", "midnight", "misty", "modern",
    "mossy", "muted", "nimble", "noble", "north", "olive", "opal", "pale", "patient", "pearl",
    "quiet", "rapid", "rosy", "rustic", "sable", "sandy", "scarlet", "silent", "silver", "soft",
    "solar", "spry", "still", "stormy", "sunny", "swift", "tidal", "tranquil", "velvet", "vivid",
    "warm", "wild", "winter", "wise",
];

const NOUNS: &[&str] = &[
    "anchor",
    "atlas",
    "bay",
    "beacon",
    "birch",
    "bloom",
    "brook",
    "canyon",
    "cedar",
    "cliff",
    "cloud",
    "comet",
    "cove",
    "creek",
    "crest",
    "dawn",
    "delta",
    "dune",
    "echo",
    "ember",
    "field",
    "fjord",
    "forest",
    "garden",
    "glade",
    "glen",
    "grove",
    "harbor",
    "haven",
    "heath",
    "horizon",
    "island",
    "juniper",
    "lagoon",
    "lantern",
    "ledge",
    "lighthouse",
    "lily",
    "maple",
    "meadow",
    "mesa",
    "mist",
    "moon",
    "morning",
    "moss",
    "oasis",
    "ocean",
    "orchard",
    "peak",
    "pine",
    "plateau",
    "pond",
    "prairie",
    "quartz",
    "rain",
    "reef",
    "ridge",
    "river",
    "rock",
    "root",
    "shore",
    "sky",
    "slope",
    "spring",
    "spruce",
    "star",
    "stone",
    "stream",
    "summit",
    "sunset",
    "thicket",
    "tide",
    "timber",
    "trail",
    "valley",
    "vault",
    "willow",
    "wind",
    "wood",
];

/// Pick a two-word label that is not already in `taken`.
///
/// Uses the UUID generator as the entropy source (already a workspace dependency) and checks the
/// result against the live session labels. A tail counter guarantees termination even if the
/// caller has somehow consumed every pair.
#[must_use]
pub fn generated_session_label<'a>(taken: impl IntoIterator<Item = &'a str>) -> String {
    let taken: Vec<&str> = taken.into_iter().collect();
    for _ in 0..64 {
        let random = Uuid::new_v4().as_u128();
        let adjective = ADJECTIVES[(random as usize) % ADJECTIVES.len()];
        let noun = NOUNS[((random >> 32) as usize) % NOUNS.len()];
        let label = format!("{adjective}-{noun}");
        if !taken.iter().any(|existing| *existing == label) {
            return label;
        }
    }
    let base = format!(
        "{}-{}",
        ADJECTIVES[(Uuid::new_v4().as_u128() as usize) % ADJECTIVES.len()],
        NOUNS[(Uuid::new_v4().as_u128() as usize >> 16) % NOUNS.len()]
    );
    (2..=999)
        .map(|suffix| format!("{base}-{suffix}"))
        .find(|candidate| !taken.iter().any(|existing| *existing == candidate))
        .unwrap_or_else(|| format!("session-{}", Uuid::new_v4().simple()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_labels_are_two_memorable_words() {
        for _ in 0..256 {
            let label = generated_session_label([]);
            let parts: Vec<&str> = label.split('-').collect();
            assert_eq!(parts.len(), 2, "{label}");
            assert!(ADJECTIVES.contains(&parts[0]), "{label}");
            assert!(NOUNS.contains(&parts[1]), "{label}");
        }
    }

    #[test]
    fn generated_labels_avoid_the_labels_already_in_use() {
        let mut labels = Vec::new();
        for _ in 0..64 {
            let label = generated_session_label(labels.iter().map(String::as_str));
            assert!(!labels.contains(&label), "duplicate {label}");
            labels.push(label);
        }
    }

    #[test]
    fn main_session_is_stable_for_migration() {
        let first = SessionRecord::main();
        let second = SessionRecord::main();
        assert_eq!(first.id, second.id);
        assert_eq!(first.label, DEFAULT_SESSION_LABEL);
        assert!(first.endpoint.is_local());
        assert_eq!(first.endpoint.group_label(), "This Mac");
    }

    #[test]
    fn session_record_round_trips_with_a_remote_endpoint() {
        let mut session = SessionRecord::new_local("morning-cove");
        session.endpoint = SessionEndpoint::RemoteDaemon {
            host_id: "host-1".to_owned(),
        };
        session.tabs.push(TabId::new());
        let encoded = serde_json::to_string(&session).expect("serialize session");
        let decoded: SessionRecord = serde_json::from_str(&encoded).expect("deserialize session");
        assert_eq!(decoded.label, "morning-cove");
        assert_eq!(decoded.tabs, session.tabs);
        assert_eq!(decoded.endpoint, session.endpoint);
    }
}
