# Working document: iteration 152 — SSH/project splits, restore proof and harness automation

> **Document status: DRAFT.**
> Drafted on 2026-12-07, right after iteration 148 (`76c1e76`), before 149–151 were executed.
> This plan depends on the split model as it exists after 147 (and on any leaf changes that
> 149–151 may introduce), so re-read the baseline before starting. File paths, schema details and
> action names must be re-checked in the tree.
> Input: 147/148 reports (local-only split limitation, restore notes), ADR 0040 (split tree and
> persistence v3), `tmp/rec145-3.md` (pane/tab interaction states), and the 149–151 drafts.

## 1. Objective

Close the feature-parity and reliability gaps left by the split/palette iterations:

1. SSH and project-workspace tabs can own splits, each leaf with its own session/reconnect state;
2. the persisted split tree restores through a real relaunch, not only a unit round-trip;
3. the visual harness can prove focus-dependent behaviour (tab title follows the active pane) and
   multi-leaf restore automatically;
4. the close guard, memory pressure and session teardown stay correct with N leaves.

## 2. Draft rules

- Revalidate before coding: `SplitNode::Leaf` contents, the local-only guards, topology schema
  version and the restore path.
- Do not start this iteration before the 149 timeline is stable: an SSH split multiplies the number
  of panes and any per-pane timeline cost by N.
- Prefer deleting the local-only guard over adding a parallel SSH split implementation.

## 3. Baseline facts (as of 148 — revalidate later)

| Area | State at 148 | Consequence |
|---|---|---|
| Split leaf | `SplitNode::Leaf { pane_id, pane: Entity<PaneView> }` | No per-leaf host/project metadata; all split semantics are tab-level |
| Local-only guard | Split/duplicate on SSH or project tabs returns “Splits are available for local tabs in this release.” | Remove once leaves carry metadata |
| Tab metadata | `Tab { ssh_host_id, ssh_title, project_workspace_id, … }` | Reconnect, prompt and startup steps assume one session per tab |
| Persistence | `TOPOLOGY_SCHEMA_VERSION = 3`; `PersistedTabState { panes, split, focused_pane }` | Panes persist, but host/project binding is still tab-level; migration needs a new version |
| Close guard | `Tab::requires_close_confirmation` walks leaves; `terminate_all_sessions` visits all leaves | Must stay correct when leaves have different kinds |
| Tab title | Resolved from `tab.active_pane()` via `focused_pane_tab_title` | With SSH leaves, the label must keep the host fallback |
| Harness | `--action` dispatches `COMMANDS`; `focus-pane-*` actions exist; no relaunch/second-run mode | Restore and title-follow checks are manual today |
| Visual evidence | 148 verified title-follow on the real window via two screenshots | Automate it |

## 4. Decisions (tentative)

### 4.1 Leaf kind replaces tab-level keying

Introduce an explicit leaf descriptor, for example:

```text
enum PaneKindState {
    Local { cwd },
    Ssh { host_id, title, reconnect: ReconnectPolicy },
    ProjectWorkspace { workspace_id, plan_step },
}
```

`SplitNode::Leaf` carries it (or `PaneView` owns it and the tree stores the id). `Tab` keeps only
presentation metadata (color, pinned, active pane). Split/duplicate/close operate on the leaf kind.

### 4.2 One session per leaf, one reconnect policy per leaf

- SSH: each leaf owns its connection/session; reconnect applies to that leaf only; auth prompts are
  attributed to the leaf.
- Project workspace: each leaf owns its startup step sequence and environment; tab-level “open
  workspace” becomes “open a leaf in the current tab”.
- The close guard aggregates leaves; a running remote command still blocks tab close with a clear
  message naming the pane.

### 4.3 Persistence schema 4

- `PersistedPaneState` gains a kind binding (host id + resumable metadata, workspace id + step);
- `PersistedSplitNode` stays structurally the same;
- reader accepts ≤4, writer normalises to 4, v3 files restore as today (single local leaf);
- SSH secrets are **never** written to topology; restore re-uses the credential store/reconnect
  flow and asks for auth when required.

### 4.4 Restore is proven by relaunch, not by unit tests

Add a harness mode that:

1. launches with an isolated HOME, creates tabs/splits/drafts, writes topology;
2. terminates the process;
3. relaunches with the same HOME, screenshots and asserts the tree, focus and drafts;
4. dumps a manifest section describing tab count, leaf count, focused pane and kinds.

### 4.5 Focus-dependent assertions become automatic

Use the existing `focus-pane-left/right/up/down` commands to prove:

- the tab label changes when focus moves to a leaf with a different command/cwd;
- the pane header, git badge and running/interrupt affordance follow focus;
- the close button target and close guard follow the focused leaf.

## 5. Staged plan (draft)

### Stage 0 — Revalidate and simplify

