use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

fn default_entrypoint() -> String {
    "main.lua".to_owned()
}

fn default_runtime() -> String {
    "luau".to_owned()
}

fn default_memory_mib() -> usize {
    16
}

fn default_wall_time_ms() -> u64 {
    5_000
}

fn default_instruction_budget() -> u64 {
    5_000_000
}

fn default_max_host_calls() -> u32 {
    100
}

fn default_max_processes() -> u32 {
    4
}

fn default_max_output_kib() -> usize {
    512
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SchemaVersion {
    Integer(u32),
    Text(String),
}

impl Default for SchemaVersion {
    fn default() -> Self {
        Self::Integer(1)
    }
}

impl SchemaVersion {
    #[must_use]
    pub fn major(&self) -> Option<u32> {
        match self {
            Self::Integer(value) => Some(*value),
            Self::Text(value) => value.split('.').next()?.parse().ok(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    #[default]
    MiniApp,
    AgentSkill,
}

/// Non-authority product features exposed by the Luau host.
///
/// Filesystem, process and network authority are controlled exclusively by
/// `[permissions]` and `[[binaries]]`. The legacy filesystem booleans remain
/// readable so packages from the first dogfood iteration do not fail to parse,
/// but they never raise the manifest permission ceiling.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "capabilities are an explicit independent permission set in the package schema"
)]
#[serde(default)]
pub struct MiniAppCapabilities {
    pub context_read: bool,
    pub ui: bool,
    pub storage: bool,
    pub workspace_file_read: bool,
    pub workspace_file_write: bool,
    pub workspace_file_move: bool,
    pub workspace_file_delete: bool,
    pub network: bool,
    pub process_profiles: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FsScope {
    None,
    #[default]
    CwdRecursive,
    ExplicitPaths,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionLevel {
    #[default]
    Read,
    Write,
    Network,
    Full,
}

impl PermissionLevel {
    const fn rank(self) -> u8 {
        match self {
            Self::Read => 0,
            Self::Write => 1,
            Self::Network => 2,
            Self::Full => 3,
        }
    }

    #[must_use]
    pub fn allows_write(self) -> bool {
        self.rank() >= Self::Write.rank()
    }

    #[must_use]
    pub fn allows_network(self) -> bool {
        self.rank() >= Self::Network.rank()
    }

    #[must_use]
    pub fn allows_outside_paths(self) -> bool {
        self == Self::Full
    }
}

impl PartialOrd for PermissionLevel {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PermissionLevel {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank().cmp(&other.rank())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MiniAppPermissions {
    pub fs_scope: FsScope,
    pub max_level: PermissionLevel,
    pub network: bool,
}

impl Default for MiniAppPermissions {
    fn default() -> Self {
        Self {
            fs_scope: FsScope::CwdRecursive,
            max_level: PermissionLevel::Read,
            network: false,
        }
    }
}

impl MiniAppPermissions {
    #[must_use]
    pub fn can_read_workspace(&self) -> bool {
        self.fs_scope != FsScope::None
    }

    #[must_use]
    pub fn can_write_workspace(&self) -> bool {
        self.can_read_workspace() && self.max_level.allows_write()
    }

    #[must_use]
    pub fn can_request_outside_path(&self) -> bool {
        self.fs_scope == FsScope::ExplicitPaths || self.max_level.allows_outside_paths()
    }

    #[must_use]
    pub fn can_request_network(&self) -> bool {
        self.network && self.max_level.allows_network()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MiniAppLimits {
    #[serde(default = "default_memory_mib")]
    pub memory_mib: usize,
    #[serde(default = "default_wall_time_ms")]
    pub wall_time_ms: u64,
    #[serde(default = "default_instruction_budget")]
    pub instruction_budget: u64,
    #[serde(default = "default_max_host_calls")]
    pub max_host_calls: u32,
    #[serde(default = "default_max_processes")]
    pub max_processes: u32,
    #[serde(default = "default_max_output_kib")]
    pub max_output_kib: usize,
}

impl Default for MiniAppLimits {
    fn default() -> Self {
        Self {
            memory_mib: default_memory_mib(),
            wall_time_ms: default_wall_time_ms(),
            instruction_budget: default_instruction_budget(),
            max_host_calls: default_max_host_calls(),
            max_processes: default_max_processes(),
            max_output_kib: default_max_output_kib(),
        }
    }
}

impl MiniAppLimits {
    pub const MAX_MEMORY_MIB: usize = 64;
    pub const MAX_WALL_TIME_MS: u64 = 30 * 60 * 1_000;
    pub const MAX_INSTRUCTION_BUDGET: u64 = 50_000_000;
    pub const MAX_HOST_CALLS: u32 = 1_000;
    pub const MAX_PROCESSES: u32 = 64;
    pub const MAX_OUTPUT_KIB: usize = 4_096;

    pub fn validate(&self) -> Result<(), String> {
        if self.memory_mib == 0 || self.memory_mib > Self::MAX_MEMORY_MIB {
            return Err(format!(
                "limits.memory_mib must be in 1..={}",
                Self::MAX_MEMORY_MIB
            ));
        }
        if self.wall_time_ms == 0 || self.wall_time_ms > Self::MAX_WALL_TIME_MS {
            return Err(format!(
                "limits.wall_time_ms must be in 1..={}",
                Self::MAX_WALL_TIME_MS
            ));
        }
        if self.instruction_budget == 0 || self.instruction_budget > Self::MAX_INSTRUCTION_BUDGET {
            return Err(format!(
                "limits.instruction_budget must be in 1..={}",
                Self::MAX_INSTRUCTION_BUDGET
            ));
        }
        if self.max_host_calls == 0 || self.max_host_calls > Self::MAX_HOST_CALLS {
            return Err(format!(
                "limits.max_host_calls must be in 1..={}",
                Self::MAX_HOST_CALLS
            ));
        }
        if self.max_processes > Self::MAX_PROCESSES {
            return Err(format!(
                "limits.max_processes must be <= {}",
                Self::MAX_PROCESSES
            ));
        }
        if self.max_output_kib == 0 || self.max_output_kib > Self::MAX_OUTPUT_KIB {
            return Err(format!(
                "limits.max_output_kib must be in 1..={}",
                Self::MAX_OUTPUT_KIB
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstallHints {
    pub macos: Option<String>,
    pub linux: Option<String>,
    pub debian: Option<String>,
    pub arch: Option<String>,
    pub windows: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BinaryAccess {
    #[default]
    Read,
    Write,
}

impl BinaryAccess {
    #[must_use]
    pub const fn may_write(self) -> bool {
        matches!(self, Self::Write)
    }
}

/// A bounded probe declaration. Arrays contain arguments only. String form is
/// accepted for compatibility with the v4 specification and must begin with
/// the same bare executable name declared by the binary entry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProbeCommand {
    Arguments(Vec<String>),
    CommandLine(String),
}

impl Default for ProbeCommand {
    fn default() -> Self {
        Self::Arguments(Vec::new())
    }
}

impl ProbeCommand {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Arguments(arguments) => arguments.is_empty(),
            Self::CommandLine(command) => command.trim().is_empty(),
        }
    }

    pub fn fixed_arguments(&self, program: &str) -> Result<Vec<String>, String> {
        match self {
            Self::Arguments(arguments) => validate_fixed_probe(program, arguments),
            Self::CommandLine(command) => {
                let fields = parse_probe_command(command)?;
                let Some((executable, arguments)) = fields.split_first() else {
                    return Ok(Vec::new());
                };
                if executable != program {
                    return Err(format!(
                        "probe command must begin with the declared program {program}"
                    ));
                }
                validate_fixed_probe(program, arguments)
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BinaryRequirement {
    pub id: String,
    pub program: String,
    pub name: Option<String>,
    pub required: bool,
    /// Minimum effect class for every normal invocation of this binary. This
    /// is package metadata, not Rust-owned knowledge about the executable.
    pub access: BinaryAccess,
    /// When true, every normal invocation requests an action-scoped network
    /// grant. URL-like arguments also trigger the grant independently.
    pub network: bool,
    pub min_version: Option<String>,
    pub tested_version: Option<String>,
    pub max_version: Option<String>,
    pub version_regex: Option<String>,
    pub version_probe: Vec<String>,
    pub check_cmd: Option<String>,
    pub required_capabilities: Vec<String>,
    pub capability_probe: ProbeCommand,
    pub note: Option<String>,
    pub help: Option<String>,
    pub install_hint_id: Option<String>,
    pub install: InstallHints,
}

impl Default for BinaryRequirement {
    fn default() -> Self {
        Self {
            id: String::new(),
            program: String::new(),
            name: None,
            required: true,
            access: BinaryAccess::Read,
            network: false,
            min_version: None,
            tested_version: None,
            max_version: None,
            version_regex: None,
            version_probe: Vec::new(),
            check_cmd: None,
            required_capabilities: Vec::new(),
            capability_probe: ProbeCommand::default(),
            note: None,
            help: None,
            install_hint_id: None,
            install: InstallHints::default(),
        }
    }
}

impl BinaryRequirement {
    #[must_use]
    pub fn effective_id(&self) -> &str {
        if self.id.is_empty() {
            self.name.as_deref().unwrap_or(&self.program)
        } else {
            &self.id
        }
    }

    #[must_use]
    pub fn effective_program(&self) -> &str {
        if self.program.is_empty() {
            self.name.as_deref().unwrap_or_default()
        } else {
            &self.program
        }
    }

    pub fn fixed_version_probe(&self) -> Result<Vec<String>, String> {
        if !self.version_probe.is_empty() {
            return validate_fixed_probe(self.effective_program(), &self.version_probe);
        }
        let Some(check_cmd) = self.check_cmd.as_deref() else {
            return Ok(Vec::new());
        };
        let fields = parse_probe_command(check_cmd)?;
        let Some((executable, arguments)) = fields.split_first() else {
            return Ok(Vec::new());
        };
        if executable != self.effective_program() {
            return Err(format!(
                "binary {} check_cmd must begin with the declared program",
                self.effective_id()
            ));
        }
        validate_fixed_probe(self.effective_program(), arguments)
    }

    pub fn validate(&self) -> Result<(), String> {
        let id = self.effective_id();
        let program = self.effective_program();
        if id.is_empty() || !valid_identifier(id) {
            return Err(
                "binary id must contain only ASCII letters, digits, '.', '_' or '-'".to_owned(),
            );
        }
        if program.is_empty()
            || program.contains('/')
            || program.contains('\\')
            || !valid_identifier(program)
        {
            return Err(format!(
                "binary {id} program must be a bare executable name"
            ));
        }
        for version in [
            self.min_version.as_deref(),
            self.tested_version.as_deref(),
            self.max_version.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            parse_lenient_version(version).map_err(|error| format!("binary {id}: {error}"))?;
        }
        if let Some(pattern) = self.version_regex.as_deref() {
            let regex = regex::Regex::new(pattern)
                .map_err(|error| format!("binary {id} has invalid version_regex: {error}"))?;
            if regex.captures_len() < 2 {
                return Err(format!(
                    "binary {id} version_regex must contain a capture group for the version"
                ));
            }
        }
        let version_probe = self.fixed_version_probe()?;
        let requires_version_probe = self.min_version.is_some()
            || self.tested_version.is_some()
            || self.max_version.is_some()
            || self.version_regex.is_some();
        if requires_version_probe && version_probe.is_empty() {
            return Err(format!(
                "binary {id} declares version constraints without version_probe or check_cmd"
            ));
        }
        let _ = self.capability_probe.fixed_arguments(program)?;
        if self.required_capabilities.len() > 64 {
            return Err(format!(
                "binary {id} may declare at most 64 required capabilities"
            ));
        }
        let mut capability_names = BTreeSet::new();
        for capability in &self.required_capabilities {
            if capability.trim().is_empty()
                || capability.chars().count() > 128
                || capability
                    .chars()
                    .any(|character| matches!(character, '\0' | '\n' | '\r'))
            {
                return Err(format!(
                    "binary {id} capability names must contain 1..=128 printable characters"
                ));
            }
            if !capability_names.insert(capability) {
                return Err(format!(
                    "binary {id} contains duplicate required capability {capability:?}"
                ));
            }
        }
        if !self.required_capabilities.is_empty() && self.capability_probe.is_empty() {
            return Err(format!(
                "binary {id} declares required_capabilities without capability_probe arguments"
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BinaryDependencies {
    pub binaries: Vec<BinaryRequirement>,
}

/// Legacy profile metadata is parsed only to produce a deterministic validation
/// error. It is never consulted by the runtime.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandDeclaration {
    pub id: String,
    pub binary: String,
    pub profile: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillArgumentType {
    #[default]
    String,
    Path,
    File,
    Directory,
    Integer,
    Boolean,
    Enum,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillArgument {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: SkillArgumentType,
    pub description: String,
    pub required: bool,
    pub multiple: bool,
    pub default: Option<String>,
    /// Allowed values for `type = "enum"`.
    pub values: Vec<String>,
    /// Canonical named form. Defaults to `--<name>` when omitted.
    pub flag: Option<String>,
    /// Explicit compact tokens such as `meta-no = "no"`.
    pub aliases: BTreeMap<String, String>,
}

impl SkillArgument {
    #[must_use]
    pub fn effective_flag(&self) -> String {
        self.flag
            .clone()
            .unwrap_or_else(|| format!("--{}", self.name))
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_identifier(&self.name) {
            return Err(format!(
                "argument name {:?} must contain only ASCII letters, digits, '.', '_' or '-'",
                self.name
            ));
        }
        if self.description.chars().count() > 240 {
            return Err(format!(
                "argument {} description must contain at most 240 characters",
                self.name
            ));
        }
        if self.multiple
            && !matches!(
                self.kind,
                SkillArgumentType::Path
                    | SkillArgumentType::File
                    | SkillArgumentType::Directory
                    | SkillArgumentType::String
            )
        {
            return Err(format!(
                "argument {} may be multiple only for string/path/file/directory types",
                self.name
            ));
        }
        if self.required && self.default.is_some() {
            return Err(format!(
                "argument {} cannot be both required and have a default",
                self.name
            ));
        }
        if self.multiple && self.default.is_some() {
            return Err(format!(
                "multiple argument {} cannot declare a scalar default",
                self.name
            ));
        }
        if matches!(self.kind, SkillArgumentType::Enum) {
            if self.values.is_empty() {
                return Err(format!("enum argument {} must declare values", self.name));
            }
            let mut unique = BTreeSet::new();
            for value in &self.values {
                if value.trim().is_empty()
                    || value.len() > 256
                    || value
                        .chars()
                        .any(|character| matches!(character, '\0' | '\n' | '\r'))
                {
                    return Err(format!(
                        "enum argument {} values must contain 1..=256 printable characters",
                        self.name
                    ));
                }
                if !unique.insert(value) {
                    return Err(format!(
                        "enum argument {} contains duplicate value {value:?}",
                        self.name
                    ));
                }
            }
        } else if !self.values.is_empty() {
            return Err(format!(
                "argument {} may declare values only when type = enum",
                self.name
            ));
        }
        let flag = self.effective_flag();
        if !flag.starts_with("--")
            || flag.len() < 3
            || flag.chars().skip(2).any(|character| {
                !(character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
            })
        {
            return Err(format!(
                "argument {} flag must use --kebab-or_snake syntax",
                self.name
            ));
        }
        for (token, value) in &self.aliases {
            if token.trim().is_empty()
                || token.len() > 128
                || token.starts_with('-')
                || token.contains('=')
                || token.chars().any(char::is_whitespace)
            {
                return Err(format!(
                    "argument {} alias tokens must be compact non-flag words",
                    self.name
                ));
            }
            self.validate_value(value)?;
        }
        if let Some(default) = self.default.as_deref() {
            self.validate_value(default)?;
        }
        Ok(())
    }

    pub fn validate_value(&self, value: &str) -> Result<(), String> {
        if value.contains('\0') {
            return Err(format!("argument {} contains NUL", self.name));
        }
        if value.len() > 64 * 1024 {
            return Err(format!(
                "argument {} exceeds the 64 KiB value limit",
                self.name
            ));
        }
        match self.kind {
            SkillArgumentType::Integer => value
                .parse::<i64>()
                .map(|_| ())
                .map_err(|_| format!("argument {} expects an integer, got {value:?}", self.name)),
            SkillArgumentType::Boolean => {
                if matches!(
                    value.to_ascii_lowercase().as_str(),
                    "true" | "false" | "1" | "0" | "yes" | "no" | "on" | "off"
                ) {
                    Ok(())
                } else {
                    Err(format!(
                        "argument {} expects a boolean, got {value:?}",
                        self.name
                    ))
                }
            }
            SkillArgumentType::Path | SkillArgumentType::File | SkillArgumentType::Directory => {
                if value.trim().is_empty() {
                    Err(format!("argument {} expects a non-empty path", self.name))
                } else {
                    Ok(())
                }
            }
            SkillArgumentType::Enum => {
                if self.values.iter().any(|candidate| candidate == value) {
                    Ok(())
                } else {
                    Err(format!(
                        "argument {} expects one of [{}], got {value:?}",
                        self.name,
                        self.values.join(", ")
                    ))
                }
            }
            SkillArgumentType::String => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "declarative UI flags are independent fields in the stable package schema"
)]
#[serde(default)]
pub struct MiniAppUi {
    /// Enables the host-rendered launch form. Even when false, the picker can
    /// open the generic path-list launcher so a package remains usable without
    /// custom GPUI code.
    pub enabled: bool,
    pub title: Option<String>,
    pub description: Option<String>,
    pub run_label: Option<String>,
    pub drop_label: Option<String>,
    pub accepts_files: bool,
    pub accepts_directories: bool,
    pub allow_multiple: bool,
}

impl Default for MiniAppUi {
    fn default() -> Self {
        Self {
            enabled: false,
            title: None,
            description: None,
            run_label: None,
            drop_label: None,
            accepts_files: true,
            accepts_directories: true,
            allow_multiple: true,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PackageIntegrity {
    #[serde(alias = "script_sha256", alias = "main_sha256")]
    pub entrypoint_sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillManifest {
    pub schema_version: SchemaVersion,
    pub kind: PackageKind,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: Option<String>,
    pub license: Option<String>,
    #[serde(default = "default_runtime")]
    pub runtime: String,
    #[serde(default = "default_entrypoint")]
    pub entrypoint: String,
    pub trigger: Option<String>,
    pub min_api_version: Option<String>,
    #[serde(alias = "tested_on_nexus")]
    pub tested_on_host: Option<String>,
    pub capabilities: MiniAppCapabilities,
    pub permissions: MiniAppPermissions,
    pub limits: MiniAppLimits,
    pub integrity: PackageIntegrity,
    pub dependencies: BinaryDependencies,
    pub binaries: Vec<BinaryRequirement>,
    pub commands: Vec<CommandDeclaration>,
    pub args: Vec<SkillArgument>,
    pub ui: MiniAppUi,
}

impl Default for SkillManifest {
    fn default() -> Self {
        Self {
            schema_version: SchemaVersion::default(),
            kind: PackageKind::MiniApp,
            id: String::new(),
            name: String::new(),
            version: String::new(),
            description: String::new(),
            author: None,
            license: None,
            runtime: default_runtime(),
            entrypoint: default_entrypoint(),
            trigger: None,
            min_api_version: None,
            tested_on_host: None,
            capabilities: MiniAppCapabilities::default(),
            permissions: MiniAppPermissions::default(),
            limits: MiniAppLimits::default(),
            integrity: PackageIntegrity::default(),
            dependencies: BinaryDependencies::default(),
            binaries: Vec::new(),
            commands: Vec::new(),
            args: Vec::new(),
            ui: MiniAppUi::default(),
        }
    }
}

impl SkillManifest {
    #[must_use]
    pub fn normalized_capabilities(&self) -> MiniAppCapabilities {
        let mut capabilities = self.capabilities.clone();
        capabilities.workspace_file_read = self.permissions.can_read_workspace();
        capabilities.workspace_file_write = self.permissions.can_write_workspace();
        capabilities.workspace_file_move = self.permissions.can_write_workspace();
        capabilities.workspace_file_delete = self.permissions.can_write_workspace();
        capabilities.network = self.permissions.can_request_network();
        capabilities.process_profiles.clear();
        capabilities
    }

    #[must_use]
    pub fn all_binaries(&self) -> Vec<BinaryRequirement> {
        let mut binaries = self.dependencies.binaries.clone();
        for legacy in &self.binaries {
            let id = legacy.effective_id();
            if !binaries.iter().any(|entry| entry.effective_id() == id) {
                binaries.push(legacy.clone());
            }
        }
        binaries
    }

    #[must_use]
    pub fn declared_binary_id(&self, requested: &str) -> Option<String> {
        self.all_binaries()
            .into_iter()
            .find(|binary| {
                binary.effective_id() == requested || binary.effective_program() == requested
            })
            .map(|binary| binary.effective_id().to_owned())
    }

    #[must_use]
    pub fn argument_bounds(&self) -> (usize, Option<usize>) {
        let minimum = self
            .args
            .iter()
            .filter(|argument| argument.required)
            .count();
        let maximum = if self.args.is_empty() || self.args.iter().any(|argument| argument.multiple)
        {
            None
        } else {
            Some(self.args.len())
        };
        (minimum, maximum)
    }

    pub fn normalize_arguments(&self, supplied: Vec<String>) -> Result<Vec<String>, String> {
        // Packages created before the argument schema remain compatible: an empty
        // declaration means an untyped variadic argv surface. New packages should
        // declare [[args]] so CLI, completion, forms and Luau receive one model.
        if self.args.is_empty() {
            return Ok(supplied);
        }

        let mut values = vec![Vec::<String>::new(); self.args.len()];
        let mut flags = BTreeMap::<String, usize>::new();
        let mut aliases = BTreeMap::<String, (usize, String)>::new();
        for (index, argument) in self.args.iter().enumerate() {
            flags.insert(argument.effective_flag(), index);
            flags.insert(argument.name.clone(), index);
            for (token, value) in &argument.aliases {
                aliases.insert(token.clone(), (index, value.clone()));
            }
        }

        let mut positional_cursor = 0usize;
        let mut token_index = 0usize;
        while token_index < supplied.len() {
            let token = &supplied[token_index];
            if let Some((argument_index, alias_value)) = aliases.get(token) {
                push_argument_value(
                    &self.args[*argument_index],
                    &mut values[*argument_index],
                    alias_value.clone(),
                )?;
                token_index += 1;
                continue;
            }

            let named = token
                .split_once('=')
                .and_then(|(name, value)| {
                    flags.get(name).copied().map(|index| (index, Some(value)))
                })
                .or_else(|| flags.get(token).copied().map(|index| (index, None)));
            if let Some((argument_index, inline_value)) = named {
                let argument = &self.args[argument_index];
                let value = if let Some(value) = inline_value {
                    value.to_owned()
                } else if matches!(argument.kind, SkillArgumentType::Boolean) {
                    "true".to_owned()
                } else {
                    token_index += 1;
                    supplied
                        .get(token_index)
                        .cloned()
                        .ok_or_else(|| format!("{} requires a value", argument.effective_flag()))?
                };
                push_argument_value(argument, &mut values[argument_index], value)?;
                token_index += 1;
                continue;
            }
            if token.starts_with("--")
                || token
                    .split_once('=')
                    .is_some_and(|(name, _)| valid_identifier(name))
            {
                return Err(format!("unknown named argument {token:?}"));
            }

            while positional_cursor < self.args.len()
                && !self.args[positional_cursor].multiple
                && !values[positional_cursor].is_empty()
            {
                positional_cursor += 1;
            }
            let Some(argument) = self.args.get(positional_cursor) else {
                return Err(format!("unexpected argument {token:?}"));
            };
            push_argument_value(argument, &mut values[positional_cursor], token.clone())?;
            if !argument.multiple {
                positional_cursor += 1;
            }
            token_index += 1;
        }

        let mut normalized = Vec::new();
        for (index, argument) in self.args.iter().enumerate() {
            if values[index].is_empty() {
                if let Some(default) = argument.default.as_deref() {
                    argument.validate_value(default)?;
                    normalized.push(default.to_owned());
                } else if argument.required {
                    return Err(format!("missing required argument {}", argument.name));
                }
            } else {
                normalized.extend(values[index].iter().cloned());
            }
        }
        Ok(normalized)
    }

    pub fn validate(&self) -> Result<(), Vec<String>> {
        self.validate_with_integrity(true)
    }

    pub(crate) fn validate_with_integrity(
        &self,
        require_entrypoint_hash: bool,
    ) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        if self.schema_version.major() != Some(1) {
            errors.push("only skill schema version 1 is supported".to_owned());
        }
        if !valid_package_id(&self.id) {
            errors.push("id must be a stable reverse-domain or kebab-case identifier".to_owned());
        }
        if self.name.trim().is_empty() || self.name.chars().count() > 96 {
            errors.push("name must contain 1..=96 characters".to_owned());
        }
        if self.description.trim().is_empty() || self.description.chars().count() > 1_024 {
            errors.push("description must contain 1..=1024 characters".to_owned());
        }
        if self
            .author
            .as_ref()
            .is_some_and(|value| value.chars().count() > 160)
        {
            errors.push("author must contain at most 160 characters".to_owned());
        }
        if self
            .license
            .as_ref()
            .is_some_and(|value| value.chars().count() > 96)
        {
            errors.push("license must contain at most 96 characters".to_owned());
        }
        if Version::parse(&self.version).is_err() {
            errors.push("version must be valid SemVer".to_owned());
        }
        if let Some(version) = self.min_api_version.as_deref()
            && parse_lenient_version(version).is_err()
        {
            errors.push("min_api_version must contain a valid version".to_owned());
        }
        if let Some(version) = self.tested_on_host.as_deref()
            && parse_lenient_version(version).is_err()
        {
            errors.push("tested_on_host must contain a valid version".to_owned());
        }
        if self.kind == PackageKind::MiniApp {
            if !matches!(self.runtime.as_str(), "luau" | "host-luau" | "nexus-luau") {
                errors.push(format!("unsupported runtime {:?}", self.runtime));
            }
            if !valid_entrypoint_path(&self.entrypoint) {
                errors.push(
                    "entrypoint must be a normalized package-relative .lua file outside ignored runtime directories"
                        .to_owned(),
                );
            }
        }
        if let Some(trigger) = self.trigger.as_deref()
            && (trigger.is_empty()
                || trigger.starts_with('/')
                || trigger.chars().any(char::is_whitespace))
        {
            errors.push(
                "trigger must be a bare alias without '/', whitespace, or an empty value"
                    .to_owned(),
            );
        }
        if let Err(error) = self.limits.validate() {
            errors.push(error);
        }
        if self.permissions.network && !self.permissions.max_level.allows_network() {
            errors.push(
                "permissions.network requires max_level = \"network\" or \"full\"".to_owned(),
            );
        }
        if self.kind == PackageKind::MiniApp
            && require_entrypoint_hash
            && !valid_sha256(&self.integrity.entrypoint_sha256)
        {
            errors.push(
                "integrity.entrypoint_sha256 must be a 64-character SHA-256 hex digest".to_owned(),
            );
        }

        let binaries = self.all_binaries();
        let mut binary_ids = BTreeSet::new();
        for binary in &binaries {
            if let Err(error) = binary.validate() {
                errors.push(error);
            }
            if !binary_ids.insert(binary.effective_id().to_owned()) {
                errors.push(format!("duplicate binary id {}", binary.effective_id()));
            }
            if binary.access.may_write() && !self.permissions.can_write_workspace() {
                errors.push(format!(
                    "binary {} declares access = write above the package permission ceiling",
                    binary.effective_id()
                ));
            }
            if binary.network && !self.permissions.can_request_network() {
                errors.push(format!(
                    "binary {} declares network access above the package permission ceiling",
                    binary.effective_id()
                ));
            }
        }
        if !self.capabilities.process_profiles.is_empty() {
            errors.push(
                "capabilities.process_profiles is unsupported; declare binaries in [[binaries]]"
                    .to_owned(),
            );
        }
        if !self.commands.is_empty() {
            errors.push(
                "[[commands]] and Rust-owned process profiles are unsupported; invoke a declared binary by id"
                    .to_owned(),
            );
        }
        let mut command_ids = BTreeSet::new();
        for command in &self.commands {
            if command.id.is_empty() || !valid_identifier(&command.id) {
                errors.push("legacy command id is invalid".to_owned());
            }
            if !command_ids.insert(command.id.clone()) {
                errors.push(format!("duplicate command id {}", command.id));
            }
            if !binary_ids.contains(&command.binary) {
                errors.push(format!(
                    "command {} references undeclared binary {}",
                    command.id, command.binary
                ));
            }
        }

        let mut argument_names = BTreeSet::new();
        let mut argument_flags = BTreeSet::new();
        let mut argument_aliases = BTreeSet::new();
        let mut saw_optional = false;
        for (index, argument) in self.args.iter().enumerate() {
            if let Err(error) = argument.validate() {
                errors.push(error);
            }
            if !argument_names.insert(argument.name.clone()) {
                errors.push(format!("duplicate argument name {:?}", argument.name));
            }
            let flag = argument.effective_flag();
            if !argument_flags.insert(flag.clone()) {
                errors.push(format!("duplicate argument flag {flag:?}"));
            }
            for alias in argument.aliases.keys() {
                if !argument_aliases.insert(alias.clone()) {
                    errors.push(format!("duplicate compact argument alias {alias:?}"));
                }
            }
            if argument.multiple && index + 1 != self.args.len() {
                errors.push(format!(
                    "multiple argument {} must be the final positional argument",
                    argument.name
                ));
            }
            if argument.required {
                if saw_optional {
                    errors.push(format!(
                        "required argument {} cannot follow an optional positional argument",
                        argument.name
                    ));
                }
            } else {
                saw_optional = true;
            }
        }
        for alias in &argument_aliases {
            if argument_names.contains(alias) {
                errors.push(format!(
                    "compact argument alias {alias:?} collides with an argument name"
                ));
            }
        }
        if self.args.len() > 32 {
            errors.push("a mini-app may declare at most 32 arguments".to_owned());
        }
        if self
            .ui
            .title
            .as_ref()
            .is_some_and(|title| title.trim().is_empty() || title.chars().count() > 96)
        {
            errors.push("ui.title must contain 1..=96 characters when supplied".to_owned());
        }
        if self
            .ui
            .description
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 320)
        {
            errors.push("ui.description must contain 1..=320 characters when supplied".to_owned());
        }
        for (name, value) in [
            ("ui.run_label", self.ui.run_label.as_ref()),
            ("ui.drop_label", self.ui.drop_label.as_ref()),
        ] {
            if value.is_some_and(|value| value.trim().is_empty() || value.chars().count() > 64) {
                errors.push(format!(
                    "{name} must contain 1..=64 characters when supplied"
                ));
            }
        }
        if self.ui.enabled && !self.capabilities.ui {
            errors.push("ui.enabled requires capabilities.ui = true".to_owned());
        }
        if self.capabilities.storage {
            errors.push(
                "capabilities.storage is reserved but not implemented by the current Host API"
                    .to_owned(),
            );
        }
        if self.ui.enabled && !self.ui.accepts_files && !self.ui.accepts_directories {
            let has_non_path_argument = self.args.iter().any(|argument| {
                !matches!(
                    argument.kind,
                    SkillArgumentType::Path
                        | SkillArgumentType::File
                        | SkillArgumentType::Directory
                )
            });
            if !has_non_path_argument {
                errors.push(
                    "ui.enabled must accept files/directories or declare a non-path argument"
                        .to_owned(),
                );
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

fn push_argument_value(
    argument: &SkillArgument,
    values: &mut Vec<String>,
    value: String,
) -> Result<(), String> {
    if !argument.multiple && !values.is_empty() {
        return Err(format!(
            "argument {} was supplied more than once",
            argument.name
        ));
    }
    argument.validate_value(&value)?;
    values.push(value);
    Ok(())
}

fn valid_entrypoint_path(value: &str) -> bool {
    let has_lua_extension = std::path::Path::new(value)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lua"));
    if value.is_empty() || !has_lua_extension || value.starts_with('/') || value.contains('\\') {
        return false;
    }
    let mut components = value.split('/');
    components.all(|component| {
        !component.is_empty()
            && component != "."
            && component != ".."
            && !matches!(component, ".git" | ".DS_Store" | "cache" | "logs")
    })
}

fn valid_package_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    !value.is_empty()
        && value.len() <= 160
        && value != "catalog"
        && value.bytes().all(|byte| !byte.is_ascii_uppercase())
        && !value.contains("..")
        && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parse_probe_command(value: &str) -> Result<Vec<String>, String> {
    if value.contains('\n') || value.contains('\r') || value.contains('\0') {
        return Err("probe command contains a control character".to_owned());
    }
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    for character in value.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            continue;
        }
        if character == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        if matches!(character, '\'' | '"') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            } else {
                current.push(character);
            }
            continue;
        }
        if quote.is_none() && character.is_whitespace() {
            if !current.is_empty() {
                fields.push(std::mem::take(&mut current));
            }
            continue;
        }
        if quote.is_none() && matches!(character, ';' | '|' | '&' | '`' | '<' | '>') {
            return Err("probe commands may not contain shell operators".to_owned());
        }
        current.push(character);
    }
    if escaped || quote.is_some() {
        return Err("probe command contains an unterminated quote or escape".to_owned());
    }
    if !current.is_empty() {
        fields.push(current);
    }
    Ok(fields)
}

fn validate_fixed_probe(program: &str, arguments: &[String]) -> Result<Vec<String>, String> {
    if arguments.len() > 64 {
        return Err(format!(
            "binary {program} probe may contain at most 64 arguments"
        ));
    }
    for argument in arguments {
        if argument.len() > 4_096 {
            return Err(format!(
                "binary {program} probe argument exceeds the 4 KiB limit"
            ));
        }
        if argument.contains('\0') || argument.contains('\n') || argument.contains('\r') {
            return Err(format!(
                "binary {program} probe arguments must not contain control characters"
            ));
        }
    }
    Ok(arguments.to_vec())
}

pub(crate) fn parse_lenient_version(value: &str) -> Result<Version, String> {
    if let Ok(version) = Version::parse(value.trim()) {
        return Ok(version);
    }
    let captures = regex::Regex::new(r"(?P<major>\d+)(?:\.(?P<minor>\d+))?(?:\.(?P<patch>\d+))?")
        .expect("constant version regex")
        .captures(value)
        .ok_or_else(|| format!("could not parse version {value:?}"))?;
    let major = captures
        .name("major")
        .and_then(|value| value.as_str().parse::<u64>().ok())
        .ok_or_else(|| format!("could not parse version {value:?}"))?;
    let minor = captures
        .name("minor")
        .and_then(|value| value.as_str().parse::<u64>().ok())
        .unwrap_or(0);
    let patch = captures
        .name("patch")
        .and_then(|value| value.as_str().parse::<u64>().ok())
        .unwrap_or(0);
    Ok(Version::new(major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_permissions_are_read_only_in_current_directory() {
        let permissions = MiniAppPermissions::default();
        assert!(permissions.can_read_workspace());
        assert!(!permissions.can_write_workspace());
        assert!(!permissions.can_request_outside_path());
        assert!(!permissions.can_request_network());
    }

    #[test]
    fn check_command_rejects_shell_operators() {
        let requirement = BinaryRequirement {
            name: Some("example-tool".to_owned()),
            check_cmd: Some("example-tool -version | first-line".to_owned()),
            ..BinaryRequirement::default()
        };
        assert!(requirement.fixed_version_probe().is_err());
    }

    #[test]
    fn binary_effects_cannot_exceed_package_ceiling() {
        let mut manifest = SkillManifest {
            id: "example-package".to_owned(),
            name: "Example".to_owned(),
            version: "1.0.0".to_owned(),
            description: "Example".to_owned(),
            integrity: PackageIntegrity {
                entrypoint_sha256: "0".repeat(64),
            },
            ..SkillManifest::default()
        };
        manifest.binaries.push(BinaryRequirement {
            id: "example-tool".to_owned(),
            program: "example-tool".to_owned(),
            access: BinaryAccess::Write,
            ..BinaryRequirement::default()
        });
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn capability_probe_string_must_name_declared_binary() {
        let probe = ProbeCommand::CommandLine("other-tool --capabilities".to_owned());
        assert!(probe.fixed_arguments("example-tool").is_err());
    }

    #[test]
    fn version_regex_requires_a_capture_group() {
        let requirement = BinaryRequirement {
            id: "example-tool".to_owned(),
            program: "example-tool".to_owned(),
            version_regex: Some(r"version \d+".to_owned()),
            version_probe: vec!["--version".to_owned()],
            ..BinaryRequirement::default()
        };
        assert!(requirement.validate().is_err());
    }

    #[test]
    fn manifest_validates_api_version_metadata() {
        let manifest = SkillManifest {
            id: "example-package".to_owned(),
            name: "Example".to_owned(),
            version: "1.0.0".to_owned(),
            description: "Example".to_owned(),
            min_api_version: Some("not-a-version".to_owned()),
            integrity: PackageIntegrity {
                entrypoint_sha256: "0".repeat(64),
            },
            ..SkillManifest::default()
        };
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn lenient_versions_accept_vendor_prefixes() {
        assert_eq!(
            parse_lenient_version("n6.1.1-static").expect("version"),
            Version::new(6, 1, 1)
        );
    }

    #[test]
    fn positional_arguments_apply_defaults_and_validate_types() {
        let manifest = SkillManifest {
            name: "Example".to_owned(),
            args: vec![
                SkillArgument {
                    name: "count".to_owned(),
                    kind: SkillArgumentType::Integer,
                    required: true,
                    ..SkillArgument::default()
                },
                SkillArgument {
                    name: "enabled".to_owned(),
                    kind: SkillArgumentType::Boolean,
                    default: Some("true".to_owned()),
                    ..SkillArgument::default()
                },
            ],
            ..SkillManifest::default()
        };
        assert_eq!(
            manifest
                .normalize_arguments(vec!["3".to_owned()])
                .expect("arguments"),
            vec!["3".to_owned(), "true".to_owned()]
        );
        assert!(
            manifest
                .normalize_arguments(vec!["nope".to_owned()])
                .is_err()
        );
    }

    #[test]
    fn named_enum_flags_and_declared_compact_aliases_normalize_in_manifest_order() {
        let manifest = SkillManifest {
            name: "Converter".to_owned(),
            args: vec![
                SkillArgument {
                    name: "meta".to_owned(),
                    kind: SkillArgumentType::Enum,
                    values: vec!["yes".to_owned(), "no".to_owned()],
                    default: Some("yes".to_owned()),
                    aliases: BTreeMap::from([("meta-no".to_owned(), "no".to_owned())]),
                    ..SkillArgument::default()
                },
                SkillArgument {
                    name: "target".to_owned(),
                    kind: SkillArgumentType::Path,
                    required: true,
                    ..SkillArgument::default()
                },
            ],
            ..SkillManifest::default()
        };
        assert_eq!(
            manifest
                .normalize_arguments(vec!["meta-no".to_owned(), "./image.png".to_owned()])
                .expect("compact alias"),
            vec!["no".to_owned(), "./image.png".to_owned()]
        );
        assert_eq!(
            manifest
                .normalize_arguments(vec![
                    "--target=./image.png".to_owned(),
                    "--meta".to_owned(),
                    "yes".to_owned(),
                ])
                .expect("named flags"),
            vec!["yes".to_owned(), "./image.png".to_owned()]
        );
    }

    #[test]
    fn named_arguments_reject_duplicates_and_unknown_enum_values() {
        let manifest = SkillManifest {
            name: "Converter".to_owned(),
            args: vec![SkillArgument {
                name: "meta".to_owned(),
                kind: SkillArgumentType::Enum,
                values: vec!["yes".to_owned(), "no".to_owned()],
                ..SkillArgument::default()
            }],
            ..SkillManifest::default()
        };
        assert!(
            manifest
                .normalize_arguments(vec!["--meta=maybe".to_owned()])
                .is_err()
        );
        assert!(
            manifest
                .normalize_arguments(vec!["--meta=yes".to_owned(), "--meta=no".to_owned()])
                .is_err()
        );
    }

    #[test]
    fn empty_argument_schema_preserves_legacy_variadic_arguments() {
        let manifest = SkillManifest::default();
        assert_eq!(manifest.argument_bounds(), (0, None));
        assert_eq!(
            manifest
                .normalize_arguments(vec!["one".to_owned(), "two".to_owned()])
                .expect("legacy arguments"),
            vec!["one".to_owned(), "two".to_owned()]
        );
    }

    #[test]
    fn enabled_host_ui_requires_ui_capability() {
        let manifest = SkillManifest {
            id: "example-package".to_owned(),
            name: "Example".to_owned(),
            version: "1.0.0".to_owned(),
            description: "Example".to_owned(),
            ui: MiniAppUi {
                enabled: true,
                ..MiniAppUi::default()
            },
            integrity: PackageIntegrity {
                entrypoint_sha256: "0".repeat(64),
            },
            ..SkillManifest::default()
        };
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn trigger_must_be_a_bare_alias() {
        let manifest = SkillManifest {
            id: "example-package".to_owned(),
            name: "Example".to_owned(),
            version: "1.0.0".to_owned(),
            description: "Example".to_owned(),
            trigger: Some("/example".to_owned()),
            integrity: PackageIntegrity {
                entrypoint_sha256: "0".repeat(64),
            },
            ..SkillManifest::default()
        };
        assert!(manifest.validate().is_err());
    }
    #[test]
    fn unsupported_storage_capability_is_rejected_instead_of_silently_ignored() {
        let manifest = SkillManifest {
            id: "example-package".to_owned(),
            name: "Example".to_owned(),
            version: "1.0.0".to_owned(),
            description: "Example".to_owned(),
            capabilities: MiniAppCapabilities {
                storage: true,
                ..MiniAppCapabilities::default()
            },
            integrity: PackageIntegrity {
                entrypoint_sha256: "0".repeat(64),
            },
            ..SkillManifest::default()
        };
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn entrypoint_rejects_ignored_or_non_normalized_paths() {
        for invalid in [
            "./main.lua",
            "cache/main.lua",
            "logs/main.lua",
            "a//main.lua",
        ] {
            assert!(
                !valid_entrypoint_path(invalid),
                "{invalid:?} must be rejected"
            );
        }
        assert!(valid_entrypoint_path("src/main.lua"));
    }

    #[test]
    fn package_ids_cannot_escape_or_collide_with_managed_catalog() {
        for invalid in [
            ".",
            "..",
            ".hidden",
            "hidden.",
            "a..b",
            "catalog",
            "Uppercase",
        ] {
            assert!(!valid_package_id(invalid), "{invalid:?} must be rejected");
        }
        assert!(valid_package_id("org.example-media_tool"));
    }
}
