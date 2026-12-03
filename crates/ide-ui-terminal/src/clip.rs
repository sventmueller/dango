//! The pasteboard: copying the selection, pasting and dropping text, files and images (E9), and text programs copy
//! with OSC 52.
//!
//! Files come first, as Finder puts their names and icons on the pasteboard too; text comes before an image, as many
//! apps add a picture of what was copied.

use std::path::PathBuf;

use ide_terminal::{PasteAction, Refusal, Session};
use objc2::runtime::AnyObject;
use objc2::{ClassType, DefinedClass};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypeHTML, NSPasteboardTypePNG, NSPasteboardTypeRTF,
    NSPasteboardTypeString, NSPasteboardTypeTIFF, NSPasteboardURLReadingFileURLsOnlyKey,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSNumber, NSURL};
use splat_i18n::tf;

use super::view::TerminalView;
use crate::session::Process;
use ide_ui_common::util::{main_soon, ns};
use ide_ui_terminal_render::constant;

mod rich;

/// Puts `text` on the general pasteboard.
pub(crate) fn store(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(&ns(text), constant!(NSPasteboardTypeString));
}

pub(crate) fn text(pasteboard: &NSPasteboard) -> Option<String> {
    pasteboard
        .stringForType(constant!(NSPasteboardTypeString))
        .map(|text| text.to_string())
}

