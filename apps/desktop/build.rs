//! Gives keycove.exe its icon on Windows, and embeds the app icons the person can switch to
//! (`assets/app-icons`, drawn by `scripts/icongen`): their .ico files as resources for the window
//! and the tray, their pictures for the app itself, listed in `$OUT_DIR/app_icons.rs`. It also notes
//! which commit and day the build is from, for the About page.

use std::fmt::Write as _;
use std::path::PathBuf;

/// Resource ids of the app icons start here; 1 is the exe's own icon.
const FIRST_RESOURCE: u16 = 101;

/// The commit this build is from, or "unknown" outside a git checkout.
fn git(root: &std::path::Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git").args(args).current_dir(root).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    (output.status.success() && !text.trim().is_empty()).then(|| text.trim().to_owned())
}

/// A day of the Gregorian calendar (UTC) from days since 1970-01-01.
fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn note_build(root: &std::path::Path) {
    // A new commit (or a checkout) changes the log of HEAD; that is when this has to run again.
    if let Some(dir) = git(root, &["rev-parse", "--absolute-git-dir"]) {
        let log = PathBuf::from(dir).join("logs/HEAD");
        if log.exists() {
            println!("cargo:rerun-if-changed={}", log.display());
        }
    }
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let commit = git(root, &["rev-parse", "--short=8", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let seconds = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|text| text.parse::<i64>().ok())
        .or_else(|| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
            i64::try_from(now.as_secs()).ok()
        })
        .unwrap_or(0);
    println!("cargo:rustc-env=KEYCOVE_COMMIT={commit}");
    println!("cargo:rustc-env=KEYCOVE_BUILT={}", civil_date(seconds.div_euclid(86_400)));
}

fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    note_build(&root);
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
