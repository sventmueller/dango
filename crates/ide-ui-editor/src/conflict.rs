//! The bar above an editor whose file changed on disk while it held unsaved text, or whose file is gone (E24). It
//! offers the differences, a three-way merge against the version the text started from, the file's version and the
//! editor's own, and stays until one is chosen; typing goes on meanwhile, and a further change of the file updates it.

use ide_core::explain::Explain;
use ide_document::merge::{self, Reconciliation};
use std::ops::Range;

use ide_document::{Change, DiskCheck, FileContent, Outcome};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::workspace_host::Tabs;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSBezelStyle, NSBox, NSBoxType, NSButton, NSColor,
    NSControlSize, NSImageView, NSLayoutConstraint, NSLayoutConstraintOrientation, NSLineBreakMode, NSStackView,
    NSStackViewGravity, NSTextField, NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSEdgeInsets, NSPoint, NSRange, NSSize};
use splat_i18n::{t, tf};

use super::view::EditorTextView;
use super::{display_name, update_dirty};
use crate::util::{label, ns, set_action, symbol};
use model::Notice;

mod git;
mod model;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

pub(crate) use git::{caret_moved, choose as choose_git, delete_file, mark_resolved, show_base, start as start_git};

/// What the bar is about.
pub(crate) enum State {
    /// The file holds this version, which differs from the one the editor's text started from.
    Changed(FileContent),
    /// A merge marked this many places where both sides changed the same lines.
    Marked(usize),
    /// git left the file with conflicts, which the user resolves place by place (E345).
    Git(Box<git::Resolving>),
    Removed,
}

/// The views of the bar, which takes no room while it is hidden.
pub(crate) struct Bar {
    view: Retained<NSBox>,
    message: Retained<NSTextField>,
    buttons: Retained<NSStackView>,
    collapsed: Retained<NSLayoutConstraint>,
}

impl Bar {
    pub(crate) fn new(mtm: MainThreadMarker) -> Bar {
        let view = NSBox::new(mtm);
        view.setBoxType(NSBoxType::Custom);
        view.setTitlePosition(NSTitlePosition::NoTitle);
        view.setBorderWidth(0.0);
        view.setCornerRadius(0.0);
        view.setFillColor(&NSColor::systemYellowColor().colorWithAlphaComponent(0.18));
        view.setContentViewMargins(NSSize::new(10.0, 5.0));
        let message = label(mtm, "");
        message.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        message
            .setContentCompressionResistancePriority_forOrientation(200.0, NSLayoutConstraintOrientation::Horizontal);
        let buttons = NSStackView::new(mtm);
        buttons.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        buttons.setSpacing(ide_ui_common::style::space::S);
        let row = NSStackView::new(mtm);
        row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        row.setSpacing(ide_ui_common::style::space::M);
        // The gap before the buttons gives way before their stack grows, which would leave them beside the message.
        row.setHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
        row.setEdgeInsets(NSEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        });
        if let Some(image) = symbol("exclamationmark.triangle.fill", "") {
            let icon = NSImageView::imageViewWithImage(&image, mtm);
            icon.setContentTintColor(Some(&NSColor::systemOrangeColor()));
            row.addView_inGravity(&icon, NSStackViewGravity::Leading);
        }
        row.addView_inGravity(&message, NSStackViewGravity::Leading);
        row.addView_inGravity(&buttons, NSStackViewGravity::Trailing);
        if let Some(content) = view.contentView() {
            content.addSubview(&row);
            crate::util::pin_edges(&row, &content);
        }
        let collapsed = view.heightAnchor().constraintEqualToConstant(0.0);
        collapsed.setActive(true);
        view.setHidden(true);
        Bar {
            view,
            message,
            buttons,
            collapsed,
        }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.view
    }

    fn show(&self, target: &EditorTextView, message: &str, buttons: &[(&str, Sel)]) {
        let changed = self.view.isHidden() || self.message.stringValue().to_string() != message;
        self.message.setStringValue(&ns(message));
        for old in self.buttons.arrangedSubviews().iter() {
            self.buttons.removeArrangedSubview(&old);
            old.removeFromSuperview();
        }
        for (title, action) in buttons {
            self.buttons.addArrangedSubview(&button(target, title, *action));
        }
        self.collapsed.setActive(false);
        self.view.setHidden(false);
        if changed {
            ide_ui_common::panel::announce(target.mtm(), message);
        }
    }

    fn hide(&self) {
        self.view.setHidden(true);
        self.collapsed.setActive(true);
    }
}

