//! The rows of the workspaces panel: what each says, and its cell of the folder's symbol, the name over the folder and
//! its branch, and the dot of what its documents report.

use std::path::PathBuf;

use ide_ui_common::ui_size;
use ide_ui_common::util::{activate, hide_from_voiceover, symbol_at, tinted};
use ide_ui_common::workspace_host::WindowId;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSImageView, NSLayoutAttribute, NSLineBreakMode, NSStackView, NSStackViewGravity,
    NSTableView, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSEdgeInsets;
use splat_i18n::t;

use crate::util::{label, ns, symbol};
use crate::window::WindowController;
use crate::window::workspaces::{self, Status};

/// The height of a row of two lines at the default interface size.
const ROW_HEIGHT: f64 = 38.0;
/// How far a row keeps from the list's edges.
const ROW_INSET: f64 = 4.0;
/// The size of a row's status dot.
const DOT: f64 = 7.0;
/// The size of the ring around a row's status dot.
const RING: f64 = 10.0;

/// A workspace as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) id: WindowId,
    pub(crate) title: String,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) status: Status,
    /// Whether it is the workspace that shows.
    pub(crate) shown: bool,
}

/// The rows of `controller`'s group, in its order.
pub(super) fn of(controller: &WindowController) -> Vec<Row> {
    let selected = controller.context().workspaces().of(controller.id()).selected();
    workspaces::members(controller)
        .iter()
        .map(|member| {
            let folder = member.project();
            Row {
                id: member.id(),
                title: workspaces::title_of(member),
                folder,
                status: member.workspace_status(),
                shown: selected.map_or(member.id() == controller.id(), |id| id == member.id().get()),
            }
        })
        .collect()
}

/// Keeps `table`'s rows two lines high at the interface size the user chose.
pub(super) fn follow_row_height(table: &NSTableView) {
    ui_size::keep(table, ui_size::Aspect::Length, |table| {
        table.setRowHeight(ui_size::scaled(ROW_HEIGHT));
    });
}

/// The cell of `row`, its folder on `branch`.
pub(super) fn cell(mtm: MainThreadMarker, row: &Row, branch: Option<String>) -> Retained<NSView> {
    let icon = NSImageView::new(mtm);
    ui_size::follow_symbol_image(
        &icon,
        if row.folder.is_some() { "folder" } else { "macwindow" },
        &row.title,
    );
    icon.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    let title = label(mtm, &row.title);
    ui_size::set_system_font(&title, ide_ui_common::style::BODY);
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let detail_text = detail(row, branch.as_deref());
    let detail = label(mtm, &detail_text);
    ui_size::set_system_font(&detail, ide_ui_common::style::SMALL);
    detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
    detail.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    let lines = NSStackView::new(mtm);
    lines.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    lines.setAlignment(NSLayoutAttribute::Leading);
    lines.setSpacing(ide_ui_common::style::space::NONE);
    lines.addArrangedSubview(&title);
    lines.addArrangedSubview(&detail);
    for text in [&*title, &*detail] {
        text.setContentCompressionResistancePriority_forOrientation(
            200.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
    }
    let cell = NSStackView::new(mtm);
    cell.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    ui_size::follow_spacing(&cell, ide_ui_common::style::space::S);
    cell.setEdgeInsets(NSEdgeInsets {
        top: 0.0,
        left: ROW_INSET,
        bottom: 0.0,
        right: ROW_INSET,
    });
    cell.addView_inGravity(&icon, NSStackViewGravity::Leading);
    cell.addView_inGravity(&lines, NSStackViewGravity::Leading);
    let words = status_words(row.status);
    if let Some((colour, words)) = &words {
        cell.addView_inGravity(&dot(mtm, colour, words), NSStackViewGravity::Trailing);
    }
    cell.setAccessibilityElement(true);
    cell.setAccessibilityRole(Some(crate::util::constant!(objc2_app_kit::NSAccessibilityGroupRole)));
    let spoken = [
        Some(row.title.as_str()),
        Some(detail_text.as_str()),
        words.as_ref().map(|(_, words)| *words),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(", ");
    cell.setAccessibilityLabel(Some(&ns(&spoken)));
    cell.into_super()
}

/// The dot of `colour`, which means `words`, with a white ring on the emphasized selection.
fn dot(mtm: MainThreadMarker, colour: &NSColor, words: &str) -> Retained<NSImageView> {
    // AppKit draws a template white on the emphasized selection, whatever its tint: the ring needs that, the dot may not.
    let ring = NSImageView::new(mtm);
    ring.setImage(symbol("circle.fill", words).as_deref());
    ui_size::follow_image_symbol(&ring, RING);
    ring.setContentTintColor(Some(&NSColor::clearColor()));
    ring.setToolTip(Some(&ns(words)));
    let dot = NSImageView::new(mtm);
    let colour = colour.retain();
    ui_size::keep(&*dot, ui_size::Aspect::Symbol, move |dot: &NSImageView| {
        let image = symbol_at("circle.fill", "", ui_size::scaled(DOT));
        dot.setImage(image.map(|image| tinted(&image, &colour)).as_deref());
    });
    hide_from_voiceover(&dot);
    dot.setTranslatesAutoresizingMaskIntoConstraints(false);
    ring.addSubview(&dot);
    activate([
        dot.centerXAnchor().constraintEqualToAnchor(&ring.centerXAnchor()),
        dot.centerYAnchor().constraintEqualToAnchor(&ring.centerYAnchor()),
    ]);
    ring
}

/// The second line of a row: the folder, shortened at home, and its branch.
fn detail(row: &Row, branch: Option<&str>) -> String {
    let Some(folder) = &row.folder else {
        return String::new();
    };
    let path = crate::app::display_path(folder);
    match branch {
        Some(branch) => format!("{path} · {branch}"),
        None => path,
    }
}

/// The dot's colour and what it means, as a tab's dot has them: red waits for the user, green works.
fn status_words(status: Status) -> Option<(Retained<NSColor>, &'static str)> {
    match status {
        Status::Quiet => None,
        Status::Working => Some((NSColor::systemGreenColor(), t("Arbeitet"))),
        Status::Waiting => Some((NSColor::systemRedColor(), t("Wartet auf dich"))),
    }
}
