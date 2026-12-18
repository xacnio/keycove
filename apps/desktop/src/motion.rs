//! Motion: short fades and lifts when things appear, so changes are easy to follow. Every
//! animation goes through here, and all of them stop when motion is reduced (the system's setting
//! — Windows' "Animation effects", macOS's "Reduce motion", GNOME's animations — or Keycove's own).

use keycove_i18n::t;
use crate::theme::px;
use gpui::prelude::*;
use gpui::{Animation, AnimationExt, AnyElement, ElementId};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The person's choice in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// Follow Windows: Settings › Accessibility › Visual effects › Animation effects.
    #[default]
    System,
    Full,
    Reduced,
}

impl Motion {
    pub const ALL: [Self; 3] = [Self::System, Self::Full, Self::Reduced];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => t("System default"),
            Self::Full => t("On"),
            Self::Reduced => t("Reduced"),
        }
    }
}

static REDUCED: AtomicBool = AtomicBool::new(false);

/// Applies the setting; call at start and whenever it changes.
pub fn apply(choice: Motion) {
    let reduced = match choice {
        Motion::System => system_reduced(),
        Motion::Full => false,
        Motion::Reduced => true,
    };
    REDUCED.store(reduced, Ordering::Relaxed);
}

/// True when things should appear in place, without moving or fading.
pub fn reduced() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

/// Whether Windows has its animation effects turned off.
pub fn system_reduced() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };
        let mut on = BOOL(1);
        // SAFETY: the parameter is a BOOL, written into `on`.
        let read = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&mut on as *mut BOOL).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        read.is_ok() && !on.as_bool()
    }
    #[cfg(target_os = "macos")]
    // SAFETY: a property read on the shared workspace.
    unsafe {
        use objc::runtime::{BOOL, Object, YES};
        use objc::{class, msg_send, sel, sel_impl};
        let workspace: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let reduce: BOOL = msg_send![workspace, accessibilityDisplayShouldReduceMotion];
        reduce == YES
    }
    // GNOME's switch, read once a run: asking means starting a program.
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *REDUCED.get_or_init(|| {
            std::process::Command::new("gsettings")
                .args(["get", "org.gnome.desktop.interface", "enable-animations"])
                .output()
                .is_ok_and(|output| output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "false")
        })
    }
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

/// An animation of `length` that starts after `delay`: the easing waits, then runs.
fn delayed(delay: Duration, length: Duration) -> Animation {
    let total = (delay + length).as_secs_f32();
    let start = delay.as_secs_f32() / total;
    Animation::new(delay + length).with_easing(move |t| ease_out(((t - start) / (1. - start)).clamp(0., 1.)))
}

/// Fades in and rises `rise` pixels into place the first time it is drawn under `id`; drawn
/// again under the same id it stays put. A new id (another item, another page) plays it again.
pub fn enter<E>(element: E, id: impl Into<ElementId>, rise: f32) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    enter_after(element, id, rise, 0)
}

/// [`enter`], started after the `index`th step of a short stagger, for rows of a list.
pub fn enter_after<E>(element: E, id: impl Into<ElementId>, rise: f32, index: usize) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if reduced() {
        return element.into_any_element();
    }
    // Only the first rows wait; a long list does not trickle in.
    let delay = Duration::from_millis(18 * index.min(10) as u64);
    element
        .with_animation(id, delayed(delay, Duration::from_millis(220)), move |element, t| {
            element.opacity(t).relative().top(px((1. - t) * rise))
        })
        .into_any_element()
}

/// A fade only, for whole pages and backdrops where movement would be too much.
pub fn fade<E>(element: E, id: impl Into<ElementId>) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if reduced() {
        return element.into_any_element();
    }
    element
        .with_animation(id, Animation::new(Duration::from_millis(160)).with_easing(ease_out), |element, t| {
            element.opacity(t)
        })
        .into_any_element()
}

/// The vault coming in as it unlocks: out of the dim, settling up into place a little slower than
/// a page, so unlocking reads as the veil lifting off the app.
pub fn reveal<E>(element: E, id: impl Into<ElementId>) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if reduced() {
        return element.into_any_element();
    }
    element
        .with_animation(id, Animation::new(Duration::from_millis(420)).with_easing(ease_out), |element, t| {
            element.opacity(0.15 + 0.85 * t).relative().top(px((1. - t) * 18.))
        })
        .into_any_element()
}

/// A toast: rises in, waits, then fades out by the time it is taken away after `life`.
pub fn toast<E>(element: E, id: impl Into<ElementId>, life: Duration) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if reduced() {
        return element.into_any_element();
    }
    let rise = Duration::from_millis(220);
    let fall = Duration::from_millis(260);
    let hold = life.saturating_sub(rise + fall + Duration::from_millis(80));
    element
        .with_animations(
            id,
            vec![
                Animation::new(rise).with_easing(ease_out),
                Animation::new(hold),
                Animation::new(fall).with_easing(|t| t * t),
            ],
            |element, step, t| match step {
                0 => element.opacity(t).relative().top(px((1. - t) * 10.)),
                1 => element,
                _ => element.opacity(1. - t),
            },
        )
        .into_any_element()
}

thread_local! {
    static FLIPPED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Marks that the person just flipped a switch, so the one that changed slides over. Switches
/// drawn for the first time (a page opening) stay put.
pub fn flipped() {
    FLIPPED.with(|cell| cell.set(Some(std::time::Instant::now())));
}

/// The knob of a switch sliding to its new side. `on` is part of the id, so a flip starts a new
/// animation; switches that did not change keep their finished one and do not move.
pub fn slide_knob<E>(knob: E, on: bool, travel: f32) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if reduced() {
        return knob.into_any_element();
    }
    let fresh = FLIPPED.with(|cell| cell.get()).is_some_and(|at| at.elapsed() < Duration::from_millis(250));
    let id = if on { "knob-on" } else { "knob-off" };
    knob.with_animation(id, Animation::new(Duration::from_millis(160)).with_easing(ease_out), move |knob, t| {
        if !fresh {
            return knob;
        }
        // Drawn at its new side; starts where it was and slides over.
        let from = if on { -travel } else { travel };
        knob.relative().left(px(from * (1. - t)))
    })
    .into_any_element()
}
