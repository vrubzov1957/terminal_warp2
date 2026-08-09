# Cactus / Needle runtime lock

Nexus integrates Cactus Engine only through `nexus-cactus-runtime`. Runtime/model binaries are deliberately not checked into this source archive.

For normal development use:

```bash
just run
```

The run path first calls `scripts/prepare-cactus-needle.sh`. If the pinned artifacts were prepared by an earlier checkout, it verifies/migrates the old iteration-72 cache and restores the gitignored working-tree staging automatically. If no prepared artifacts exist, an interactive run explains the Cactus license and asks before any fresh acquisition/build. Noninteractive runs never accept the license implicitly.

For an explicit fresh setup after reviewing the license:

```bash
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
```

The setup script:

1. uses the pinned revisions and model SHA-256 from `LOCK.toml`;
2. downloads the official `Cactus-Compute/needle` CQ4 bundle and verifies SHA-256;
3. checks out the exact Cactus v2.0.1 commit;
4. builds the native Cactus shared library using upstream `cactus build --python`;
5. writes durable copies under the Nexus Cactus cache;
6. stages the model under `assets/models/needle-cq4/` and the runtime under `assets/cactus/<platform>/<arch>/` for development/packaging.

The runtime also discovers the durable cache directly. `NEXUS_CACTUS_LIBRARY` and `NEXUS_NEEDLE_MODEL` remain explicit overrides.

## License gate

Needle is MIT licensed. Cactus Engine v2.0.1 is **not** plain MIT: its bundled license permits free use only for the categories/thresholds described in `LICENSE-CACTUS`; other organizations need a commercial license. Fresh Cactus acquisition/build therefore requires explicit acceptance; production redistribution must be reviewed against that license.
