use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id_type!(WorkspaceId);
id_type!(TabId);
id_type!(PaneId);
id_type!(BlockId);
id_type!(SessionId);
id_type!(TabLineageId);
id_type!(ClosedSessionArchiveId);
id_type!(ActivityItemId);
id_type!(SearchActivityId);
id_type!(ProfileId);
id_type!(RequestId);
id_type!(CandidateId);
id_type!(HistoryEntryId);

impl CandidateId {
    #[must_use]
    pub fn from_stable_bytes(value: &[u8]) -> Self {
        Self(Uuid::new_v5(&Uuid::NAMESPACE_OID, value))
    }
}
