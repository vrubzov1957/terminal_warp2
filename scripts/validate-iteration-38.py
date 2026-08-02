#!/usr/bin/env python3
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
ERRORS: list[str] = []


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def require(source: str, needle: str, message: str) -> None:
    if needle not in source:
        ERRORS.append(message)


def reject(source: str, needle: str, message: str) -> None:
    if needle in source:
        ERRORS.append(message)


pane = read("crates/nexus-ui/src/pane.rs")
reject(
    pane,
    "clear_input(&self.mini_app_launch_args",
    "iteration-37 mini-app input still calls an inaccessible helper",
)
require(
    pane,
    "let uses_shell_diagnostics = self.composer_uses_shell_diagnostics(&text);",
    "composer diagnostics are not computed before moving the String into Arc",
)
require(
    pane,
    ".overflow_x_scrollbar()",
    "search preview does not use the supported GPUI horizontal scrollbar API",
)
preview = pane[pane.find('id("workspace-search-preview-content")') :]
if not preview or preview.find(".track_scroll(content_scroll)") > preview.find(
    ".overflow_y_scrollbar()"
):
    ERRORS.append("track_scroll must be applied before converting the Div into Scrollable")
for needle, message in [
    (".run_label", "manifest-driven mini-app run label is not rendered"),
    (".drop_label", "manifest-driven mini-app drop label is not rendered"),
    ("let description = launch", "manifest-driven mini-app description is not rendered"),
]:
    require(pane, needle, message)

workspace = read("crates/nexus-ui/src/workspace.rs")
reject(workspace, ".overflow_x_scroll()", "workspace tabs still use an unsupported GPUI scroll API")
tab_scroll = workspace[workspace.find('id("workspace-tab-scroll")') :]
if not tab_scroll or tab_scroll.find(".track_scroll(&self.tab_scroll)") > tab_scroll.find(
    ".overflow_x_scrollbar()"
):
    ERRORS.append("workspace tab scrolling does not track the Div before scrollbar conversion")

runtime = read("crates/nexus-skills/src/runtime.rs")
reject(runtime, ".outside_write.outside_write", "duplicate outside-write field access remains")
for needle, message in [
    ("package_module_environment", "package-local require is missing"),
    ('preload.set(\n        "json"', "require('json') compatibility preload is missing"),
    ('preload.set(\n        "lfs"', "require('lfs') compatibility preload is missing"),
    ("ignored_package_entry(&entry.file_name())", "unhashed runtime directories can enter require"),
    ("let final_check = match package.load_mode", "package is not rechecked after source/module load"),
    ("verify_binary_identity", "resolved binary identity is not rechecked immediately before spawn"),
    ("could not validate process path argument", "path-like process arguments do not fail closed"),
    ("read_update_mode_does_not_create_a_missing_file", "io.open r+ regression test is missing"),
    ("update_file_handles_support_seek_and_lines_without_new_authority", "safe file seek/lines compatibility test is missing"),
    ("require_does_not_load_unhashed_cache_or_log_modules", "unhashed module regression test is missing"),
    ('package_table.set("loadlib", Value::Nil)', "native module loading is not explicitly disabled"),
    (".or_else(|_| self.guard.resolve_create_path(&candidate))", "nested output path permission classification is missing"),
]:
    require(runtime, needle, message)

package = read("crates/nexus-skills/src/package.rs")
for needle, message in [
    ("let root_metadata = fs::symlink_metadata(requested_root)?;", "package root symlink is not checked before canonicalization"),
    ("pub(crate) fn ignored_package_entry", "package ignore policy is not centralized"),
    ("validate_package_relative_file", "entrypoint path components are not checked before reading"),
    ("package_root_symlink_is_rejected", "package-root symlink regression test is missing"),
    ("entrypoint_rejects_symlinked_intermediate_directory_before_read", "intermediate-symlink regression test is missing"),
]:
    require(package, needle, message)

manifest = read("crates/nexus-skills/src/manifest.rs")
for needle, message in [
    ("regex.captures_len() < 2", "version_regex capture-group validation is missing"),
    ("valid_entrypoint_path", "normalized entrypoint validation is missing"),
    ('value != "catalog"', "reserved managed package ID is not rejected"),
    ('!value.contains("..")', "path-like package IDs are not rejected"),
    ("capabilities.storage is reserved but not implemented", "unsupported storage capability is silently accepted"),
    ("pub description: Option<String>", "declarative custom UI description is missing"),
    ("pub run_label: Option<String>", "declarative custom run label is missing"),
    ("pub drop_label: Option<String>", "declarative custom drop label is missing"),
]:
    require(manifest, needle, message)

service = read("crates/nexus-skills/src/service.rs")
for needle, message in [
    ("mutations: Arc<Mutex<()>>", "package mutations are not serialized"),
    ('self.managed_root.join(".transactions")', "install staging is not isolated from package discovery"),
    ("install_catalog_artifact", "catalog identity/version verification is missing"),
    ("permission or binary declarations changed; explicit review required", "upgrade permission-change gate is missing"),
    ("ignored_package_entry(&entry.file_name())", "managed copy includes unhashed runtime directories"),
    ("MAX_TAPS", "tap count/size bounds are missing"),
    ("catalog_artifact_must_match_index_identity_and_version", "catalog mismatch regression test is missing"),
    ("managed_install_excludes_unhashed_runtime_directories", "managed-copy ignore-policy regression test is missing"),
    ("uninstall_refuses_managed_symlink_destinations", "managed uninstall symlink regression test is missing"),
]:
    require(service, needle, message)

binary = read("crates/nexus-skills/src/binary.rs")
for needle, message in [
    ("BINARY_CHECK_CACHE_LIMIT", "binary compatibility cache remains unbounded"),
    ("binary_identity_key(identity)", "binary cache key omits stable file identity"),
    ("pub fingerprint: String", "binary identity omits bounded content fingerprint"),
    ("binary_fingerprint_changes_for_same_length_content", "binary fingerprint regression test is missing"),
]:
    require(binary, needle, message)

path_guard = read("crates/nexus-skills/src/path_guard.rs")
for needle, message in [
    ("activate_temporary_file", "transactional file replacement helper is missing"),
    ("TransactionRollback", "file-operation rollback failures are not represented"),
    ("move_overwrite_never_removes_destination_directory", "move overwrite directory-preservation regression test is missing"),
    ("nested_nonexistent_parent_path_is_classified_outside_workspace", "nested nonexistent outside path regression test is missing"),
    ("overwrite_copy_replaces_regular_file_without_touching_source", "copy overwrite regression test is missing"),
]:
    require(path_guard, needle, message)

command = read("crates/nexus-skills/src/command.rs")
process = read("crates/nexus-skills/src/process.rs")
for source, label in [(command, "internal command"), (process, "process command")]:
    require(source, "field_started", f"{label} parser loses empty quoted arguments")
    require(source, "windows", f"{label} parser lacks Windows path regression coverage")

for path in [
    "docs/ITERATION_38_COMPILE_RECOVERY_SKILLS_RUNTIME_HARDENING_2026-08-02.md",
    "docs/SKILLS_MINI_APPS_QUICKSTART.md",
]:
    if not (ROOT / path).is_file():
        ERRORS.append(f"missing iteration-38 documentation: {path}")

if ERRORS:
    print("Iteration 38 static validation failed:", file=sys.stderr)
    for error in ERRORS:
        print(f"- {error}", file=sys.stderr)
    raise SystemExit(1)

print("Iteration 38 static validation passed")
