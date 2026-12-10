//! Renaming a workspace in its row: begun by the app, the pencil, a click on the selected workspace's name or the
//! table as a click reaches it; kept as the field loses the keyboard, dropped by Escape, never for the Terminal, and
//! left to the menu alone where the settings say so.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{NSControl, NSEvent, NSResponder, NSTextField, NSTextView};
use objc2_foundation::NSString;

use crate::fixture::{Fixture, Heard, button, click, terminal, workspace};

pub(crate) fn run(mtm: MainThreadMarker) {
    let fixture = Fixture::new(mtm);
    fixture.listen();
    let rows = [
        terminal(1),
        workspace(2, "dango", "Repos/dango", Some("main")),
        workspace(3, "notes", "notes", None),
    ];
    fixture.show(&rows, Some(2));
    keep_and_cancel(&fixture, &rows);
    clicks(&fixture);
    setting(&fixture);
}

/// What the user typed becomes the name; Escape and an unchanged name leave it; the Terminal keeps its name.
fn keep_and_cancel(fixture: &Fixture, rows: &[ide_ui_workspaces::Workspace]) {
    fixture.sidebar.begin_rename(1);
    assert!(!fixture.editing(&fixture.name_field(0)), "the Terminal keeps its name");
    fixture.sidebar.begin_rename(42);

    fixture.sidebar.begin_rename(2);
    let field = fixture.name_field(1);
    assert!(
        fixture.editing(&field) && field.isEditable(),
        "the name turns into a field"
    );
    assert_eq!(
        editor_text(&field).as_deref(),
        Some("dango"),
        "the field holds the name"
    );
    fixture.sidebar.begin_rename(2);
    assert!(fixture.editing(&field), "beginning again keeps the field");
    type_into(&field, "dango-renamed");
    assert!(
        !command(fixture, &field, sel!(insertNewline:)),
        "Return is left to the field"
    );
    fixture.end_editing();
    assert!(
        !fixture.editing(&field) && !field.isEditable(),
        "the field is a label again"
    );
    assert_eq!(fixture.take(), [Heard::Renamed(2, "dango-renamed".into())]);

    fixture.sidebar.begin_rename(3);
    let notes = fixture.name_field(2);
    type_into(&notes, "typo");
    assert!(command(fixture, &notes, sel!(cancelOperation:)), "Escape is taken");
    fixture.end_editing();
    assert!(!fixture.editing(&notes), "Escape ends the renaming");
    assert_eq!(notes.stringValue().to_string(), "notes", "and gives the name back");
    assert!(fixture.take().is_empty(), "Escape renames nothing");

    fixture.sidebar.begin_rename(2);
    let field = fixture.name_field(1);
    type_into(&field, "journal");
    let mut changed = rows.to_vec();
    changed[1].name = "dango-renamed".into();
    changed[2].branch = Some("main".into());
    fixture.show(&changed, Some(2));
    assert_eq!(
        editor_text(&field).as_deref(),
        Some("journal"),
        "the app showing rows anew leaves the name being typed"
    );
    assert!(
        crate::fixture::texts(&fixture.cell(2)).contains(&"~/notes · main".to_string()),
        "while the other rows show what changed"
    );
    fixture.end_editing();
    assert_eq!(fixture.take(), [Heard::Renamed(2, "journal".into())]);
    fixture.show(rows, Some(2));
    assert_eq!(
        fixture.name_field(1).stringValue().to_string(),
        "dango",
        "the row shows the app's name"
    );
}

/// The pencil, a click on the selected workspace's name, and the table deciding on a click begin renaming.
fn clicks(fixture: &Fixture) {
    click(&button(&fixture.cell(2), sel!(termSidebarEditName:)));
    let notes = fixture.name_field(2);
    assert!(fixture.editing(&notes), "the pencil renames its workspace");
    fixture.end_editing();

    let (pencils, renames) = fixture.sidebar.click_name(1);
    assert_eq!(
        pencils,
        [false, true, true],
        "every row but the Terminal has the pencil"
    );
    assert!(renames, "a click on the selected workspace's name renames it");
    let field = fixture.name_field(1);
    assert!(fixture.editing(&field));
    assert!(
        !fixture.sidebar.click_name(1).1,
        "a click while renaming starts nothing new"
    );
    fixture.end_editing();
    assert!(
        !fixture.sidebar.click_name(2).1,
        "a click on another workspace's name selects it"
    );
    assert!(!fixture.sidebar.click_name(0).1, "nor does one on the Terminal's");

    assert!(
        !validate(fixture, &field),
        "the table keeps the click on the selected name for renaming"
    );
    assert!(fixture.editing(&field), "and renames");
    fixture.end_editing();
    let other = fixture.name_field(2);
    validate(fixture, &other);
    assert!(
        !fixture.editing(&other),
        "a click on another row's name leaves it to the table"
    );
    assert!(fixture.take().is_empty(), "no name changed");
}

/// With renaming left to the menu, no row has the pencil and a click on a name renames nothing.
fn setting(fixture: &Fixture) {
    fixture.sidebar.begin_rename(2);
    let field = fixture.name_field(1);
    type_into(&field, "kept");
    fixture.sidebar.set_click_renames(false);
    assert!(!fixture.editing(&field), "switching the setting ends the renaming");
    assert_eq!(
        fixture.take(),
        [Heard::Renamed(2, "kept".into())],
        "and keeps what the user typed"
    );
    fixture.sidebar.set_click_renames(false);
    let (pencils, renames) = fixture.sidebar.click_name(1);
    assert_eq!(pencils, [false, false, false], "no row has the pencil");
    assert!(!renames, "a click on the name renames nothing");
    let field = fixture.name_field(1);
    validate(fixture, &field);
    assert!(
        !fixture.editing(&field),
        "the table takes the click on the name as any other"
    );
    fixture.sidebar.begin_rename(3);
    assert!(fixture.editing(&fixture.name_field(2)), "the menu still renames");
    fixture.end_editing();
    fixture.sidebar.set_click_renames(true);
    assert_eq!(
        fixture.sidebar.click_name(1).0,
        [false, true, true],
        "the pencils come back"
    );
    fixture.end_editing();
}

/// Replaces what the field being edited holds, as typing does.
fn type_into(field: &NSTextField, text: &str) {
    field
        .currentEditor()
        .expect("the field is being edited")
        .setString(&NSString::from_str(text));
}

fn editor_text(field: &NSTextField) -> Option<String> {
    field.currentEditor().map(|editor| editor.string().to_string())
}

/// Sends `command` to the sidebar as the field's editor does with a key; whether the sidebar took it.
fn command(fixture: &Fixture, field: &NSTextField, command: Sel) -> bool {
    let editor: Retained<NSTextView> = field
        .currentEditor()
        .and_then(|editor| editor.downcast().ok())
        .expect("a field is edited in a text view");
    let control: &NSControl = field;
    // SAFETY: The text field delegate's method, with the field, its editor and a selector, as AppKit sends it.
    unsafe { msg_send![&*fixture.sidebar, control: control, textView: &*editor, doCommandBySelector: command] }
}

/// What the table answers when a click without an event would make `field` the first responder.
fn validate(fixture: &Fixture, field: &NSTextField) -> bool {
    let responder: &NSResponder = field;
    // SAFETY: NSTableView's method, with a view of its own and no event, as AppKit may send it.
    unsafe { msg_send![&*fixture.table, validateProposedFirstResponder: responder, forEvent: Option::<&NSEvent>::None] }
}
