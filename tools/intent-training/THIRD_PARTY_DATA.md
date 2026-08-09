# Optional intent-training data sources

These sources are **developer/release training inputs only**. They are never downloaded or read by
Nexus Terminal at runtime, and they never create runtime command recipes automatically.

| Source | Role | Upstream license note |
|---|---|---|
| `tldr-pages/tldr` | multilingual human-authored CLI descriptions/examples | page content is CC-BY-4.0; retain attribution/provenance for derived training work |
| `withfig/autocomplete` | CLI command/subcommand/option capability inventory | MIT |
| `TellinaTool/nl2bash` | English weak-supervision NL↔Bash pairs mapped only to existing Nexus actions | `data/bash` is separately marked MIT upstream; repository code has separate licensing |

`dataset_sources.json` is the machine-readable fetch list. `sync_datasets.py` records the exact
resolved commits. Before shipping a model trained with optional third-party data, review the exact
source snapshot and attribution obligations and retain the generated `source-provenance.json` with
the release model metadata.

The iteration-79 committed model bundle uses `bundled_curated_only` provenance; optional third-party
data was not used to build those checked-in binaries.
