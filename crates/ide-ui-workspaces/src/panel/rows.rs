//! The rows of the workspaces panel: what each says, and its cell of the name over what tells the workspace from the
//! others, and the dot of what its documents report.

use std::path::PathBuf;

use ide_ui_common::ui_size;
use ide_ui_common::util::{activate, hide_from_voiceover, label, ns, symbol, symbol_at, tinted};
use ide_ui_common::workspace_host::{AgentStatus, WorkspaceId};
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
/// The height of a server's heading at the default interface size.
const HEADING_HEIGHT: f64 = 28.0;
/// How far a row keeps from the list's trailing edge.
const ROW_INSET: f64 = 16.0;
/// Where a row starts against its cell, so that its name lines up with the panel's title.
const LEAD: f64 = 2.0;
const DOT: f64 = 7.0;
/// The size of the ring around a row's status dot.
const RING: f64 = 10.0;

/// A workspace as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: WorkspaceId,
    /// The name it shows.
    pub title: String,
    /// Its folder, if it has one on this Mac.
    pub folder: Option<PathBuf>,
    /// The machine and folder of a remote workspace, which works there.
    pub remote: Option<crate::model::Remote>,
    /// What its documents report.
    pub status: Status,
    /// Whether it is the workspace that shows.
    pub shown: bool,
    /// Its folder is trusted on the iPhone's word, which its tooltip and menu say (docs/phase-25.md, R141).
    pub trusted_on_phone: bool,
}

/// A line of the list: the heading of a server's workspaces, or a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Item {
    /// A heading, with the key of its server, `None` for this Mac's own.
    Heading {
        server: Option<String>,
        title: String,
        detail: Option<String>,
        why: Option<String>,
        /// Whether a workspace can be made on its server.
        takes_new: bool,
    },
    Row(Row),
}

/// The lines of `rows`, this Mac's workspaces, and of `sections`, those of added servers: headings only while there
/// are added servers.
pub(super) fn items(rows: Vec<Row>, sections: Vec<super::host::Section>) -> Vec<Item> {
    if sections.is_empty() {
        return rows.into_iter().map(Item::Row).collect();
    }
    let mut items = vec![Item::Heading {
        server: None,
        title: t("Dieser Mac").to_owned(),
        detail: None,
        why: None,
        takes_new: false,
    }];
    items.extend(rows.into_iter().map(Item::Row));
    for section in sections {
        items.push(Item::Heading {
            server: Some(section.server),
            title: section.title,
            detail: section.detail,
            why: section.why,
            takes_new: section.takes_new,
        });
        items.extend(section.rows.into_iter().map(Item::Row));
    }
    items
}

/// The lines whose cells differ between `old` and `new`; `None` where lines came, went or changed places. Which
/// workspace shows is the list's selection, not part of its cell.
pub(super) fn changed(old: &[Item], new: &[Item]) -> Option<Vec<usize>> {
    let same_place = |(old, new): (&Item, &Item)| match (old, new) {
        (Item::Row(old), Item::Row(new)) => old.id == new.id,
        (Item::Heading { server: old, .. }, Item::Heading { server: new, .. }) => old == new,
        _ => false,
    };
    if old.len() != new.len() || !old.iter().zip(new).all(same_place) {
        return None;
    }
    let same_cell = |old: &Item, new: &Item| match (old, new) {
        (Item::Row(old), Item::Row(new)) => {
            *old == Row {
                shown: old.shown,
                ..new.clone()
            }
        }
        _ => old == new,
    };
    let differs = |(at, (old, new)): (usize, (&Item, &Item))| (!same_cell(old, new)).then_some(at);
    Some(old.iter().zip(new).enumerate().filter_map(differs).collect())
}

/// The cell of a heading: its title and, after it, how its connection stands, with `plus` at its end, which makes a
/// workspace on its server.
pub(super) fn heading_cell(
    mtm: MainThreadMarker,
    title: &str,
    detail: Option<&str>,
    plus: Option<Retained<objc2_app_kit::NSButton>>,
) -> Retained<NSView> {
    let text = match detail {
        Some(detail) => format!("{title} · {detail}"),
        None => title.to_owned(),
    };
    let heading = label(mtm, &text);
    ui_size::set_system_font(&heading, ide_ui_common::style::SMALL);
    heading.setTextColor(Some(&NSColor::secondaryLabelColor()));
    heading.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let outer = NSView::new(mtm);
    heading.setTranslatesAutoresizingMaskIntoConstraints(false);
    outer.addSubview(&heading);
    activate([
        heading
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&outer.leadingAnchor(), LEAD),
        heading
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&outer.trailingAnchor(), -ROW_INSET),
        heading
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&outer.bottomAnchor(), -4.0),
    ]);
    if let Some(plus) = plus {
        plus.setTranslatesAutoresizingMaskIntoConstraints(false);
        outer.addSubview(&plus);
        activate([
            plus.trailingAnchor()
                .constraintEqualToAnchor_constant(&outer.trailingAnchor(), -ROW_INSET),
            plus.centerYAnchor().constraintEqualToAnchor(&heading.centerYAnchor()),
        ]);
    }
    outer.setAccessibilityElement(true);
    outer.setAccessibilityRole(Some(ide_ui_common::constant!(objc2_app_kit::NSAccessibilityGroupRole)));
    outer.setAccessibilityLabel(Some(&ns(&text)));
    outer
}

