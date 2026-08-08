# Cactus / Needle runtime lock

Nexus integrates Cactus Engine only through `nexus-cactus-runtime`. Runtime/model binaries are deliberately not checked into this source archive.

Run from the repository root:

```bash
NEXUS_ACCEPT_CACTUS_LICENSE=1 ./scripts/setup-cactus-needle.sh
```

The script:

1. reads the pinned revisions and model SHA-256 from `LOCK.toml`;
2. downloads the official `Cactus-Compute/needle` CQ4 bundle and verifies SHA-256;
3. checks out the exact Cactus v2.0.1 commit;
4. builds the native Cactus shared library using upstream `cactus build --python`;
5. stages the model under `assets/models/needle-cq4/` and the runtime under `assets/cactus/<platform>/<arch>/`.

For local development the same paths can be overridden with `NEXUS_CACTUS_LIBRARY` and `NEXUS_NEEDLE_MODEL`.

## License gate

Needle is MIT licensed. Cactus Engine v2.0.1 is **not** plain MIT: its bundled license permits free use only for the categories/thresholds described in `LICENSE-CACTUS`; other organizations need a commercial license. The setup script therefore requires explicit `NEXUS_ACCEPT_CACTUS_LICENSE=1` before building Cactus. Production redistribution must be reviewed against that license.
