//! Looks at an open editor's file on the disk lane, so that a file the watcher reports, or one on a volume that stops
//! answering, never holds up typing. The lane also compares the file with the text, so the main thread only makes the
//! edits, one editor per turn of the main queue, so that a checkout changing the files of many editors holds up no turn
//! with all their reloads. A look at a text or a file that moved on meanwhile is followed by another.

use dispatch2::MainThreadBound;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};

use crate::conflict::Stale;
use crate::held::shared::{Finding, Look};
use crate::util::{RETRY, main_after};
use crate::view::{EditorTextView, State};

/// Looks at the file of `view`, an editor of `cx`, if it has one, and follows what changed there once the look is done.
/// While a write of the editor runs, which may already show in the file, the look waits for its end.
pub(super) fn look(cx: &State, view: &EditorTextView, why: Look) {
    let file = &view.ivars().file;
    if file.writes.borrow().is_writing() {
        let why = file.disk_waits.get().filter(|_| why == Look::Changed).unwrap_or(why);
        file.disk_waits.set(Some(why));
        return;
    }
    let Some(job) = view.document().disk_look() else {
        return;
    };
    let asked = file.disk_asked.get() + 1;
    file.disk_asked.set(asked);
    let (serial, way) = (view.ivars().serial, cx.way());
    let lanes = [&ide_core::lane::DISK, &ide_core::lane::READS];
    let queued = lanes.into_iter().any(|lane| {
        let (job, way) = (job.clone(), way.clone());
        lane.ask(
            move || job.run(),
            move |found| {
                way.soon(move |cx| {
                    let finding = Finding {
                        serial,
                        asked,
                        why,
                        found,
                    };
                    take_turn(cx, Some(finding));
                });
            },
        )
        .is_ok()
    });
    if queued {
        return;
    }
    if why == Look::Recovered {
        crate::recovery::store(cx, view);
    }
    let editor = MainThreadBound::new(Weak::from(view), view.mtm());
    main_after(RETRY, move || {
        let view = ide_core::main_thread::marker().and_then(|mtm| editor.get(mtm).load());
        if let Some(view) = view.filter(|view| view.ivars().file.disk_asked.get() == asked) {
            look(view.cx(), &view, Look::Changed);
        }
    });
}

/// No write of `view` runs anymore: the look that waited for that begins.
pub(super) fn written(cx: &State, view: &EditorTextView) {
    if view.ivars().file.writes.borrow().is_writing() {
        return;
    }
    if let Some(why) = view.ivars().file.disk_waits.take() {
        look(cx, view, why);
    }
}

/// Queues `finding` behind those of other editors, which the main queue takes one per turn; `None` takes the next.
fn take_turn(cx: &State, finding: Option<Finding>) {
    let queue = &cx.editor().disk_found;
    if let Some(finding) = finding {
        queue.waiting.borrow_mut().push_back(finding);
        if !queue.draining.replace(true) {
            cx.way().soon(|cx| take_turn(cx, None));
        }
        return;
    }
    let finding = queue.waiting.borrow_mut().pop_front();
    if let Some(finding) = finding {
        found(cx, finding);
    }
    if queue.waiting.borrow().is_empty() {
        queue.draining.set(false);
    } else {
        cx.way().soon(|cx| take_turn(cx, None));
    }
}

fn found(cx: &State, finding: Finding) {
    let Finding {
        serial,
        asked,
        why,
        found,
    } = finding;
    let Some(view) = crate::view::find_editor(cx, serial) else {
        return;
    };
    let file = &view.ivars().file;
    if file.disk_asked.get() != asked {
        if why == Look::Recovered {
            crate::recovery::store(cx, &view);
        }
        return;
    }
    if file.writes.borrow().is_writing() {
        look(cx, &view, why);
        return;
    }
    match found {
        Some(Ok(found)) => {
            if let Err(Stale) = crate::conflict::follow(&view, found) {
                look(cx, &view, why);
                return;
            }
        }
        Some(Err(error)) if why == Look::Recovered => ide_core::diag::report("looking at a recovered file", error),
        Some(Err(_)) => {}
        None => ide_core::diag::report("looking at a file", "the look panicked"),
    }
    if why == Look::Recovered {
        crate::recovery::store(cx, &view);
    }
}
