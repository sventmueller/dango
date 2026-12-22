//! What the Leitstand's views get from an app that makes no editable excerpts for a review: none, and an excerpt may
//! always close. AppKit makes views on the main thread alone, which the test harness never runs a test on, so this
//! test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::cell::Cell;
use std::path::Path;
use std::rc::{Rc, Weak};

use ide_factory::OrderId;
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_factory::{DescriptionField, FieldOwner, SpecAction, ViewsHost};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSView};

/// An app that builds only what the trait asks of every app.
struct Plain;

impl ViewsHost for Plain {
    fn spec_view(
        &self,
        _window: WorkspaceId,
        _root: &Path,
        _order: &OrderId,
        _then: Rc<dyn Fn(SpecAction)>,
    ) -> Option<Retained<NSView>> {
        None
    }

    #[expect(clippy::unreachable, reason = "the test asks for no description field")]
    fn description_field(
        &self,
        _mtm: MainThreadMarker,
        _window: WorkspaceId,
        _cwd: &Path,
        _placeholder: &str,
        _owner: Weak<dyn FieldOwner>,
    ) -> Rc<dyn DescriptionField> {
        unreachable!("the test asks for no description field")
    }
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    let host = Plain;
    let saves = Rc::new(Cell::new(0));
    let counted = Rc::clone(&saves);
    let excerpt = host.excerpt(
        WorkspaceId::new(1),
        (Path::new("/p"), Path::new("/p/.worktrees/o-1")),
        Path::new("src/lib.rs"),
        1..4,
        Box::new(move || counted.set(counted.get() + 1)),
    );
    assert!(excerpt.is_none(), "an app without excerpts makes none");
    assert_eq!(saves.get(), 0, "nothing was saved");

    let view = NSView::new(mtm);
    let may = Rc::new(Cell::new(None));
    let told = Rc::clone(&may);
    host.excerpt_closing(&view, Box::new(move |closes| told.set(Some(closes))));
    assert_eq!(
        may.get(),
        Some(true),
        "an excerpt without unsaved changes closes at once"
    );
    host.excerpt_closed(&view);
}
