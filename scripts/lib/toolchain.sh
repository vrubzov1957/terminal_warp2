# Put the Rust toolchain on PATH when the process that started us did not have it.
#
# Source it before running any Rust tool from a script:
#
#     . "$(dirname -- "$0")/lib/toolchain.sh"
#
# rustup installs into `$CARGO_HOME/bin` (default `$HOME/.cargo/bin`) and registers that
# directory on the **user** PATH — but a `just` started by an editor, a task runner or a shell
# that predates the install still carries the older PATH. The symptom is
# `[nexus-semantic-input] cargo: command not found` on a host where `cargo --version` works in a
# fresh terminal, and it shows up first on Windows because that is where the toolchain is
# installed after the shell is already running. Every repository script and every `just` recipe
# therefore comes through this file, so the fix lives in one place; on a host that already
# resolves cargo it does nothing.

# A Windows-style `C:\Users\me\.cargo` has to be rewritten as `/c/Users/me/.cargo` before it can
# be spliced into the POSIX PATH this shell is using (and before it can be globbed by the shader
# compiler discovery below).
nexus_win_path_to_posix() {
    printf '%s\n' "$1" | sed -e 's|\\|/|g' -e 's|^\([A-Za-z]\):|/\1|'
}

if [ -z "${NEXUS_TOOLCHAIN_SH:-}" ]; then
    NEXUS_TOOLCHAIN_SH=1

    if ! command -v cargo >/dev/null 2>&1; then
        nexus_cargo_dirs=""
        if [ -n "${CARGO_HOME:-}" ]; then
            case "$CARGO_HOME" in
                [A-Za-z]:*) nexus_cargo_dirs="$nexus_cargo_dirs $(nexus_win_path_to_posix "$CARGO_HOME")/bin" ;;
                *) nexus_cargo_dirs="$nexus_cargo_dirs $CARGO_HOME/bin" ;;
            esac
        fi
        if [ -n "${HOME:-}" ]; then
            nexus_cargo_dirs="$nexus_cargo_dirs $HOME/.cargo/bin"
        fi
        if [ -n "${USERPROFILE:-}" ]; then
            nexus_cargo_dirs="$nexus_cargo_dirs $(nexus_win_path_to_posix "$USERPROFILE")/.cargo/bin"
        fi

        for nexus_dir in $nexus_cargo_dirs; do
            if [ -d "$nexus_dir" ]; then
                PATH="$nexus_dir:$PATH"
                break
            fi
        done
        export PATH

        unset nexus_dir nexus_cargo_dirs
    fi
fi

# Fail with the actual remedy instead of `cargo: command not found`, for scripts that cannot
# continue without the toolchain.
# Python on Windows defaults to the locale codepage (e.g. cp1252) for text I/O, which turns the
# repository's UTF-8 sources into mojibake inside the static/iteration validators. Forcing UTF-8
# mode makes them read exactly the bytes they read on macOS. This is a no-op on other platforms,
# where the locale is already UTF-8.
case "$(uname -s 2>/dev/null || echo unknown)" in
    MINGW* | MSYS* | CYGWIN*) export PYTHONUTF8="${PYTHONUTF8:-1}" ;;
esac

nexus_require_cargo() {
    if ! command -v cargo >/dev/null 2>&1; then
        echo "cargo: not found on PATH" >&2
        echo "install it with rustup (https://rustup.rs) and make sure its bin directory is on PATH:" >&2
        echo "  ${CARGO_HOME:-\$HOME/.cargo}/bin" >&2
        exit 127
    fi
}

