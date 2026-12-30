//! The picture of one window, never of the screen (E657).

use std::sync::mpsc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use block2::RcBlock;
use ide_mac_control::wire::{Picture, Refused, Right};
use ide_ui_common::util::guarded;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, ClassType};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImageCompressionFactor};
use objc2_core_foundation::CGRect;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSDictionary, NSError, NSNumber};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow,
};

use crate::ax::Element;

/// The longest side in pixels, which models take without shrinking it.
const LONGEST: f64 = 1400.0;
/// How long macOS may take over each step.
const PATIENCE: Duration = Duration::from_secs(8);

unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

pub(crate) fn is_allowed() -> bool {
    // SAFETY: Asking for the state of the right has no preconditions.
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Has macOS ask the user.
pub(crate) fn ask() {
    // SAFETY: Asking for the right has no preconditions.
    let _ = unsafe { CGRequestScreenCaptureAccess() };
}

/// Hands an object of ScreenCaptureKit from the thread it calls back on to the one that waits.
struct Handed<T>(T);

// SAFETY: What is handed over is immutable once ScreenCaptureKit made it and is used by one thread at a time.
unsafe impl<T> Send for Handed<T> {}

fn failed(error: *mut NSError) -> Refused {
    // SAFETY: ScreenCaptureKit hands over an error or null for the length of the call.
    let why = unsafe { error.as_ref() }.map(|error| error.localizedDescription().to_string());
    Refused::Failed {
        why: why.unwrap_or_else(|| "no picture came".to_owned()),
    }
}

type Told<T> = mpsc::Receiver<Result<Handed<T>, Refused>>;

fn wait<T>(told: &Told<T>) -> Result<T, Refused> {
    let answer = told.recv_timeout(PATIENCE);
    answer.map_err(|_| failed(std::ptr::null_mut()))?.map(|handed| handed.0)
}

/// The windows one of which `wanted` is, told by its title and then by whether it shows; refused where that leaves two,
/// as the picture may then be of another document than the elements.
fn the_one<W>(mut found: Vec<Found<W>>, title: &str, is_minimized: bool) -> Result<W, Refused> {
    let mut narrow = |is: &dyn Fn(&Found<W>) -> bool| {
        if found.len() > 1 && found.iter().any(is) {
            found.retain(is);
        }
    };
    narrow(&|window| window.title == title);
    // The other tabs of a window lie at its place without showing.
    if !is_minimized {
        narrow(&|window| window.shows);
    }
    let one = found.pop().ok_or(Refused::NoWindow)?;
    if found.is_empty() {
        return Ok(one.window);
    }
    Err(Refused::Failed {
        why: "two windows of the app lie at the same place and look the same to it".to_owned(),
    })
}

/// A window at the place of the one looked for.
struct Found<W> {
    window: W,
    title: String,
    shows: bool,
}

/// The window of `pid` that is `wanted`, which lies at `frame`.
fn window(pid: libc::pid_t, wanted: &Element, frame: CGRect) -> Result<Retained<SCWindow>, Refused> {
    let (tell, told) = mpsc::channel();
    let found = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        guarded((), || {
            // SAFETY: A valid object or null; the reference taken outlives the call.
            let content = unsafe { Retained::retain(content) };
            // Whoever waited may have given up.
            drop(tell.send(content.map(Handed).ok_or_else(|| failed(error))));
        });
    });
    // SAFETY: ScreenCaptureKit copies the block and calls it once.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &found,
        );
    }
    let content = wait(&told)?;
    // SAFETY: Reading what is shared has no preconditions.
    let windows = unsafe { content.windows() };
    let apart = |window: &SCWindow| {
        // SAFETY: As above.
        let at = unsafe { window.frame() };
        (at.origin.x - frame.origin.x).abs()
            + (at.origin.y - frame.origin.y).abs()
            + (at.size.width - frame.size.width).abs()
            + (at.size.height - frame.size.height).abs()
    };
    let own = windows.iter().filter(|window| {
        // SAFETY: As above.
        let owner = unsafe { window.owningApplication().map(|app| app.processID()) };
        owner == Some(pid)
    });
    let near: Vec<(f64, Retained<SCWindow>)> = own
        .map(|window| (apart(&window), window))
        .filter(|(apart, _)| *apart < 40.0)
        .collect();
    let nearest = near.iter().map(|(apart, _)| *apart).fold(f64::INFINITY, f64::min);
    let found = near.into_iter().filter(|(apart, _)| *apart <= nearest + 1.0);
    let found = found.map(|(_, window)| {
        // SAFETY: As above.
        let (title, shows) = unsafe { (window.title(), window.isOnScreen()) };
        Found {
            title: title.map(|title| title.to_string()).unwrap_or_default(),
            shows,
            window,
        }
    });
    the_one(
        found.collect(),
        &wanted.text("AXTitle"),
        wanted.text("AXMinimized") == "1",
    )
}

