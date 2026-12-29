//! The attachments of a draft below its text. A file is only ever written where the user says and never opened here, as
//! the agent may have picked it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use base64::Engine;
use dispatch2::MainThreadBound;
use ide_central::drafts::enclosed;
use ide_central::model::draft::size;
use ide_central::wire::{AttachedFile, Call, DraftAttachment};
use ide_core::explain::{Explain, Explained};
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{activate, auto_layout, hide_from_voiceover, label, main_soon, ns, spawn, symbol};
use ide_ui_common::{build, paint, ui_size};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSControlSize, NSImageView, NSLayoutConstraintOrientation, NSLineBreakMode, NSModalResponseOK, NSSavePanel,
    NSScrollView, NSStackView,
};
use splat_i18n::{t, tf};

use super::DraftView;
use super::views::about;
use crate::host::ask;

/// How high the list gets before it scrolls.
const TALLEST: f64 = 112.0;

/// Fills `files` with a row for each of `attachments`, which the user can take off while they `may_change` them.
pub(super) fn draw(view: &DraftView, files: &NSStackView, attachments: &[DraftAttachment], may_change: bool) {
    build::clear(files);
    if attachments.is_empty() {
        return;
    }
    let mtm = view.mtm();
    let rows = build::column(mtm, space::S, &[]);
    for (place, file) in attachments.iter().enumerate() {
        build::add_full_width(&rows, &row(view, place, file, may_change));
    }
    let scroll = NSScrollView::new(mtm);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    let document = ide_ui_common::util::flipped(mtm);
    document.addSubview(&rows);
    scroll.setDocumentView(Some(&document));
    build::add_full_width(files, &scroll);
    auto_layout(&[&scroll, &document, &rows]);
    let clip = scroll.contentView();
    let as_high = scroll.heightAnchor().constraintEqualToAnchor(&rows.heightAnchor());
    as_high.setPriority(510.0);
    activate([
        as_high,
        scroll.heightAnchor().constraintLessThanOrEqualToConstant(TALLEST),
        document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        document.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor()),
        rows.topAnchor().constraintEqualToAnchor(&document.topAnchor()),
        rows.leadingAnchor().constraintEqualToAnchor(&document.leadingAnchor()),
        rows.trailingAnchor()
            .constraintEqualToAnchor(&document.trailingAnchor()),
        rows.bottomAnchor().constraintEqualToAnchor(&document.bottomAnchor()),
    ]);
}

fn row(view: &DraftView, place: usize, file: &DraftAttachment, may_change: bool) -> Retained<NSStackView> {
    let mtm = view.mtm();
    let icon = NSImageView::new(mtm);
    icon.setImage(symbol("paperclip", "").as_deref());
    ui_size::follow_image_symbol(&icon, style::symbol::SMALL);
    icon.setContentTintColor(Some(&paint::icon_muted()));
    hide_from_voiceover(&icon);
    build::hug(&icon);
    let name = label(mtm, &file.name);
    ui_size::set_system_font(&name, style::BODY);
    name.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    name.setToolTip(Some(&ns(&file.name)));
    name.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let bytes = label(mtm, &size(file.size));
    ui_size::set_system_font(&bytes, style::SMALL);
    bytes.setTextColor(Some(&paint::text_muted()));
    build::hug(&bytes);
    let row = build::row(mtm, space::M, &[&icon, &name, &bytes, &build::spacer(mtm)]);
    let add = |title: &str, action| {
        let button = build::push_button(mtm, title, view, action);
        ui_size::follow_control_size(&button, NSControlSize::Small);
        button.setTag(place.cast_signed());
        about(&button, title, &file.name);
        build::hug(&button);
        row.addArrangedSubview(&button);
    };
    add(t("Sichern unter …"), sel!(ideDraftSaveFile:));
    if may_change {
        add(t("Entfernen"), sel!(ideDraftDetach:));
    }
    row
}

/// Asks where to put a copy of `file` and writes it there.
pub(super) fn save(view: &DraftView, file: &DraftAttachment) {
    let Some(window) = view.window() else { return };
    let panel = NSSavePanel::savePanel(view.mtm());
    // Only the last part of a name counts, so none leads elsewhere.
    let name = Path::new(&file.name)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    panel.setNameFieldStringValue(&ns(&name.unwrap_or_default()));
    let (me, picked, attachment) = (Weak::from(view), panel.clone(), file.id.clone());
    let chosen = block2::RcBlock::new(move |answer| {
        ide_ui_common::util::guarded((), || {
            let path = picked
                .URL()
                .and_then(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()));
            if let (Some(me), Some(path), true) = (me.load(), path, answer == NSModalResponseOK) {
                fetch(&me, attachment.clone(), path);
            }
        });
    });
    panel.beginSheetModalForWindow_completionHandler(&window, &chosen);
}

