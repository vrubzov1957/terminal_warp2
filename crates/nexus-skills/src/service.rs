use crate::{
    binary::{BinaryCheck, BinaryState, ResolvedBinary, inspect_binary},
    catalog::{
        SkillCatalogEntry, SkillCatalogIndex, fuzzy_score, normalize_lookup,
        resolve_catalog_local_path,
    },
    command::SkillCliCommand,
    development::{initialize_skill_project, update_skill_entrypoint_hash},
    manifest::{PackageKind, parse_lenient_version},
    package::{
        PackageDiagnosticLevel, PackageLoadMode, SkillPackage, SkillSummary, ignored_package_entry,
    },
    runtime::{MiniAppRuntimeEvent, PermissionBroker, execute},
};
use directories::ProjectDirs;
use parking_lot::{Mutex, RwLock};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
};

const HOST_API_VERSION: &str = "1.0.0";
const MAX_TAPS: usize = 64;
const MAX_TAP_SOURCE_BYTES: usize = 2_048;
const MAX_TAP_FILE_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug)]
pub struct SkillServiceConfig {
    pub enabled: bool,
    pub catalog_url: Option<String>,
    pub catalog_cache_dir: Option<PathBuf>,
    pub additional_roots: Vec<PathBuf>,
}

impl Default for SkillServiceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            catalog_url: None,
            catalog_cache_dir: None,
            additional_roots: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SkillNoticeLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillCommandNotice {
    pub level: SkillNoticeLevel,
    pub title: String,
    pub message: String,
}

