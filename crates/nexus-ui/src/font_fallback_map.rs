//! UI compatibility re-export for the shared terminal glyph policy.
//! Keep the source of truth in `nexus-domain` so the authoritative snapshot projection and GPUI
//! fallback resolver use the same scalar/range decisions.

pub use nexus_domain::{TerminalFallbackRole, fallback_role_for_grapheme};
