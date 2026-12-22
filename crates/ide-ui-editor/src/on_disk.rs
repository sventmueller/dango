//! Looks at an open editor's file on the disk lane, so that a file the watcher reports, or one on a volume that stops
//! answering, never holds up typing; only what the look found comes back to the main thread, one editor per turn of
//! the main queue, so that a checkout changing the files of many editors holds up no turn with all their reloads.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;

use ide_document::{DiskCheck, DiskProbe};
use objc2::DefinedClass;

use super::view::EditorTextView;
use crate::State;
use crate::util::main_soon;

/// Why the file is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// The watcher or a git operation of the app's own reported it.
    Changed,
    /// The editor's text came back after a crash, and its copy is stored again after the look.
    Recovered,
}

/// What looks found that their editors have not followed yet, in the order the looks ended.
#[derive(Default)]
pub(crate) struct Found {
    waiting: RefCell<VecDeque<Finding>>,
    draining: Cell<bool>,
}

struct Finding {
    serial: ide_ui_common::text_view::EditorSerial,
    asked: u64,
    probe: DiskProbe,
    why: Look,
    check: Option<io::Result<DiskCheck>>,
}

/// Looks at the file of `view`, an editor of `cx`, if it has one, and follows what changed there once the look is done.
pub(super) fn look(cx: &State, view: &EditorTextView, why: Look) {
    let Some(probe) = view.document().disk_probe() else {
        return;
    };
    let asked = view.ivars().file.disk_asked.get() + 1;
    view.ivars().file.disk_asked.set(asked);
    let serial = view.ivars().serial;
    let lanes = [&ide_core::lane::DISK, &ide_core::lane::READS];
    let queued = lanes.into_iter().any(|lane| {
        let (sent, probe) = (probe.clone(), probe.clone());
        lane.ask(
            move || sent.check(),
            move |check| {
                main_soon(move || {
                    take_turn(Some(Finding {
                        serial,
                        asked,
                        probe,
                        why,
                        check,
                    }));
                });
            },
        )
        .is_ok()
    });
    if !queued {
        follow(cx, view, why, None);
    }
}

/// Queues `finding` behind those of other editors, which the main queue takes one per turn; `None` takes the next.
fn take_turn(finding: Option<Finding>) {
    let cx = crate::state();
    let queue = &cx.editor().disk_found;
    if let Some(finding) = finding {
        queue.waiting.borrow_mut().push_back(finding);
        if !queue.draining.replace(true) {
            main_soon(|| take_turn(None));
        }
        return;
    }
    let finding = queue.waiting.borrow_mut().pop_front();
    if let Some(finding) = finding {
        found(&cx, finding);
    }
    if queue.waiting.borrow().is_empty() {
        queue.draining.set(false);
    } else {
        main_soon(|| take_turn(None));
    }
}

fn found(cx: &State, finding: Finding) {
    let Finding {
        serial,
        asked,
        probe,
        why,
        check,
    } = finding;
    let Some(view) = super::find_editor_in(cx, serial) else {
        return;
    };
    if view.ivars().file.disk_asked.get() != asked {
        if why == Look::Recovered {
            super::recovery::store(cx, &view);
        }
        return;
    }
    // A save or an earlier look moved the document's idea of its file since, which this look did not start from.
    if view.document().disk_probe().as_ref() != Some(&probe) {
        look(cx, &view, why);
        return;
    }
    follow(cx, &view, why, check);
}

fn follow(cx: &State, view: &EditorTextView, why: Look, check: Option<io::Result<DiskCheck>>) {
    match check {
        Some(Ok(check)) => super::conflict::follow(view, check),
        Some(Err(error)) if why == Look::Recovered => ide_core::diag::report("looking at a recovered file", error),
        _ => {}
    }
    if why == Look::Recovered {
        super::recovery::store(cx, view);
    }
}