fn button(target: &EditorTextView, title: &str, action: Sel) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, target.mtm()) };
    set_action(&button, target, action);
    button.setBezelStyle(NSBezelStyle::Push);
    button.setControlSize(NSControlSize::Small);
    button.setFont(Some(&ide_ui_common::style::small_system()));
    button
}

/// Follows what a look at the file of `view` found. An editor without unsaved text takes a changed file as it is;
/// one with unsaved text gets the bar, whatever a merge would make of it, and a gone file gets it in any case.
pub(crate) fn follow(view: &EditorTextView, check: DiskCheck) {
    let content = match check {
        DiskCheck::Changed(content) => content,
        DiskCheck::Missing => {
            take(view, DiskCheck::Missing);
            set(view, Some(State::Removed));
            return;
        }
        check => {
            take(view, check);
            return;
        }
    };
    let asks = matches!(
        view.document().reconciliation(&content),
        Reconciliation::Merged(_) | Reconciliation::Conflict(_)
    );
    if asks {
        set(view, Some(State::Changed(content)));
        return;
    }
    take(view, DiskCheck::Changed(content));
    if model::settled_by_saving(view.ivars().file.conflict.borrow().as_ref()) {
        set(view, None);
    }
}

fn take(view: &EditorTextView, check: DiskCheck) {
    let held = matches!(check, DiskCheck::Changed(_)).then(|| Held::of(view));
    let lossy = matches!(
        view.document().read_only(),
        Some(ide_document::ReadOnly::Binary | ide_document::ReadOnly::Undecodable)
    );
    let clean = (held.is_some() && !lossy && !view.document().is_dirty()).then(|| view.document().snapshot());
    let outcome = view.document_mut().take_disk(check);
    if let (Some(clean), Ok(Outcome::Reloaded(_))) = (clean, &outcome)
        && let Some(version) = clean.replaced_version()
    {
        crate::local_history::record(version);
    }
    match outcome {
        Ok(Outcome::Reloaded(changes) | Outcome::Merged(changes)) => {
            view.apply_model_changes(&changes);
            if let Some(held) = held {
                held.restore(view, &changes);
            }
            update_dirty(view);
        }
        Ok(Outcome::Conflict { disk, .. }) => set(view, Some(State::Changed(disk))),
        Ok(Outcome::Kept | Outcome::Removed) => update_dirty(view),
        Ok(Outcome::Unchanged) => {}
        Err(error) => ide_core::diag::report("taking a file's change", format!("{error:?}")),
    }
}

/// The selection of an editor and the first line on screen, which stay on their text when the file's version replaces
/// the text around them (E236).
struct Held {
    selection: Range<usize>,
    /// The UTF-16 offset of the first line on screen, its top and the top of what the editor shows.
    top: Option<(usize, f64, f64)>,
}

impl Held {
    fn of(view: &EditorTextView) -> Held {
        let selected = view.selectedRange();
        let shown = view
            .enclosingScrollView()
            .map(|scroll| scroll.contentView().bounds().origin.y);
        let top = super::top_byte(view).zip(shown).and_then(|(byte, shown)| {
            let at = view.document().text().byte_to_utf16(byte).ok()?;
            Some((at, super::byte_y_near(view, byte)?, shown))
        });
        Held {
            selection: selected.location..selected.location + selected.length,
            top,
        }
    }

    fn restore(self, view: &EditorTextView, changes: &[Change]) {
        let selection = model::carried_selection(self.selection, changes);
        let now = view.selectedRange();
        if now.location != selection.start || now.length != selection.len() {
            view.setSelectedRange(NSRange::new(selection.start, selection.len()));
        }
        let Some((top, was, shown)) = self.top else { return };
        let top = model::carried(top..top, changes).start;
        let byte = view.document().text().utf16_to_byte(top).ok();
        let (Some(is), Some(scroll)) = (
            byte.and_then(|byte| super::place::byte_y_below_changes(view, byte)),
            view.enclosingScrollView(),
        ) else {
            return;
        };
        let clip = scroll.contentView();
        let bounds = clip.bounds();
        let origin = bounds.origin;
        let wanted = model::kept_scroll(shown, was, is, view.frame().size.height, bounds.size.height);
        if model::must_scroll(origin.y, wanted) {
            clip.scrollToPoint(NSPoint::new(origin.x, wanted));
            scroll.reflectScrolledClipView(&clip);
        }
    }
}

fn set(view: &EditorTextView, state: Option<State>) {
    *view.ivars().file.conflict.borrow_mut() = state;
    refresh(view);
}