/// Reads the file at `path`, of which `room` bytes are allowed, off the main thread and hands it to `then`.
pub(super) fn read(
    view: &DraftView,
    path: PathBuf,
    room: u64,
    then: impl FnOnce(&DraftView, Result<AttachedFile, Explained>) + 'static,
) {
    let slot = Rc::new(RefCell::new(Some((Weak::from(view), then))));
    let back = MainThreadBound::new(Rc::clone(&slot), view.mtm());
    let started = spawn("central-attach", move || {
        let file = uploaded(&path, room);
        main_soon(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let waiting = back.into_inner(mtm).take();
            if let Some((view, then)) = waiting.and_then(|(view, then)| Some((view.load()?, then))) {
                then(&view, file);
            }
        });
    });
    if let (Err(why), Some((_, then))) = (started, slot.take()) {
        then(view, Err(why));
    }
}

/// The file at `path` of this Mac as it goes to the server, which may be another machine.
fn uploaded(path: &Path, room: u64) -> Result<AttachedFile, Explained> {
    ide_core::main_guard::blocking("reading a file to attach");
    let (name, content) = enclosed(path, room)?;
    let content = base64::engine::general_purpose::STANDARD.encode(content);
    Ok(AttachedFile { name, content })
}

fn fetch(view: &DraftView, attachment: String, path: PathBuf) {
    let (mtm, me) = (view.mtm(), Weak::from(view));
    let call = Call::ReadAttachment {
        draft: view.ivars().id.clone(),
        attachment,
    };
    ask::<AttachedFile>(call, move |file| match file {
        Ok(file) => write(mtm, me, file, path),
        Err(why) => {
            if let Some(me) = me.load() {
                me.fail(why);
            }
        }
    });
}

fn write(mtm: MainThreadMarker, view: Weak<DraftView>, file: AttachedFile, path: PathBuf) {
    let slot = Rc::new(RefCell::new(Some(view)));
    let back = MainThreadBound::new(Rc::clone(&slot), mtm);
    let started = spawn("central-attachment", move || {
        let written = written(&file, &path);
        main_soon(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let view = back.into_inner(mtm).take().and_then(|view| view.load());
            if let (Some(view), Err(why)) = (view, written) {
                view.fail(why);
            }
        });
    });
    if let (Err(why), Some(view)) = (started, slot.take().and_then(|view| view.load())) {
        view.fail(why);
    }
}

fn written(file: &AttachedFile, path: &Path) -> Result<(), Explained> {
    ide_core::main_guard::blocking("writing an attachment");
    let unwritten = |why: &str| Explained(tf("Der Anhang ließ sich nicht sichern: {}", &[why]));
    let content = base64::engine::general_purpose::STANDARD.decode(&file.content);
    let content = content.map_err(|why| unwritten(&why.to_string()))?;
    ide_core::atomic_write::write_chosen(path, &content).map_err(|why| unwritten(&why.explain()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_file_goes_with_its_content_and_no_folder_of_this_mac() {
        let folder = ide_core::testing::scratch("central-attach");
        let path = folder.join("a.txt");
        std::fs::write(&path, b"Hallo").expect("written");
        let file = uploaded(&path, 5).expect("the file");
        assert_eq!((file.name.as_str(), file.content.as_str()), ("a.txt", "SGFsbG8="));
        assert!(uploaded(&path, 4).is_err(), "more than is allowed");
        assert!(uploaded(&folder, 5).is_err() && uploaded(&folder.join("b.txt"), 5).is_err());
    }

    #[test]
    fn an_attachment_is_written_whole_and_a_broken_one_not_at_all() {
        let folder = ide_core::testing::scratch("central-attachment");
        let path = folder.join("a.txt");
        let file = |content: &str| AttachedFile {
            name: "a.txt".into(),
            content: content.into(),
        };
        written(&file("SGFsbG8="), &path).expect("the file");
        assert_eq!(std::fs::read(&path).expect("the file"), b"Hallo");
        let broken = folder.join("b.txt");
        assert!(written(&file("%%"), &broken).is_err());
        assert!(!broken.exists());
    }
}
