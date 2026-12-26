//! A workspace's file list as an app builds it with a watcher of its own: the list of this Mac's folder makes files on
//! disk and follows the disk, the list of a remote workspace's copy makes, renames and deletes on the server's queue
//! and says where that failed. AppKit makes views on the main thread alone, which the test harness never runs a test
//! on, so this test has a `main` of its own; the questions the list asks are answered from the run loop while they
//! wait.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ide_core::lane::Lane;
use ide_core::testing::{Scratch, scratch};
use ide_document::store::{Checksum, StoreError};
use ide_document::{New, Store};
use ide_ui_common::util::main_on_run_loop;
use ide_ui_common::workspace_host::{
    self, AgentStatus, AppEnvHost, FilesHost, IdentityHost, NoticesHost, TabDecorHost, TabId, TabKind, TabsHost,
    TrustHost, Workspace, WorkspaceId,
};
use ide_ui_files::{DiskHost, EventsHost, OpenHost, Side, State, Style, StyleHost};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSButton, NSColor,
    NSEvent, NSEventModifierFlags, NSEventType, NSModalPanelRunLoopMode, NSOutlineView, NSStackView, NSTextField,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSRunLoop, NSSize, NSString};

const REMOTE: WorkspaceId = WorkspaceId::new(1);
const LOCAL: WorkspaceId = WorkspaceId::new(2);
const NOWHERE: WorkspaceId = WorkspaceId::new(3);

/// The folders of the two workspaces: the copy of a remote one and one of this Mac.
static ROOTS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
/// What the app heard from the lists, one line per call.
static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// What the server was asked to do, one line per change.
static SERVER: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The answers to the questions still to come: the text to type, if any, before the first button.
static ANSWERS: Mutex<VecDeque<Option<String>>> = Mutex::new(VecDeque::new());
/// The texts of every question answered.
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LANE: Lane = Lane::new("files-test-server", 1, 16);

thread_local! {
    static ANSWERED: RefCell<Vec<Retained<NSWindow>>> = const { RefCell::new(Vec::new()) };
}

fn roots() -> &'static (PathBuf, PathBuf) {
    ROOTS.get().expect("the folders are made first")
}

fn record(list: &Mutex<Vec<String>>, line: String) {
    list.lock().expect("no test thread panicked").push(line);
}

