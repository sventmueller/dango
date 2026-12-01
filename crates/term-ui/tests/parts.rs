//! A session's pane builds its find bar, notice and input field only once they are needed. AppKit makes views on the
//! main thread alone, which the test harness never runs a test on, so this test has a `main` of its own.

use std::rc::Rc;
use std::sync::Arc;

use ide_core::{Processes, Spawner};
use ide_ui_common::workspace_host::WindowId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSStackView, NSView};
use term_config::Config;
use term_config::theme::Themes;
use term_ui::{Change, Host, Opened, State, TerminalView};

/// The app as far as a terminal view needs one: the default settings and nothing that reacts.
struct Stub;

thread_local! {
    static STATE: Rc<State> = Rc::new(State::default());
    static CONFIG: Rc<Config> = Rc::new(Config::default());
    static THEMES: Rc<Themes> = Rc::new(Themes::load(&[]));
}

impl Host for Stub {
    fn state(&self) -> Rc<State> {
        STATE.with(Rc::clone)
    }

    fn try_state(&self) -> Option<Rc<State>> {
        Some(self.state())
    }

    fn opened(&self, _window: WindowId, _what: Opened) {}

    fn spawner(&self) -> Arc<dyn Spawner> {
        Arc::new(Processes::new())
    }

    fn config(&self) -> Rc<Config> {
        CONFIG.with(Rc::clone)
    }

    fn themes(&self) -> Rc<Themes> {
        THEMES.with(Rc::clone)
    }

    fn changed(&self, _view: u64, _change: Change) {}

    fn suggest(&self, _view: u64, _prefix: &str) -> Option<String> {
        None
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
    term_ui::install(&STUB);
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
}
