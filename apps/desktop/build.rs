//! Gives keycove.exe its icon on Windows.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let root = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let icon = root.join("assets/keycove.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon = icon.to_string_lossy().replace('\\', "/");
    let resources = std::path::Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("keycove.rc");
    std::fs::write(&resources, format!("1 ICON \"{icon}\"\n")).expect("write Keycove resources");
    embed_resource::compile(resources, embed_resource::NONE)
        .manifest_optional()
        .expect("embed Keycove icon");
}
