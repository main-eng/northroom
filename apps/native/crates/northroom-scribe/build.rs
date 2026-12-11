//! ONNX Runtime's Mac build asks the system's version through a function of the compiler's
//! own runtime library, which Rust's link line leaves out. This has the linker add it for
//! the program and its tests; the crate as the app links it has no runtime and needs nothing.

fn main() {
    let on_a_mac = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    let is_the_program = std::env::var_os("CARGO_FEATURE_PROGRAM").is_some();
    if on_a_mac && is_the_program {
        println!("cargo:rustc-link-arg=-fapple-link-rtlib");
    }
}
