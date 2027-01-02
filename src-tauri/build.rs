fn main() {
    intel_mac_runtime();
    tauri_build::build()
}

/// The MP3 encoder asks the processor what it can do through a helper in Apple's compiler runtime
/// (`__cpu_model`), which Rust doesn't link on Intel Macs by itself.
fn intel_mac_runtime() {
    let is = |k: &str, v: &str| std::env::var(k).is_ok_and(|x| x == v);
    if !is("CARGO_CFG_TARGET_OS", "macos") || !is("CARGO_CFG_TARGET_ARCH", "x86_64") {
        return;
    }
    let out = std::process::Command::new("clang").arg("--print-resource-dir").output().expect("clang (Xcode command line tools)");
    let lib = std::path::Path::new(String::from_utf8_lossy(&out.stdout).trim()).join("lib/darwin/libclang_rt.osx.a");
    assert!(lib.exists(), "{} is missing", lib.display());
    println!("cargo:rustc-link-arg={}", lib.display());
}
