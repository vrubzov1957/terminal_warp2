# Bundled Hack font slot

Iteration 113 reserves these four files for the official Hack v3.003 TTF release:

- `Hack-Regular.ttf`
- `Hack-Bold.ttf`
- `Hack-Italic.ttf`
- `Hack-BoldItalic.ttf`

The packaging environment could not reach the GitHub release asset, so the files in this artifact are intentionally zero-byte placeholders. Replace them with the four TTF files from the official `source-foundry/Hack` v3.003 release before distribution. Nexus only attempts to register embedded Hack when every required face is non-empty; otherwise it uses an installed system Hack family when present and falls back to Menlo for an uncustomized configuration.

Upstream: https://github.com/source-foundry/Hack
Release: https://github.com/source-foundry/Hack/releases/tag/v3.003
