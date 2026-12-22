//! The rows: what each shows, which one is selected and who picked it, the switches of their panels with the number
//! of changed files, the connection of a remote workspace in its second line, the dot of their agents, and the settings
//! at the foot.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use ide_ui_workspaces::{Connection, Panel, Remote, Status, Workspace};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackgroundStyle, NSButton, NSColor, NSImageView, NSScrollView, NSTableCellView, NSTextField,
    NSView,
};
use objc2_foundation::NSIndexSet;
use splat_i18n::t;

use crate::fixture::{Fixture, Heard, agent, button, click, find, home, same_color, shows, terminal, texts, workspace};

pub(crate) fn run(mtm: MainThreadMarker) {
    let fixture = Fixture::new(mtm);
    footer(&fixture);
    let rows = vec![
        terminal(1),
        workspace(2, "dango", "Repos/dango", Some("main")),
        Workspace {
            tabs: vec![agent(Status::Running)],
            ..workspace(3, "notes", "notes", None)
        },
    ];
    content(&fixture, &rows);
    selection(&fixture, &rows);
    switches(&fixture, &rows);
    remote(&fixture, &rows);
    order_and_size(&fixture, &rows);
}

/// The settings button sits at the bottom left below the list and opens the settings once the app says how.
fn footer(fixture: &Fixture) {
    assert_eq!(fixture.table.numberOfRows(), 0, "a new sidebar lists nothing");
    let gear = button(&fixture.container, sel!(termSidebarSettings:));
    // Constraints place a button's alignment rectangle, which leaves out the bezel's shadow.
    let frame = gear.alignmentRectForFrame(gear.frame());
    assert!(
        (frame.origin.x - 6.0).abs() < 0.5 && (frame.origin.y - 6.0).abs() < 0.5,
        "the gear keeps its inset from the bottom left: {frame:?}"
    );
    let list = find::<NSScrollView>(&fixture.container).expect("the list scrolls");
    assert!(
        (list.frame().origin.y - (frame.origin.y + frame.size.height + 2.0)).abs() < 0.5,
        "the list ends just above the gear"
    );
    let tip = fixture.sidebar.press_settings();
    assert!(
        tip.is_some_and(|tip| !tip.is_empty()),
        "the gear shows with its tooltip"
    );
    assert!(
        fixture.take().is_empty(),
        "the gear does nothing before the app says what it opens"
    );
    let heard = fixture.heard.clone();
    fixture
        .sidebar
        .on_settings(move || heard.borrow_mut().push(Heard::Settings));
    fixture.sidebar.press_settings();
    assert_eq!(fixture.take(), [Heard::Settings], "the gear opens the settings");
}

/// Each row shows its name and the second line, the folder from `~` and the branch, and reads both to VoiceOver.
fn content(fixture: &Fixture, rows: &[Workspace]) {
    let home = home();
    fixture.show(rows, Some(2));
    assert_eq!(fixture.table.numberOfRows(), 3);
    assert_eq!(fixture.table.selectedRow(), 1, "the app's workspace is selected");
    assert_eq!(fixture.sidebar.selected(), Some(2));
    assert!(
        fixture.take().is_empty(),
        "the app's own selection is no pick of the user"
    );
    assert_eq!(
        texts(&fixture.cell(0)),
        ["Terminal"],
        "the Terminal in the home folder has no second line"
    );
    assert_eq!(
        texts(&fixture.cell(1)),
        ["dango", "~/Repos/dango · main"],
        "a row shows its name over its folder and branch"
    );
    for (at, row) in rows.iter().enumerate() {
        assert_eq!(
            fixture.cell(at).accessibilityLabel().map(|label| label.to_string()),
            Some(row.spoken(&home)),
            "row {at} reads its workspace"
        );
    }
    let dot = |at: usize| {
        crate::fixture::all::<NSImageView>(&fixture.cell(at))
            .into_iter()
            .find(|view| shows(view))
    };
    assert!(dot(1).is_none(), "a row without agents at work has no dot");
    let working = dot(2).expect("a row whose agent works has a dot");
    assert!(same_color(working.contentTintColor(), &NSColor::systemGreenColor()));
    let mut waiting = rows.to_vec();
    waiting[2].tabs = vec![agent(Status::Waiting)];
    fixture.show(&waiting, Some(2));
    let waits = dot(2).expect("a row whose agent waits has a dot");
    assert!(
        same_color(waits.contentTintColor(), &NSColor::systemRedColor()),
        "an agent that waits for the user turns the dot red"
    );
    let mut renamed = waiting.clone();
    renamed[1].name = "dango-2".into();
    fixture.show(&renamed, Some(2));
    assert_eq!(texts(&fixture.cell(1))[0], "dango-2", "a row shows a new name in place");
    fixture.show(rows, Some(2));
    assert_eq!(texts(&fixture.cell(1))[0], "dango");
}

