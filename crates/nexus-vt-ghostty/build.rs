fn main() {
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_LIB_DIR");
    if std::env::var_os("CARGO_FEATURE_LIBGHOSTTY_VT").is_none() {
        return;
    }
    let directory = std::env::var("GHOSTTY_VT_LIB_DIR").expect(
        "GHOSTTY_VT_LIB_DIR is not set; run through scripts/cargo-nexus.sh with \
         NEXUS_LIBGHOSTTY_VT=1 so the prebuilt library is staged first",
    );
    println!("cargo:rustc-link-search=native={directory}");
    // The Windows release ships an import library (`ghostty-vt.lib`) for `ghostty-vt.dll` plus a
    // static archive. The static archive is windows-gnu and the MSVC linker rejects its
    // compiler_rt object (LNK1143), so Windows links the DLL; every other target publishes
    // `libghostty-vt.a`.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        println!("cargo:rustc-link-lib=dylib=ghostty-vt");
    } else {
        println!("cargo:rustc-link-lib=static=ghostty-vt");
    }
    // The default release bundles simdutf and therefore has no C++ runtime dependency; the static
    // pkg-config file has an empty `Libs.private` (PACKAGING-LIBGHOSTTY.md). Only a `-fsys=simdutf`
    // build would need `c++` on macOS / `stdc++` on Linux.
}

// CI note (iteration 153, ADR 0046): the `vt-ghostty` matrix job in `.github/workflows/ci.yml`
// stages the library through `scripts/prepare-libghostty-vt.sh` (or `GHOSTTY_VT_LIB_DIR`) on macOS,
// Ubuntu and Windows, then runs `cargo test -p nexus-vt-ghostty --features libghostty-vt` and
// builds the app. That test executes the shared `nexus-vt-engine` conformance corpus against both
// engines; it is the anti-drift gate.
