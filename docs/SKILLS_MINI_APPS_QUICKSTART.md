# Trusted-local Mini-App quickstart

A package is an inspectable directory:

```text
my-mini-app/
├── skill.toml
├── main.lua
├── README.md
└── compat.json        # optional compatibility evidence
```

The runtime is Luau with a Lua 5.1-compatible surface. `host.*` is the canonical, product-neutral API. The same frozen API table is temporarily available as `nexus.*` so early packages continue to run.

## Minimal read-only package

```toml
schema_version = 1
kind = "mini_app"
id = "workspace-report"
name = "Workspace Report"
version = "0.1.0"
description = "Reports the active directory."
entrypoint = "main.lua"
min_api_version = "1.0"

[integrity]
entrypoint_sha256 = "<sha256-of-main.lua>"

[capabilities]
context_read = true
ui = true

[permissions]
fs_scope = "cwd_recursive"
max_level = "read"
network = false

[limits]
memory_mib = 8
wall_time_ms = 2000
instruction_budget = 1000000
max_host_calls = 20
max_processes = 0
max_output_kib = 128
```

```lua
local api = host or nexus
local ctx = api.context.current()
api.ui.heading("Workspace Report")
api.ui.markdown("Root: `" .. ctx.cwd .. "`")
for _, entry in ipairs(api.files.list(".")) do
    print(entry.name)
end
```

Compute the exact entrypoint digest after every source change:

```bash
shasum -a 256 main.lua
```

A digest mismatch blocks discovery and execution.

## Declaring external binaries

Rust does not contain FFmpeg-, ImageMagick-, Docker-, or utility-specific command logic. A package declares each executable it may invoke:

```toml
[[binaries]]
id = "converter"
program = "example-converter"
required = true
access = "write"       # read | write
network = false
check_cmd = "example-converter --version"
version_regex = 'version ([0-9]+(?:\.[0-9]+){1,2})'
min_version = "2.0.0"          # hard floor
tested_version = "2.4.1"       # newer versions only warn
# max_version = "3.0.0"        # optional hard ceiling for a known break
help = "Run the version command and consult the package README."

[binaries.install]
macos = "brew install example-converter"
debian = "sudo apt install example-converter"
windows = "winget install Example.Converter"
```

The script may invoke only the declared ID or program name:

```lua
local api = host or nexus
local result = api.process.run("converter", {
    "input.dat",
    "--output=out/result.dat"
})
print(result.success, result.stderr)
```

`io.popen("example-converter --version")` and `os.execute(...)` use the same manifest allowlist. Shell operators, substitutions, interpreters hidden inside a command string, and undeclared executables are rejected. Commands are spawned directly by absolute executable path, never through a shell.

## Permission model

The action starts with read access inside the active terminal CWD according to `fs_scope`.

- The first write inside the CWD asks for an action-scoped permission.
- An outside path is denied unless `fs_scope = "explicit_paths"` or the manifest allows `full`; when eligible, the prompt shows the exact resolved path.
- Network is denied unless both `network = true` and `max_level = "network"` or `"full"`; the prompt shows the detected URL/endpoint.
- Runtime code never raises authority beyond the manifest ceiling.
- File move/copy/remove operations pass through the same Rust checks.

Binary declarations may set `access = "write"` or `network = true` so an opaque utility cannot silently downplay its effects. Script options may request a stricter class, but cannot weaken the manifest declaration.

## Compatibility metadata

`tested_version` records the version used by the package author. A newer installed version produces a warning, not a block. `min_version` blocks old versions. `max_version` is optional and should be used only for a known breaking change. `compat.json` can record curator/CI results without changing package code or package version.

## Scope and trust

This is a trusted-local, in-process runtime. It limits Luau APIs, files, child-process entry points, time, memory, output, and host calls, but it is not a kernel sandbox for an allowed third-party executable. Public untrusted packages still require a future process/Wasm isolation boundary.

