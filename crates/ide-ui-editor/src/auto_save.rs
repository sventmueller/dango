//! Editors that save on their own (E562), once typing rests or when the user leaves them. The write is that of `saving`,
//! which opens no dialog for it.

use ide_document::auto_save::{AutoSave, Obstacle, Verdict, verdict};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{
    NSApplication, NSTextInputClient, NSView, NSWindow, NSWindowDidBecomeKeyNotification,
    NSWindowDidResignKeyNotification,
};

use crate::followers::Turn;
use crate::saving::Manner;
use crate::util::{constant, observe};
use crate::view::{EditorTextView, Follower, State, find_editor_in};

/// How many seconds typing rests before the text is saved, and how long a save waits for what passes.
const PAUSE: f64 = 1.0;

/// Each edit puts the save off until typing rests.
pub(crate) const RESTS: Follower = Follower::once(
    ide_core::signpost::name!("edit: auto save"),
    Turn::Schedule,
    |view, _| edited(view),
)
.restarting(edited);

fn choice(cx: &State) -> AutoSave {
    cx.editor().auto_save.get_or_read(crate::host::auto_save)
}

/// Has the open editors follow the setting once it changed, those with unsaved text at once.
pub(crate) fn follow_setting(cx: &State) {
    cx.editor().auto_save.forget();
    for view in cx.editors().live() {
        edited(&view);
    }
}

/// The text of `view` changed, or is to be saved after all: the pause begins.
pub(crate) fn edited(view: &EditorTextView) {
    if choice(view.cx()) == AutoSave::AfterPause {
        view.later(sel!(ideAutoSaveRested), PAUSE);
    }
}

/// Typing in `view` rested.
pub(crate) fn rested(view: &EditorTextView) {
    if choice(view.cx()) == AutoSave::AfterPause {
        attempt(view, Manner::Pause);
    }
}

/// The new tab's editor `view` hears of its window, which is another one once its tab moves, losing the keyboard, as
/// with an app in the background, and getting it back.
pub(crate) fn watch(view: &EditorTextView) {
    let lost = constant!(NSWindowDidResignKeyNotification);
    let got = constant!(NSWindowDidBecomeKeyNotification);
    for (name, then) in [(lost, left as fn(&EditorTextView)), (got, came_back)] {
        let editor = Weak::from(view);
        let watch = observe(view.mtm(), name, None, move |notification| {
            let Some(editor) = editor.load() else { return };
            let window = notification
                .object()
                .and_then(|object| object.downcast::<NSWindow>().ok());
            if window.is_some() && window == editor.window() {
                then(&editor);
            }
        });
        view.ivars().watches.borrow_mut().push(watch);
    }
}

/// `view` may have lost the keyboard, which shows once the run loop is done with what moves it. While a write of it runs,
/// its text may be unsaved again after that.
pub(crate) fn left(view: &EditorTextView) {
    let unsaved = || view.document().is_dirty() || view.ivars().file.writes.borrow().is_writing();
    if choice(view.cx()) == AutoSave::OnLeaving && unsaved() {
        view.later(sel!(ideAutoSaveLeft), 0.0);
    }
}

/// `view` saves as ⌘S does if the keyboard is elsewhere by now.
pub(crate) fn left_for_good(view: &EditorTextView) {
    if is_left(view) {
        attempt(view, Manner::Leaving);
    }
}

fn is_left(view: &EditorTextView) -> bool {
    choice(view.cx()) == AutoSave::OnLeaving && !has_keyboard(view)
}

/// Whether what the user types goes to `view` or to a field around its text, such as that of its find bar.
fn has_keyboard(view: &EditorTextView) -> bool {
    let Some(window) = view.window().filter(|window| window.isKeyWindow()) else {
        return false;
    };
    let Some(first) = window.firstResponder() else {
        return false;
    };
    let Some(first) = first.downcast_ref::<NSView>() else {
        return false;
    };
    match view.enclosingScrollView() {
        Some(scroll) => first.isDescendantOf(&scroll),
        None => first.isDescendantOf(view),
    }
}

