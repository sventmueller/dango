//! The rows of the workspaces panel: what each says, and its cell of the name over what tells the workspace from the
//! others, and the dot of what its documents report.

use std::path::PathBuf;

use ide_ui_common::ui_size;
use ide_ui_common::util::{activate, hide_from_voiceover, label, ns, symbol, symbol_at, tinted};
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSImageView, NSLayoutAttribute, NSLineBreakMode, NSStackView, NSStackViewGravity,
    NSTableView, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSEdgeInsets;
use splat_i18n::t;

/// The height of a row of two lines at the default interface size.
const ROW_HEIGHT: f64 = 42.0;
/// How far a row keeps from the list's trailing edge.
const ROW_INSET: f64 = 16.0;
/// Where a row starts against its cell, so that its name lines up with the panel's title.
const LEAD: f64 = 2.0;
/// The size of a row's status dot.
const DOT: f64 = 7.0;
/// The size of the ring around a row's status dot.
const RING: f64 = 10.0;

/// A workspace as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The workspace.
    pub id: WorkspaceId,
    /// The name it shows.
    pub title: String,
    /// Its folder, if it has one on this Mac.
    pub folder: Option<PathBuf>,
    /// The machine and folder of a remote workspace, which works there (E25).
    pub remote: Option<crate::model::Remote>,
    /// What its documents report.
    pub status: Status,
    /// Whether it is the workspace that shows.
    pub shown: bool,
}

/// What a workspace's documents report, as its row shows it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    /// Nothing works and nothing waits.
    #[default]
    Quiet,
    /// Something works.
    Working,
    /// Something waits for the user.
    Waiting,
}

/// Keeps `table`'s rows two lines high at the interface size the user chose.
pub(super) fn follow_row_height(table: &NSTableView) {
    ui_size::keep(table, ui_size::Aspect::Length, |table| {
        table.setRowHeight(ui_size::scaled(ROW_HEIGHT));
    });
}

/// The cell of `row`.
pub(super) fn cell(mtm: MainThreadMarker, row: &Row) -> Retained<NSView> {
    let title = label(mtm, &row.title);
    ui_size::set_system_font(&title, ide_ui_common::style::BODY);
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let detail_text = detail(row);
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
        left: 0.0,
        bottom: 0.0,
        right: ROW_INSET,
    });
    cell.addView_inGravity(&lines, NSStackViewGravity::Leading);
    if let Some((colour, words)) = status_words(row.status) {
        cell.addView_inGravity(&dot(mtm, &colour, words), NSStackViewGravity::Trailing);
    }
    // A stack view keeps its views inside its cell, so the row starts past the cell's leading edge from a view around it.
    let outer = NSView::new(mtm);
    cell.setTranslatesAutoresizingMaskIntoConstraints(false);
    outer.addSubview(&cell);
    activate([
        cell.leadingAnchor()
            .constraintEqualToAnchor_constant(&outer.leadingAnchor(), LEAD),
        cell.trailingAnchor().constraintEqualToAnchor(&outer.trailingAnchor()),
        cell.topAnchor().constraintEqualToAnchor(&outer.topAnchor()),
        cell.bottomAnchor().constraintEqualToAnchor(&outer.bottomAnchor()),
    ]);
    let cell = outer;
    if let Some(place) = place(row) {
        cell.setToolTip(Some(&ns(&place)));
    }
    cell.setAccessibilityElement(true);
    cell.setAccessibilityRole(Some(ide_ui_common::constant!(objc2_app_kit::NSAccessibilityGroupRole)));
    let spoken = [row.title.as_str(), detail_text.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    cell.setAccessibilityLabel(Some(&ns(&spoken)));
    cell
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

/// Where `row` works: its folder, shortened at home, or the machine and folder of a remote workspace.
fn place(row: &Row) -> Option<String> {
    match (&row.remote, &row.folder) {
        (Some(remote), _) => Some(remote.place()),
        (None, Some(folder)) => Some(ide_ui_common::panel::display_path(folder)),
        (None, None) => None,
    }
}

/// The second line of a row: the folder the user chose, shortened at home, or the machine and folder of a remote
/// workspace with its connection while that is not open, and what its documents report.
fn detail(row: &Row) -> String {
    let mut parts: Vec<String> = place(row).into_iter().collect();
    if let Some(remote) = &row.remote
        && remote.connection != crate::model::Connection::Connected
    {
        parts.push(remote.connection.spoken().to_string());
    }
    parts.extend(status_words(row.status).map(|(_, words)| words.to_string()));
    parts.join(" · ")
}

/// The dot's colour and what it means, as a tab's dot has them: red waits for the user, green works.
fn status_words(status: Status) -> Option<(Retained<NSColor>, &'static str)> {
    match status {
        Status::Quiet => None,
        Status::Working => Some((NSColor::systemGreenColor(), t("Arbeitet"))),
        Status::Waiting => Some((NSColor::systemRedColor(), t("Wartet auf dich"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Connection, Remote};

    fn row(remote: Option<Remote>) -> Row {
        Row {
            id: WorkspaceId::new(1),
            title: "project".into(),
            folder: remote.is_none().then(|| PathBuf::from("/src/project")),
            remote,
            status: Status::Quiet,
            shown: false,
        }
    }

    #[test]
    fn a_remote_workspaces_row_names_where_it_works_and_a_connection_that_is_not_open() {
        let remote = |connection| Remote {
            account: "sven@evo-1".into(),
            folder: "/opt/dango/repos/ts".into(),
            connection,
        };
        assert_eq!(
            detail(&row(Some(remote(Connection::Connected)))),
            "sven@evo-1:/opt/dango/repos/ts"
        );
        assert_eq!(
            detail(&row(Some(remote(Connection::Failed)))),
            format!("sven@evo-1:/opt/dango/repos/ts · {}", Connection::Failed.spoken())
        );
    }

    #[test]
    fn a_rows_second_line_names_the_chosen_folder_and_what_waits() {
        assert_eq!(detail(&row(None)), "/src/project");
        let waiting = Row {
            status: Status::Waiting,
            ..row(None)
        };
        assert_eq!(detail(&waiting), format!("/src/project · {}", t("Wartet auf dich")));
    }
}