impl SkillCommandNotice {
    fn info(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            level: SkillNoticeLevel::Info,
            title: title.into(),
            message: message.into(),
        }
    }

    fn warning(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            level: SkillNoticeLevel::Warning,
            title: title.into(),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum SkillCommandOutcome {
    Browse,
    Prepared(Arc<PreparedSkillAction>),
    Notice(SkillCommandNotice),
}

#[derive(Clone, Debug)]
pub struct PreparedSkillAction {
    pub package: Arc<SkillPackage>,
    pub workspace_root: PathBuf,
    pub binary_checks: Arc<[BinaryCheck]>,
    pub warnings: Arc<[String]>,
    pub arguments: Arc<[String]>,
    resolved_binaries: BTreeMap<String, ResolvedBinary>,
}

impl PreparedSkillAction {
    #[must_use]
    pub fn skill(&self) -> SkillSummary {
        self.package.summary()
    }

    /// Starts one fresh, bounded Luau action. Permission requests and the final
    /// result are delivered on the returned channel. The worker blocks only on
    /// an explicit allow/deny response for the current request; closing the UI
    /// drops the prompt and fails the action closed.
    pub fn start(&self) -> std::io::Result<flume::Receiver<MiniAppRuntimeEvent>> {
        let package = Arc::clone(&self.package);
        let binaries = self.resolved_binaries.clone();
        let workspace_root = self.workspace_root.clone();
        let warnings = self.warnings.to_vec();
        let arguments = self.arguments.to_vec();
        let package_name = package.manifest.name.clone();
        let (events, receiver) = flume::bounded(8);
        let worker_events = events.clone();
        std::thread::Builder::new()
            .name("host-skill-runtime".to_owned())
            .spawn(move || {
                let broker = PermissionBroker::new(worker_events.clone());
                let event = match execute(
                    package,
                    binaries,
                    workspace_root,
                    arguments,
                    warnings,
                    broker,
                ) {
                    Ok(result) => MiniAppRuntimeEvent::Completed(Arc::new(result)),
                    Err(error) => MiniAppRuntimeEvent::Failed {
                        package_name,
                        message: error.to_string(),
                    },
                };
                let _ = worker_events.send(event);
            })?;
        Ok(receiver)
    }
}

#[derive(Clone, Debug)]
pub struct SkillService {
    state: Arc<RwLock<SkillCatalogState>>,
    roots: Arc<[PathBuf]>,
    managed_root: Arc<PathBuf>,
    catalog_directory: Arc<PathBuf>,
    catalog_url: Arc<str>,
    mutations: Arc<Mutex<()>>,
    enabled: bool,
}

#[derive(Debug, Default)]
struct SkillCatalogState {
    packages: BTreeMap<String, Arc<SkillPackage>>,
    lookup: BTreeMap<String, String>,
    catalog: SkillCatalogIndex,
    catalog_lookup: BTreeMap<String, usize>,
    last_workspace_root: Option<PathBuf>,
    discovery_errors: Vec<String>,
}

#[derive(Clone, Debug)]
enum PackageReferenceResolution {
    Package(Arc<SkillPackage>),
    Catalog(SkillCatalogEntry),
    Missing(Vec<String>),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct TapFile {
    taps: Vec<String>,
}

impl SkillService {
    #[must_use]
    pub fn open_default() -> Self {
        Self::open(SkillServiceConfig::default())
    }

    #[must_use]
    pub fn open(config: SkillServiceConfig) -> Self {
        let (managed_root, catalog_directory, mut roots) = default_roots(&config);
        let mut seen_roots = BTreeSet::new();
        roots.retain(|root| seen_roots.insert(root.clone()));
        let service = Self {
            state: Arc::new(RwLock::new(SkillCatalogState::default())),
            roots: roots.into(),
            managed_root: Arc::new(managed_root),
            catalog_directory: Arc::new(catalog_directory),
            catalog_url: Arc::from(config.catalog_url.unwrap_or_default()),
            mutations: Arc::new(Mutex::new(())),
            enabled: config.enabled,
        };
        service.refresh_for_workspace(None);
        service
    }

    #[must_use]
    pub fn with_roots(roots: impl IntoIterator<Item = PathBuf>) -> Self {
        let roots = roots.into_iter().collect::<Vec<_>>();
        let managed_root = roots
            .first()
            .cloned()
            .unwrap_or_else(|| PathBuf::from("skills"));
        let catalog_directory = managed_root.join("catalog");
        let service = Self {
            state: Arc::new(RwLock::new(SkillCatalogState::default())),
            roots: roots.into(),
            managed_root: Arc::new(managed_root),
            catalog_directory: Arc::new(catalog_directory),
            catalog_url: Arc::from(""),
            mutations: Arc::new(Mutex::new(())),
            enabled: true,
        };
        service.refresh_for_workspace(None);
        service
    }

    pub fn refresh_for_workspace(&self, workspace_root: Option<&Path>) {
        if !self.enabled {
            let mut state = self.state.write();
            state.packages.clear();
            state.lookup.clear();
            state.catalog = SkillCatalogIndex::default();
            state.catalog_lookup.clear();
            state.discovery_errors.clear();
            state.last_workspace_root = workspace_root.map(Path::to_path_buf);
            return;
        }
        let mut discovered = BTreeMap::new();
        let mut errors = Vec::new();
        for root in self.roots.iter() {
            discover_root(root, &mut discovered, &mut errors);
        }
        if let Some(workspace_root) = workspace_root {
            discover_root(
                &workspace_root.join(".nexus/skills"),
                &mut discovered,
                &mut errors,
            );
        }
        let lookup = build_lookup(&discovered);
        let catalog = match SkillCatalogIndex::load_from_directory(&self.catalog_directory) {
            Ok(catalog) => catalog,
            Err(error) => {
                errors.push(format!(
                    "could not load local skill catalog {}: {error}",
                    self.catalog_directory.display()
                ));
                SkillCatalogIndex::default()
            }
        };
        let catalog_lookup = build_catalog_lookup(&catalog);
        let mut state = self.state.write();
        state.packages = discovered;
        state.lookup = lookup;
        state.catalog = catalog;
        state.catalog_lookup = catalog_lookup;
        state.discovery_errors = errors;
        state.last_workspace_root = workspace_root.map(Path::to_path_buf);
        tracing::info!(
            packages = state.packages.len(),
            catalog_packages = state.catalog.packages.len(),
            diagnostics = state.discovery_errors.len(),
            workspace = ?state.last_workspace_root,
            "refreshed trusted-local mini-app catalog"
        );
    }

    fn ensure_workspace_catalog(&self, workspace_root: &Path) {
        let current = self.state.read().last_workspace_root.clone();
        if current.as_deref() != Some(workspace_root) {
            self.refresh_for_workspace(Some(workspace_root));
        }
    }

    #[must_use]
    pub fn summaries(&self) -> Vec<SkillSummary> {
        self.state
            .read()
            .packages
            .values()
            .map(|package| package.summary())
            .collect()
    }

    #[must_use]
    pub fn discovery_errors(&self) -> Vec<String> {
        self.state.read().discovery_errors.clone()
    }

    pub fn execute_cli(
        &self,
        command: SkillCliCommand,
        workspace_root: impl AsRef<Path>,
    ) -> anyhow::Result<SkillCommandOutcome> {
        anyhow::ensure!(
            self.enabled,
            "Skills and mini-apps are disabled in config.toml"
        );
        let workspace_root = canonical_working_directory(workspace_root.as_ref())?;
        self.ensure_workspace_catalog(&workspace_root);
        match command {
            SkillCliCommand::Browse => Ok(SkillCommandOutcome::Browse),
            SkillCliCommand::Run {
                reference,
                arguments,
            } => self.prepare_reference(
                &reference,
                &workspace_root,
                PackageLoadMode::Verified,
                arguments,
            ),
            SkillCliCommand::DevelopmentRun {
                directory,
                arguments,
            } => {
                let path = resolve_user_path(&workspace_root, &directory);
                let package = Arc::new(SkillPackage::load_development(path)?);
                if package.manifest.kind == PackageKind::AgentSkill {
                    return Ok(SkillCommandOutcome::Notice(SkillCommandNotice::info(
                        "AI agent skill detected",
                        format!(
                            "{} {} is an agent skill. /skill-dev executes Luau mini-apps only.",
                            package.manifest.name, package.manifest.version
                        ),
                    )));
                }
                let prepared = self.prepare_package(package, &workspace_root, arguments)?;
                Ok(SkillCommandOutcome::Prepared(Arc::new(prepared)))
            }
            SkillCliCommand::DevelopmentInit { directory } => {
                let result = initialize_skill_project(&workspace_root, &directory)?;
                self.refresh_for_workspace(Some(&workspace_root));
                Ok(SkillCommandOutcome::Notice(SkillCommandNotice::info(
                    "Mini-app project initialized",
                    format!(
                        "Created {} ({}) in {}. Edit skill.toml and main.lua, then run /skill-dev-hash {} before a normal /skill launch.",
                        result.package_name,
                        result.package_id,
                        result.directory.display(),
                        result.directory.display()
                    ),
                )))
            }
            SkillCliCommand::DevelopmentHash { directory } => {
                let result = update_skill_entrypoint_hash(&workspace_root, &directory)?;
                self.refresh_for_workspace(Some(&workspace_root));
                let binaries = if result.declared_binaries.is_empty() {
                    "none".to_owned()
                } else {
                    result.declared_binaries.join(", ")
                };
                Ok(SkillCommandOutcome::Notice(SkillCommandNotice::warning(
                    "Mini-app entrypoint signed",
                    format!(
                        "Updated {} for {} with SHA-256 {}. Declared binaries: {binaries}. Permission ceiling: {}. Verify that every executable used by the script is declared and that this ceiling is the lowest sufficient level.",
                        result.entrypoint,
                        result.directory.display(),
                        result.sha256,
                        result.permission_ceiling
                    ),
                )))
            }
            SkillCliCommand::Update => Ok(SkillCommandOutcome::Notice(self.update_catalog()?)),
            SkillCliCommand::Upgrade { package } => Ok(SkillCommandOutcome::Notice(
                self.upgrade(package.as_deref(), &workspace_root)?,
            )),
            SkillCliCommand::Install { reference } => Ok(SkillCommandOutcome::Notice(
                self.install_reference(&reference, &workspace_root)?,
            )),
            SkillCliCommand::Uninstall { package } => {
                let id = self.installed_id(&package).unwrap_or(package);
                self.uninstall(&id)?;
                Ok(SkillCommandOutcome::Notice(SkillCommandNotice::info(
                    "Mini-app uninstalled",
                    format!(
                        "Removed {id}. System binaries and user project files were not changed."
                    ),
                )))
            }
            SkillCliCommand::Tap { repository } => {
                Ok(SkillCommandOutcome::Notice(self.add_tap(&repository)?))
            }
        }
    }

    pub fn prepare(
        &self,
        skill_id: &str,
        workspace_root: impl AsRef<Path>,
    ) -> anyhow::Result<PreparedSkillAction> {
        self.prepare_with_arguments(skill_id, workspace_root, Vec::new())
    }

    pub fn prepare_with_arguments(
        &self,
        skill_id: &str,
        workspace_root: impl AsRef<Path>,
        arguments: Vec<String>,
    ) -> anyhow::Result<PreparedSkillAction> {
        let workspace_root = canonical_working_directory(workspace_root.as_ref())?;
        let id = self
            .installed_id(skill_id)
            .unwrap_or_else(|| skill_id.to_owned());
        let package = self
            .state
            .read()
            .packages
            .get(&id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("mini-app {skill_id:?} is not installed"))?;
        self.prepare_package(package, &workspace_root, arguments)
    }

    pub fn install_from_folder(&self, source: impl AsRef<Path>) -> anyhow::Result<SkillSummary> {
        let package = SkillPackage::load(source.as_ref())?;
        self.install_loaded_package(package)
    }

    fn install_catalog_artifact(
        &self,
        entry: &SkillCatalogEntry,
        source: &Path,
    ) -> anyhow::Result<SkillSummary> {
        let package = SkillPackage::load(source)?;
        anyhow::ensure!(
            package.manifest.id == entry.id,
            "catalog artifact id mismatch: index declares {}, package declares {}",
            entry.id,
            package.manifest.id
        );
        anyhow::ensure!(
            Version::parse(&package.manifest.version)? == Version::parse(&entry.version)?,
            "catalog artifact version mismatch: index declares {}, package declares {}",
            entry.version,
            package.manifest.version
        );
        anyhow::ensure!(
            package.manifest.kind
                == (if entry.is_agent_skill() {
                    PackageKind::AgentSkill
                } else {
                    PackageKind::MiniApp
                }),
            "catalog artifact kind does not match the catalog entry"
        );
        self.install_loaded_package(package)
    }

    fn install_loaded_package(&self, package: SkillPackage) -> anyhow::Result<SkillSummary> {
        let _mutation = self.mutations.lock();
        anyhow::ensure!(
            package.is_runnable(),
            "package is invalid and was not installed"
        );
        fs::create_dir_all(self.managed_root.as_ref())?;
        let destination = self.managed_root.join(&package.manifest.id);
        match fs::symlink_metadata(&destination) {
            Ok(metadata) => anyhow::ensure!(
                metadata.is_dir() && !metadata.file_type().is_symlink(),
                "managed package destination must be a regular directory"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }

        // Transaction files live below a non-package directory so a crash cannot
        // make a half-installed copy discoverable as a normal managed package.
        let transaction_root = self.managed_root.join(".transactions");
        fs::create_dir_all(&transaction_root)?;
        let transaction_id = uuid::Uuid::new_v4();
        let temporary =
            transaction_root.join(format!("{}.install-{transaction_id}", package.manifest.id));
        let backup =
            transaction_root.join(format!("{}.previous-{transaction_id}", package.manifest.id));

        let prepared_copy = (|| -> anyhow::Result<SkillPackage> {
            copy_package_tree(package.root.as_ref(), &temporary)?;
            let verified = SkillPackage::load(&temporary)?;
            anyhow::ensure!(
                verified.content_hash == package.content_hash,
                "managed package copy failed integrity verification"
            );
            Ok(verified)
        })();
        if let Err(error) = prepared_copy {
            let _ = fs::remove_dir_all(&temporary);
            let _ = fs::remove_dir(&transaction_root);
            return Err(error);
        }

        let had_previous = destination.exists();
        if had_previous {
            if let Err(error) = fs::rename(&destination, &backup) {
                let _ = fs::remove_dir_all(&temporary);
                let _ = fs::remove_dir(&transaction_root);
                return Err(error.into());
            }
        }
        if let Err(error) = fs::rename(&temporary, &destination) {
            let rollback = if had_previous {
                fs::rename(&backup, &destination)
            } else {
                Ok(())
            };
            let _ = fs::remove_dir_all(&temporary);
            let _ = fs::remove_dir(&transaction_root);
            return match rollback {
                Ok(()) => Err(error.into()),
                Err(rollback_error) => Err(anyhow::anyhow!(
                    "failed to activate managed package: {error}; additionally failed to restore the previous package: {rollback_error}"
                )),
            };
        }

        let activated = SkillPackage::load(&destination).and_then(|activated| {
            anyhow::ensure!(
                activated.content_hash == package.content_hash,
                "activated managed package failed integrity verification"
            );
            Ok(activated)
        });
        let activated = match activated {
            Ok(activated) => activated,
            Err(error) => {
                let remove_result = fs::remove_dir_all(&destination);
                let rollback_result = if had_previous && remove_result.is_ok() {
                    fs::rename(&backup, &destination)
                } else {
                    Ok(())
                };
                let _ = fs::remove_dir(&transaction_root);
                let mut details = vec![error.to_string()];
                if let Err(remove_error) = remove_result {
                    details.push(format!(
                        "failed to remove invalid activated package: {remove_error}"
                    ));
                }
                if let Err(rollback_error) = rollback_result {
                    details.push(format!(
                        "failed to restore previous package: {rollback_error}"
                    ));
                }
                return Err(anyhow::Error::msg(details.join("; ")));
            }
        };
        if had_previous && let Err(error) = fs::remove_dir_all(&backup) {
            tracing::warn!(
                backup = %backup.display(),
                error = %error,
                "installed package is active but the previous transaction backup could not be removed"
            );
        }
        let _ = fs::remove_dir(&transaction_root);
        let summary = activated.summary();
        let workspace_root = self.state.read().last_workspace_root.clone();
        self.refresh_for_workspace(workspace_root.as_deref());
        Ok(summary)
    }

    pub fn uninstall(&self, skill_id: &str) -> anyhow::Result<()> {
        let _mutation = self.mutations.lock();
        anyhow::ensure!(valid_package_id(skill_id), "invalid package id");
        let destination = self.managed_root.join(skill_id);
        anyhow::ensure!(
            destination.starts_with(self.managed_root.as_ref()),
            "package path escaped the managed root"
        );
        let metadata = fs::symlink_metadata(&destination)
            .map_err(|error| anyhow::anyhow!("mini-app {skill_id:?} is not installed: {error}"))?;
        anyhow::ensure!(
            metadata.is_dir() && !metadata.file_type().is_symlink(),
            "managed package destination must be a regular directory"
        );
        fs::remove_dir_all(destination)?;
        let workspace_root = self.state.read().last_workspace_root.clone();
        self.refresh_for_workspace(workspace_root.as_deref());
        Ok(())
    }

    fn prepare_reference(
        &self,
        reference: &str,
        workspace_root: &Path,
        load_mode: PackageLoadMode,
        arguments: Vec<String>,
    ) -> anyhow::Result<SkillCommandOutcome> {
        match self.resolve_reference(reference, workspace_root, load_mode)? {
            PackageReferenceResolution::Package(package) => {
                if package.manifest.kind == PackageKind::AgentSkill {
                    return Ok(SkillCommandOutcome::Notice(SkillCommandNotice::info(
                        "AI agent skill detected",
                        format!(
                            "{} {} is an agent skill. Agent Runtime activation is intentionally deferred; it will not be executed as a Luau mini-app.",
                            package.manifest.name, package.manifest.version
                        ),
                    )));
                }
                let prepared = self.prepare_package(package, workspace_root, arguments)?;
                Ok(SkillCommandOutcome::Prepared(Arc::new(prepared)))
            }
            PackageReferenceResolution::Catalog(entry) => {
                let package_kind = if entry.is_agent_skill() {
                    "AI agent skill"
                } else {
                    "mini-app"
                };
                Ok(SkillCommandOutcome::Notice(SkillCommandNotice::info(
                    format!("{package_kind} is available but not installed"),
                    format!(
                        "{} ({}) — {}\nInstall with: {}",
                        entry.name,
                        entry.version,
                        entry.description,
                        entry.install_command()
                    ),
                )))
            }
            PackageReferenceResolution::Missing(suggestions) => {
                if self.catalog_url.is_empty() {
                    tracing::info!(
                        query = %reference,
                        cache = %self.catalog_directory.display(),
                        "mini-app was not found locally; a configured repository search would use the local mirror produced by /skill update"
                    );
                } else {
                    tracing::info!(
                        query = %reference,
                        catalog_url = %self.catalog_url,
                        cache = %self.catalog_directory.display(),
                        "mini-app was not found locally; searched the current local catalog mirror"
                    );
                }
                let message = if suggestions.is_empty() {
                    format!(
                        "No package directory, installed mini-app or local catalog entry matched {reference:?}. Run /skill update after configuring [skills].catalog_url."
                    )
                } else {
                    format!(
                        "No exact match for {reference:?}. Similar catalog entries:\n{}",
                        suggestions.join("\n")
                    )
                };
                Ok(SkillCommandOutcome::Notice(SkillCommandNotice::warning(
                    "Mini-app not found",
                    message,
                )))
            }
        }
    }

    fn prepare_package(
        &self,
        package: Arc<SkillPackage>,
        workspace_root: &Path,
        arguments: Vec<String>,
    ) -> anyhow::Result<PreparedSkillAction> {
        anyhow::ensure!(
            package.manifest.kind == PackageKind::MiniApp,
            "agent skills cannot execute in the Luau mini-app runtime"
        );
        if !package.is_runnable() {
            let errors = package
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.level == PackageDiagnosticLevel::Error)
                .map(|diagnostic| diagnostic.message.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            anyhow::bail!("package is invalid: {errors}");
        }
        enforce_host_api_floor(&package)?;
        let arguments = package
            .manifest
            .normalize_arguments(arguments)
            .map_err(anyhow::Error::msg)?;

        let mut checks = Vec::new();
        let mut resolved_binaries = BTreeMap::new();
        let mut warnings = package
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.level == PackageDiagnosticLevel::Warning)
            .map(|diagnostic| diagnostic.message.clone())
            .collect::<Vec<_>>();
        for requirement in package.manifest.all_binaries() {
            let check = inspect_binary(&requirement, workspace_root);
            if let Some(warning) = check.warning.clone() {
                warnings.push(warning);
            }
            match &check.state {
                BinaryState::Available => {
                    if let Some(resolved) = check.resolved.clone() {
                        append_compat_warnings(&package, &resolved, &mut warnings);
                        resolved_binaries.insert(check.id.clone(), resolved);
                    }
                }
                BinaryState::ProbeFailed(error)
                    if requirement.min_version.is_none()
                        && requirement.required_capabilities.is_empty() =>
                {
                    warnings.push(format!(
                        "could not identify {} version ({error}); execution remains allowed because no minimum is declared",
                        check.program
                    ));
                    if let Some(resolved) = check.resolved.clone() {
                        resolved_binaries.insert(check.id.clone(), resolved);
                    }
                }
                _ if !requirement.required => {
                    warnings.push(format!(
                        "optional binary {} is unavailable: {}",
                        check.program,
                        binary_state_label(&check.state)
                    ));
                }
                _ => {
                    let mut guidance = Vec::new();
                    if let Some(hint) = check.install_hint.as_deref() {
                        guidance.push(format!("Suggested command: {hint}"));
                    }
                    if let Some(help) = check.help.as_deref() {
                        guidance.push(format!("Help: {help}"));
                    }
                    let guidance = if guidance.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", guidance.join(" "))
                    };
                    anyhow::bail!(
                        "required binary {} is unavailable: {}.{guidance}",
                        check.program,
                        binary_state_label(&check.state),
                    );
                }
            }
            checks.push(check);
        }
        Ok(PreparedSkillAction {
            package,
            workspace_root: workspace_root.to_path_buf(),
            binary_checks: checks.into(),
            warnings: warnings.into(),
            arguments: arguments.into(),
            resolved_binaries,
        })
    }

    fn resolve_reference(
        &self,
        reference: &str,
        workspace_root: &Path,
        load_mode: PackageLoadMode,
    ) -> anyhow::Result<PackageReferenceResolution> {
        let direct = resolve_user_path(workspace_root, reference);
        if direct.join("skill.toml").is_file() {
            let package = match load_mode {
                PackageLoadMode::Verified => SkillPackage::load(direct)?,
                PackageLoadMode::Development => SkillPackage::load_development(direct)?,
            };
            return Ok(PackageReferenceResolution::Package(Arc::new(package)));
        }
        if explicit_path(reference) && direct.exists() {
            anyhow::bail!("{} does not contain skill.toml", direct.display());
        }

        let normalized = normalize_lookup(reference);
        let state = self.state.read();
        if let Some(id) = state.lookup.get(&normalized)
            && let Some(package) = state.packages.get(id)
        {
            return Ok(PackageReferenceResolution::Package(Arc::clone(package)));
        }
        if let Some(entry) = catalog_entry(&state, reference) {
            return Ok(PackageReferenceResolution::Catalog(entry.clone()));
        }
        let suggestions = combined_suggestions(&state, reference, 5);
        Ok(PackageReferenceResolution::Missing(suggestions))
    }

    fn installed_id(&self, reference: &str) -> Option<String> {
        let state = self.state.read();
        let normalized = normalize_lookup(reference);
        state.lookup.get(&normalized).cloned().or_else(|| {
            state
                .packages
                .contains_key(reference)
                .then(|| reference.to_owned())
        })
    }

    fn install_reference(
        &self,
        reference: &str,
        workspace_root: &Path,
    ) -> anyhow::Result<SkillCommandNotice> {
        let direct = resolve_user_path(workspace_root, reference);
        if direct.join("skill.toml").is_file() {
            let summary = self.install_from_folder(&direct)?;
            return Ok(SkillCommandNotice::info(
                "Mini-app installed",
                format!(
                    "Installed {} {} from {}.",
                    summary.name,
                    summary.version,
                    direct.display()
                ),
            ));
        }
        let state = self.state.read();
        if let Some(id) = state.lookup.get(&normalize_lookup(reference)) {
            return Ok(SkillCommandNotice::info(
                "Mini-app already installed",
                format!("{id} is already present in the managed/local catalog."),
            ));
        }
        let Some(entry) = catalog_entry(&state, reference).cloned() else {
            drop(state);
            return Ok(SkillCommandNotice::warning(
                "Mini-app not found",
                format!(
                    "No local package or catalog entry matched {reference:?}. Run /skill update first."
                ),
            ));
        };
        drop(state);
        if let Some(path) = resolve_catalog_local_path(&self.catalog_directory, &entry)
            && path.join("skill.toml").is_file()
        {
            let summary = self.install_catalog_artifact(&entry, &path)?;
            return Ok(SkillCommandNotice::info(
                "Mini-app installed",
                format!(
                    "Installed {} {} from the local catalog mirror.",
                    summary.name, summary.version
                ),
            ));
        }
        tracing::info!(
            package = %entry.id,
            source = ?entry.source,
            "catalog package download/install transport is scaffolded for a later iteration"
        );
        Ok(SkillCommandNotice::warning(
            "Catalog install is not active yet",
            format!(
                "Found {} {} in the local mirror, but its remote artifact transport is deferred. Source: {}",
                entry.name,
                entry.version,
                entry.source.as_deref().unwrap_or("not specified")
            ),
        ))
    }

    fn update_catalog(&self) -> anyhow::Result<SkillCommandNotice> {
        fs::create_dir_all(self.catalog_directory.as_ref())?;
        let mut sources = Vec::new();
        if !self.catalog_url.trim().is_empty() {
            sources.push(self.catalog_url.to_string());
        }
        sources.extend(self.load_taps()?.taps);
        if sources.is_empty() {
            tracing::info!(
                cache = %self.catalog_directory.display(),
                "no skill catalog repository is configured; /skill update would refresh the local mirror after [skills].catalog_url is set"
            );
            let workspace = self.state.read().last_workspace_root.clone();
            self.refresh_for_workspace(workspace.as_deref());
            return Ok(SkillCommandNotice::warning(
                "Skill catalog is not configured",
                format!(
                    "Set [skills].catalog_url in config.toml. The current local mirror is {}.",
                    self.catalog_directory.display()
                ),
            ));
        }

        let mut merged = BTreeMap::<String, SkillCatalogEntry>::new();
        let mut deferred = Vec::new();
        for source in sources {
            if let Some(directory) = local_catalog_source(&source) {
                let index = SkillCatalogIndex::load_from_directory(&directory)?;
                let canonical_directory = fs::canonicalize(&directory)?;
                for mut entry in index.packages {
                    if let Some(local_path) = entry.local_path.as_ref() {
                        let candidate = if local_path.is_absolute() {
                            local_path.clone()
                        } else {
                            directory.join(local_path)
                        };
                        let canonical_candidate = match fs::canonicalize(&candidate) {
                            Ok(candidate) if candidate.starts_with(&canonical_directory) => {
                                candidate
                            }
                            Ok(candidate) => {
                                tracing::warn!(
                                    package = %entry.id,
                                    path = %candidate.display(),
                                    catalog = %canonical_directory.display(),
                                    "catalog local_path escaped the configured catalog directory"
                                );
                                continue;
                            }
                            Err(error) => {
                                tracing::warn!(
                                    package = %entry.id,
                                    path = %candidate.display(),
                                    error = %error,
                                    "catalog local artifact path is unavailable"
                                );
                                continue;
                            }
                        };
                        entry.local_path = Some(canonical_candidate);
                    }
                    merged.entry(entry.id.clone()).or_insert(entry);
                }
            } else {
                tracing::info!(
                    repository = %source,
                    cache = %self.catalog_directory.display(),
                    "remote skill catalog synchronization is scaffolded; a later transport will update this local mirror"
                );
                deferred.push(source);
            }
        }
        if !merged.is_empty() {
            let index = SkillCatalogIndex {
                schema_version: 1,
                generated_at: None,
                packages: merged.into_values().collect(),
            };
            write_catalog_index(&self.catalog_directory, &index)?;
        }
        let workspace = self.state.read().last_workspace_root.clone();
        self.refresh_for_workspace(workspace.as_deref());
        let count = self.state.read().catalog.packages.len();
        let suffix = if deferred.is_empty() {
            String::new()
        } else {
            format!(
                " Remote transport remains deferred for: {}.",
                deferred.join(", ")
            )
        };
        Ok(SkillCommandNotice::info(
            "Skill catalog mirror refreshed",
            format!(
                "The local mirror now contains {count} entries at {}.{suffix}",
                self.catalog_directory.display()
            ),
        ))
    }

    fn upgrade(
        &self,
        requested: Option<&str>,
        workspace_root: &Path,
    ) -> anyhow::Result<SkillCommandNotice> {
        let requested_id = requested.and_then(|reference| self.installed_id(reference));
        let state = self.state.read();
        let ids = match requested {
            Some(_) => requested_id.into_iter().collect::<Vec<_>>(),
            None => state
                .packages
                .iter()
                .filter(|(_, package)| package.root.starts_with(self.managed_root.as_ref()))
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>(),
        };
        if ids.is_empty() {
            return Ok(SkillCommandNotice::warning(
                "No installed mini-app matched",
                requested.map_or_else(
                    || "There are no installed mini-apps to upgrade.".to_owned(),
                    |value| format!("No installed mini-app matched {value:?}."),
                ),
            ));
        }

        let mut candidates = Vec::new();
        let mut deferred = Vec::new();
        for id in ids {
            let Some(installed) = state.packages.get(&id) else {
                continue;
            };
            let Some(entry) = catalog_entry(&state, &id).cloned() else {
                continue;
            };
            let Some(catalog_version) = entry.parsed_version() else {
                continue;
            };
            let Ok(installed_version) = Version::parse(&installed.manifest.version) else {
                continue;
            };
            if catalog_version <= installed_version {
                continue;
            }
            let Some(path) = resolve_catalog_local_path(&self.catalog_directory, &entry) else {
                deferred.push(format!("{} {} (remote artifact)", entry.id, entry.version));
                continue;
            };
            if !path.join("skill.toml").is_file() {
                deferred.push(format!(
                    "{} {} (artifact unavailable)",
                    entry.id, entry.version
                ));
                continue;
            }
            let candidate = match SkillPackage::load(&path) {
                Ok(candidate) => candidate,
                Err(error) => {
                    deferred.push(format!("{} {} ({error})", entry.id, entry.version));
                    continue;
                }
            };
            if candidate.manifest.id != entry.id
                || Version::parse(&candidate.manifest.version).ok() != Some(catalog_version)
            {
                deferred.push(format!(
                    "{} {} (catalog metadata mismatch)",
                    entry.id, entry.version
                ));
                continue;
            }
            if installed.manifest.permissions != candidate.manifest.permissions
                || installed.manifest.normalized_capabilities()
                    != candidate.manifest.normalized_capabilities()
                || installed.manifest.all_binaries() != candidate.manifest.all_binaries()
            {
                deferred.push(format!(
                    "{} {} (permission or binary declarations changed; explicit review required)",
                    entry.id, entry.version
                ));
                continue;
            }
            let incompatible =
                candidate
                    .manifest
                    .all_binaries()
                    .into_iter()
                    .find_map(|requirement| {
                        let check = inspect_binary(&requirement, workspace_root);
                        check.blocks_execution(requirement.required).then(|| {
                            format!(
                                "{} {} ({}: {})",
                                entry.id,
                                entry.version,
                                check.program,
                                binary_state_label(&check.state)
                            )
                        })
                    });
            if let Some(reason) = incompatible {
                deferred.push(reason);
                continue;
            }
            candidates.push((entry, path));
        }
        drop(state);

        let mut upgraded = Vec::new();
        for (entry, path) in candidates {
            let summary = self.install_catalog_artifact(&entry, &path)?;
            upgraded.push(format!("{} {}", summary.id, summary.version));
        }
        if upgraded.is_empty() && deferred.is_empty() {
            return Ok(SkillCommandNotice::info(
                "Mini-apps are current",
                "No newer versions were found in the local catalog mirror.",
            ));
        }
        if !deferred.is_empty() {
            tracing::info!(
                packages = ?deferred,
                "some mini-app upgrades require transport, compatibility fixes or explicit review"
            );
        }
        Ok(SkillCommandNotice::info(
            "Mini-app upgrade check complete",
            format!(
                "Upgraded: {}. Deferred or blocked: {}.",
                if upgraded.is_empty() {
                    "none".to_owned()
                } else {
                    upgraded.join(", ")
                },
                if deferred.is_empty() {
                    "none".to_owned()
                } else {
                    deferred.join(", ")
                }
            ),
        ))
    }

    fn add_tap(&self, repository: &str) -> anyhow::Result<SkillCommandNotice> {
        let repository = repository.trim();
        anyhow::ensure!(!repository.is_empty(), "tap repository may not be empty");
        anyhow::ensure!(
            repository.len() <= MAX_TAP_SOURCE_BYTES && !repository.chars().any(char::is_control),
            "tap repository must contain at most 2048 non-control bytes"
        );
        let mut taps = self.load_taps()?;
        if !taps.taps.iter().any(|value| value == repository) {
            anyhow::ensure!(
                taps.taps.len() < MAX_TAPS,
                "at most {MAX_TAPS} taps are supported"
            );
            taps.taps.push(repository.to_owned());
            taps.taps.sort();
            taps.taps.dedup();
            fs::create_dir_all(self.catalog_directory.as_ref())?;
            atomic_write(
                &self.catalog_directory.join("taps.toml"),
                toml::to_string_pretty(&taps)?.as_bytes(),
            )?;
        }
        tracing::info!(
            repository,
            "registered custom skill tap; fetch is performed by /skill update when transport supports the source"
        );
        Ok(SkillCommandNotice::info(
            "Skill tap registered",
            format!(
                "Added {repository}. Run /skill update. Custom taps are uncurated and require explicit package review."
            ),
        ))
    }

    fn load_taps(&self) -> anyhow::Result<TapFile> {
        let path = self.catalog_directory.join("taps.toml");
        match fs::metadata(&path) {
            Ok(metadata) => {
                anyhow::ensure!(
                    metadata.is_file() && metadata.len() <= MAX_TAP_FILE_BYTES,
                    "taps.toml must be a regular file no larger than 256 KiB"
                );
                let source = fs::read_to_string(path)?;
                let taps: TapFile = toml::from_str(&source)?;
                anyhow::ensure!(taps.taps.len() <= MAX_TAPS, "too many configured taps");
                anyhow::ensure!(
                    taps.taps.iter().all(|value| {
                        !value.trim().is_empty()
                            && value.len() <= MAX_TAP_SOURCE_BYTES
                            && !value.chars().any(char::is_control)
                    }),
                    "configured tap source is invalid"
                );
                Ok(taps)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(TapFile::default()),
            Err(error) => Err(error.into()),
        }
    }
}

fn enforce_host_api_floor(package: &SkillPackage) -> anyhow::Result<()> {
    let Some(required) = package.manifest.min_api_version.as_deref() else {
        return Ok(());
    };
    let required = parse_lenient_version(required).map_err(anyhow::Error::msg)?;
    let current = Version::parse(HOST_API_VERSION)?;
    anyhow::ensure!(
        current >= required,
        "package requires host API >= {required}; current API is {current}"
    );
    Ok(())
}

fn binary_state_label(state: &BinaryState) -> String {
    match state {
        BinaryState::Available => "available".to_owned(),
        BinaryState::Missing => "not found in PATH".to_owned(),
        BinaryState::Rejected(reason) => format!("rejected: {reason}"),
        BinaryState::ProbeFailed(reason) => format!("version probe failed: {reason}"),
        BinaryState::VersionTooOld { found, minimum } => {
            format!("version {found} is below required {minimum}")
        }
        BinaryState::VersionTooNew { found, maximum } => {
            format!("version {found} is above supported maximum {maximum}")
        }
        BinaryState::CapabilitiesMissing(missing) => {
            format!("required capabilities are missing: {}", missing.join(", "))
        }
    }
}

fn append_compat_warnings(
    package: &SkillPackage,
    binary: &ResolvedBinary,
    warnings: &mut Vec<String>,
) {
    let Some(version) = binary.version.as_ref() else {
        return;
    };
    let Some(verified) = package
        .compat
        .as_deref()
        .and_then(|value| value.get("verified"))
        .and_then(JsonValue::as_array)
    else {
        return;
    };
    let platform = std::env::consts::OS;
    for item in verified {
        let Some(object) = item.as_object() else {
            continue;
        };
        let matches_binary = object
            .get("binary")
            .and_then(JsonValue::as_str)
            .is_some_and(|value| value == binary.id.as_str() || value == binary.program.as_str());
        let matches_version = object
            .get("version")
            .and_then(JsonValue::as_str)
            .is_some_and(|value| parse_lenient_version(value).ok().as_ref() == Some(version));
        let matches_platform = object
            .get("os")
            .and_then(JsonValue::as_str)
            .is_none_or(|value| value.starts_with(platform));
        if !(matches_binary && matches_version && matches_platform) {
            continue;
        }
        if object
            .get("status")
            .and_then(JsonValue::as_str)
            .is_some_and(|status| !status.eq_ignore_ascii_case("pass"))
        {
            warnings.push(format!(
                "compat.json reports {} {} as not verified on this platform; review the package README before continuing",
                binary.program, version
            ));
        }
    }
}

fn default_roots(config: &SkillServiceConfig) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let project_dirs = ProjectDirs::from("dev", "nexus", "NexusTerminal");
    let data_directory = project_dirs
        .as_ref()
        .map(|dirs| dirs.data_local_dir().to_path_buf())
        .unwrap_or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".nexus-terminal")
        });
    let managed = data_directory.join("skills");
    let catalog = config
        .catalog_cache_dir
        .clone()
        .unwrap_or_else(|| managed.join("catalog"));
    let mut roots = bundled_skill_roots();
    roots.push(managed.clone());
    roots.extend(config.additional_roots.iter().cloned());
    if let Some(custom) = env::var_os("NEXUS_SKILLS_DIR") {
        roots.extend(env::split_paths(&custom));
    }
    (managed, catalog, roots)
}