fn lines(list: &Mutex<Vec<String>>) -> Vec<String> {
    list.lock().expect("no test thread panicked").clone()
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The server of the remote workspace: it does nothing to the copy and refuses a file called `bad`.
struct Server;

impl Store for Server {
    fn lane(&self) -> &Lane {
        &LANE
    }

    fn write(&self, _path: &Path, _bytes: &[u8], _expected: Option<Checksum>) -> Result<(), StoreError> {
        Ok(())
    }

    fn create(&self, path: &Path, new: New<'_>) -> io::Result<()> {
        let kind = if new == New::Folder { "folder" } else { "file" };
        record(&SERVER, format!("create {} {kind}", name(path)));
        if name(path) == "bad" {
            return Err(io::Error::other("refused by the test's server"));
        }
        Ok(())
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        record(&SERVER, format!("rename {} {}", name(from), name(to)));
        Ok(())
    }

    fn delete(&self, path: &Path) -> io::Result<()> {
        record(&SERVER, format!("delete {}", name(path)));
        Ok(())
    }

    fn holds(&self, _path: &Path) -> bool {
        false
    }
}

/// The app as the file lists see it: it notes what they tell it and is the server of the remote workspace's copy.
struct App;

impl StyleHost for App {
    fn style(&self) -> Style {
        Style {
            panes: true,
            outdent: 8.0,
        }
    }
}

impl OpenHost for App {
    fn open_file(&self, _workspace: WorkspaceId, path: &Path, preview: bool) {
        record(&CALLS, format!("open {} {preview}", path.display()));
    }

    fn open_as_preview(&self, _workspace: WorkspaceId, _path: &Path) {}

    fn open_in_browser_tab(&self, _workspace: WorkspaceId, _path: &Path) {}
}

impl EventsHost for App {
    fn list_ready(&self, workspace: WorkspaceId) {
        record(&CALLS, format!("list ready {}", workspace.get()));
    }

    fn files_changed(&self, dirs: &[PathBuf]) {
        record(&CALLS, format!("files changed {}", dirs.len()));
    }

    fn git_changed(&self, root: &Path) {
        record(&CALLS, format!("git changed {}", root.display()));
    }

    fn changed(&self, root: &Path) {
        record(&CALLS, format!("changed {}", root.display()));
    }

    fn paths_changed(&self, root: &Path, paths: &[PathBuf]) {
        let names: Vec<String> = paths.iter().map(PathBuf::as_path).map(name).collect();
        record(&CALLS, format!("paths changed {} {}", root.display(), names.join(" ")));
    }
}

impl DiskHost for App {
    fn store(&self, root: &Path) -> Option<Arc<dyn Store>> {
        (root == roots().0).then(|| Arc::new(Server) as Arc<dyn Store>)
    }
}

/// An app that gives only what it must, so the list gets the defaults.
struct Plain(Mutex<Vec<String>>);

impl StyleHost for Plain {
    fn style(&self) -> Style {
        Style {
            panes: false,
            outdent: 0.0,
        }
    }
}

impl OpenHost for Plain {
    fn open_file(&self, _workspace: WorkspaceId, path: &Path, preview: bool) {
        record(&self.0, format!("open {} {preview}", path.display()));
    }

    fn open_as_preview(&self, _workspace: WorkspaceId, _path: &Path) {}

    fn open_in_browser_tab(&self, _workspace: WorkspaceId, _path: &Path) {}
}

impl EventsHost for Plain {
    fn list_ready(&self, _workspace: WorkspaceId) {}

    fn files_changed(&self, _dirs: &[PathBuf]) {}

    fn git_changed(&self, _root: &Path) {}

    fn changed(&self, root: &Path) {
        record(&self.0, format!("changed {}", root.display()));
    }
}

impl DiskHost for Plain {
    fn store(&self, _root: &Path) -> Option<Arc<dyn Store>> {
        None
    }
}

/// The workspaces: the remote one's copy, the one of this Mac and one without a folder.
struct Workspaces;

impl IdentityHost for Workspaces {
    fn is_open(&self, _workspace: WorkspaceId) -> bool {
        true
    }

    fn frontmost(&self) -> Option<WorkspaceId> {
        None
    }

    fn ns_window(&self, _workspace: WorkspaceId) -> Option<Retained<NSWindow>> {
        None
    }

    fn project_root(&self, workspace: WorkspaceId) -> Option<PathBuf> {
        match workspace {
            REMOTE => Some(roots().0.clone()),
            LOCAL => Some(roots().1.clone()),
            _ => None,
        }
    }
}

impl TrustHost for Workspaces {
    fn is_trusted(&self, _workspace: WorkspaceId) -> bool {
        true
    }

    fn ask_trust_again(&self, _workspace: WorkspaceId) {}
}

impl TabsHost for Workspaces {
    fn add_tab(
        &self,
        _workspace: WorkspaceId,
        _kind: TabKind,
        _key: Option<String>,
        _title: &str,
        _view: Retained<NSView>,
    ) -> Option<TabId> {
        None
    }

    fn add_preview_tab(
        &self,
        workspace: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        self.add_tab(workspace, kind, key, title, view)
    }

    fn keep_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn select_tab_with_key(&self, _workspace: WorkspaceId, _key: &str) -> bool {
        false
    }

    fn set_tab_title(&self, _workspace: WorkspaceId, _tab: TabId, _title: &str) {}

    fn select_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn close_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn selected_tab(&self, _workspace: WorkspaceId) -> Option<TabId> {
        None
    }

    fn tab_with_key(&self, _workspace: WorkspaceId, _key: &str) -> Option<TabId> {
        None
    }

    fn rekey_tab(&self, _workspace: WorkspaceId, _tab: TabId, _key: Option<String>) {}

    fn holds_tab(&self, _workspace: WorkspaceId, _tab: TabId) -> bool {
        false
    }
}

impl TabDecorHost for Workspaces {
    fn set_tab_status(&self, _workspace: WorkspaceId, _tab: TabId, _status: AgentStatus) {}

    fn set_tab_tint(&self, _workspace: WorkspaceId, _tab: TabId, _color: &NSColor) {}

    fn set_tab_four_colours(&self, _workspace: WorkspaceId, _tab: TabId, _colors: [Retained<NSColor>; 4]) {}
}

impl NoticesHost for Workspaces {
    fn show_notice(&self, _workspace: WorkspaceId, _text: &str) {}

    fn refresh_activity(&self, _workspace: WorkspaceId) {}
}

impl FilesHost for Workspaces {
    fn open_file(&self, _workspace: WorkspaceId, _path: &Path) {}
}

impl AppEnvHost for Workspaces {
    fn environment(&self, _wait: Duration) -> Option<Vec<(String, String)>> {
        Some(Vec::new())
    }
}

static APP: App = App;
static WORKSPACES: Workspaces = Workspaces;

/// Runs the main run loop until `done`, at most ten seconds.
fn spin_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "{what} did not happen");
        // SAFETY: Reading a constant Foundation exports.
        let mode = unsafe { NSDefaultRunLoopMode };
        NSRunLoop::mainRunLoop().runMode_beforeDate(mode, &NSDate::dateWithTimeIntervalSinceNow(0.05));
    }
}

