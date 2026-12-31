//! What the linker is told so that the scribe's engine finds what it needs of the system. The
//! crate as the app links it has no engine and needs none of this.

/// Whether cargo set `name` for this build.
fn set(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=VULKAN_SDK");
    if !set("CARGO_FEATURE_PROGRAM") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // The engine's Metal code asks the system's version through a function of the
        // compiler's own runtime library, which Rust's link line leaves out. This has the
        // linker add it for the program and its tests.
        println!("cargo:rustc-link-arg=-fapple-link-rtlib");
        return;
    }
    // Elsewhere the engine's own build names Vulkan's loader, so the linker has to find it, in the
    // Vulkan SDK (`scripts/with-speech-engine.sh`). It takes nothing from it (`vulkan`).
    if let Ok(sdk) = std::env::var("VULKAN_SDK") {
        let library = if set("CARGO_CFG_WINDOWS") {
            "Lib"
        } else {
            "lib"
        };
        println!("cargo:rustc-link-search=native={sdk}/{library}");
    }
}
