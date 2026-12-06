fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || std::env::var_os("CARGO_FEATURE_MOCK").is_none()
    {
        return;
    }

    // GPUI uses TaskDialogIndirect. The executable must select Common Controls v6.
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../third_party/gpui/resources/windows/gpui.manifest.xml");
    println!("cargo::rerun-if-changed={}", manifest.display());
    println!("cargo::rustc-link-arg-bin=jaal-mock=/MANIFEST:EMBED");
    println!(
        "cargo::rustc-link-arg-bin=jaal-mock=/MANIFESTINPUT:{}",
        manifest.display()
    );
}
