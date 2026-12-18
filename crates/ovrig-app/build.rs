//! Embeds ovrig.manifest in ovrig.exe. It makes UTF-8 the process's code
//! page, so the C and C++ libraries in it open paths outside the system's
//! ANSI code page: ovrtx is installed under the user's folder, and its loader
//! fails on an accented user name without this.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=ovrig.manifest");
    let target = |key: &str| std::env::var(key).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "msvc" {
        let manifest = std::path::Path::new(&target("CARGO_MANIFEST_DIR")).join("ovrig.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
