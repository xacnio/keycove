//! Writes the app icons for every platform from the drawings in `design/app-icons`:
//!
//! - desktop: `apps/desktop/assets/app-icons/<id>.ico` (window, taskbar, tray) and `<id>.png`
//!   (in the app), and `apps/desktop/assets/keycove.ico`, the exe's own icon (the default);
//! - Android: an adaptive icon per drawing (`mipmap-anydpi-v26/app_icon_<id>.xml` over a
//!   full-bleed background and the mark on its own, both in `drawable-nodpi`) and a preview tile;
//! - iPhone: `ios/Keycove/Resources/Assets.xcassets`, a 1024 px square icon set per drawing (the default is
//!   `AppIcon`, the others `AppIcon-<id>`) and a small `Preview-<id>` picture for the picker;
//! - the browser extension: `extension/icons/icon<size>.png` (the default).
//!
//! A drawing is a 512 × 512 rounded tile: a background, maybe a rim (`fill="none"`), and the mark
//! last in `<g transform="translate(32 32) scale(7)">`.

use resvg::{tiny_skia, usvg};
use std::fs;
use std::path::{Path, PathBuf};

/// The icon the app starts with.
const DEFAULT: &str = "violet";
/// Desktop icon sizes: the notification area and title bar up to large taskbar and Explorer icons.
const ICO_SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
/// Android adaptive layers are 108 dp; 432 px is their xxxhdpi size.
const LAYER: u32 = 432;

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let mut ids: Vec<String> = fs::read_dir(root.join("design/app-icons"))
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            (path.extension()? == "svg").then(|| path.file_stem().unwrap().to_string_lossy().into_owned())
        })
        .collect();
    ids.sort();
    let desktop = root.join("apps/desktop/assets/app-icons");
    let res = root.join("android/app/src/main/res");
    fs::create_dir_all(&desktop).unwrap();
    fs::create_dir_all(res.join("drawable-nodpi")).unwrap();
    let catalog = root.join("ios/Keycove/Resources/Assets.xcassets");
    fs::create_dir_all(&catalog).unwrap();
    write_text(&catalog.join("Contents.json"), CATALOG_INFO);
    for id in &ids {
        let tile = fs::read_to_string(root.join(format!("design/app-icons/{id}.svg"))).unwrap();
        let ico = ico(&tile);
        fs::write(desktop.join(format!("{id}.ico")), &ico).unwrap();
        fs::write(desktop.join(format!("{id}.png")), png(&tile, 128)).unwrap();
        if id == DEFAULT {
            fs::write(root.join("apps/desktop/assets/keycove.ico"), &ico).unwrap();
            for size in [16, 32, 48, 128] {
                fs::write(root.join(format!("extension/icons/icon{size}.png")), png(&tile, size)).unwrap();
            }
        }
        write_ios(&catalog, id, &tile);
        let name = format!("app_icon_{}", id.replace('-', "_"));
        let drawables = res.join("drawable-nodpi");
        fs::write(drawables.join(format!("{name}_bg.png")), png(&background(&tile), LAYER)).unwrap();
        fs::write(drawables.join(format!("{name}_fg.png")), png(&mark(&tile), LAYER)).unwrap();
        fs::write(drawables.join(format!("{name}_preview.png")), png(&tile, 144)).unwrap();
        write_text(
            &res.join(format!("mipmap-anydpi-v26/{name}.xml")),
            &format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Written by scripts/icongen from design/app-icons/{id}.svg. -->\n<adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <background android:drawable=\"@drawable/{name}_bg\" />\n    <foreground android:drawable=\"@drawable/{name}_fg\" />\n    <monochrome android:drawable=\"@drawable/ic_launcher_monochrome\" />\n</adaptive-icon>\n"
            ),
        );
        println!("{id}");
    }
}

fn write_text(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
}

/// The drawing at `side` × `side` pixels.
fn png(svg: &str, side: u32) -> Vec<u8> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("a valid drawing");
    let mut pixmap = tiny_skia::Pixmap::new(side, side).unwrap();
    let size = tree.size();
    let transform = tiny_skia::Transform::from_scale(side as f32 / size.width(), side as f32 / size.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap.encode_png().unwrap()
}

/// The pixels, unpremultiplied RGBA.
fn rgba(svg: &str, side: u32) -> Vec<u8> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("a valid drawing");
    let mut pixmap = tiny_skia::Pixmap::new(side, side).unwrap();
    let size = tree.size();
    let transform = tiny_skia::Transform::from_scale(side as f32 / size.width(), side as f32 / size.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap.pixels().iter().flat_map(|pixel| {
        let color = pixel.demultiply();
        [color.red(), color.green(), color.blue(), color.alpha()]
    }).collect()
}

