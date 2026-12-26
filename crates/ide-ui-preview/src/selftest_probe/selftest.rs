//! What the self-test reads of the previews and asks of the decoding service.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::text_view::EditorSerial;

use crate::preview::Preview;
use crate::{State, sync};

/// Which Markdown preview the self-test means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    File(PathBuf),
    /// The one that follows an editor.
    Editor(EditorSerial),
}

impl From<&Path> for Which {
    fn from(path: &Path) -> Which {
        Which::File(path.to_path_buf())
    }
}

impl From<&PathBuf> for Which {
    fn from(path: &PathBuf) -> Which {
        Which::File(path.clone())
    }
}

impl From<EditorSerial> for Which {
    fn from(editor: EditorSerial) -> Which {
        Which::Editor(editor)
    }
}

/// The open preview the self-test means.
fn find(state: &State, which: impl Into<Which>) -> Option<Rc<Preview>> {
    let which = which.into();
    state
        .open
        .borrow()
        .iter()
        .find(|p| match &which {
            Which::File(path) => p.path() == path,
            Which::Editor(editor) => p.editor() == *editor,
        })
        .cloned()
}

/// The text the Markdown preview shows, its attachments as U+FFFC, and how many attachments it has.
pub fn text(state: &State, which: impl Into<Which>) -> Option<(String, usize)> {
    let preview = find(state, which)?;
    let storage = &preview.views.storage;
    let text = storage.string().to_string();
    let mut attachments = 0;
    let key = ide_ui_common::constant!(objc2_app_kit::NSAttachmentAttributeName);
    for (at, _) in text.char_indices().filter(|(_, c)| *c == '\u{FFFC}') {
        let utf16 = text[..at].encode_utf16().count();
        // SAFETY: An index inside the storage and AppKit's attachment key.
        let value = unsafe { storage.attribute_atIndex_effectiveRange(key, utf16, std::ptr::null_mut()) };
        attachments += usize::from(value.is_some());
    }
    Some((text, attachments))
}

/// Whether the Markdown preview shows `needle`, asked without copying its text.
pub fn shows(state: &State, which: impl Into<Which>, needle: &str) -> bool {
    find(state, which).is_some_and(|preview| {
        preview
            .views
            .storage
            .string()
            .containsString(&ide_ui_common::util::ns(needle))
    })
}

/// Whether the preview offers to load the pictures from the web.
pub fn offers_web_pictures(state: &State, which: impl Into<Which>) -> Option<bool> {
    Some(find(state, which)?.views.offers_web_pictures())
}

/// Presses the button of the offer.
pub fn load_web_pictures(state: &State, which: impl Into<Which>) {
    if let Some(preview) = find(state, which) {
        preview.allow_web_pictures();
    }
}

/// The addresses from the web the preview reports to the render path as shown.
pub fn web_pictures_shown(state: &State, which: impl Into<Which>) -> Option<Vec<String>> {
    Some(splat_render::Viewer::web_images_shown(&*find(state, which)?.viewer()))
}

pub fn top_line(state: &State, which: impl Into<Which>) -> Option<String> {
    let preview = find(state, which)?;
    let at = sync::char_at_top(&preview.views)?;
    let units: Vec<u16> = preview.views.storage.string().to_string().encode_utf16().collect();
    let start = units[..at.min(units.len())]
        .iter()
        .rposition(|u| *u == u16::from(b'\n'))
        .map_or(0, |n| n + 1);
    let end = units[start..]
        .iter()
        .position(|u| *u == u16::from(b'\n'))
        .map_or(units.len(), |n| start + n);
    Some(String::from_utf16_lossy(&units[start..end]))
}

/// Scrolls the preview so that `y` of its view is at the top.
pub fn scroll_to(state: &State, which: impl Into<Which>, y: f64) {
    if let Some(preview) = find(state, which) {
        preview.views.text.scrollPoint(objc2_foundation::NSPoint::new(0.0, y));
    }
}

/// Lets the preview and its editor follow each other's scrolling now instead of on the run loop's next round.
pub fn settle(state: &State, which: impl Into<Which>) {
    if let Some(preview) = find(state, which) {
        sync::follow_due(&preview);
    }
}

/// The visible top of the preview, in its view's coordinates.
pub fn scrolled(state: &State, which: impl Into<Which>) -> Option<f64> {
    Some(find(state, which)?.views.text.visibleRect().origin.y)
}

/// The number of pages the PDF tab `view` shows.
pub fn page_count(view: &objc2_app_kit::NSView) -> usize {
    crate::pdf::page_count(view)
}

pub fn is_quick_look(view: &objc2_app_kit::NSView) -> bool {
    crate::quick_look::shows(view)
}

/// The size in pixels the service decoded the picture file `path` to, read and decoded as a picture tab does.
pub fn decode_file(path: &Path) -> Option<(u32, u32)> {
    match crate::image::decode_file(path)? {
        splat_decoder::Decoded::Rgba { width, height, .. } => Some((width, height)),
        _ => None,
    }
}

/// Whether the service refused both to read `path` and to open a network connection.
pub fn sandboxed(path: &str) -> Option<bool> {
    Some(!splat_decoder::self_check(false, path)? && !splat_decoder::self_check(true, path)?)
}

/// The processes running a program from the app bundle's XPC services, found by their executable's path.
pub fn service_pids() -> Vec<i32> {
    let services = format!(
        "{}/Contents/XPCServices/",
        objc2_foundation::NSBundle::mainBundle().bundlePath()
    );
    let mut pids = vec![0i32; 4096];
    let size = i32::try_from(pids.len() * std::mem::size_of::<i32>()).unwrap_or(i32::MAX);
    // SAFETY: The buffer holds `size` bytes of pids, which the call fills and counts.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(usize::try_from(count).unwrap_or(0));
    pids.into_iter()
        .filter(|&pid| path_of(pid).is_some_and(|path| path.starts_with(&services)))
        .collect()
}

fn path_of(pid: i32) -> Option<String> {
    let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let size = u32::try_from(buffer.len()).ok()?;
    // SAFETY: The buffer holds `size` bytes, into which the call writes the program's path.
    let length = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), size) };
    let length = usize::try_from(length).ok().filter(|&n| n > 0)?;
    Some(String::from_utf8_lossy(&buffer[..length]).into_owned())
}