/// The picture of `wanted`, a window of `pid` at `frame`, with how many of its pixels are a point.
pub(crate) fn of(pid: libc::pid_t, wanted: &Element, frame: CGRect) -> Result<(Picture, f64), Refused> {
    if !is_allowed() {
        return Err(Refused::Right { right: Right::Screen });
    }
    let window = window(pid, wanted, frame)?;
    let scale = (LONGEST / frame.size.width.max(frame.size.height)).min(2.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a window's sides are above zero and at most as long as LONGEST"
    )]
    let (width, height) = (
        (frame.size.width * scale).round() as u32,
        (frame.size.height * scale).round() as u32,
    );
    let (tell, told) = mpsc::channel();
    let taken = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
        guarded((), || {
            let image = std::ptr::NonNull::new(image);
            // SAFETY: A valid image for the length of the call; the reference taken outlives it.
            let image = image.map(|image| unsafe { objc2_core_foundation::CFRetained::retain(image) });
            // Whoever waited may have given up.
            drop(tell.send(image.map(Handed).ok_or_else(|| failed(error))));
        });
    });
    // SAFETY: A window ScreenCaptureKit named, a configuration made here and a block it copies and calls once.
    unsafe {
        let filter = SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window);
        let configuration = SCStreamConfiguration::new();
        configuration.setWidth(width as usize);
        configuration.setHeight(height as usize);
        configuration.setScalesToFit(true);
        configuration.setShowsCursor(false);
        configuration.setIgnoreShadowsSingleWindow(true);
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            &filter,
            &configuration,
            Some(&taken),
        );
    }
    let image = wait(&told)?;
    let picture = Picture {
        media_type: "image/jpeg".to_owned(),
        base64: STANDARD.encode(jpeg(&image).ok_or_else(|| failed(std::ptr::null_mut()))?),
        width,
        height,
    };
    Ok((picture, scale))
}

fn jpeg(image: &CGImage) -> Option<Vec<u8>> {
    let map = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), image);
    let quality = NSNumber::new_f64(0.8);
    // SAFETY: The key is a constant AppKit defines for the life of the process.
    let key = unsafe { NSImageCompressionFactor };
    let quality: &AnyObject = quality.as_super().as_super().as_super();
    let options = NSDictionary::from_slices(&[key], &[quality]);
    // SAFETY: The options hold the number this key takes.
    let data = unsafe { map.representationUsingType_properties(NSBitmapImageFileType::JPEG, &options) }?;
    Some(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_only_of_a_window_that_is_told_from_the_others() {
        let found = |windows: &[(u8, &str, bool)]| -> Vec<Found<u8>> {
            let windows = windows.iter().map(|(window, title, shows)| Found {
                window: *window,
                title: (*title).to_owned(),
                shows: *shows,
            });
            windows.collect()
        };
        let one = |windows: &[(u8, &str, bool)], is_minimized| the_one(found(windows), "A", is_minimized);
        assert_eq!(one(&[], false), Err(Refused::NoWindow));
        assert_eq!(one(&[(1, "other title", false)], false), Ok(1));
        assert_eq!(one(&[(1, "B", true), (2, "A", false)], false), Ok(2));
        assert_eq!(one(&[(1, "A", false), (2, "A", true)], false), Ok(2), "a tab");
        assert!(one(&[(1, "A", false), (2, "A", true)], true).is_err());
        assert!(one(&[(1, "A", true), (2, "A", true)], false).is_err());
    }
}