/// The height of a heading at the interface size the user chose.
pub(super) fn heading_height() -> f64 {
    ui_size::scaled(HEADING_HEIGHT)
}

/// What a workspace's documents report, as its row shows it, the most pressing last.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// Nothing works and nothing waits.
    #[default]
    Quiet,
    Working,
    /// Something ended with an error.
    Failed,
    /// Something waits for the user.
    Waiting,
}

impl Status {
    /// What documents of `statuses` report together: the most pressing of them.
    pub fn of(statuses: impl IntoIterator<Item = AgentStatus>) -> Status {
        let reported = |status| match status {
            AgentStatus::Idle | AgentStatus::Attention => Status::Quiet,
            AgentStatus::Running => Status::Working,
            AgentStatus::Failed => Status::Failed,
            AgentStatus::Waiting => Status::Waiting,
        };
        statuses.into_iter().map(reported).max().unwrap_or_default()
    }
}

/// Keeps `table`'s rows two lines high at the interface size the user chose.
pub(super) fn follow_row_height(table: &NSTableView) {
    ui_size::keep(table, ui_size::Aspect::Length, |table| {
        table.setRowHeight(ui_size::scaled(ROW_HEIGHT));
    });
}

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
    if let Some(tip) = tip(row) {
        cell.setToolTip(Some(&ns(&tip)));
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

/// The tooltip of a row: where it works, and that the iPhone trusted it.
fn tip(row: &Row) -> Option<String> {
    let phone = row.trusted_on_phone.then(|| t("Vom iPhone vertraut").to_owned());
    let lines: Vec<String> = place(row).into_iter().chain(phone).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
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

/// The dot's colour and what it means, as a tab's dot has them: red waits for the user or failed, green works.
fn status_words(status: Status) -> Option<(Retained<NSColor>, &'static str)> {
    match status {
        Status::Quiet => None,
        Status::Working => Some((NSColor::systemGreenColor(), t("Arbeitet"))),
        Status::Failed => Some((NSColor::systemRedColor(), t("Fehlgeschlagen"))),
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
            trusted_on_phone: false,
        }
    }

    #[test]
    fn a_row_the_iphone_trusted_says_so_in_its_tooltip() {
        assert_eq!(tip(&row(None)).as_deref(), Some("/src/project"));
        let trusted = Row {
            trusted_on_phone: true,
            ..row(None)
        };
        assert_eq!(
            tip(&trusted),
            Some(format!("/src/project\n{}", t("Vom iPhone vertraut")))
        );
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

    #[test]
    fn a_failed_agent_says_so_and_only_one_that_waits_is_more_pressing() {
        use AgentStatus::{Attention, Failed, Idle, Running, Waiting};
        assert_eq!(Status::of([Running, Failed, Idle]), Status::Failed);
        assert_eq!(Status::of([Failed, Waiting, Running]), Status::Waiting);
        assert_eq!(Status::of([Idle, Running]), Status::Working);
        assert_eq!(Status::of([Attention]), Status::Quiet);
        assert_eq!(Status::of([]), Status::Quiet);
        let failed = Row {
            status: Status::Failed,
            ..row(None)
        };
        assert_eq!(detail(&failed), format!("/src/project · {}", t("Fehlgeschlagen")));
    }

    #[test]
    fn headings_show_only_once_a_server_was_added_and_this_macs_come_first() {
        let rows = vec![row(None)];
        assert_eq!(items(rows.clone(), Vec::new()), vec![Item::Row(row(None))]);
        let section = crate::panel::Section {
            server: "me@box".into(),
            title: "me@box".into(),
            detail: Some("offline".into()),
            why: None,
            takes_new: true,
            rows: vec![Row {
                id: WorkspaceId::new(7),
                ..row(None)
            }],
        };
        let shown = items(rows, vec![section]);
        assert_eq!(shown.len(), 4);
        assert!(matches!(&shown[0], Item::Heading { server: None, .. }));
        assert_eq!(shown[1], Item::Row(row(None)));
        assert!(matches!(&shown[2], Item::Heading { server: Some(key), detail: Some(_), .. } if key == "me@box"));
        assert!(matches!(&shown[3], Item::Row(row) if row.id == WorkspaceId::new(7)));
    }

    #[test]
    fn only_the_lines_whose_cells_differ_are_made_anew() {
        let at = |id| Row {
            id: WorkspaceId::new(id),
            ..row(None)
        };
        let old = items(vec![at(1), at(2), at(3)], Vec::new());
        assert_eq!(changed(&old, &old), Some(Vec::new()));
        let shows = Row { shown: true, ..at(1) };
        assert_eq!(
            changed(&old, &items(vec![shows, at(2), at(3)], Vec::new())),
            Some(Vec::new())
        );
        let waits = Row {
            status: Status::Waiting,
            ..at(2)
        };
        assert_eq!(
            changed(&old, &items(vec![at(1), waits, at(3)], Vec::new())),
            Some(vec![1])
        );
        assert_eq!(changed(&old, &items(vec![at(2), at(1), at(3)], Vec::new())), None);
        assert_eq!(changed(&old, &items(vec![at(1), at(2)], Vec::new())), None);
    }
}