fn bundled_skill_roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/skills")];
    if let Ok(executable) = env::current_exe()
        && let Some(executable_dir) = executable.parent()
        && let Some(contents_dir) = executable_dir.parent()
    {
        roots.push(contents_dir.join("Resources/skills"));
        roots.push(contents_dir.join("share/nexus-terminal/skills"));
    }
    roots
}

fn catalog_entry<'a>(
    state: &'a SkillCatalogState,
    reference: &str,
) -> Option<&'a SkillCatalogEntry> {
    let normalized = normalize_lookup(reference);
    let index = *state.catalog_lookup.get(&normalized)?;
    state.catalog.packages.get(index)
}

fn build_catalog_lookup(catalog: &SkillCatalogIndex) -> BTreeMap<String, usize> {
    let mut lookup = BTreeMap::new();
    for (index, entry) in catalog.packages.iter().enumerate() {
        for term in entry.search_terms() {
            let normalized = normalize_lookup(term);
            if !normalized.is_empty() {
                lookup.entry(normalized).or_insert(index);
            }
        }
    }
    lookup
}

fn build_lookup(packages: &BTreeMap<String, Arc<SkillPackage>>) -> BTreeMap<String, String> {
    let mut lookup = BTreeMap::new();
    for (id, package) in packages {
        let mut aliases = vec![
            id.clone(),
            package.manifest.name.clone(),
            package
                .root
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_owned(),
        ];
        if let Some(trigger) = package.manifest.trigger.as_deref() {
            aliases.push(trigger.trim_start_matches('/').to_owned());
        }
        for alias in aliases {
            let normalized = normalize_lookup(&alias);
            if !normalized.is_empty() {
                lookup.entry(normalized).or_insert_with(|| id.clone());
            }
        }
    }
    lookup
}

