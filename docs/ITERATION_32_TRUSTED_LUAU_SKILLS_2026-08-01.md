# Iteration 32 — Historical Luau foundation

Iteration 32 introduced package discovery, Luau VM creation, the `/` picker and initial dogfood packages. Its Rust-owned media command profiles were an experimental implementation and are superseded by iteration 33.

The current authoritative design is documented in:

- `ITERATION_33_GENERIC_LUAU_PERMISSION_RUNTIME_2026-08-02.md`;
- `SKILLS_MINI_APPS_QUICKSTART.md`.

Do not build new packages against iteration-32 profile IDs. Current packages declare executable names, compatibility probes, effects and help in `skill.toml`, keep argv/business logic in Lua, and rely on generic Rust permission enforcement.
