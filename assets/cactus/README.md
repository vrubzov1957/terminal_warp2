# Cactus native runtime resources

Platform-specific Cactus Engine libraries under this directory are generated, gitignored staging copies. The durable developer runtime lives under `${NEXUS_CACTUS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/nexus-terminal/cactus}/runtime/<platform>/<arch>/`.

`just run` restores the staged copy through `scripts/prepare-cactus-needle.sh`; packaged macOS builds copy the staged runtime into `Contents/Resources/cactus`. This prevents a source-archive replacement from silently disabling command tips after the runtime was already prepared.