/// A row the user selects is told to the app once; the app's own selection is not.
fn selection(fixture: &Fixture, rows: &[Workspace]) {
    fixture
        .table
        .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(2), false);
    assert_eq!(
        fixture.take(),
        [Heard::Picked(3)],
        "the user picked the third workspace"
    );
    assert_eq!(fixture.sidebar.selected(), Some(3));
    fixture.show(rows, Some(2));
    assert_eq!(fixture.table.selectedRow(), 1, "the app moves the selection back");
    assert!(fixture.take().is_empty(), "the app's selection is not told back to it");
    let selectable = |row: isize| -> bool {
        // SAFETY: The table delegate's method, with the sidebar's own table and a row number.
        unsafe { msg_send![&*fixture.source(), tableView: &*fixture.table, shouldSelectRow: row] }
    };
    assert!(selectable(0) && selectable(2), "every row can be selected");
    assert!(!selectable(3) && !selectable(-1), "nothing past the rows can");
    // SAFETY: The table delegate's method, with the sidebar's own table and a row number.
    let height: f64 = unsafe { msg_send![&*fixture.source(), tableView: &*fixture.table, heightOfRow: 0isize] };
    assert!(height > 20.0, "a row has room for two lines: {height}");
}

/// The rows' switches open and close the panels, the Git switch only in a repository, in the accent colour while
/// open and white on the emphasized selection, with the number of changed files beside it.
fn switches(fixture: &Fixture, rows: &[Workspace]) {
    assert!(
        crate::fixture::all::<NSButton>(&fixture.cell(1)).is_empty(),
        "rows have no switches before the panels exist"
    );
    let heard = fixture.heard.clone();
    fixture
        .sidebar
        .on_panel_toggle(move |id, panel| heard.borrow_mut().push(Heard::Toggled(id, panel)));
    fixture.lay_out();
    let git = |at: usize| button(&fixture.cell(at), sel!(termSidebarToggleGit:));
    let files = |at: usize| button(&fixture.cell(at), sel!(termSidebarToggleFiles:));
    assert!(
        shows(&git(1)) && shows(&files(1)),
        "a repository's row has both switches"
    );
    assert!(
        !shows(&git(2)) && shows(&files(2)),
        "a folder outside a repository has no Git switch"
    );
    click(&files(1));
    click(&git(1));
    assert_eq!(
        fixture.take(),
        [Heard::Toggled(2, Panel::Files), Heard::Toggled(2, Panel::Git)],
        "the switches toggle their panels of their workspace"
    );

    let mut open = rows.to_vec();
    open[1].panels = vec![Panel::Git];
    fixture.show(&open, Some(2));
    assert!(
        same_color(git(1).contentTintColor(), &NSColor::controlAccentColor()),
        "an open panel's switch is tinted"
    );
    assert!(same_color(files(1).contentTintColor(), &NSColor::secondaryLabelColor()));
    let label = git(1)
        .accessibilityLabel()
        .map(|label| label.to_string())
        .unwrap_or_default();
    assert!(
        label.ends_with(t("geöffnet")),
        "VoiceOver hears the panel is open: {label}"
    );
    let cell: Retained<NSTableCellView> = fixture.cell(1).downcast().expect("a row is a table cell");
    let (own_git, own_files) = (
        button(&cell, sel!(termSidebarToggleGit:)),
        button(&cell, sel!(termSidebarToggleFiles:)),
    );
    cell.setBackgroundStyle(NSBackgroundStyle::Emphasized);
    let white = NSColor::alternateSelectedControlTextColor();
    assert!(
        same_color(own_git.contentTintColor(), &white),
        "the emphasized selection turns the switches white"
    );
    assert!(same_color(own_files.contentTintColor(), &white));
    cell.setBackgroundStyle(NSBackgroundStyle::Normal);
    assert!(same_color(own_git.contentTintColor(), &NSColor::controlAccentColor()));
    assert!(same_color(
        own_files.contentTintColor(),
        &NSColor::secondaryLabelColor()
    ));

    let mut counted = open.clone();
    counted[1].changes = 12;
    fixture.show(&counted, Some(2));
    assert_eq!(
        git(1).title().to_string(),
        "12",
        "the Git switch counts the changed files"
    );
    let label = git(1)
        .accessibilityLabel()
        .map(|label| label.to_string())
        .unwrap_or_default();
    assert!(label.contains("12"), "VoiceOver hears the count: {label}");
    let mut fewer = counted.clone();
    fewer[1].changes = 0;
    fewer[2].changes = 3;
    fixture.show(&fewer, Some(2));
    assert_eq!(git(1).title().to_string(), "", "no changes, no number");
    fixture.show(&open, Some(2));
    assert_eq!(
        git(1).title().to_string(),
        "",
        "without any count the switch is its symbol alone"
    );

    let pencil = |at: usize| button(&fixture.cell(at), sel!(termSidebarEditName:));
    assert!(!shows(&pencil(0)), "the Terminal cannot be renamed");
    assert!(shows(&pencil(1)), "a workspace has the pencil that renames it");
}