/// The files on `pasteboard`, as Finder copies or drags them.
pub(crate) fn files(pasteboard: &NSPasteboard) -> Vec<PathBuf> {
    let classes = NSArray::from_slice(&[NSURL::class()]);
    let yes = NSNumber::numberWithBool(true);
    let value: &AnyObject = &yes;
    let only_files = NSDictionary::from_slices(&[constant!(NSPasteboardURLReadingFileURLsOnlyKey)], &[value]);
    // SAFETY: Pasteboards read NSURL objects, and the option takes a boolean number.
    let urls = unsafe { pasteboard.readObjectsForClasses_options(&classes, Some(&only_files)) };
    let Some(urls) = urls else { return vec![] };
    urls.iter()
        .filter_map(|object| object.downcast::<NSURL>().ok())
        .filter_map(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
        .collect()
}

/// Whether `pasteboard` holds an image.
fn holds_image(pasteboard: &NSPasteboard) -> bool {
    pasteboard
        .availableTypeFromArray(&NSArray::from_slice(&[
            constant!(NSPasteboardTypePNG),
            constant!(NSPasteboardTypeTIFF),
        ]))
        .is_some()
}

/// Whether `pasteboard` holds something the terminal takes.
pub(crate) fn accepts(pasteboard: &NSPasteboard) -> bool {
    pasteboard
        .availableTypeFromArray(&NSArray::from_slice(&[
            constant!(NSPasteboardTypeString),
            constant!(NSPasteboardTypeFileURL),
            constant!(NSPasteboardTypePNG),
            constant!(NSPasteboardTypeTIFF),
        ]))
        .is_some()
}

/// Says in `view` why an image was not pasted, if it was not; what pasting it did.
fn tell(view: &TerminalView, pasted: std::io::Result<PasteAction>) -> Option<PasteAction> {
    match &pasted {
        Ok(PasteAction::Refuse(Refusal::Remote(program))) => view.notify(&tf(
            "Kein Bild eingefügt: „{}“ läuft auf einem anderen Rechner, der den Pfad nicht kennt.",
            &[program],
        )),
        Err(error) => view.notify(&tf(
            "Das Bild ließ sich nicht einfügen: {}",
            &[&ide_core::explain::Explain::explain(error)],
        )),
        Ok(_) => {}
    }
    pasted.ok()
}

/// Pastes the image `tiff` into `view` once splat's sandboxed decoding service (E22) turned it into PNG, which can take
/// seconds.
fn convert(view: &TerminalView, tiff: Vec<u8>) {
    let id = view.id();
    let queued = ide_core::lane::WORK.ask(
        move || splat_decoder::png_of_pasted_tiff(&tiff),
        move |png| {
            main_soon(move || match (super::find(id), png.flatten()) {
                (Some(view), Some(png)) => {
                    view.ivars().process.paste_png(&view, &png);
                }
                _ => objc2_app_kit::NSBeep(),
            });
        },
    );
    if queued.is_err() {
        ide_core::diag::report("converting a pasted picture", "the work lane is full");
        objc2_app_kit::NSBeep();
    }
}

impl Process {
    pub(crate) fn copy_selection(&self) {
        if let Some(text) = self.selected_text() {
            store(&rich::trimmed(&text));
        }
    }

    /// Pastes what `pasteboard` holds: files as their paths, text, else an image as `Session::paste_image` decides,
    /// which is returned; a TIFF that has to become a file is pasted later.
    pub(crate) fn paste_from(&self, view: &TerminalView, pasteboard: &NSPasteboard) -> Option<PasteAction> {
        let paths = files(pasteboard);
        if !paths.is_empty() {
            self.with(|session| session.paste_paths(&paths));
            return None;
        }
        if let Some(text) = text(pasteboard) {
            self.paste_text(view, &text);
            return None;
        }
        if let Some(png) = pasteboard.dataForType(constant!(NSPasteboardTypePNG)) {
            return self.paste_png(view, &png.to_vec());
        }
        let tiff = pasteboard.dataForType(constant!(NSPasteboardTypeTIFF))?;
        if let Some(action) = self.with(Session::paste_image_without_file)? {
            return tell(view, Ok(action));
        }
        convert(view, tiff.to_vec());
        None
    }

    /// Pastes the image `png` as `Session::paste_image` decides, which is returned.
    fn paste_png(&self, view: &TerminalView, png: &[u8]) -> Option<PasteAction> {
        let dir = ide_terminal::paste::default_image_dir();
        tell(view, self.with(|session| session.paste_image(png, &dir))?)
    }

    /// Pastes files dropped onto the view as their paths, dropped text, or a dropped image as pasting one does;
    /// whether there was any of them.
    pub(crate) fn drop_from(&self, view: &TerminalView, pasteboard: &NSPasteboard) -> bool {
        let paths = files(pasteboard);
        let text = text(pasteboard);
        if paths.is_empty() && text.is_none() {
            if !holds_image(pasteboard) {
                return false;
            }
            self.paste_from(view, pasteboard);
            if let Some(window) = view.window() {
                window.makeFirstResponder(Some(view));
            }
            return true;
        }
        // The paths of this Mac mean nothing to a shell on another machine (E25).
        if !paths.is_empty() && view.ivars().completer.remote() {
            objc2_app_kit::NSBeep();
            return false;
        }
        match text {
            _ if !paths.is_empty() => {
                self.with(|session| session.paste_paths(&paths));
            }
            Some(text) => {
                self.paste_text(view, &text);
            }
            None => {}
        }
        if let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
        true
    }
}

impl TerminalView {
    /// Copies the selection as plain text and, where the session knows its colours, as RTF and HTML too (F114).
    pub fn copy_formatted(&self) {
        let Some(styled) = self.with_session(ide_terminal::Session::selected_styled).flatten() else {
            return self.ivars().process.copy_selection();
        };
        let plain = styled.plain();
        if plain.is_empty() {
            return;
        }
        let face = super::host().config().face();
        let size = self.font_size();
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        pasteboard.setString_forType(&ns(&plain), constant!(NSPasteboardTypeString));
        let rtf = NSData::with_bytes(rich::rtf(&styled, &face.family, size).as_bytes());
        pasteboard.setData_forType(Some(&rtf), constant!(NSPasteboardTypeRTF));
        pasteboard.setString_forType(
            &ns(&rich::html(&styled, &face.family, size)),
            constant!(NSPasteboardTypeHTML),
        );
    }
}