# Rewrite a POSIX `/d/...` path as `D:/...` so a native Windows cargo can open it.
#
# Under Git Bash a path argument such as `--config /d/x/y.toml` is rewritten by MSYS before
# `cargo.exe` sees it, but a path written *inside* a generated file is not: cargo reads
# `/d/x/y.toml` as drive-relative and reports `D:\d\x\y.toml` (`os error 3`). Anything this
# repository hands to cargo as file content — the generated `--config` values below — therefore
# goes through here first. On macOS and Linux the path is already what cargo wants and is
# returned unchanged.
nexus_native_path() {
    case "$(uname -s 2>/dev/null || echo unknown)" in
        MINGW* | MSYS* | CYGWIN*)
            case "$1" in
                /[A-Za-z]/*)
                    _nexus_rest="${1#/}"
                    _nexus_drive="$(printf '%s' "${_nexus_rest%%/*}" | tr '[:lower:]' '[:upper:]')"
                    printf '%s\n' "$_nexus_drive:/${_nexus_rest#*/}"
                    unset _nexus_rest _nexus_drive
                    ;;
                *) printf '%s\n' "$1" ;;
            esac
            ;;
        *) printf '%s\n' "$1" ;;
    esac
}

# Convert a POSIX path this shell can see into the native `C:\...` form a Windows API expects.
# Returns the input unchanged off Windows.
nexus_posix_to_native() {
    case "$(uname -s 2>/dev/null || echo unknown)" in
        MINGW* | MSYS* | CYGWIN*)
            if command -v cygpath >/dev/null 2>&1; then
                cygpath -w "$1"
            else
                nexus_native_path "$1"
            fi
            ;;
        *) printf '%s\n' "$1" ;;
    esac
}

# GPUI's Windows build script compiles its HLSL shaders with the DirectX `fxc.exe`, but only
# under `#[cfg(not(debug_assertions))]` — so `cargo check`/`clippy`/`test` never need it while
# every *release* build does. GPUI probes only `GPUI_FXC_PATH`, `where.exe fxc.exe` and one
# hardcoded SDK (10.0.26100.0), so a machine carrying any other Windows SDK build panics with
# "Failed to find fxc.exe" even though the compiler is installed. Locate it here instead.
#
# No-op off Windows and when `GPUI_FXC_PATH` already points at a real file, so the macOS branch
# and an explicitly configured toolchain are untouched.
nexus_export_shader_compiler() {
    case "$(uname -s 2>/dev/null || echo unknown)" in
        MINGW* | MSYS* | CYGWIN*) ;;
        *) return 0 ;;
    esac

    if [ -n "${GPUI_FXC_PATH:-}" ] && [ -f "$GPUI_FXC_PATH" ]; then
        return 0
    fi

    # 1. An explicit, already-configured location always wins.
    if [ -n "${GPUI_FXC_PATH:-}" ] && [ -f "$(nexus_posix_to_native "$GPUI_FXC_PATH")" ]; then
        return 0
    fi

    # 2. Whatever `where.exe` finds on PATH.
    if command -v where.exe >/dev/null 2>&1; then
        _nexus_fxc="$(where.exe fxc.exe 2>/dev/null | head -1 || true)"
        if [ -n "$_nexus_fxc" ]; then
            GPUI_FXC_PATH="$_nexus_fxc"
            export GPUI_FXC_PATH
            unset _nexus_fxc
            return 0
        fi
    fi

    # 3. Newest installed Windows SDK. GPUI's own probe covers exactly one SDK version, so this
    #    is what makes an ordinary machine work. `ProgramFiles(x86)` cannot be written in POSIX
    #    parameter expansion, so read it through `printenv`.
    for _nexus_root in \
        "$(nexus_win_path_to_posix "$(printenv 'ProgramFiles(x86)' 2>/dev/null || true)")" \
        "$(nexus_win_path_to_posix "${ProgramFiles:-}")"; do
        case "$_nexus_root" in
            /[A-Za-z]/*) ;;
            *) continue ;;
        esac
        _nexus_found=""
        for _nexus_candidate in "$_nexus_root"/Windows\ Kits/10/bin/*/x64/fxc.exe; do
            [ -f "$_nexus_candidate" ] && _nexus_found="$_nexus_candidate"
        done
        if [ -n "$_nexus_found" ]; then
            GPUI_FXC_PATH="$(nexus_posix_to_native "$_nexus_found")"
            export GPUI_FXC_PATH
            unset _nexus_found _nexus_root _nexus_candidate
            return 0
        fi
    done
    unset _nexus_root _nexus_found _nexus_candidate
}