/// Shows the bar for the view's state, or hides it; while nothing else shows, it says why a large file (E235), one
/// whose text could not be read as it is, or one the file system protects takes no typing.
pub(crate) fn refresh(view: &EditorTextView) {
    let name = view.document().path().map(display_name).unwrap_or_default();
    let notice = model::notice(
        view.ivars().file.conflict.borrow().as_ref(),
        view.document().is_large(),
        view.document().read_only(),
    );
    let shown = notice.map(|notice| match notice {
        Notice::ReadOnly => (
            view.document().read_only().map(|why| why.explain()).unwrap_or_default(),
            crate::encoding::bar_buttons(view),
        ),
        Notice::Changed => (
            tf("„{}“ wurde außerhalb geändert.", &[&name]),
            vec![
                (t("Unterschiede zeigen"), sel!(ideConflictDiff:)),
                (t("Zusammenführen"), sel!(ideConflictMerge:)),
                (t("Version von der Platte laden"), sel!(ideConflictLoad:)),
                (t("Meine behalten"), sel!(ideConflictKeep:)),
            ],
        ),
        Notice::Marked(count) => (
            if count == 1 {
                tf("„{}“: ein Konflikt beim Zusammenführen", &[&name])
            } else {
                tf("„{}“: {} Konflikte beim Zusammenführen", &[&name, &count.to_string()])
            },
            vec![
                (t("Vorheriger Konflikt"), sel!(ideConflictPrevious:)),
                (t("Nächster Konflikt"), sel!(ideConflictNext:)),
            ],
        ),
        Notice::Git => {
            let caret = view.selectedRange().location;
            match &*view.ivars().file.conflict.borrow() {
                Some(State::Git(resolving)) => git::bar(resolving, &name, caret),
                _ => (String::new(), Vec::new()),
            }
        }
        Notice::Removed => (
            tf("„{}“ wurde auf der Platte gelöscht.", &[&name]),
            vec![
                (t("Sichern"), sel!(ideConflictSave:)),
                (t("Schließen"), sel!(ideConflictClose:)),
            ],
        ),
    });
    let bar = view.ivars().around.bar.borrow();
    let Some(bar) = bar.as_ref() else { return };
    match shown {
        Some((message, buttons)) => bar.show(view, &message, &buttons),
        None => bar.hide(),
    }
}

/// The file's version the bar is about, taken out of the view's state; the state stays if it is about something else.
fn changed_version(view: &EditorTextView) -> Option<FileContent> {
    let mut state = view.ivars().file.conflict.borrow_mut();
    match state.take() {
        Some(State::Changed(content)) => Some(content),
        other => {
            *state = other;
            None
        }
    }
}

/// Takes `disk` as the file's version and makes the text `text`, as one undo step.
fn adopt(view: &EditorTextView, disk: FileContent, text: &str) {
    let adopted = view.document_mut().adopt_disk(disk, text);
    match adopted {
        Ok(changes) => {
            view.apply_model_changes(&changes);
            update_dirty(view);
        }
        Err(error) => ide_core::diag::report("settling a change on disk", format!("{error:?}")),
    }
}

/// Opens a tab with the differences between the file's version and the editor's text.
pub(crate) fn show_differences(view: &EditorTextView) {
    let (Some(workspace), Some(path)) = (view.workspace(), view.document().path().map(ToOwned::to_owned)) else {
        return;
    };
    let state = view.ivars().file.conflict.borrow();
    let Some(State::Changed(disk)) = &*state else { return };
    let buffer = view.document().text().to_string();
    super::compare::show(view.cx(), &workspace, &path, &disk.text, &buffer);
}

/// Merges the file's changes into the editor's text against the version both started from: a clean merge as one undo
/// step, overlapping changes between conflict markers for the user to settle.
pub(crate) fn merge(view: &EditorTextView) {
    let Some(disk) = changed_version(view) else { return };
    let reconciliation = view.document().reconciliation(&disk);
    match reconciliation {
        Reconciliation::Merged(text) => {
            adopt(view, disk, &text);
            set(view, None);
        }
        Reconciliation::Conflict(conflict) => {
            let marked = conflict.with_markers(t("deine Fassung"), t("Fassung auf der Platte"));
            adopt(view, disk, &marked);
            set(view, Some(State::Marked(conflict.hunks().len())));
            go_to_conflict(view, true);
        }
        Reconciliation::KeepBuffer => {
            let text = view.document().text().to_string();
            adopt(view, disk, &text);
            set(view, None);
        }
        Reconciliation::Reload => {
            let text = disk.text.clone();
            adopt(view, disk, &text);
            set(view, None);
        }
    }
}

