# Iteration 88 — target-Mac native compile / Clippy repair

Date: 2026-08-10

## Input evidence

The authoritative target evidence for this pass is `it87compile.md`, produced on the target Mac from the iteration-87 candidate.

The native run reaches `nexus-ui` and fails before launch with one GPUI type-inference error:

- `workspace.rs`: `on_drop::<TabDragPayload>(cx.listener(...))` leaves the event type generic inside `Context::listener`, so Rust cannot infer the closure's second parameter even though the outer `on_drop` has a turbofish.

The same target run reaches Clippy for the dependency graph and reports four remaining findings in `nexus-context`:

- two `assigning_clones` findings while replacing SSH host/connection labels with `"redacted"`;
- one `assigning_clones` finding when copying the active workspace id into a history search request;
- one `needless_pass_by_value` finding for `ContextLimits` in workspace search.

## Repair

### GPUI typed drop callback

GPUI 0.2.2's typed drop contract dispatches `&T`. The tab drop callback now spells the event parameter as `dragged: &TabDragPayload`. This keeps the native GPUI drag/drop architecture introduced in iteration 85 and fixes the inference boundary instead of reverting to a manual mouse state machine.

The matching `on_drag_move::<TabDragPayload>` listener already uses `&DragMoveEvent<TabDragPayload>` explicitly and is retained.

A repository-wide dependency-free audit now rejects untyped nested generic `on_drop::<T>(cx.listener(...))` / `on_drag_move::<T>(cx.listener(...))` patterns of the same form.

### `nexus-context` ownership cleanup

- `"redacted".clone_into(host_id)` / `clone_into(connection_id)` reuse the existing `String` allocations.
- `history_request.project_workspace_id.clone_from(&active.workspace_id)` replaces assignment from a clone.
- `ContextLimits` is now `Copy`. Its fields (`usize`, `usize`, `Duration`) are all small copy types, so retaining the by-value API is explicit and cheap rather than changing all callers to borrow a tiny policy snapshot.
- The adjacent display-root redaction path now borrows `display_root` through `as_deref()` while building the derived cwd instead of cloning the temporary `PathBuf`. This was not a target error, but it removes an unnecessary allocation in the same ownership-sensitive block.

## What was deliberately not changed

- No workspace Clippy lint was disabled. `clippy::all` and `clippy::pedantic` remain enabled.
- No Cactus/LLM request behavior, prompt contract, AI credential storage, SSH protocol semantics, terminal projection behavior or project-workspace behavior changed.
- Tab DnD remains GPUI-native (`on_drag`, `on_drag_move`, `drag_over`, `on_drop`).
- Transitive future-Rust warnings for `block 0.1.6` and `proc-macro-error2 2.0.1` remain separate dependency debt.

## Validation on the packaging host

The packaging environment still has no Rust/Cargo/Clippy/rustfmt or macOS GPUI runtime. Therefore source-level validators can prove the exact reported spellings are gone and repository contracts remain intact, but only the target Mac can prove the complete native graph after these blockers are removed.

Required target sequence:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
just run-ai-trace
```

Because the previous Clippy invocation stopped before `nexus-ui` and every downstream target were guaranteed lint-clean, another full run may expose a later layer. Such a later diagnostic is not evidence that the current supplied inventory was skipped; it is exactly why promotion remains gated on the complete native matrix.

## Proactive nexus-ui Clippy pass

The target Clippy process stopped in `nexus-context`, so `nexus-ui` was not yet demonstrated lint-clean by that run. We therefore normalized high-confidence instances of the same Rust 1.97 pedantic classes before the next native cycle: assignment clones now reuse destination allocations via `clone_from`/`clone_into`, and non-default `map(...).unwrap_or(_else)` fallbacks use `map_or`/`map_or_else`. No workspace-wide Clippy allowance was added.
