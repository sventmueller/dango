//! The welcome page of a window without a folder: what to open, and the folders opened recently.

use std::path::PathBuf;

use ide_core::settings::{State, remembered};
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSColor, NSFont, NSLayoutAttribute, NSStackView, NSUserInterfaceLayoutOrientation, NSView,
};
use splat_i18n::t;

use super::super::WindowController;
use super::layout;
use crate::util::{borderless_button, label, ns};

/// How many recent folders the welcome tab lists.
const SHOWN_RECENT: usize = 8;

/// The recent folders that still exist, as the welcome tab lists them.
pub(crate) fn recent_folders() -> Vec<PathBuf> {
    State::load_user()
        .get(&remembered::RECENT_PROJECTS)
        .into_iter()
        .filter(|p| p.is_dir())
        .take(SHOWN_RECENT)
        .collect()
}

/// Fills `view` with the page, whose recent folders `target` opens.
pub(super) fn fill(target: &WindowController, view: &NSView) {
    let mtm = target.mtm();
    let title = layout::title(mtm, ide_product::NAME);
    let tagline = label(mtm, t("Code, Terminal und Agenten in einem Fenster."));
    tagline.setTextColor(Some(&NSColor::secondaryLabelColor()));
    let header = layout::header(mtm, &[&title, &tagline]);

    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(ide_ui_common::style::space::L);
    let starts = label(mtm, t("Loslegen"));
    starts.setFont(Some(&NSFont::boldSystemFontOfSize(ide_ui_common::style::HEADING)));
    stack.addArrangedSubview(&starts);
    stack.setCustomSpacing_afterView(ide_ui_common::style::space::M, &starts);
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

    let recent = recent_folders();
    if !recent.is_empty() {
        let heading = label(mtm, t("Zuletzt geöffnet"));
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(ide_ui_common::style::HEADING)));
        stack.addArrangedSubview(&heading);
        stack.setCustomSpacing_afterView(ide_ui_common::style::space::GROUP, &steps);
        for (index, folder) in recent.iter().enumerate() {
            let entry = borderless_button(
                mtm,
                &crate::app::display_path(folder),
                Some(target),
                sel!(ideOpenWelcomeRecent:),
            );
            entry.setTag(isize::try_from(index).unwrap_or(-1));
            entry.setContentTintColor(Some(&NSColor::linkColor()));
            entry.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
            stack.addArrangedSubview(&entry);
        }
    }
    layout::place(view, &header, &stack);
}
