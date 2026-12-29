//! Pictures of the windows for whoever looks at a run, taken off the screen or drawn by the windows themselves.

use super::*;

/// Saves a picture of `window` as `<report folder>/<name>.png`: a real capture of just this window by
/// `screencapture`, else AppKit's own drawing, which leaves out layer content such as TextKit 2 text and glass.
pub(crate) fn snapshot(window: &objc2_app_kit::NSWindow, name: &str) {
    let Some(path) = picture_path(name) else {
        return;
    };
    window.displayIfNeeded();
    flush_to_screen();
    if !capture(&["-o", "-l", &window.windowNumber().to_string()], &path) {
        draw_window(window, &path);
    }
}

/// Saves AppKit's own drawing of `window` as `<report folder>/<name>.png`, without its glass and layer content.
pub(crate) fn drawn_snapshot(window: &objc2_app_kit::NSWindow, name: &str) {
    if let Some(path) = picture_path(name) {
        draw_window(window, &path);
    }
}

/// Where the picture `name` goes, beside the report; none when the run takes no pictures, with
/// `IDE_SELFTEST_NO_PICTURES` set.
pub(crate) fn picture_path(name: &str) -> Option<PathBuf> {
    if std::env::var_os("IDE_SELFTEST_NO_PICTURES").is_some() {
        return None;
    }
    let report = std::env::var_os("IDE_SELFTEST_REPORT")?;
    Some(PathBuf::from(report).with_file_name(format!("{name}.png")))
}

/// How long `screencapture` may take before the picture counts as failed.
const CAPTURE_LIMIT: Duration = Duration::from_secs(15);

/// Has `screencapture` save what `args` select to `path`, as the only selftest run on this Mac doing so: captures of
/// several runs at once queue up in the system's capture service, up to seconds each. False if it failed or took too
/// long.
pub(crate) fn capture(args: &[&str], path: &Path) -> bool {
    let _turn = capture_turn();
    let Ok(mut child) = std::process::Command::new("/usr/sbin/screencapture")
        .arg("-x")
        .args(args)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success() && path.exists(),
            // `screencapture` tells its end only by exiting, and `try_wait` cannot block with a limit.
            Ok(None) if started.elapsed() < CAPTURE_LIMIT => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// The lock in the user's temporary folder that a run holds while it captures; without it, the run captures at once.
fn capture_turn() -> Option<std::fs::File> {
    let lock = std::env::temp_dir().join(format!("{}.selftest-capture.lock", ide_product::BUNDLE_ID));
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock)
        .ok()?;
    file.lock().ok()?;
    Some(file)
}

/// Hands pending drawing to the window server now: `screencapture` reads what it shows, which otherwise lags until the
/// run loop commits Core Animation's transaction.
pub(crate) fn flush_to_screen() {
    if let Some(class) = objc2::runtime::AnyClass::get(c"CATransaction") {
        // SAFETY: `+[CATransaction flush]` takes no arguments and returns nothing.
        let _: () = unsafe { objc2::msg_send![class, flush] };
    }
    // The window server composites the committed layers out of process and tells the app nothing when it has.
    std::thread::sleep(Duration::from_millis(50));
}

fn draw_window(window: &objc2_app_kit::NSWindow, path: &std::path::Path) {
    let Some(content) = window.contentView() else { return };
    // SAFETY: The window's frame view, which draws the title bar and toolbar, outlives this call like the window.
    let view = unsafe { content.superview() }.unwrap_or(content);
    let bounds = view.bounds();
    let Some(bitmap) = view.bitmapImageRepForCachingDisplayInRect(bounds) else {
        return;
    };
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &bitmap);
    // SAFETY: An empty properties dictionary is valid for PNG.
    let data = unsafe {
        bitmap.representationUsingType_properties(
            objc2_app_kit::NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    };
    if let Some(data) = data {
        let _ = std::fs::write(path, data.to_vec());
    }
}