/// A remote workspace's second line reads `ssh://` before the place on the server, coloured by how the connection is
/// and white on the emphasized selection, with the account and the state in its tooltip and for VoiceOver; the row has
/// no switch of its own for the connection, whose items its context menu holds.
fn remote(fixture: &Fixture, rows: &[Workspace]) {
    let tints = [
        (Connection::Connected, NSColor::secondaryLabelColor()),
        (Connection::Connecting, NSColor::tertiaryLabelColor()),
        (Connection::Disconnected, NSColor::systemOrangeColor()),
        (Connection::Failed, NSColor::systemRedColor()),
    ];
    let second = |cell: &NSView| {
        crate::fixture::all::<NSTextField>(cell)
            .into_iter()
            .filter(|field| shows(field))
            .nth(1)
            .expect("the row has a second line")
    };
    let remote_row = |connection| Workspace {
        remote: Some(Remote {
            account: "me@box".into(),
            folder: String::new(),
            connection,
        }),
        panels: vec![Panel::Files],
        ..workspace(4, "box", "box", None)
    };
    for (connection, tint) in tints {
        let mut remote = rows.to_vec();
        remote.push(remote_row(connection));
        fixture.show(&remote, Some(2));
        let cell = fixture.cell(3);
        let switches: Vec<_> = crate::fixture::all::<NSButton>(&cell)
            .into_iter()
            .filter(|button| shows(button) && button.action() != Some(sel!(termSidebarEditName:)))
            .collect();
        assert_eq!(switches.len(), 2, "a remote workspace has only the panels' switches");
        assert_eq!(
            texts(&cell),
            ["box", "ssh://me@box:~"],
            "the second line is the place on the server"
        );
        let detail = second(&cell);
        assert!(same_color(detail.textColor(), &tint), "{connection:?} has its colour");
        let tip = detail.toolTip().map(|tip| tip.to_string()).unwrap_or_default();
        assert!(
            tip.contains("me@box") && tip.contains(connection.spoken()),
            "the tooltip names the account and the state: {tip}"
        );
        let spoken = cell
            .accessibilityLabel()
            .map(|label| label.to_string())
            .unwrap_or_default();
        assert!(
            spoken.contains(connection.spoken()),
            "VoiceOver hears the state: {spoken}"
        );
        assert!(
            shows(&button(&cell, sel!(termSidebarToggleGit:))),
            "Git runs on the server, its switch shows"
        );
        let files = button(&cell, sel!(termSidebarToggleFiles:));
        assert!(same_color(files.contentTintColor(), &NSColor::controlAccentColor()));
    }

    let mut failed = rows.to_vec();
    failed.push(remote_row(Connection::Failed));
    fixture.show(&failed, Some(2));
    let cell: Retained<NSTableCellView> = fixture.cell(3).downcast().expect("a row is a table cell");
    cell.setBackgroundStyle(NSBackgroundStyle::Emphasized);
    assert!(
        same_color(second(&cell).textColor(), &NSColor::alternateSelectedControlTextColor()),
        "the emphasized selection turns the second line white"
    );
    cell.setBackgroundStyle(NSBackgroundStyle::Normal);
    assert!(same_color(second(&cell).textColor(), &NSColor::systemRedColor()));

    let mut local = rows.to_vec();
    local.push(workspace(4, "box", "box", Some("main")));
    fixture.show(&local, Some(2));
    let detail = second(&fixture.cell(3));
    assert!(
        same_color(detail.textColor(), &NSColor::secondaryLabelColor()),
        "a local workspace's second line has the plain colour again"
    );
    assert!(
        detail.toolTip().is_none(),
        "a local workspace has no connection to name"
    );
}

/// Rows in another order are made anew, and a larger interface size makes taller rows.
fn order_and_size(fixture: &Fixture, rows: &[Workspace]) {
    let swapped = vec![rows[0].clone(), rows[2].clone(), rows[1].clone()];
    fixture.show(&swapped, Some(2));
    assert_eq!(texts(&fixture.cell(1))[0], "notes", "the rows follow the new order");
    assert_eq!(fixture.table.selectedRow(), 2, "the selection follows its workspace");
    let before = fixture.table.rectOfRow(0).size.height;
    ide_ui_common::ui_size::set(ide_ui_common::ui_size::MAX);
    fixture.show(&swapped, Some(2));
    let after = fixture.table.rectOfRow(0).size.height;
    assert!(
        after > before,
        "a larger interface size makes taller rows: {before} → {after}"
    );
    assert_eq!(
        texts(&fixture.cell(2))[0],
        "dango",
        "the rows made anew show their workspaces"
    );
    ide_ui_common::ui_size::set(ide_ui_common::ui_size::DEFAULT);
    fixture.show(rows, Some(2));
    let back = fixture.table.rectOfRow(0).size.height;
    assert!(
        (back - before).abs() < 0.5,
        "the default size gives the rows their height back: {back}"
    );
}
