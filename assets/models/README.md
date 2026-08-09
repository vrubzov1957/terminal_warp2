# Local model resources

`needle-cq4/` is a generated, gitignored staging directory for the pinned official Cactus-Compute Needle CQ4 bundle. The durable developer copy lives under `${NEXUS_CACTUS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/nexus-terminal/cactus}/models/needle-cq4` so replacing a source archive does not remove the already prepared model.

`just run` calls `scripts/prepare-cactus-needle.sh`, which restores this staging directory from that persistent cache. Fresh acquisition remains explicitly gated by the Cactus Engine license; the model/runtime binaries are intentionally not committed into the source repository/archive.
