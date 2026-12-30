fn main() {
    println!("cargo:rerun-if-changed=res");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        embed_resource::compile("res/seny.rc", embed_resource::NONE).manifest_required().unwrap();
    }
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|o| o == "macos") {
        // Load only the system libraries we really use.
        println!("cargo:rustc-link-arg-bins=-Wl,-dead_strip_dylibs");
    }
}
