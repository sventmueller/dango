//! A session's pane builds its find bar, notice and input field only once they are needed. AppKit makes views on the
//! main thread alone, which the test harness never runs a test on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::rc::Rc;
use std::sync::Arc;

use ide_core::{Processes, Spawner};
use ide_terminal_config::Config;
use ide_terminal_config::theme::Themes;
use ide_ui_common::workspace_host::WindowId;
use ide_ui_terminal::{Change, Opened, State, TerminalView};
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

    fn try_state(&self) -> Option<Rc<State>> {
        Some(self.state())
    }
}

impl ide_ui_terminal::SettingsHost for Stub {
    fn config(&self) -> Rc<Config> {
        CONFIG.with(Rc::clone)
    }

    fn themes(&self) -> Rc<Themes> {
        THEMES.with(Rc::clone)
    }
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
}

impl ide_ui_terminal::MenuHost for Stub {}

impl ide_ui_terminal::PortsHost for Stub {}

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
    let (view, root) = TerminalView::new(mtm, WindowId::new(1), std::env::temp_dir());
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