/// Answers the next questions, in this order, as they come up: types the text, if any, and takes the first button.
fn expect_questions(answers: &[Option<&str>]) {
    ANSWERS
        .lock()
        .expect("no test thread panicked")
        .extend(answers.iter().map(|a| a.map(str::to_string)));
    watch_questions();
}

/// Runs `f` on a later turn of the main run loop, inside a modal session as well: `main_on_run_loop` queues for the
/// common modes, which a modal alert's run loop does not run.
fn in_modal_too(f: impl FnOnce() + 'static) {
    let f = std::cell::Cell::new(Some(f));
    let block = block2::RcBlock::new(move || {
        ide_core::main_thread::guarded((), || {
            if let Some(f) = f.take() {
                f();
            }
        });
    });
    // SAFETY: Called on the main thread for the main run loop, which runs the block on the main thread.
    let modes = unsafe { NSArray::from_slice(&[NSDefaultRunLoopMode, NSModalPanelRunLoopMode]) };
    // SAFETY: The block stays on the main thread, see above.
    unsafe { NSRunLoop::mainRunLoop().performInModes_block(&modes, &block) };
    // An empty block that wakes the run loop, which a queued block alone does not.
    main_on_run_loop(|| {});
}

/// Looks for a question on every turn of the run loop, also inside a modal session, while answers are left.
fn watch_questions() {
    in_modal_too(|| {
        let mtm = MainThreadMarker::new().expect("the run loop calls on the main thread");
        if let Some(window) = NSApplication::sharedApplication(mtm).modalWindow() {
            let new = ANSWERED.with(|done| !done.borrow().iter().any(|w| std::ptr::eq(&**w, &*window)));
            if new && let Some(answer) = ANSWERS.lock().expect("no test thread panicked").pop_front() {
                answer_question(mtm, &window, answer.as_deref());
            }
        }
        if !ANSWERS.lock().expect("no test thread panicked").is_empty() {
            watch_questions();
        }
    });
}

fn answer_question(mtm: MainThreadMarker, window: &Retained<NSWindow>, text: Option<&str>) {
    let mut fields = Vec::new();
    if let Some(content) = window.contentView() {
        text_fields(&content, &mut fields);
    }
    let said: Vec<String> = fields.iter().map(|f| f.stringValue().to_string()).collect();
    record(&ASKED, said.join(" | "));
    if let Some(text) = text {
        let field = fields
            .iter()
            .find(|f| f.isEditable())
            .expect("the question has a field to type into");
        field.setStringValue(&NSString::from_str(text));
    }
    ANSWERED.with(|done| done.borrow_mut().push(window.clone()));
    let app = NSApplication::sharedApplication(mtm);
    app.stopModalWithCode(NSAlertFirstButtonReturn);
    // A modal session notices that it was stopped outside an event only with the next event.
    if let Some(event) =
        NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::ApplicationDefined,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags::empty(),
            0.0,
            0,
            None,
            0,
            0,
            0,
        )
    {
        app.postEvent_atStart(&event, false);
    }
}

fn text_fields(view: &NSView, out: &mut Vec<Retained<NSTextField>>) {
    for sub in view.subviews() {
        if let Ok(field) = sub.clone().downcast::<NSTextField>() {
            out.push(field);
        }
        text_fields(&sub, out);
    }
}

/// The buttons of the list's title row: a new file, a new folder and folding every folder.
fn header_buttons(row: &NSView) -> Vec<Retained<NSButton>> {
    let row: &NSStackView = row.downcast_ref().expect("the title row is a stack");
    row.arrangedSubviews()
        .iter()
        .filter_map(|view| view.downcast::<NSButton>().ok())
        .collect()
}

/// Clicks `button`, which sends its action to the list at once.
fn click(button: &NSButton) {
    // SAFETY: The button's target is the list's data source, which the list keeps alive, and its actions take the
    // sender.
    unsafe { button.performClick(None) };
}

