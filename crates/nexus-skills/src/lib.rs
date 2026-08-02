//! Trusted-local Luau mini-apps for Nexus Terminal.
//!
//! The runtime exposes a small compatibility layer around Lua 5.1-style APIs.
//! Filesystem, process and network authority are still owned by Rust and are
//! bounded by the package manifest. `host.*` is the product-neutral API name;
//! `nexus.*` remains a compatibility alias for early packages.

mod binary;
mod catalog;
mod command;
mod development;
mod manifest;
mod package;
mod path_guard;
mod process;
mod runtime;
mod service;

pub use binary::{BinaryCheck, BinaryState, ResolvedBinary};
pub use catalog::{SkillCatalogEntry, SkillCatalogIndex};
pub use command::{SkillCliCommand, SkillCliParseError, parse_skill_cli};
pub use development::{
    SkillDevHashResult, SkillDevInitResult, initialize_skill_project, update_skill_entrypoint_hash,
};
pub use manifest::{
    BinaryAccess, BinaryRequirement, CommandDeclaration, FsScope, MiniAppCapabilities,
    MiniAppLimits, MiniAppPermissions, MiniAppUi, PackageKind, PermissionLevel, ProbeCommand,
    SkillArgument, SkillArgumentType, SkillManifest,
};
pub use package::{
    PackageDiagnostic, PackageDiagnosticLevel, PackageLoadMode, SkillPackage, SkillSummary,
};
pub use process::ProcessRunRecord;
pub use runtime::{
    FileAccessKind, MiniAppProgress, MiniAppRunResult, MiniAppRuntimeError, MiniAppRuntimeEvent,
    PermissionPrompt, PermissionRequest, PermissionRequestKind,
};
pub use service::{
    PreparedSkillAction, SkillCommandNotice, SkillCommandOutcome, SkillNoticeLevel, SkillService,
    SkillServiceConfig,
};
