// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! The icon a program on this computer carries, for the connected browsers. Nothing is fetched.

use gpui::{Image, ImageFormat};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SIDE: u32 = 64;

thread_local! {
    static LOADED: RefCell<HashMap<PathBuf, Option<Arc<Image>>>> = RefCell::new(HashMap::new());
}

pub fn of(program: &Path) -> Option<Arc<Image>> {
    if program.as_os_str().is_empty() {
        return None;
    }
    LOADED.with(|loaded| {
        let mut loaded = loaded.borrow_mut();
        loaded
            .entry(program.to_path_buf())
            .or_insert_with(|| png(program).map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes))))
            .clone()
    })
}

#[cfg(windows)]
fn png(program: &Path) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        GdiFlush, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON, PrivateExtractIconsW};
    let mut name = [0u16; 260];
    let text: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(program.as_os_str()).collect();
    if text.len() >= name.len() {
        return None;
    }
    name[..text.len()].copy_from_slice(&text);
    let side = SIDE as i32;
    let mut pixels = vec![0u8; (SIDE * SIDE * 4) as usize];
    // SAFETY: every handle is released; the DIB holds side × side 32-bit pixels, copied before it is deleted.
    unsafe {
        let mut icons = [HICON::default()];
        let found = PrivateExtractIconsW(&name, 0, side, side, Some(&mut icons), None, 0);
        let [icon] = icons;
        if found == 0 || found == u32::MAX || icon.is_invalid() {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let mut drawn = false;
        if let Ok(bitmap) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let before = SelectObject(dc, bitmap);
            drawn = DrawIconEx(dc, 0, 0, icon, side, side, 0, None, DI_NORMAL).is_ok();
            let _ = GdiFlush();
            if !bits.is_null() {
                let length = pixels.len();
                pixels.copy_from_slice(std::slice::from_raw_parts(bits.cast::<u8>(), length));
            }
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap);
        }
        let _ = DeleteDC(dc);
        let _ = DestroyIcon(icon);
        if !drawn {
            return None;
        }
    }
    // Premultiplied BGRA to straight RGBA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        let alpha = u32::from(pixel[3]);
        if alpha > 0 {
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    let picture = image::RgbaImage::from_raw(SIDE, SIDE, pixels)?;
    // An icon without transparency data comes out empty.
    if picture.pixels().all(|pixel| pixel.0[3] == 0) {
        return None;
    }
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// The bundle's icon as Finder shows it.
#[cfg(target_os = "macos")]
fn png(program: &Path) -> Option<Vec<u8>> {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    const PNG: u64 = 4;
    let bundle = program.ancestors().find(|path| path.extension().is_some_and(|end| end == "app"))?;
    let path = std::ffi::CString::new(bundle.to_str()?).ok()?;
    // SAFETY: autoreleased objects used right away on the main thread; the data is copied out.
    unsafe {
        let path: *mut Object = msg_send![class!(NSString), stringWithUTF8String: path.as_ptr()];
        let workspace: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let icon: *mut Object = msg_send![workspace, iconForFile: path];
        let tiff: *mut Object = msg_send![icon, TIFFRepresentation];
        if tiff.is_null() {
            return None;
        }
        let sizes: *mut Object = msg_send![class!(NSBitmapImageRep), imageRepsWithData: tiff];
        let count: usize = msg_send![sizes, count];
        let mut best: Option<(i64, *mut Object)> = None;
        for index in 0..count {
            let size: *mut Object = msg_send![sizes, objectAtIndex: index];
            let wide: i64 = msg_send![size, pixelsWide];
            // The smallest that is large enough, or else the largest.
            let wanted = i64::from(SIDE);
            if best.is_none_or(|(has, _)| if has < wanted { wide > has } else { wide >= wanted && wide < has }) {
                best = Some((wide, size));
            }
        }
        let (_, size) = best?;
        let none: *mut Object = msg_send![class!(NSDictionary), dictionary];
        let data: *mut Object = msg_send![size, representationUsingType: PNG properties: none];
        if data.is_null() {
            return None;
        }
        let bytes: *const u8 = msg_send![data, bytes];
        let length: usize = msg_send![data, length];
        (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes, length).to_vec())
    }
}

/// Browsers keep their logo beside the program; the rest are looked up in the icon theme.
#[cfg(all(unix, not(target_os = "macos")))]
fn png(program: &Path) -> Option<Vec<u8>> {
    let dir = program.parent()?;
    let name = program.file_name()?.to_str()?;
    let beside = [128, 64, 48].iter().flat_map(|size| {
        [dir.join(format!("product_logo_{size}.png")), dir.join(format!("browser/chrome/icons/default/default{size}.png"))]
    });
    let theme = [128, 64, 48].iter().flat_map(|size| {
        [name, name.trim_end_matches("-bin")]
            .map(|name| PathBuf::from(format!("/usr/share/icons/hicolor/{size}x{size}/apps/{name}.png")))
    });
    beside.chain(theme).find_map(|path| {
        let bytes = std::fs::read(path).ok().filter(|bytes| bytes.len() < 512 * 1024)?;
        let size = image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png).into_dimensions().ok()?;
        (size.0 <= 8 * SIDE && size.1 <= 8 * SIDE).then_some(bytes)
    })
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn a_program_shows_its_own_icon() {
        let explorer = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe");
        let picture = image::load_from_memory(&super::png(&explorer).unwrap()).unwrap().into_rgba8();
        assert_eq!(picture.dimensions(), (super::SIDE, super::SIDE));
        assert!(picture.pixels().any(|pixel| pixel.0[3] == 255));
        assert!(super::png(std::path::Path::new(r"C:\no\such.exe")).is_none());
    }
}