fn combined_suggestions(state: &SkillCatalogState, query: &str, limit: usize) -> Vec<String> {
    let mut scored = BTreeMap::<String, (i64, String)>::new();
    for package in state.packages.values() {
        let score = [
            package.manifest.id.as_str(),
            package.manifest.name.as_str(),
            package
                .root
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default(),
        ]
        .into_iter()
        .filter_map(|candidate| fuzzy_score(query, candidate))
        .max();
        if let Some(score) = score {
            scored.insert(
                package.manifest.id.clone(),
                (
                    score,
                    format!(
                        "{} — {} (installed; run /skill {})",
                        package.manifest.name, package.manifest.description, package.manifest.id
                    ),
                ),
            );
        }
    }
    for entry in state.catalog.suggestions(query, limit.saturating_mul(2)) {
        let score = entry
            .search_terms()
            .filter_map(|candidate| fuzzy_score(query, candidate))
            .max()
            .unwrap_or_default();
        scored.entry(entry.id.clone()).or_insert_with(|| {
            (
                score,
                format!(
                    "{} — {} (install: {})",
                    entry.name,
                    entry.description,
                    entry.install_command()
                ),
            )
        });
    }
    let mut values = scored.into_values().collect::<Vec<_>>();
    values.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    values
        .into_iter()
        .take(limit)
        .map(|(_, message)| message)
        .collect()
}