/// The user came back to `view`: its status bar says why its text is still unsaved, which nobody read while it was
/// hidden.
pub(crate) fn came_back(view: &EditorTextView) {
    if view.ivars().file.unsaved_because.borrow().is_none() || !has_keyboard(view) {
        return;
    }
    let because = view.ivars().file.unsaved_because.take();
    if let Some(because) = because.filter(|_| view.document().is_dirty()) {
        crate::lsp::status::note(view, &because);
    }
}

/// Saves `view` in `manner` unless something keeps it, and asks again in a moment where that passes. The run loop still
/// holds an editor that closed meanwhile, whose text goes nowhere anymore.
fn attempt(view: &EditorTextView, manner: Manner) {
    if find_editor_in(view.cx(), view.ivars().serial).is_none() {
        return;
    }
    match verdict(obstacles(view)) {
        Verdict::Save if manner == Manner::Leaving => save_as_asked(view),
        Verdict::Save => crate::saving::save_automatically(view, manner),
        Verdict::Later => again(view, manner),
        Verdict::No => {}
    }
}

/// Takes back the write `view` began on its own, unless its lane has begun it, and has the editor try again in a moment,
/// so that text the user is about to give up does not reach the disk. Whether such a write runs, which `once_over` waits
/// for.
pub(crate) fn withdraw(view: &EditorTextView) -> bool {
    let writes = &view.ivars().file.writes;
    if writes.borrow_mut().withdraw() {
        let manner = writes.borrow().manner;
        crate::saving::withdrawn(view);
        again(view, manner);
    }
    writes.borrow().is_unasked()
}

/// Tries the save of `view` in `manner` once more in a moment.
pub(crate) fn again(view: &EditorTextView, manner: Manner) {
    match manner {
        Manner::Pause => view.later(sel!(ideAutoSaveRested), PAUSE),
        Manner::Leaving => view.later(sel!(ideAutoSaveLeft), PAUSE),
        Manner::Asked => {}
    }
}

/// Saves `view` formatted, as ⌘S does; what keeps it, and whether the user is back in it, is looked at once more when the
/// formatter answered.
fn save_as_asked(view: &EditorTextView) {
    let write = |view: &EditorTextView| match verdict(obstacles(view)) {
        _ if !is_left(view) => {}
        Verdict::Save => crate::saving::save_automatically(view, Manner::Leaving),
        Verdict::Later => again(view, Manner::Leaving),
        Verdict::No => {}
    };
    #[cfg(feature = "lsp")]
    {
        let editor = Weak::from(view);
        crate::lsp::save(
            view,
            Box::new(move |_| {
                if let Some(view) = editor.load() {
                    write(&view);
                }
            }),
        );
    }
    #[cfg(not(feature = "lsp"))]
    write(view);
}

fn obstacles(view: &EditorTextView) -> impl Iterator<Item = Obstacle> {
    let file = &view.ivars().file;
    let document = view.document();
    let app = NSApplication::sharedApplication(view.mtm());
    let asks = |window: &NSWindow| window.attachedSheet().is_some();
    // The question what closing a window's other tabs and workspaces would lose hangs on the one that shows.
    let asking = app.modalWindow().is_some()
        || view
            .window()
            .is_some_and(|own| asks(&own) || !own.isVisible() && app.windows().iter().any(|w| asks(&w)));
    [
        (!document.is_dirty(), Obstacle::Saved),
        (document.path().is_none(), Obstacle::Unnamed),
        (document.read_only().is_some(), Obstacle::ReadOnly),
        (file.conflict.borrow().is_some(), Obstacle::Conflict),
        (file.given_up.get().is_some(), Obstacle::GivenUp),
        (view.ivars().tab.get().is_none(), Obstacle::Excerpt),
        (view.hasMarkedText(), Obstacle::Composing),
        (asking, Obstacle::Asking),
        (file.writes.borrow().is_writing(), Obstacle::Writing),
    ]
    .into_iter()
    .filter_map(|(stands, obstacle)| stands.then_some(obstacle))
}