/// An .ico: 32-bit bitmaps up to 48 px, the larger ones as PNG.
fn ico(svg: &str) -> Vec<u8> {
    let images: Vec<(u32, Vec<u8>)> = ICO_SIZES
        .iter()
        .map(|&side| (side, if side >= 64 { png(svg, side) } else { bitmap(&rgba(svg, side), side) }))
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (side, data) in &images {
        let byte = if *side >= 256 { 0 } else { *side as u8 };
        out.extend_from_slice(&[byte, byte, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in images {
        out.extend_from_slice(&data);
    }
    out
}

/// A bottom-up BGRA bitmap with its (empty) AND mask, as an icon entry holds it.
fn bitmap(rgba: &[u8], side: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(side as i32).to_le_bytes());
    out.extend_from_slice(&((side * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for row in (0..side).rev() {
        for column in 0..side {
            let at = ((row * side + column) * 4) as usize;
            out.extend_from_slice(&[rgba[at + 2], rgba[at + 1], rgba[at], rgba[at + 3]]);
        }
    }
    let mask_row = side.div_ceil(32) * 4;
    out.extend(std::iter::repeat_n(0u8, (mask_row * side) as usize));
    out
}

const MARK_START: &str = "<g transform=\"translate(32 32) scale(7)\">";

/// Android's background layer: the tile's background without its corners or rim, drawn over 108 dp
/// so the 512 px tile is the 72 dp a launcher shows and the rest bleeds past the mask.
fn background(tile: &str) -> String {
    let start = tile.find(MARK_START).expect("the mark");
    let end = start + tile[start..].find("</g>").unwrap() + 4;
    let mut svg = format!("{}{}", &tile[..start], &tile[end..]);
    svg = svg.replacen("viewBox=\"0 0 512 512\"", "viewBox=\"-128 -128 768 768\"", 1);
    svg = remove_attribute(&svg, "clip-path");
    // The rim belongs to the tile's edge, which the launcher's mask replaces.
    while let Some(at) = svg.find("fill=\"none\"") {
        let open = svg[..at].rfind('<').unwrap();
        let close = at + svg[at..].find("/>").unwrap() + 2;
        svg.replace_range(open..close, "");
    }
    svg.replace("<rect width=\"512\" height=\"512\"", "<rect x=\"-128\" y=\"-128\" width=\"768\" height=\"768\"")
        .replace("M512 0V512H0Z", "M896 -384V896H-384Z")
}

/// Android's foreground layer: the mark alone, the same size over the same 108 dp.
fn mark(tile: &str) -> String {
    let defs = tile.find("<defs>").map(|start| &tile[start..tile.find("</defs>").unwrap() + 7]).unwrap_or("");
    let start = tile.find(MARK_START).expect("the mark");
    let end = start + tile[start..].find("</g>").unwrap() + 4;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-128 -128 768 768\">{defs}{}</svg>",
        &tile[start..end]
    )
}

fn remove_attribute(svg: &str, name: &str) -> String {
    let mut out = svg.to_string();
    while let Some(at) = out.find(&format!(" {name}=\"")) {
        let value = at + name.len() + 3;
        let end = value + out[value..].find('"').unwrap() + 1;
        out.replace_range(at..end, "");
    }
    out
}

const CATALOG_INFO: &str = "{
  \"info\" : {
    \"author\" : \"xcode\",
    \"version\" : 1
  }
}
";

/// iPhone: the tile as a full-bleed 1024 px square (iOS rounds it itself) and a small preview.
fn write_ios(catalog: &Path, id: &str, tile: &str) {
    let set = if id == DEFAULT { "AppIcon".to_string() } else { format!("AppIcon-{id}") };
    let folder = catalog.join(format!("{set}.appiconset"));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("icon.png"), square(tile, 1024)).unwrap();
    write_text(
        &folder.join("Contents.json"),
        "{
  \"images\" : [
    {
      \"filename\" : \"icon.png\",
      \"idiom\" : \"universal\",
      \"platform\" : \"ios\",
      \"size\" : \"1024x1024\"
    }
  ],
  \"info\" : {
    \"author\" : \"xcode\",
    \"version\" : 1
  }
}
",
    );
    let preview = catalog.join(format!("Preview-{id}.imageset"));
    fs::create_dir_all(&preview).unwrap();
    fs::write(preview.join("preview.png"), png(tile, 180)).unwrap();
    write_text(
        &preview.join("Contents.json"),
        "{
  \"images\" : [
    {
      \"filename\" : \"preview.png\",
      \"idiom\" : \"universal\",
      \"scale\" : \"3x\"
    }
  ],
  \"info\" : {
    \"author\" : \"xcode\",
    \"version\" : 1
  }
}
",
    );
}

/// The tile without corners or rim, edge to edge: the background layer with the mark over it, cropped
/// to the 512 units the tile covers (the layers are 768 wide). Opaque, as the App Store wants.
fn square(tile: &str, side: u32) -> Vec<u8> {
    let whole = side * 3 / 2;
    let layer = |svg: &str| {
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("a valid drawing");
        let mut pixmap = tiny_skia::Pixmap::new(whole, whole).unwrap();
        let scale = whole as f32 / tree.size().width();
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        pixmap
    };
    let mut base = layer(&background(tile));
    let mark = layer(&mark(tile));
    base.draw_pixmap(0, 0, mark.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    let edge = (whole - side) / 2;
    let rect = tiny_skia::IntRect::from_xywh(edge as i32, edge as i32, side, side).unwrap();
    base.clone_rect(rect).unwrap().encode_png().unwrap()
}
