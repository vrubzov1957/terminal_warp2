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
    // The Windows release ships an import library named `ghostty-vt.lib` and a static archive
    // named `ghostty-vt-static.lib`; every other target publishes `libghostty-vt.a`.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        println!("cargo:rustc-link-lib=static=ghostty-vt-static");
    } else {
        println!("cargo:rustc-link-lib=static=ghostty-vt");
    }
    // The default release bundles simdutf and therefore has no C++ runtime dependency; the static
    // pkg-config file has an empty `Libs.private` (PACKAGING-LIBGHOSTTY.md). Only a `-fsys=simdutf`
    // build would need `c++` on macOS / `stdc++` on Linux.
}

// CI note (iteration 146, ADR 0039): the repository has no GitHub Actions beyond the manual
// macOS job yet. When CI is introduced, add one job per OS that stages the library through
// `scripts/prepare-libghostty-vt.sh` (or sets `GHOSTTY_VT_LIB_DIR`) and runs
// `cargo test -p nexus-vt-ghostty --features libghostty-vt`. That test executes the shared
// `nexus-vt-engine` conformance corpus against both engines; it is the anti-drift gate.