- Check whether 149–151 already changed `SplitNode` or `PaneView` ownership.
- Delete stale tab-level assumptions in split/duplicate/reconnect paths before adding metadata.
- Inventory all `ssh_host_id`/`project_workspace_id` reads that must become leaf-level.

### Stage 1 — Leaf metadata and local parity

- Add the leaf kind; migrate local panes first (no behaviour change).
- Update split, duplicate, close, focus, persistence reads and the close guard to use leaf metadata.
- Unit tests: split an SSH leaf, close one of two leaves, duplicate a project leaf.

### Stage 2 — SSH splits

- One session per SSH leaf with independent reconnect and auth prompt routing.
- Tab title: focused leaf’s non-`ssh` running command, else host label, else “SSH session”.
- Transfers/side panel: scope to the focused leaf or tab; decide and document (recommend: tab-level
  transfer list filtered by host).

### Stage 3 — Project-workspace splits

- Per-leaf startup steps, environment and cwd; tab-level run controls operate on the focused leaf.
- Prevent duplicate workspace definitions from racing on the same session.

### Stage 4 — Schema 4 and restore

- Implement the versioned migration with tests for v2/v3→v4.
- Ensure a corrupt/partial leaf falls back to the tab’s single pane without data loss.
- Add the relaunch harness mode and manifest assertions.

### Stage 5 — Automation and reliability

- Add the focus/title manifest assertion (split → focus left/right → capture label).
- Add close-guard tests with mixed leaf kinds; memory-pressure test with 4 SSH leaves.
- Run the full gate matrix and the 149/150/151 visual sets on a four-pane SSH/project layout.

## 6. Acceptance checklist (draft)

- [ ] Local, SSH and project tabs all support split right/down, duplicate, maximize and close.
- [ ] Each SSH leaf reconnects independently; auth prompts name the correct pane.
- [ ] Closing a tab with a running remote command still asks, naming the pane.
- [ ] Topology schema 4 round-trips leaf kinds; v3 files restore as before.
- [ ] Relaunch harness proves tabs, leaves, focus and drafts survive a restart.
- [ ] Tab label follows the focused leaf in an automated manifest assertion.
- [ ] Four SSH leaves at once keep the 149 timeline and 148 chrome correct.
- [ ] Gates and static validation pass; docs updated.

## 7. Risks

| Risk | Why it matters | Handling |
|---|---|---|
| Leaf metadata touches many tab-level reads | A missed read silently uses the wrong host/project | Compile-driven migration; one accessor per concept; tests per aggregate |
| SSH secrets in topology | Persisting a password/token is a security bug | Never store secrets; restore through credential store/reconnect |
| Reconnect storms | N leaves reconnecting at once can thrash | Per-leaf policy, backoff, visible status per pane |
| Schema migration | Losing restored tabs is user-visible data loss | Versioned reader, fallback to single leaf, round-trip tests |
| Harness relaunch | A GUI process + isolated HOME needs clean teardown | Add a controlled quit path; assert no orphan PTYs |
| Scope | SSH/project splits can grow into a networking rewrite | Keep the session core; only leaf ownership changes |

## 8. Verification plan (draft)

```bash
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

scripts/cargo-nexus.sh fmt --all
scripts/cargo-nexus.sh clippy --workspace --all-targets -- -D warnings
scripts/cargo-nexus.sh test --workspace
python3 scripts/static-validate.py

# split parity (after the actions exist)
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-152-ssh-split \
  --action open-hosts --action split-right --screenshot split=9 --wait 4

# restore proof (harness mode to be added)
NEXUS_VISUAL_TEST_SKIP_BUILD=1 scripts/visual-test.sh --out /tmp/nexus-visual-152-restore \
  --action split-right --action new-tab --relaunch --screenshot restored=10 --wait 4
```

## 9. Replan triggers

- 149/150 rework pane ownership or the paint path → re-baseline before Stage 1.
- SSH reconnect semantics prove to be tab-scoped in the session core → either scope them per leaf
  in `nexus-session` first, or keep SSH split out and ship project splits only.
- Harness relaunch needs a product “quit gracefully” path → add it as a small prerequisite.
- Schema 4 exceeds the iteration → split migration into its own iteration; do not ship a
  half-migrated writer.

## 10. Report / ADR needs (draft)

- ADR 0045 (number to confirm): leaf metadata, SSH/project split semantics, schema 4 and secret
  policy.
- Iteration 152 report: parity matrix (local/SSH/project × split/duplicate/close/restore), harness
  evidence, schema migration tests.
- CHANGELOG: SSH/project splits, leaf-level reconnect, restore proof, focus assertions.

## 11. Where these drafts go next

The roadmap after 152 is intentionally empty here. Candidates already recorded elsewhere:
Milestone A2 (custom `Element` canvas / sub-pixel scroll) if 149 measures a need, Ghostty default
flip after 150 has run in the field, and further Rex motion polish. Each of those gets its own
working document written **after** the preceding iteration reports exist, not before.
