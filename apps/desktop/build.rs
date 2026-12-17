//! Gives keycove.exe its icon on Windows, and embeds the app icons the person can switch to
//! (`assets/app-icons`, drawn by `scripts/icongen`): their .ico files as resources for the window
//! and the tray, their pictures for the app itself, listed in `$OUT_DIR/app_icons.rs`.

use std::fmt::Write as _;
use std::path::PathBuf;

/// Resource ids of the app icons start here; 1 is the exe's own icon.
const FIRST_RESOURCE: u16 = 101;

fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let folder = root.join("assets/app-icons");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut ids: Vec<String> = std::fs::read_dir(&folder)
        .expect("assets/app-icons")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "ico").then(|| path.file_stem().unwrap().to_string_lossy().into_owned())
        })
        .collect();
    ids.sort();
    let slash = |path: PathBuf| path.to_string_lossy().replace('\\', "/");
    let mut list = String::from("&[\n");
    for (index, id) in ids.iter().enumerate() {
        let picture = slash(folder.join(format!("{id}.png")));
        let resource = FIRST_RESOURCE + index as u16;
        writeln!(list, "    AppIcon {{ id: {id:?}, resource: {resource}, picture: include_bytes!({picture:?}) }},").unwrap();
    }
    list.push(']');
    std::fs::write(out.join("app_icons.rs"), list).expect("write the app icon list");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = root.join("assets/keycove.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let mut resources = format!("1 ICON \"{}\"\n", slash(icon));
    for (index, id) in ids.iter().enumerate() {
        let file = slash(folder.join(format!("{id}.ico")));
        writeln!(resources, "{} ICON \"{file}\"", FIRST_RESOURCE + index as u16).unwrap();
    }
    let script = out.join("keycove.rc");
    std::fs::write(&script, resources).expect("write Keycove resources");
    embed_resource::compile(script, embed_resource::NONE)
        .manifest_optional()
        .expect("embed Keycove icons");
}
