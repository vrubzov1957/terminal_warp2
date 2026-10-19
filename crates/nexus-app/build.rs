//! Compiles the application icon into the PE image on Windows.
//!
//! GPUI's Windows backend loads the window-class icon from resource **ID 1** of the
//! executable (`load_icon` → `LoadImageW(module, MAKEINTRESOURCE(1))`) and falls back to a
//! null handle on failure, which makes Windows paint the generic icon in the taskbar and
//! Alt-Tab. This build script assembles a multi-size `.ico` from the tracked PNG sources
//! (PNG-compressed icon entries are valid since Vista — no image codecs needed), writes a
//! one-line `.rc`, compiles it with the Windows SDK `rc.exe`, and hands the `.res` to the
//! linker. No build-dependencies are introduced.
//!
//! Every failure degrades to a `cargo:warning` instead of a build error: a machine without
//! a Windows SDK must still be able to compile Nexus (it just gets the generic icon).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Icon sizes tracked under `assets/icons/` that belong in the resource (≤ 256 px; the ICO
/// directory cannot address larger images).
const ICON_SIZES: &[u32] = &[16, 32, 64, 128, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if !target_is_windows() {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("out dir"));
    let icons_dir = manifest_dir.join("../../assets/icons");

    let mut pngs = Vec::new();
    for size in ICON_SIZES {
        let path = icons_dir.join(format!("nexus-terminal-{size}.png"));
        println!("cargo:rerun-if-changed={}", path.display());
        if path.is_file() {
            pngs.push((*size, path));
        }
    }
    if pngs.is_empty() {
        println!(
            "cargo:warning=no assets/icons/nexus-terminal-*.png found; skipping icon resource"
        );
        return;
    }

    let ico_path = out_dir.join("nexus-terminal.ico");
    if let Err(error) = write_png_ico(&pngs, &ico_path) {
        println!(
            "cargo:warning=could not assemble the icon file ({error}); skipping icon resource"
        );
        return;
    }

    // RC string literals take backslashes literally, so a Windows path needs doubling.
    let rc_path = out_dir.join("nexus-app.rc");
    let rc_line = format!(
        "1 ICON \"{}\"",
        ico_path.display().to_string().replace('\\', "\\\\")
    );
    if let Err(error) = fs::write(&rc_path, rc_line) {
        println!("cargo:warning=could not write the .rc file ({error}); skipping icon resource");
        return;
    }

    let Some(rc_exe) = find_rc_executable() else {
        println!(
            "cargo:warning=rc.exe not found (install the Windows SDK); \
             the built exe will show the generic taskbar icon"
        );
        return;
    };

    let res_path = out_dir.join("nexus-app.res");
    let output = Command::new(&rc_exe)
        .arg("/nologo")
        .arg(format!("/fo{}", res_path.display()))
        .arg(&rc_path)
        .output();
    match output {
        Ok(output) if output.status.success() => {
            // link.exe consumes `.res` files as ordinary inputs, embedding the resource
            // table the loader (and gpui's LoadImageW) reads afterwards.
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(output) => {
            println!(
                "cargo:warning=rc.exe failed ({}); skipping icon resource: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Err(error) => {
            println!("cargo:warning=could not run rc.exe ({error}); skipping icon resource");
        }
    }
}

/// Assemble an `.ico` whose entries carry the PNG files verbatim. Windows Vista and later
/// accept PNG-compressed icon entries, so no BMP/DIB re-encoding is required.
fn write_png_ico(pngs: &[(u32, PathBuf)], target: &Path) -> std::io::Result<()> {
    // The ICO directory addresses at most 65535 images and 4 GiB of payload, and this script only
    // ever feeds it the handful of tracked sizes; assert that instead of truncating silently.
    let count = u16::try_from(pngs.len()).expect("icon count fits in u16");
    let mut out = Vec::new();
    // ICONDIR: reserved, type (1 = icon), image count.
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    let header_size = 6 + 16 * pngs.len();
    let mut offset = u32::try_from(header_size).expect("icon directory offset fits in u32");
    let mut payloads = Vec::new();
    for (size, path) in pngs {
        let bytes = fs::read(path)?;
        // 256 is spelled `0` in an ICONDIRENTRY: the field is one byte and cannot hold 256.
        let dimension = u8::try_from(*size).unwrap_or(0);
        let length = u32::try_from(bytes.len()).expect("icon payload fits in u32");
        // ICONDIRENTRY.
        out.push(dimension);
        out.push(dimension);
        out.push(0); // palette colors
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&length.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += length;
        payloads.push(bytes);
    }
    for payload in payloads {
        out.extend_from_slice(&payload);
    }
    fs::write(target, out)
}

/// Whether the artifact being built is a Windows PE image.
///
/// `cfg(windows)` is a *target family* cfg, not a plain key: cargo exports it as an empty
/// `CARGO_CFG_WINDOWS` variable plus `CARGO_CFG_TARGET_FAMILY=windows`. Comparing that empty
/// variable against `"windows"` is therefore always false, which silently disabled this whole
/// script and left the shipped executable with no icon resource at all. The target OS (or the
/// triple, for a fresh toolchain that renames the variable) is the reliable signal.
fn target_is_windows() -> bool {
    env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os.eq_ignore_ascii_case("windows"))
        || env::var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|family| {
            family
                .split(',')
                .any(|value| value.eq_ignore_ascii_case("windows"))
        })
        || env::var("TARGET").is_ok_and(|target| target.contains("windows"))
}

/// Locate `rc.exe`: the SDK the build environment advertises first, then the newest
/// installed Windows 10/11 SDK, then whatever `rc` resolves to on `PATH`.
fn find_rc_executable() -> Option<PathBuf> {
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        // `x64` covers x86_64 and every architecture the SDK has no dedicated directory for.
        _ => "x64",
    };

    if let (Ok(sdk_dir), Ok(sdk_version)) =
        (env::var("WindowsSdkDir"), env::var("WindowsSDKVersion"))
    {
        let base = PathBuf::from(sdk_dir);
        for candidate in [
            base.join(format!(
                "bin/{}/{arch}/rc.exe",
                sdk_version.trim_end_matches('\\')
            )),
            base.join(format!("bin/{arch}/rc.exe")),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    for kits_root in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        let root = PathBuf::from(kits_root);
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        // Highest version first: versioned directories sort lexicographically for the
        // `10.0.xxxxx.0` scheme in practice; fall back to plain mtime ordering.
        let mut versions: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        versions.sort();
        versions.reverse();
        for version_dir in versions {
            for candidate in [
                version_dir.join(format!("{arch}/rc.exe")),
                version_dir.join("rc.exe"),
            ] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        let legacy = root.join(format!("{arch}/rc.exe"));
        if legacy.is_file() {
            return Some(legacy);
        }
    }

    let on_path = Command::new("rc")
        .arg("--version")
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    drop(on_path);
    which_rc_on_path()
}

fn which_rc_on_path() -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        for name in ["rc.exe", "rc"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
