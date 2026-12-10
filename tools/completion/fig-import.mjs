// Import static completion data from the MIT-licensed Fig autocomplete package.
//
// The package ships compiled ESM specs under `build/`. Generators and dynamic functions are
// ignored; only command names, subcommands and option names are kept. The result is a flat list
// of path nodes that `assets/completions/vendor/fig.toml` stores and Nexus merges below its own
// curated dictionary.
//
// Usage:
//   # `scripts/update-completion-dictionaries.sh` performs this download with a pinned checksum;
//   # set NEXUS_DOWNLOAD_PROXY only if your network needs a proxy.
//   curl -L -o /tmp/fig.tgz \
//     https://registry.npmjs.org/@withfig/autocomplete/-/autocomplete-2.692.3.tgz
//   mkdir -p /tmp/fig && tar -xzf /tmp/fig.tgz -C /tmp/fig
//   node tools/completion/fig-import.mjs /tmp/fig/package/build \
//     assets/completions/vendor/fig.toml

import { writeFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { join } from "node:path";

const COMMANDS = [
  "git", "docker", "docker-compose", "podman", "kubectl", "helm", "cargo", "rustup",
  "npm", "pnpm", "yarn", "bun", "deno", "node", "python", "python3", "pip", "pip3",
  "poetry", "uv", "go", "make", "cmake", "systemctl", "brew", "apt", "dpkg", "dnf",
  "pacman", "gh", "aws", "az", "gcloud", "terraform", "ansible", "ansible-playbook",
  "ssh", "scp", "rsync", "tar", "curl", "wget", "ffmpeg", "code", "open", "vim",
  "nvim", "nano", "emacs", "tmux", "screen", "jq", "yq", "sqlite3", "psql", "mysql",
  "redis-cli", "gpg", "openssl", "dotnet", "winget", "choco", "scoop", "bat", "eza",
  "fd", "rg", "fzf", "htop", "tree", "zip", "unzip", "kill", "ps", "lsof", "man",
  "find", "grep", "sed", "awk", "chmod", "chown", "cp", "mv", "rm", "ls", "cat",
  "less", "more", "head", "tail", "touch", "mkdir", "rmdir", "ln", "stat", "file",
  "du", "df", "date", "sleep", "echo", "which", "whereis", "xargs", "tee", "sort",
  "uniq", "wc", "tr", "cut", "paste", "diff", "patch", "curl",
];

const MAX_DEPTH = 6;
const MAX_NODES_PER_COMMAND = 800;

function optionNames(option) {
  const raw = option?.name;
  const values = Array.isArray(raw) ? raw : [raw];
  const names = [];
  for (const value of values) {
    if (typeof value !== "string") continue;
    const name = value.split("=")[0].trim();
    if (!/^--?[A-Za-z0-9]/.test(name)) continue;
    if (name.length > 64) continue;
    names.push(name);
  }
  return names;
}

function subcommandName(subcommand) {
  const name = subcommand?.name;
  if (typeof name !== "string") return null;
  const value = name.trim();
  if (!value || value.length > 64) return null;
  if (/[\s<>[\]{}()|]/.test(value)) return null;
  if (value.startsWith("-")) return null;
  return value;
}

const specCache = new Map();

async function loadSpec(buildDirectory, name) {
  if (specCache.has(name)) return specCache.get(name);
  const module = await import(pathToFileURL(join(buildDirectory, `${name}.js`)).href);
  specCache.set(name, module.default);
  return module.default;
}

// `loadSpec: "docker-compose"` is Fig's way of composing a shared spec. Resolve it before
// collecting so `docker compose up` becomes a real path node instead of a dead subcommand name.
async function hydrate(buildDirectory, spec) {
  if (!spec?.loadSpec) return spec;
  try {
    const loaded = await loadSpec(buildDirectory, spec.loadSpec);
    return {
      ...spec,
      subcommands: [...(spec.subcommands ?? []), ...(loaded.subcommands ?? [])],
      options: [...(spec.options ?? []), ...(loaded.options ?? [])],
    };
  } catch (error) {
    console.error(`skip loadSpec ${spec.loadSpec}: ${error.message}`);
    return spec;
  }
}

async function collect(buildDirectory, spec, path, depth, nodes, limit) {
  spec = await hydrate(buildDirectory, spec);
  if (!spec || depth > MAX_DEPTH || nodes.length >= limit) return;
  const subcommands = [];
  for (const subcommand of spec.subcommands ?? []) {
    const name = subcommandName(subcommand);
    if (name) subcommands.push(name);
  }
  const options = [];
  for (const option of spec.options ?? []) {
    options.push(...optionNames(option));
  }
  const uniqueSubcommands = [...new Set(subcommands)];
  const uniqueOptions = [...new Set(options)];
  if (path.length > 0 && (uniqueSubcommands.length || uniqueOptions.length)) {
    nodes.push({ path: path.join(" "), subcommands: uniqueSubcommands, options: uniqueOptions });
  }
  for (const subcommand of spec.subcommands ?? []) {
    const name = subcommandName(subcommand);
    if (!name) continue;
    await collect(buildDirectory, subcommand, [...path, name], depth + 1, nodes, limit);
  }
}

function tomlArray(values) {
  return `[${values.map((value) => JSON.stringify(value)).join(", ")}]`;
}

const [buildDirectory, output] = process.argv.slice(2);
if (!buildDirectory || !output) {
  console.error("usage: fig-import.mjs <build-dir> <output.toml>");
  process.exit(2);
}

const lines = [
  "# Generated from @withfig/autocomplete (MIT). Do not edit by hand.",
  "# Regenerate with tools/completion/fig-import.mjs; see FIG-LICENSE.txt.",
  "",
  "version = 1",
  "",
];

for (const command of [...new Set(COMMANDS)]) {
  let spec;
  try {
    spec = await loadSpec(buildDirectory, command);
  } catch (error) {
    console.error(`skip ${command}: ${error.message}`);
    continue;
  }
  const nodes = [];
  await collect(buildDirectory, spec, [command], 0, nodes, MAX_NODES_PER_COMMAND);
  for (const node of nodes) {
    lines.push("[[command]]");
    lines.push(`path = ${JSON.stringify(node.path)}`);
    if (node.subcommands.length) {
      lines.push(`subcommands = ${tomlArray(node.subcommands)}`);
    }
    if (node.options.length) {
      lines.push(`options = ${tomlArray(node.options)}`);
    }
    lines.push("");
  }
  console.error(`${command}: ${nodes.length} nodes`);
}

await writeFile(output, lines.join("\n"));
console.error(`wrote ${output}`);