## Launch and development commands

The canonical launcher is:

```text
/skill <name-or-directory> [arguments...]
```

Typing `/` opens the internal-command picker. Selecting `/skill` inserts `/skill ` and opens the installed-package picker. Each package row shows the package name, kind, description and positional argument bounds. Enter inserts the selected name into the composer without executing it; the `GUI` action opens the host-rendered launch form. Escape closes the current picker and restores the composer draft.

Resolution is deterministic:

1. an explicit filesystem directory;
2. a package folder with that name under the active local terminal CWD;
3. the in-memory index of managed, bundled, and workspace-local packages (ID, folder name, display name, and trigger aliases);
4. the local catalog mirror created by `/skill update`;
5. fuzzy suggestions from installed packages and the mirror.

Catalog entries are never executed directly. A matching but uninstalled entry produces an explicit `/skill install <id>` suggestion.

Development workflow:

```text
/skill-dev-init ./my-tool
/skill-dev ./my-tool
/skill-dev-hash ./my-tool
/skill ./my-tool
```

`/skill-dev-init` derives the initial package ID and display name from the directory name and creates `skill.toml`, `main.lua`, `README.md`, and `compat.json`. Edit the ID/name in `skill.toml` when the directory-derived defaults are not appropriate.

`/skill-dev` skips only the manifest entrypoint digest comparison. Manifest parsing, permission ceilings, declared-binary enforcement, filesystem checks, runtime limits, and package TOCTOU content checks remain active.

`/skill-dev-hash` updates only `[integrity].entrypoint_sha256` while preserving the rest of the TOML text. Its result explicitly reminds the author to verify every invoked binary and the minimum sufficient permission ceiling.

Package-management scaffold:

```text
/skill update
/skill install <name-or-directory>
/skill uninstall <name>
/skill upgrade [name]
/skill tap <repository>
```

Local-directory installation, uninstall, local-mirror update, local-artifact upgrade, and tap registration work in the MVP. HTTP/GitHub fetch and remote artifact download are intentionally deferred; the commands emit structured logs and continue using the existing local mirror.


## Positional arguments and host GUI

Declare arguments in the order received by the Lua global `arg` table and `host.context.arguments()`:

```toml
[[args]]
name = "inputs"
type = "path"
description = "Files or directories to process."
required = false
multiple = true

[ui]
enabled = true
title = "My Mini-App"
accepts_files = true
accepts_directories = true
allow_multiple = true
```

Supported argument types are `string`, `path`, `file`, `directory`, `integer`, and `boolean`. A variadic argument must be last. Packages without `[[args]]` retain an untyped variadic surface. Packages without an enabled UI still use the standard host path-list launcher with native file/folder selection, drag-and-drop, scrolling and an explicit Run button.

The setting below optionally materializes completed mini-app output as a normal bounded terminal block:

```toml
[skills]
emit_completion_block = false
```

The same option is visible as **Settings → General → Mini-app completion blocks**. The mini-app panel displays the current On/Off state so the behavior is discoverable while testing a package.

## Catalog configuration

```toml
[skills]
enabled = true
catalog_url = ""
# catalog_cache_dir = "/custom/catalog/cache"
additional_roots = []
```

`catalog_url` may currently be a local directory or `file://` URL containing `index.json`. Remote URLs are recorded and logged as the future synchronization source but are not fetched yet. The mirror format is:

```json
{
  "schema_version": 1,
  "packages": [
    {
      "id": "media-batch-converter",
      "name": "Media Batch Converter",
      "kind": "mini_app",
      "version": "1.0.0",
      "description": "Batch media conversion",
      "source": "https://example.invalid/repository",
      "local_path": "packages/media-batch-converter",
      "aliases": ["media-conv"]
    }
  ]
}
```

`local_path` is optional and exists for file mirrors/dogfooding. Remote transport will consume immutable source/version/hash metadata in a later package-manager milestone.