/// Makes the editor's text the file's version, as one undo step.
pub(crate) fn load(view: &EditorTextView) {
    let Some(disk) = changed_version(view) else { return };
    let text = disk.text.clone();
    adopt(view, disk, &text);
    set(view, None);
}

/// Keeps the editor's text, unsaved, against the file's version.
pub(crate) fn keep(view: &EditorTextView) {
    let Some(disk) = changed_version(view) else { return };
    let text = view.document().text().to_string();
    adopt(view, disk, &text);
    set(view, None);
}

/// Writes the text of a gone file anew.
pub(crate) fn save(view: &EditorTextView) {
    super::save_soon(view, false);
}

/// Closes the editor of a gone file once the user agreed.
pub(crate) fn close(view: &EditorTextView) {
    if let (Some(workspace), Some(tab)) = (view.workspace(), view.ivars().tab.get()) {
        workspace.close_tab(tab);
    }
}

pub(crate) fn is_gone(view: &EditorTextView) -> bool {
    matches!(*view.ivars().file.conflict.borrow(), Some(State::Removed))
}

/// Whether `view`, an editor of `cx` whose file is gone, may close, asked every time, saved or not, since its text may
/// be the file's last copy: the user let the text go, or saved it, after which `again` hears whether it was written.
pub(crate) fn may_close(
    cx: &crate::State,
    view: &EditorTextView,
    again: &super::closing::Again,
) -> super::closing::Answer {
    let answer = discard_question(view).run_modal();
    if answer == NSAlertFirstButtonReturn {
        super::closing::save_for(view, again)
    } else if answer == NSAlertSecondButtonReturn {
        super::closing::give_up(cx, view);
        super::closing::Answer::Yes
    } else {
        super::closing::Answer::No
    }
}

/// The question before the text of a gone file's editor goes; Return cancels, as with every loss that cannot be
/// undone.
fn discard_question(view: &EditorTextView) -> Alert {
    let name = view.document().path().map(display_name).unwrap_or_default();
    let (message, informative) = if view.document().has_own_changes() {
        (
            tf("Ungesicherte Änderungen an „{}“ verwerfen?", &[&name]),
            t("Ohne Sichern gehen deine Änderungen verloren."),
        )
    } else {
        (
            tf("„{}“ wurde gelöscht. Inhalt verwerfen?", &[&name]),
            t("Dieser Editor hält die letzte Kopie der Datei. „Sichern“ stellt sie wieder her."),
        )
    };
    Alert::new(view.mtm(), &message)
        .warning()
        .informative(informative)
        .button(t("Sichern"), Role::Plain)
        .button(t("Verwerfen"), Role::Destructive)
        .button(t("Abbrechen"), Role::CancelOnReturn)
}

/// The file now holds the editor's text: the bar about its change or its loss goes.
pub(crate) fn saved(view: &EditorTextView) {
    if model::settled_by_saving(view.ivars().file.conflict.borrow().as_ref()) {
        set(view, None);
    }
}

/// The text changed: while conflict markers are in it, they are counted or found again once typing rests.
pub(crate) fn text_changed(view: &EditorTextView) {
    if matches!(
        *view.ivars().file.conflict.borrow(),
        Some(State::Marked(_) | State::Git(_))
    ) {
        view.later(sel!(ideConflictRecount), 0.3);
    }
}

/// Counts the conflict markers left; the bar goes with the last.
pub(crate) fn recount(view: &EditorTextView) {
    git::follow(view);
    if !matches!(*view.ivars().file.conflict.borrow(), Some(State::Marked(_))) {
        return;
    }
    let count = merge::conflict_markers(&view.document().text().to_string()).len();
    set(view, (count > 0).then_some(State::Marked(count)));
}

/// Selects the next conflict marker after the selection, or the previous one before it, wrapping around.
pub(crate) fn go_to_conflict(view: &EditorTextView, forward: bool) {
    let range = {
        let document = view.document();
        let text = document.text();
        let marks = merge::conflict_markers(&text.to_string());
        let caret = text.utf16_to_byte(view.selectedRange().location).unwrap_or(0);
        let Some(at) = model::next_mark(&marks, caret, forward) else {
            return;
        };
        let line = text.line_of(at);
        let (Some(bytes), Ok(start)) = (text.line_content(line), text.byte_to_utf16(at)) else {
            return;
        };
        let end = text.byte_to_utf16(bytes.end).unwrap_or(start);
        NSRange::new(start, end - start)
    };
    view.setSelectedRange(range);
    view.scrollRangeToVisible(range);
    if let Some(window) = view.window() {
        window.makeFirstResponder(Some(view));
    }
}
