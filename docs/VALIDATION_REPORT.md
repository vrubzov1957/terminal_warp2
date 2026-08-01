# Validation report

## Environment limitation

The source package was prepared in a Linux container that did not contain `cargo`, `rustc`, `rustup`, zsh or a macOS graphics/runtime environment. It is not technically possible in that environment to claim a successful Rust build, GPUI launch, macOS PTY integration, IME verification or performance measurement.

## Completed static checks

The packaging procedure performs and records:

- source-tree and local path-dependency checks;
- TOML parsing for workspace, crates, config and themes;
- XML/plist parsing;
- Bash syntax checks for Bash-compatible scripts;
- Python byte-compilation;
- shell integration marker and asset presence checks;
- Rust lexical delimiter/string/comment scan;
- checks for unfinished implementation macros;
- generated-file SHA-256 manifest;
- `git diff --check` on the baseline-to-current patch;
- ZIP integrity test.

## Mandatory macOS release gate

Run on Apple Silicon macOS 14+:

```bash
./scripts/bootstrap-macos.sh
./scripts/check.sh
python3 scripts/static-validate.py
cargo run -p nexus-app
```

Then execute `docs/COMPATIBILITY.md`, including:

- zsh, Bash, Oh My Zsh, Starship and Powerlevel10k prompt lifecycle;
- Vim/Neovim, tmux, less, fzf, htop/btop, lazygit, SSH, Python/Node REPL and sudo;
- UTF-8, emoji, combining marks, multiline, heredoc, undo/redo and macOS IME;
- large output, progress rewrite, resize storms, shell kill, disk-full/read-only history and slow filesystem;
- 10,000 prompt cycles, 10,000 overlay cycles and 24-hour soak;
- Instruments input, frame, startup, CPU and memory budgets.

A production release must not be tagged until these gates pass without P0/P1 terminal defects.

## Iteration 6 validation (2026-07-30)

The following checks were executed against the iteration 6 source candidate in the available Linux container:

| Check | Result | Notes |
|---|---|---|
| `TERM=xterm python3 scripts/static-validate.py` | passed | Source tree, TOML/plist, local dependencies, generated assets, Rust lexical structure and unfinished-macro scan passed. |
| Bash syntax for `scripts/*.sh` | passed | `bash -n` reported no errors. |
| Bash integration syntax | passed | `bash -n assets/shell-integration/nexus-bash-integration.bash` reported no errors. |
| Python source compilation | passed | All repository Python sources compiled from source text without writing cache files. |
| TOML and plist parsing | passed | Workspace/config/theme TOML and macOS plist parsed successfully. |
| Baseline-to-candidate whitespace scan | passed | No trailing whitespace, space-before-tab or malformed EOF additions remain. |
| `cargo fmt --all -- --check` | not run | `cargo` is not installed in the validation container. |
| `cargo check --workspace --all-features` | not run | `cargo` is not installed in the validation container. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not run | `cargo` is not installed in the validation container. |
| `cargo test --workspace --all-features` | not run | `cargo` is not installed in the validation container. |
| `just qa` | not run | `just` is not installed in the validation container. |
| zsh integration syntax/runtime | not run | `zsh` is not installed in the validation container. |
| GPUI/macOS runtime verification | not run | The container is Linux and has no macOS windowing, PTY or IME runtime. |

An attempt to bootstrap Rust with rustup failed before download because DNS resolution for `sh.rustup.rs` was unavailable. Therefore the candidate must still pass the mandatory macOS gate before promotion to a release branch or to the persistent `current` tree.

## Iteration 7 validation (2026-07-30)

The iteration 7 candidate is validated in the same Linux packaging environment. Static checks can validate source/package consistency but cannot prove Rust type correctness or macOS window/input behavior.

| Check | Result | Notes |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Repository structure, local path dependencies, TOML/plist data, required assets, Rust lexical structure and unfinished-macro scan passed. |
| Bash syntax for `scripts/*.sh` | passed | `bash -n` reported no errors. |
| Bash integration syntax | passed | `bash -n assets/shell-integration/nexus-bash-integration.bash` reported no errors. |
| Python source compilation | passed | Repository Python sources compiled from source text without cache output. |
| TOML and plist parsing | passed | All repository TOML files and macOS plist files parsed successfully. |
| Source whitespace/EOF scan | passed | No trailing whitespace, space-before-tab or missing final newline was detected in text sources. |
| Iteration-specific source assertions | passed | Window bounds, AutoGrow composer, Ctrl+R main-input routing, effective-CWD fallback, viewport menu clamp and zsh `ZDOTDIR` restoration are present. |
| `cargo fmt --all -- --check` | not run | `cargo`/`rustfmt` are unavailable. |
| `cargo check --workspace --all-features` | not run | `cargo`/`rustc` are unavailable. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not run | Rust toolchain is unavailable. |
| `cargo test --workspace --all-features` | not run | Rust toolchain is unavailable. |
| `just qa` | not run | `just` is unavailable. |
| zsh wrapper syntax/runtime | not run | `zsh` is unavailable. The generated source ordering is covered by a Rust unit test that must run on the target toolchain. |
| GPUI/AppKit runtime | not run | Linux cannot validate macOS native traffic lights, resize hit-testing, fullscreen titlebar, IME or pointer coordinates. |