/// A window of its own for `page`, so that a click lands on a row.
fn window_for(mtm: MainThreadMarker, page: &NSView) -> Retained<NSWindow> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 400.0));
    // SAFETY: NSWindow's designated initializer on a newly allocated window; the test keeps it, so it is never
    // released on close.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: The test holds the window as long as it needs it.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setContentView(Some(page));
    window.layoutIfNeeded();
    window
}

/// Opens the context menu on `row` of `outline` and picks the entry whose action is `action`.
fn pick_from_menu(window: &NSWindow, outline: &NSOutlineView, row: isize, action: objc2::runtime::Sel) {
    let rect = outline.rectOfRow(row);
    let middle = NSPoint::new(rect.origin.x + 10.0, rect.origin.y + rect.size.height / 2.0);
    let at = outline.convertPoint_toView(middle, None);
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::RightMouseDown,
        at,
        NSEventModifierFlags::empty(),
        0.0,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    )
    .expect("a right click");
    let menu = outline.menuForEvent(&event).expect("the list has a context menu");
    assert_eq!(outline.clickedRow(), row, "the context menu opens on the clicked row");
    let delegate = menu.delegate().expect("the list fills its menu");
    // SAFETY: The list's data source answers `menuNeedsUpdate:` with a menu, as AppKit sends it before showing one.
    let _: () = unsafe { msg_send![&*delegate, menuNeedsUpdate: &*menu] };
    let index = (0..menu.numberOfItems())
        .find(|&i| menu.itemAtIndex(i).is_some_and(|item| item.action() == Some(action)))
        .expect("the menu offers the entry");
    menu.performActionForItemAtIndex(index);
}

/// The defaults of a host that gives only what it must: a file opens beside or in a pane as in a tab of its own, and
/// files that changed are a change of their folder.
fn defaults(mtm: MainThreadMarker) {
    let plain = Plain(Mutex::new(Vec::new()));
    let file = Path::new("/p/a.rs");
    plain.open_beside(LOCAL, file, Side::Right);
    plain.open_beside(LOCAL, file, Side::Below);
    plain.open_in_pane(LOCAL, file, Some(2));
    assert_eq!(lines(&plain.0), ["open /p/a.rs false"; 3]);
    assert!(plain.pane_choices(LOCAL).is_empty());
    assert!(plain.menu_item(mtm, file).is_none());
    assert!(!plain.show_ignored());
    plain.paths_changed(Path::new("/p"), &[PathBuf::from("/p/a.rs")]);
    assert_eq!(
        lines(&plain.0)[3..],
        ["changed /p"],
        "changed files are a change of the folder"
    );
}

/// The page of `workspace`'s list once the disk opened its folder.
fn shown(state: &Rc<State>, workspace: Workspace) -> Retained<NSView> {
    spin_until("the list built", || {
        ide_ui_files::panel_view(state, &workspace, &APP).is_some()
    });
    ide_ui_files::panel_view(state, &workspace, &APP).expect("the list is built")
}

/// A folder that opens after its place showed: one let go meanwhile builds nothing, else the app hears of the list.
fn late(state: &Rc<State>) {
    let workspace = Workspace::new(LOCAL);
    let told = || lines(&CALLS).iter().filter(|l| l.starts_with("list ready")).count();
    if ide_ui_files::panel_view(state, &workspace, &APP).is_none() {
        ide_ui_files::detach(state, &workspace);
        assert!(
            ide_ui_files::of(state, &workspace).is_none(),
            "nothing is built for a list let go"
        );
    }
    if ide_ui_files::panel_view(state, &workspace, &APP).is_none() {
        spin_until("the app heard of the list", || told() == 1);
        assert!(
            ide_ui_files::of(state, &workspace).is_some(),
            "the list is there once the app hears of it"
        );
    }
    ide_ui_files::detach(state, &workspace);
}

