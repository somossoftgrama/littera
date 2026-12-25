//! Linker flags that only make sense for the final binary.
//!
//! They are emitted from a build script instead of RUSTFLAGS because RUSTFLAGS
//! would also apply to proc-macro shared objects and to test binaries.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "linux" {
        // Non-PIE: the linker resolves every relative relocation at link time,
        // which removes ~350 KB of .rela.dyn. The binary loads at a fixed base.
        println!("cargo:rustc-link-arg=-no-pie");
        // Fold identical functions and pack segments tighter.
        println!("cargo:rustc-link-arg=-Wl,--icf=all");
        println!("cargo:rustc-link-arg=-Wl,-z,noseparate-code");
        println!("cargo:rustc-link-arg=-Wl,--build-id=none");
        println!("cargo:rustc-link-arg=-Wl,-O2");
    }

    embed_windows_icon();
}

#[cfg(windows)]
fn embed_windows_icon() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    let mut res = winres::WindowsResource::new();
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let icon = std::path::Path::new(&manifest_dir).join("../../assets/icon.ico");
    if icon.exists() {
        if let Some(path_str) = icon.to_str() {
            res.set_icon(path_str);
        }
    }
    res.set("ProductName", "littera");
    res.set("FileDescription", "littera terminal emulator");
    if let Err(e) = res.compile() {
        eprintln!("warning: failed to compile windows resource: {e}");
    }
}

#[cfg(not(windows))]
fn embed_windows_icon() {}