fn discover_root(
    root: &Path,
    packages: &mut BTreeMap<String, Arc<SkillPackage>>,
    errors: &mut Vec<String>,
) {
    if root.join("skill.toml").is_file() {
        load_candidate(root, packages, errors);
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            errors.push(format!("could not scan {}: {error}", root.display()));
            return;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                errors.push(format!("could not inspect {}: {error}", path.display()));
                continue;
            }
        };
        if metadata.is_dir()
            && !metadata.file_type().is_symlink()
            && path.join("skill.toml").is_file()
        {
            load_candidate(&path, packages, errors);
        }
    }
}

fn load_candidate(
    root: &Path,
    packages: &mut BTreeMap<String, Arc<SkillPackage>>,
    errors: &mut Vec<String>,
) {
    match SkillPackage::load(root) {
        Ok(package) => {
            let id = package.manifest.id.clone();
            if let Some(previous) = packages.insert(id.clone(), Arc::new(package)) {
                let message = format!(
                    "duplicate package id {id}: {} was replaced by {} according to configured root precedence",
                    previous.root.display(),
                    root.display()
                );
                errors.push(message.clone());
                tracing::warn!(
                    package_id = %id,
                    previous = %previous.root.display(),
                    replacement = %root.display(),
                    message = %message,
                    "duplicate mini-app package id"
                );
            }
        }
        Err(error) => errors.push(format!("could not load {}: {error}", root.display())),
    }
}