fn remote(mtm: MainThreadMarker, state: &Rc<State>) {
    let workspace = Workspace::new(REMOTE);
    let page = shown(state, workspace);
    let again = ide_ui_files::panel_view(state, &workspace, &APP).expect("the same list");
    assert!(std::ptr::eq(&*page, &*again), "the list is built once");
    let tree = ide_ui_files::of(state, &workspace).expect("the list is known");
    let outline = tree.outline().expect("the list has its tree");
    spin_until("the copy's folder listed", || outline.numberOfRows() == 1);
    let window = window_for(mtm, &page);
    let row = ide_ui_files::panel_accessory(state, &workspace).expect("the title row");
    assert!(std::ptr::eq(&*row, &*tree.buttons()), "the title row is built once");
    let buttons = header_buttons(&row);
    assert_eq!(buttons.len(), 3);
    let opened = format!("open {} false", roots().0.join("new.txt").display());

    expect_questions(&[Some("new.txt")]);
    click(&buttons[0]);
    spin_until("the new file opened", || lines(&CALLS).contains(&opened));
    expect_questions(&[Some("dir")]);
    click(&buttons[1]);
    spin_until("the folder made", || lines(&SERVER).len() == 2);
    expect_questions(&[Some("bad"), None]);
    click(&buttons[0]);
    spin_until("the failure said", || lines(&ASKED).len() == 4);
    assert_eq!(
        lines(&SERVER),
        ["create new.txt file", "create dir folder", "create bad file"]
    );
    let asked = lines(&ASKED);
    assert!(asked[3].contains("bad"), "the failure names the file: {asked:?}");
    assert!(
        asked[3].contains("refused by the test's server"),
        "and says why: {asked:?}"
    );
    let opens = lines(&CALLS).iter().filter(|l| l.starts_with("open ")).count();
    assert_eq!(opens, 1, "only the new file opens, not the folder or what failed");

    expect_questions(&[Some("b.txt")]);
    pick_from_menu(&window, &outline, 0, sel!(ideRename:));
    spin_until("the file renamed", || lines(&SERVER).len() == 4);
    expect_questions(&[None]);
    pick_from_menu(&window, &outline, 0, sel!(ideDelete:));
    spin_until("the file deleted", || lines(&SERVER).len() == 5);
    assert_eq!(lines(&SERVER)[3..], ["rename a.txt b.txt", "delete a.txt"]);
    assert!(
        roots().0.join("a.txt").is_file(),
        "only the server changes; the copy follows from there"
    );
    click(&buttons[2]);
    ide_ui_files::detach(state, &workspace);
}

fn local(mtm: MainThreadMarker, state: &Rc<State>) {
    let workspace = Workspace::new(LOCAL);
    let page = shown(state, workspace);
    let tree = ide_ui_files::of(state, &workspace).expect("the list is known");
    let outline = tree.outline().expect("the list has its tree");
    spin_until("the folder listed", || outline.numberOfRows() >= 1);
    let _window = window_for(mtm, &page);
    let row = ide_ui_files::panel_accessory(state, &workspace).expect("the title row");
    let made = roots().1.join("made.txt");
    let opened = format!("open {} false", made.display());
    expect_questions(&[Some("made.txt")]);
    click(&header_buttons(&row)[0]);
    spin_until("the made file opened", || lines(&CALLS).contains(&opened));
    assert!(made.is_file(), "the file is on this Mac's disk by then");

    let root = roots().1.display().to_string();
    std::fs::write(roots().1.join(".git/index"), "changed").expect("a write into the repository");
    spin_until("the app heard of the change", || {
        let calls = lines(&CALLS);
        calls.iter().any(|l| l.starts_with("files changed"))
            && calls.contains(&format!("changed {root}"))
            && calls.contains(&format!("git changed {root}"))
    });
    spin_until("the list shows the new file", || outline.numberOfRows() >= 2);
    std::fs::write(&made, "written").expect("a write into the folder");
    spin_until("the app heard which file alone changed", || {
        lines(&CALLS).contains(&format!("paths changed {root} made.txt"))
    });
    ide_ui_files::show_ignored_changed(state);
    ide_ui_files::detach(state, &workspace);
    assert!(ide_ui_files::of(state, &workspace).is_none(), "a detached list is gone");
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let copy: Scratch = scratch("files-panel-copy");
    std::fs::write(copy.join("a.txt"), "a").expect("a file in the copy");
    let here: Scratch = scratch("files-panel-here");
    std::fs::create_dir_all(here.join(".git")).expect("a repository");
    std::fs::write(here.join("readme.md"), "# here").expect("a file of this Mac");
    let _ = ROOTS.set((copy.to_path_buf(), here.to_path_buf()));
    workspace_host::install(&WORKSPACES);
    ide_ui_files::install(&APP);

    defaults(mtm);
    // Lists that never wait for their folder, so that it opens after their place showed.
    let state = Rc::new(State::with_patience(Duration::ZERO));
    late(&state);
    assert!(
        ide_ui_files::panel_view(&state, &Workspace::new(NOWHERE), &APP).is_none(),
        "a workspace without a folder has no list"
    );
    assert!(ide_ui_files::panel_accessory(&state, &Workspace::new(NOWHERE)).is_none());
    remote(mtm, &state);
    local(mtm, &state);
    println!("file list: built, followed the disk, made, renamed and deleted on the server");
}
