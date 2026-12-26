//! A session's pane builds its find bar, notice and input field only once they are needed. AppKit makes views on the
//! main thread alone, which the test harness never runs a test on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::rc::Rc;
use std::sync::Arc;

use ide_core::{Processes, Spawner};
use ide_terminal_config::Config;
use ide_terminal_config::theme::Themes;
use ide_ui_common::workspace_host::WindowId;
use ide_ui_terminal::{Change, Opened, State, StateHost, TerminalView};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSStackView, NSView};

/// The app as far as a terminal view needs one: the default settings and nothing that reacts.
struct Stub;

thread_local! {
    static STATE: Rc<State> = Rc::new(State::default());
    static CONFIG: Rc<Config> = Rc::new(Config::default());
    static THEMES: Rc<Themes> = Rc::new(Themes::load(&[]));
}

impl ide_ui_terminal::StateHost for Stub {
    fn state(&self) -> Rc<State> {
        STATE.with(Rc::clone)
    }
}

impl ide_ui_terminal::SettingsHost for Stub {
    fn config(&self) -> Rc<Config> {
        CONFIG.with(Rc::clone)
    }

    fn themes(&self) -> Rc<Themes> {
        THEMES.with(Rc::clone)
    }

    fn switch_off(&self, _path: &[&str]) {}
}

impl ide_ui_terminal::SessionsHost for Stub {
    fn spawner(&self) -> Arc<dyn Spawner> {
        Arc::new(Processes::new())
    }
}

impl ide_ui_terminal::EventsHost for Stub {
    fn opened(&self, _window: WindowId, _what: Opened) {}

    fn changed(&self, _view: u64, _change: Change) {}
}

impl ide_ui_terminal::SuggestHost for Stub {
    fn suggest(&self, _view: u64, _prefix: &str) -> Option<String> {
        None
    }

    fn context(&self, _view: u64) -> Option<ide_suggest::Context> {
        None
    }
}

impl ide_ui_terminal::MenuHost for Stub {}

impl ide_ui_terminal::PortsHost for Stub {
    fn port_holder(&self, _port: u16, answer: Box<dyn FnOnce(Option<ide_ui_terminal::PortHolder>)>) {
        answer(None);
    }
}

static STUB: Stub = Stub;

/// Where `view` is among `column`'s parts, and how many there are.
fn place(column: &NSStackView, view: &NSView) -> (Option<usize>, usize) {
    let parts = column.arrangedSubviews();
    let at = parts.iter().position(|part| std::ptr::eq(&*part, view));
    (at, parts.len())
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    ide_ui_terminal::install(&STUB);
    let state = STUB.state();
    let (view, root) = TerminalView::new(mtm, &state, WindowId::new(1), std::env::temp_dir());
    leaves_the_open_ones(&state, mtm);
    let column: Retained<NSStackView> = root.downcast().expect("the pane is a column");
    let own: &NSView = &view;
    assert_eq!(
        place(&column, own),
        (Some(0), 1),
        "a new session's pane holds its view alone"
    );

    view.toggle_field();
    assert!(view.field_enabled());
    assert_eq!(
        place(&column, own),
        (Some(0), 1),
        "the field waits for a prompt to show at"
    );
    assert!(!view.field_shown());

    view.open_find();
    assert_eq!(place(&column, own), (Some(1), 2), "the find bar opens above the view");
    view.notify("Notiz");
    assert_eq!(
        place(&column, own),
        (Some(2), 3),
        "the notice shows between the find bar and the view"
    );
    view.end_find();
    view.open_find();
    assert_eq!(place(&column, own).1, 3, "the find bar is built once");
    println!("parts: a pane builds its find bar, notice and field when they are needed");
    block_actions_without_blocks(&view);
}

/// A view is among the open ones while it lives, and work that comes back for it after that finds nothing.
fn leaves_the_open_ones(state: &State, mtm: MainThreadMarker) {
    let open = state.all().len();
    let handle = objc2::rc::autoreleasepool(|_| {
        let (view, _root) = TerminalView::new(mtm, state, WindowId::new(2), std::env::temp_dir());
        let handle = view.handle();
        assert_eq!(state.all().len(), open + 1);
        assert_eq!(handle.get().as_deref().map(TerminalView::id), Some(view.id()));
        handle
    });
    assert!(handle.get().is_none(), "a closed view is not found");
    assert!(state.find(handle.id()).is_none());
    assert_eq!(state.all().len(), open);
    println!("parts: a view leaves the open ones as it goes");
}

/// The block and bookmark actions of a view whose shell has given no block yet do nothing and say so.
fn block_actions_without_blocks(view: &TerminalView) {
    assert!(!view.select_block(None), "no block to select");
    assert!(!view.select_block(Some(7)), "no block 7 to select");
    assert!(!view.copy_block_output(None), "no output to copy");
    assert!(!view.save_block_output(Some(7)), "no output to save");
    assert!(!view.toggle_block(None), "no block to fold");
    assert!(!view.toggle_bookmark(), "no line to mark");
    assert!(!view.jump_to_bookmark(1), "no bookmark to jump to");
    assert!(!view.jump_to_bookmark(-1), "no bookmark behind");
    println!("parts: the block actions do nothing before the shell gave a block");
}