fn copy_package_tree(source: &Path, destination: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if ignored_package_entry(&entry.file_name()) {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())?;
        anyhow::ensure!(
            !metadata.file_type().is_symlink(),
            "package symlinks are not installable"
        );
        let target = destination.join(entry.file_name());
        if metadata.is_dir() {
            copy_package_tree(&entry.path(), &target)?;
        } else if metadata.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn canonical_working_directory(path: &Path) -> anyhow::Result<PathBuf> {
    let canonical = fs::canonicalize(path)?;
    anyhow::ensure!(canonical.is_dir(), "active terminal CWD is not a directory");
    Ok(canonical)
}

fn resolve_user_path(working_directory: &Path, value: &str) -> PathBuf {
    if value == "~" || value.starts_with("~/") || value.starts_with("~\\") {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| working_directory.to_path_buf());
        return if value == "~" {
            home
        } else {
            home.join(&value[2..])
        };
    }
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        working_directory.join(path)
    }
}

fn explicit_path(value: &str) -> bool {
    value == "."
        || value == ".."
        || value.starts_with('~')
        || value.starts_with('.')
        || value.contains('/')
        || value.contains('\\')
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

fn local_catalog_source(source: &str) -> Option<PathBuf> {
    let path = source.strip_prefix("file://").map_or_else(
        || PathBuf::from(source),
        |value| PathBuf::from(percent_decode_path(value)),
    );
    if path.is_file()
        && path
            .file_name()
            .is_some_and(|name| name == std::ffi::OsStr::new("index.json"))
    {
        return path.parent().map(Path::to_path_buf);
    }
    path.is_dir().then_some(path)
}

fn percent_decode_path(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            output.push((high << 4) | low);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn write_catalog_index(directory: &Path, index: &SkillCatalogIndex) -> anyhow::Result<()> {
    fs::create_dir_all(directory)?;
    let bytes = serde_json::to_vec_pretty(index)?;
    atomic_write(&directory.join("index.json"), &bytes)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write as _;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("target has no parent directory"))?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".skill-tmp-{}", uuid::Uuid::new_v4()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    #[cfg(windows)]
    if path.exists() {
        fs::remove_file(path)?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest as _, Sha256};

    fn hex_lower(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut result = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            result.push(char::from(HEX[usize::from(byte >> 4)]));
            result.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        result
    }

    fn write_package(root: &Path, id: &str, source: &str) {
        fs::write(root.join("main.lua"), source).expect("script");
        let hash = hex_lower(&Sha256::digest(source.as_bytes()));
        fs::write(
            root.join("skill.toml"),
            format!(
                r#"schema_version = 1
id = "{id}"
name = "Inventory"
version = "0.1.0"
description = "Lists files"
entrypoint = "main.lua"

[integrity]
entrypoint_sha256 = "{hash}"

[permissions]
fs_scope = "cwd_recursive"
max_level = "read"
network = false
"#
            ),
        )
        .expect("manifest");
    }

    #[test]
    fn discovers_packages_without_executing_source() {
        let root = tempfile::tempdir().expect("root");
        let package = root.path().join("inventory");
        fs::create_dir(&package).expect("package");
        write_package(
            &package,
            "inventory",
            "error('must not run during discovery')",
        );
        let service = SkillService::with_roots([root.path().to_path_buf()]);
        assert_eq!(service.summaries().len(), 1);
    }

    #[test]
    fn local_install_uses_verified_managed_copy() {
        let source = tempfile::tempdir().expect("source");
        write_package(source.path(), "inventory", "print('ok')");
        let managed = tempfile::tempdir().expect("managed");
        let service = SkillService::with_roots([managed.path().to_path_buf()]);
        let summary = service
            .install_from_folder(source.path())
            .expect("installation");
        assert_eq!(summary.id, "inventory");
        assert!(managed.path().join("inventory/skill.toml").is_file());
    }

    #[test]
    fn current_directory_folder_precedes_installed_lookup() {
        let installed_root = tempfile::tempdir().expect("installed");
        let installed = installed_root.path().join("inventory");
        fs::create_dir(&installed).expect("installed package");
        write_package(&installed, "installed-inventory", "print('installed')");
        let cwd = tempfile::tempdir().expect("cwd");
        let local = cwd.path().join("inventory");
        fs::create_dir(&local).expect("local package");
        write_package(&local, "local-inventory", "print('local')");
        let service = SkillService::with_roots([installed_root.path().to_path_buf()]);
        service.refresh_for_workspace(Some(cwd.path()));
        let resolution = service
            .resolve_reference("inventory", cwd.path(), PackageLoadMode::Verified)
            .expect("resolution");
        let PackageReferenceResolution::Package(package) = resolution else {
            panic!("expected package");
        };
        assert_eq!(package.manifest.id, "local-inventory");
    }
    #[test]
    fn managed_install_excludes_unhashed_runtime_directories() {
        let source = tempfile::tempdir().expect("source");
        write_package(source.path(), "inventory", "print('ok')");
        fs::create_dir(source.path().join("cache")).expect("cache");
        fs::write(source.path().join("cache/untrusted.lua"), "error('no')").expect("file");
        let managed = tempfile::tempdir().expect("managed");
        let service = SkillService::with_roots([managed.path().to_path_buf()]);
        service
            .install_from_folder(source.path())
            .expect("installation");
        assert!(!managed.path().join("inventory/cache").exists());
    }

    #[test]
    fn catalog_artifact_must_match_index_identity_and_version() {
        let source = tempfile::tempdir().expect("source");
        write_package(source.path(), "inventory", "print('ok')");
        let managed = tempfile::tempdir().expect("managed");
        let service = SkillService::with_roots([managed.path().to_path_buf()]);
        let entry = SkillCatalogEntry {
            id: "different-id".to_owned(),
            name: "Different".to_owned(),
            version: "0.1.0".to_owned(),
            ..SkillCatalogEntry::default()
        };
        assert!(
            service
                .install_catalog_artifact(&entry, source.path())
                .is_err()
        );
        assert!(!managed.path().join("inventory").exists());
    }

    #[test]
    fn managed_package_ids_cannot_target_catalog_or_parent_directories() {
        assert!(!valid_package_id(".."));
        assert!(!valid_package_id("catalog"));
        assert!(valid_package_id("media-batch-converter"));
    }

    #[cfg(unix)]
    #[test]
    fn uninstall_refuses_managed_symlink_destinations() {
        use std::os::unix::fs::symlink;

        let managed = tempfile::tempdir().expect("managed");
        let outside = tempfile::tempdir().expect("outside");
        symlink(outside.path(), managed.path().join("inventory")).expect("symlink");
        let service = SkillService::with_roots([managed.path().to_path_buf()]);
        assert!(service.uninstall("inventory").is_err());
        assert!(outside.path().is_dir());
    }
}