The candidate must not replace the persistent `current` tree until the native macOS gate succeeds.

## Iteration 8 validation (2026-07-30)

The iteration 8 candidate was prepared in the same Linux packaging environment. Source-level checks can establish package consistency but cannot prove Rust API compatibility or macOS input/window behavior.

| Check | Result | Notes |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | Repository structure, path dependencies, TOML/plist data, required assets, Rust lexical structure and unfinished-macro scan passed. |
| `bash -n scripts/*.sh` | passed | Bash-compatible scripts reported no syntax errors. |
| `bash -n assets/shell-integration/nexus-bash-integration.bash` | passed | Bash integration reported no syntax errors. |
| Iteration-specific source assertions | passed | Capture routing, precise Enter recovery, one composer metric, inverted history rows, cached Git labels, memory-backed ghost fallback, pointer-side menu placement and fullscreen recovery are present. |
| Rust unit tests added | not run | Boundary-routing and Enter-recovery tests are in source, but `cargo`/`rustc` are unavailable. |
| `cargo fmt --all -- --check` | not run | `cargo`/`rustfmt` are unavailable. |
| `cargo check --workspace --all-features` | not run | Rust toolchain is unavailable. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not run | Rust toolchain is unavailable. |
| `cargo test --workspace --all-features` | not run | Rust toolchain is unavailable. |
| `just qa` | not run | `just` is unavailable. |
| zsh syntax/runtime | not run | `zsh` is unavailable. |
| GPUI/AppKit runtime | not run | Linux cannot validate macOS traffic lights, fullscreen reveal, IME, pointer coordinates or actual text layout. |

The candidate must not replace the persistent `current` tree until native checks pass.

## Iteration 23 validation (2026-08-01)

| Check | Result | Notes |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | TOML/plist/local dependencies, Rust lexical structure, iteration 17–23 contracts, required assets and shell syntax passed. |
| `python3 scripts/git-review-stress-fixture.py /tmp/nexus-git-review-stress --force` | passed | Fixture produced exactly `2000 additions / 400 deletions` and a 2,408-line unified patch. |
| Git Review source architecture audit | passed | Deep snapshot/file clones and 5,000-row retained rendering were removed; `Arc<GitReviewSnapshot>`, compact row indices and GPUI `uniform_list` are present. |
| Empty-command diagnostic audit | passed | Submission and empty-editor paths clear decorations, ghost suggestions and Input diagnostics; whitespace-only validation returns no decorations. |
| Mascot geometry audit | passed | Fixed 66 px control and 52 px face slots; variable state label is absent; idle frame hold is 8 ticks. |
| Running-composer audit | passed | Local inline execution retains normal composer chrome and badges with a non-focusable running surface. |
| `cargo fmt --all -- --check` | not run | `cargo`/`rustfmt` are unavailable in the container. |
| `cargo check --workspace --all-targets --all-features` | not run | Rust toolchain is unavailable. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not run | Rust toolchain is unavailable. |
| `cargo test --workspace --all-features` | not run | Rust toolchain is unavailable. |
| Release-build Instruments/FPS | not run | Requires Apple Silicon macOS and the GPUI/AppKit runtime. |

The candidate must not be promoted to the persistent `current` tree until the Cargo gates and the
large-diff macOS manual/performance checklist pass.

## Iteration 24 validation (2026-08-01)

| Check | Result | Notes |
|---|---|---|
| `python3 scripts/static-validate.py` | passed | 205 files; iteration 17–24 contracts, TOML/plist, local dependencies, lexical Rust structure, required assets and shell syntax passed. |
| `python3 scripts/git-review-stress-fixture.py --force /tmp/nexus-git-review-iteration24-fixture` | passed | Produced exact `2000 additions / 400 deletions` and a 2,408-line patch. |
| `git diff --no-index --check` | passed | No whitespace errors were emitted for the iteration delta. |
| TOML parse | passed | All repository TOML files parsed successfully, including the new terminal setting. |
| Secret pattern scan | passed | No common API-key or private-key material was found outside excluded specifications/docs. |
| `cargo fmt --all -- --check` | not run | `cargo`/`rustfmt` are unavailable in the packaging environment. |
| `cargo check --workspace --all-targets --all-features` | not run | Rust toolchain is unavailable. |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | not run | Rust toolchain is unavailable. |
| `cargo test --workspace --all-features` | not run | Rust toolchain is unavailable. |
| macOS Git scrolling / PTY controls / 5-second startup reproduction | not run | Requires the AppKit/Metal/GPUI runtime on the target Mac. |

The candidate remains unpromoted until Cargo gates and the manual macOS checklist pass.
