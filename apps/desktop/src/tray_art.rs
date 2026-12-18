//! The tray icon's two faces: the app icon while the vault is open, and with a small padlock by
//! its corner while it is locked, so a glance at the tray tells which.

use image::{Rgba, RgbaImage, imageops};

/// The app icon chosen in the settings at `side` pixels; with a padlock while `locked`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn app_icon(side: u32, locked: bool) -> Option<RgbaImage> {
    let picture = image::load_from_memory(crate::app_icon::current().picture).ok()?.into_rgba8();
    let icon = imageops::resize(&picture, side, side, imageops::FilterType::Lanczos3);
    Some(if locked { with_padlock(&picture, side, false) } else { icon })
}

/// For the macOS menu bar, a template image the system tints: only the alpha counts.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn template(icon: RgbaImage, locked: bool) -> RgbaImage {
    if !locked {
        return icon;
    }
    let side = icon.width();
    with_padlock(&icon, side, true)
}

/// The logo kept whole, a little smaller and up in the top-left, and a small padlock in the
/// bottom-right corner with a clear gap round it, so the two never run into each other.
/// `template`: the padlock in one solid colour, for the system to tint.
fn with_padlock(picture: &RgbaImage, side: u32, template: bool) -> RgbaImage {
    let logo = ((side as f32) * 0.80).round() as u32;
    let small = imageops::resize(picture, logo, logo, imageops::FilterType::Lanczos3);
    let mut icon = RgbaImage::new(side, side);
    imageops::overlay(&mut icon, &small, 0, 0);
    let side = side as f32;
    // The padlock's square: half the icon, in the corner.
    let size = side * 0.5;
    let origin = side - size;
    // In the square's own units: the light fill, its dark edge, and the clear gap round both.
    let edge = 1.4 / size;
    let gap = edge + 1.6 / size;
    const SAMPLES: u32 = 4;
    let total = (SAMPLES * SAMPLES) as f32;
    for y in (origin.floor() as u32)..icon.height() {
        for x in (origin.floor() as u32)..icon.width() {
            let (mut fill, mut outline, mut clear) = (0., 0., 0.);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let u = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32 - origin) / size;
                    let v = (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32 - origin) / size;
                    fill += f32::from(u8::from(padlock(u, v, 0.)));
                    outline += f32::from(u8::from(padlock(u, v, edge)));
                    clear += f32::from(u8::from(padlock(u, v, gap)));
                }
            }
            let (fill, outline, clear) = (fill / total, outline / total, clear / total);
            let pixel = icon.get_pixel_mut(x, y);
            // The gap clears the logo underneath.
            pixel.0[3] = (pixel.0[3] as f32 * (1. - clear)) as u8;
            *pixel = if template {
                Rgba([0, 0, 0, (pixel.0[3] as f32 + 255. * fill).min(255.) as u8])
            } else {
                let dark = Rgba(blend(pixel.0, [24, 22, 32, 255], outline));
                Rgba(blend(dark.0, [250, 250, 252, 255], fill))
            };
        }
    }
    icon
}

/// Whether a point of the padlock's 0..1 square is on it, grown by `grow` all round: a body
/// and a shackle.
fn padlock(u: f32, v: f32, grow: f32) -> bool {
    let body = rounded_rect(u, v, (0.14 - grow, 0.46 - grow), (0.86 + grow, 0.94 + grow), 0.10 + grow);
    let ring = (u - 0.5).hypot(v - 0.40);
    let shackle = v <= 0.46 && ring >= 0.15 - grow && ring <= 0.28 + grow && v >= 0.12 - grow;
    body || shackle
}

fn rounded_rect(u: f32, v: f32, (x0, y0): (f32, f32), (x1, y1): (f32, f32), radius: f32) -> bool {
    if u < x0 || u > x1 || v < y0 || v > y1 {
        return false;
    }
    let cx = u.clamp(x0 + radius, x1 - radius);
    let cy = v.clamp(y0 + radius, y1 - radius);
    (u - cx).hypot(v - cy) <= radius
}

/// `over` laid on `under` at `amount` (0..1), straight alpha.
fn blend(under: [u8; 4], over: [u8; 4], amount: f32) -> [u8; 4] {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round() as u8;
    [mix(under[0], over[0]), mix(under[1], over[1]), mix(under[2], over[2]), mix(under[3], over[3])]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_locked_icon_differs_and_carries_a_padlock() {
        let open = app_icon(32, false).expect("the app icon decodes");
        let locked = app_icon(32, true).expect("the app icon decodes");
        assert_eq!(locked.dimensions(), (32, 32));
        assert_ne!(open.as_raw(), locked.as_raw());
        // The padlock's body, in the corner, is light.
        let body = locked.get_pixel(24, 28).0;
        assert!(body[0] > 200 && body[3] > 200, "{body:?}");
    }
}
