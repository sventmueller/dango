//! A row's context menu, as a right click opens it: what it offers for a workspace, the Terminal and a remote
//! workspace, and what its items tell the app.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use ide_ui_workspaces::{Connection, Remote, RowAction, Workspace};
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use splat_i18n::t;

use crate::fixture::{Fixture, Heard, terminal, workspace};

pub(crate) fn run(mtm: MainThreadMarker) {
    let fixture = Fixture::new(mtm);
    let rows = [
        terminal(1),
        workspace(2, "dango", "Repos/dango", Some("main")),
        Workspace {
            remote: Some(Remote {
                account: "me@box".into(),
                folder: "/srv".into(),
                connection: Connection::Connected,
            }),
            ..workspace(3, "box", "box", None)
        },
    ];
    fixture.show(&rows, Some(2));

    let local = [t("Im Finder anzeigen"), t("Pfad kopieren")];
    assert_eq!(
        titles(&open(&fixture, 1)),
        local,
        "without actions a row offers its folder"
    );
    assert!(open(&fixture, 2).is_empty(), "a remote row has no folder on this Mac");

    fixture.listen();
    let full = [
        t("Neuer Tab"),
        t("Arbeitsbereich umbenennen"),
        t("Arbeitsbereich vertrauen"),
        "-",
        t("Im Finder anzeigen"),
        t("Pfad kopieren"),
        "-",
        t("Arbeitsbereich entfernen"),
    ];
    assert_eq!(titles(&open(&fixture, 1)), full, "a workspace's menu");
    let fixed = [
        t("Neuer Tab"),
        t("Vertrauen entziehen"),
        "-",
        t("Im Finder anzeigen"),
        t("Pfad kopieren"),
    ];
    assert_eq!(
        titles(&open(&fixture, 0)),
        fixed,
        "the trusted Terminal can be neither renamed nor removed"
    );
    let remote = [
        t("Neuer Tab"),
        t("Arbeitsbereich umbenennen"),
        t("Arbeitsbereich vertrauen"),
        "-",
        t("Neu verbinden"),
        t("Trennen"),
        t("Verbindung bearbeiten …"),
        "-",
        t("Arbeitsbereich entfernen"),
    ];
    assert_eq!(
        titles(&open(&fixture, 2)),
        remote,
        "a remote workspace's menu has its connection"
    );
    chosen(&fixture, mtm);
}

/// What the items of each kind of row tell the app.
fn chosen(fixture: &Fixture, mtm: MainThreadMarker) {
    choose(
        fixture,
        1,
        &[
            t("Neuer Tab"),
            t("Arbeitsbereich vertrauen"),
            t("Arbeitsbereich entfernen"),
        ],
    );
    assert_eq!(
        fixture.take(),
        [
            Heard::Acted(2, RowAction::NewTab),
            Heard::Acted(2, RowAction::ToggleTrust),
            Heard::Acted(2, RowAction::Close),
        ]
    );
    choose(
        fixture,
        2,
        &[t("Neu verbinden"), t("Trennen"), t("Verbindung bearbeiten …")],
    );
    assert_eq!(
        fixture.take(),
        [
            Heard::Acted(3, RowAction::Reconnect),
            Heard::Acted(3, RowAction::Disconnect),
            Heard::Acted(3, RowAction::EditConnection),
        ]
    );
    choose(fixture, 0, &[t("Vertrauen entziehen")]);
    assert_eq!(fixture.take(), [Heard::Acted(1, RowAction::ToggleTrust)]);

    choose(fixture, 1, &[t("Arbeitsbereich umbenennen")]);
    let field = fixture.name_field(1);
    assert_eq!(field.stringValue().to_string(), "dango");
    assert!(
        fixture.editing(&field),
        "renaming from the menu turns the name into a field"
    );
    fixture.end_editing();
    assert!(!fixture.editing(&field));
    assert!(fixture.take().is_empty(), "a name left as it was renames nothing");

    let gone = NSMenuItem::new(mtm);
    gone.setTag(99);
    // SAFETY: The sidebar's own menu action, sent with a menu item as AppKit sends it.
    let () = unsafe { msg_send![&*fixture.sidebar, termSidebarClose: &*gone] };
    assert!(
        fixture.take().is_empty(),
        "an item of a workspace that went does nothing"
    );
}

/// The menu of row `row` as a right click on it fills it.
fn open(fixture: &Fixture, row: usize) -> Vec<String> {
    let menu = fill(fixture, row);
    (0..menu.numberOfItems())
        .filter_map(|at| menu.itemAtIndex(at))
        .map(|item| {
            if item.isSeparatorItem() {
                "-".to_string()
            } else {
                item.title().to_string()
            }
        })
        .collect()
}

fn fill(fixture: &Fixture, row: usize) -> objc2::rc::Retained<NSMenu> {
    let at = fixture.sidebar.row_point(row, 0.5).expect("the row has a place");
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::RightMouseDown,
        at,
        NSEventModifierFlags::empty(),
        0.0,
        fixture.window.windowNumber(),
        None,
        0,
        1,
        1.0,
    )
    .expect("a right click");
    let menu = fixture.table.menuForEvent(&event).expect("the rows have a menu");
    assert_eq!(
        fixture.table.clickedRow(),
        isize::try_from(row).unwrap_or(-1),
        "the click hit row {row}"
    );
    // SAFETY: The menu delegate's method, with the table's own menu, as AppKit calls it before the menu shows.
    let () = unsafe { msg_send![&*fixture.sidebar, menuNeedsUpdate: &*menu] };
    menu
}

fn titles(shown: &[String]) -> Vec<&str> {
    shown.iter().map(String::as_str).collect()
}

/// Chooses the items titled `chosen` in row `row`'s menu, one by one.
fn choose(fixture: &Fixture, row: usize, chosen: &[&str]) {
    for title in chosen {
        let menu = fill(fixture, row);
        let at = menu.indexOfItemWithTitle(&NSString::from_str(title));
        assert!(at >= 0, "row {row}'s menu has {title}");
        menu.performActionForItemAtIndex(at);
    }
}
