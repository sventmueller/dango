//! The welcome page of a window without a folder: what to open, and the folders opened recently.

use std::path::PathBuf;

use dispatch2::MainThreadBound;
use ide_core::settings::{State, remembered};
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSFont, NSLayoutAttribute, NSStackView, NSTextField, NSUserInterfaceItemIdentification,
    NSUserInterfaceLayoutOrientation, NSView,
};
use splat_i18n::t;

use super::super::WindowController;
use super::layout;
use crate::util::{borderless_button, label, ns};
use ide_ui_common::{paint, scale};

/// How many recent folders the welcome tab lists.
const SHOWN_RECENT: usize = 8;

/// The recent folder that `button` of the page opens.
pub(crate) fn folder_of(button: &NSButton) -> Option<PathBuf> {
    button.identifier().map(|folder| PathBuf::from(folder.to_string()))
}

/// Fills `view` with the page, whose recent folders `target` opens.
pub(super) fn fill(target: &WindowController, view: &NSView) {
    let mtm = target.mtm();
    let title = layout::title(mtm, ide_product::NAME);
    let tagline = label(mtm, t("Code, Terminal und Agenten in einem Fenster."));
    tagline.setTextColor(Some(&paint::text_muted()));
    let header = layout::header(mtm, &[&title, &tagline]);

    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(ide_ui_common::style::space::L);
    let starts = label(mtm, t("Loslegen"));
    starts.setFont(Some(&NSFont::boldSystemFontOfSize(ide_ui_common::style::HEADING)));
    stack.addArrangedSubview(&starts);
    scale::set_room_after(&stack, ide_ui_common::style::space::M, &starts);
    // SAFETY: A nil target sends the action along the responder chain, which ends at the app delegate that answers it.
    let open = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(t("Ordner öffnen …")), None, Some(sel!(ideOpenFolder:)), mtm)
    };
    open.setBezelStyle(NSBezelStyle::Push);
    open.setImage(crate::util::symbol("folder", t("Ordner öffnen …")).as_deref());
    open.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageLeading);
    open.setKeyEquivalent(&ns("\r"));
    // SAFETY: A nil target sends the action along the responder chain, which ends at the app delegate that answers it.
    let server = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(t("Server hinzufügen …")), None, Some(sel!(ideAddServer:)), mtm)
    };
    server.setBezelStyle(NSBezelStyle::Push);
    server.setImage(crate::util::symbol("server.rack", t("Server hinzufügen …")).as_deref());
    server.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageLeading);
    let steps = NSStackView::new(mtm);
    steps.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    steps.setSpacing(ide_ui_common::style::space::M);
    steps.addArrangedSubview(&open);
    steps.addArrangedSubview(&server);
    stack.addArrangedSubview(&steps);

    let recent = State::load_user().get(&remembered::RECENT_PROJECTS);
    if !recent.is_empty() {
        let heading = label(mtm, t("Zuletzt geöffnet"));
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(ide_ui_common::style::HEADING)));
        stack.addArrangedSubview(&heading);
        scale::set_room_after(&stack, ide_ui_common::style::space::GROUP, &steps);
        let mut entries = Vec::with_capacity(recent.len());
        for (index, folder) in recent.iter().enumerate() {
            let entry = borderless_button(
                mtm,
                &ide_ui_common::panel::display_path(folder),
                Some(target),
                sel!(ideOpenWelcomeRecent:),
            );
            entry.setIdentifier(Some(&ns(&folder.to_string_lossy())));
            entry.setHidden(index >= SHOWN_RECENT);
            entry.setContentTintColor(Some(&paint::link()));
            entry.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
            stack.addArrangedSubview(&entry);
            entries.push(objc2::rc::Weak::from_retained(&entry));
        }
        let shown = MainThreadBound::new((objc2::rc::Weak::from_retained(&heading), entries), mtm);
        ide_ui_common::disk::asked(
            &ide_core::lane::PREVIEW,
            "looking for the recent folders",
            move || recent.iter().map(|folder| folder.is_dir()).collect(),
            move |there: Vec<bool>| {
                if let Some(mtm) = ide_core::main_thread::marker() {
                    let (heading, entries) = shown.into_inner(mtm);
                    show_first(heading.load().as_deref(), &entries, &there);
                }
            },
        );
    }
    layout::place(view, &header, &stack);
}

/// Shows the first of `entries` whose folder is `there`, and `heading` above them if there is one.
fn show_first(heading: Option<&NSTextField>, entries: &[objc2::rc::Weak<NSButton>], there: &[bool]) {
    let mut left = SHOWN_RECENT;
    for (entry, there) in entries.iter().zip(there) {
        let shows = *there && left > 0;
        left -= usize::from(shows);
        if let Some(entry) = entry.load() {
            entry.setHidden(!shows);
        }
    }
    if let Some(heading) = heading {
        heading.setHidden(left == SHOWN_RECENT);
    }
}
