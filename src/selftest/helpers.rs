//! What the scenarios about editors and their files share: waiting for a condition, typing, the editor of a tab, and
//! answering an alert as a person would.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::MainThreadBound;
use ide_core::LockIgnoringPoison;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSModalResponse, NSTextField, NSView, NSWindow,
};
use objc2_core_foundation::{CFIndex, CFRunLoop, CFRunLoopActivity, CFRunLoopObserver, kCFRunLoopCommonModes};
use objc2_foundation::{NSPoint, NSRange, NSRunLoop, NSRunLoopCommonModes, NSTimer};

use crate::editor::EditorTextView;
use crate::util::{guarded, main_after};
use crate::window::{TabId, WindowController};

mod menus;
mod windows;
pub(crate) use menus::{menu_item, send_to};
pub(crate) use windows::*;

/// How long a condition wait gives up after.
pub(crate) const WAIT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(50);

/// How long `wait_drawn` waits for a window whose views keep asking to be drawn again before it goes on regardless.
const DRAW_LIMIT: Duration = Duration::from_secs(3);

/// Runs `then` on the main thread `delay` from now, from the main dispatch queue like `main_after`, but it may hold
/// what only the main thread can touch. Only for a duration the step itself is about, such as how long a key is held
/// or the rhythm of typing; a step that waits for a state uses `wait_until`, `wait_for`, `wait_drawn` or `next_turn`,
/// and one that checks that something does not happen uses `stays`.
pub(crate) fn after(delay: Duration, then: impl FnOnce() + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let then = MainThreadBound::new(then, mtm);
    main_after(delay, move || {
        if let Some(mtm) = MainThreadMarker::new() {
            (then.into_inner(mtm))();
        }
    });
}

/// Runs `then` once the main run loop ended the turn it is in, from a turn of its own: by then AppKit laid out and drew
/// what the turn left pending, Core Animation committed it, and AppKit closed the undo group of the turn's event, all
/// of which happen in the run loop's observers before it waits again.
pub(crate) fn next_turn(then: impl FnOnce() + 'static) {
    at_turn_end(move || in_any_mode_after(Duration::ZERO, then));
}

/// Runs `then` once `window` is drawn as it stands: the end of a turn after which neither the window nor a shown view
/// in it waits to be laid out or drawn, so that a picture or a measurement of it sees the state the step made. A
/// window whose views keep asking to be drawn, such as one with an animation, goes on after `DRAW_LIMIT` with a note
/// in the log.
pub(crate) fn wait_drawn(window: &NSWindow, then: impl FnOnce() + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let window = MainThreadBound::new(objc2::Message::retain(window), mtm);
    drawn_by(Instant::now() + DRAW_LIMIT, window, Box::new(then));
}

/// Calls `then` with `root` once its window is drawn as it stands, at once when the window is closed.
pub(crate) fn when_drawn(root: PathBuf, then: impl FnOnce(PathBuf) + 'static) {
    let window = crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().as_ref() == Some(&root))
        .and_then(|controller| controller.window());
    match window {
        Some(window) => wait_drawn(&window, move || then(root)),
        None => then(root),
    }
}

/// `wait_drawn` for every window of the app, for a step whose change shows in a window it does not hold.
pub(crate) fn wait_windows_drawn(then: impl FnOnce() + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let windows = NSApplication::sharedApplication(mtm).windows();
    let then: Box<dyn FnOnce()> = windows.iter().fold(Box::new(then), |then, window| {
        let window = MainThreadBound::new(window, mtm);
        Box::new(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                wait_drawn(window.get(mtm), then);
            }
        })
    });
    then();
}

fn drawn_by(deadline: Instant, window: MainThreadBound<Retained<NSWindow>>, then: Box<dyn FnOnce()>) {
    at_turn_end(move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        match pending_drawing(window.get(mtm)) {
            Some(_) if Instant::now() < deadline => drawn_by(deadline, window, then),
            pending => {
                if let Some(view) = &pending {
                    eprintln!("selftest: {view} still asks to be drawn after {DRAW_LIMIT:?}; going on");
                }
                let late = pending.is_some();
                in_any_mode_after(Duration::ZERO, move || {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    // Something that came in between, such as a server's answer, has the window wait again.
                    if !late && pending_drawing(window.get(mtm)).is_some() {
                        return drawn_by(deadline, window, then);
                    }
                    then();
                });
            }
        }
    });
}

/// The class of a shown view of `window` that still waits to be laid out or drawn, none when the window is drawn.
fn pending_drawing(window: &NSWindow) -> Option<String> {
    fn pending(view: &NSView) -> Option<String> {
        if view.isHiddenOrHasHiddenAncestor() || {
            let shown = view.visibleRect().size;
            shown.width <= 0.0 || shown.height <= 0.0
        } {
            return None;
        }
        if view.needsLayout() || view.needsDisplay() {
            return Some(view.class().name().to_string_lossy().into_owned());
        }
        view.subviews().iter().find_map(|child| pending(&child))
    }
    if !window.isVisible() {
        return None;
    }
    // SAFETY: The window's frame view, which holds the title bar and toolbar, outlives this call like the window.
    let frame = window
        .contentView()
        .map(|content| unsafe { content.superview() }.unwrap_or(content));
    let views = frame.and_then(|view| pending(&view));
    views.or_else(|| window.viewsNeedDisplay().then(|| "the window".to_string()))
}

/// Runs `then` inside the main run loop's next observer callout before it waits or leaves its mode, after AppKit's and
/// Core Animation's own observers of it; `then` only looks and schedules, as the run loop is mid-turn.
fn at_turn_end(then: impl FnOnce() + 'static) {
    let Some(main) = CFRunLoop::main() else { return };
    let then = Cell::new(Some(then));
    let block = RcBlock::new(move |_: *mut CFRunLoopObserver, _: CFRunLoopActivity| {
        if let Some(then) = then.take() {
            guarded((), then);
        }
    });
    let activities = CFRunLoopActivity::BeforeWaiting.0 | CFRunLoopActivity::Exit.0;
    // SAFETY: The default allocator and a block the main run loop calls on the main thread, the only one that touches
    // what it holds; the highest order puts it after every observer AppKit and Core Animation add.
    let observer = unsafe { CFRunLoopObserver::with_handler(None, activities, false, CFIndex::MAX, Some(&block)) };
    let Some(observer) = observer else { return };
    // SAFETY: Reading a constant CoreFoundation exports.
    let common = unsafe { kCFRunLoopCommonModes };
    main.add_observer(Some(&observer), common);
}

/// Checks over time that `holds` keeps holding: calls `then` with false as soon as it breaks, or with true once `limit`
/// passed and it held throughout. For a check that something does not happen, whose window of observation is the
/// check itself, not a pause.
pub(crate) fn stays(limit: Duration, holds: impl Fn() -> bool + 'static, then: impl FnOnce(bool) + 'static) {
    if !holds() {
        return then(false);
    }
    wait_within(limit, move || !holds(), move |broke| then(!broke));
}

/// Calls `then` with whether `ready` held, as soon as it does or once `WAIT` passed.
pub(crate) fn wait_until(ready: impl Fn() -> bool + 'static, then: impl FnOnce(bool) + 'static) {
    wait_within(WAIT, ready, then);
}

/// `wait_until` with a limit of its own, for a condition that takes longer than `WAIT` or one whose failure should
/// end the scenario sooner.
pub(crate) fn wait_within(limit: Duration, ready: impl Fn() -> bool + 'static, then: impl FnOnce(bool) + 'static) {
    wait_for_within(limit, move || ready().then_some(()), move |found| then(found.is_some()));
}

/// Calls `then` with what `find` found, as soon as it finds something or with none once `WAIT` passed.
pub(crate) fn wait_for<T: 'static>(find: impl Fn() -> Option<T> + 'static, then: impl FnOnce(Option<T>) + 'static) {
    wait_for_within(WAIT, find, then);
}

/// `wait_for` with a limit of its own.
pub(crate) fn wait_for_within<T: 'static>(
    limit: Duration,
    find: impl Fn() -> Option<T> + 'static,
    then: impl FnOnce(Option<T>) + 'static,
) {
    poll(Instant::now() + limit, find, then);
}

fn poll<T: 'static>(deadline: Instant, find: impl Fn() -> Option<T> + 'static, then: impl FnOnce(Option<T>) + 'static) {
    after(POLL, move || match find() {
        Some(found) => then(Some(found)),
        None if Instant::now() > deadline => then(None),
        None => poll(deadline, find, then),
    });
}

/// Calls `then` with `root` and whether `ready` held for the window of `root`, as soon as it does or once `WAIT`
/// passed.
pub(crate) fn wait_on(
    root: PathBuf,
    ready: impl Fn(&WindowController) -> bool + 'static,
    then: impl FnOnce(PathBuf, bool) + 'static,
) {
    wait_on_within(root, WAIT, ready, then);
}

/// `wait_on` with a limit of its own.
pub(crate) fn wait_on_within(
    root: PathBuf,
    limit: Duration,
    ready: impl Fn(&WindowController) -> bool + 'static,
    then: impl FnOnce(PathBuf, bool) + 'static,
) {
    let folder = root.clone();
    wait_within(
        limit,
        move || project_window(&folder).is_some_and(|c| ready(&c)),
        move |ok| then(root, ok),
    );
}

/// The window whose folder is `root` as it is given, so that it is still found once the folder is gone.
pub(crate) fn project_window(root: &Path) -> Option<Retained<WindowController>> {
    crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().as_deref() == Some(root))
}

/// The end of a scenario's time, below the runner's limit for it in `xtask/src/selftest.rs`, so that the scenario
/// still writes its report when every wait runs to its bound.
pub(crate) struct Deadline(std::sync::OnceLock<Instant>);

impl Deadline {
    /// A deadline that has not started; until it does, waits keep only their own limits.
    pub(crate) const fn new() -> Deadline {
        Deadline(std::sync::OnceLock::new())
    }

    /// Ends the scenario's time `budget` from now.
    pub(crate) fn start(&self, budget: Duration) {
        let _ = self.0.set(Instant::now() + budget);
    }

    /// Calls `then` with whether `ready` held and how long it waited, as soon as it does or once `within` or the
    /// scenario's time passed.
    pub(crate) fn poll(
        &self,
        within: Duration,
        ready: impl Fn() -> bool + 'static,
        then: impl FnOnce(bool, Duration) + 'static,
    ) {
        let started = Instant::now();
        let limit = self
            .0
            .get()
            .map_or(within, |end| within.min(end.saturating_duration_since(started)));
        wait_within(limit, ready, move |ok| then(ok, started.elapsed()));
    }
}

/// Trusts `folder` and opens it as the user does; its root with links resolved.
pub(crate) fn open_trusted(folder: &Path) -> PathBuf {
    crate::trust::trust(folder);
    if let Some(mtm) = MainThreadMarker::new() {
        let cx = crate::window::app();
        crate::probe::list_workspace_at_once(&cx, folder);
        crate::app::open_project(&cx, mtm, folder.to_path_buf());
    }
    folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf())
}

/// Calls `then` with the window of `folder` once it shows, or with none once `WAIT` passed.
pub(crate) fn wait_for_window(folder: &Path, then: impl FnOnce(Option<Retained<WindowController>>) + 'static) {
    let folder = folder.to_path_buf();
    wait_for(move || window_of(&folder), then);
}

/// Calls `then` with the editor of `file` in `folder`'s window, opening it there, once it shows, or with none once
/// `WAIT` passed.
pub(crate) fn wait_for_editor(
    folder: &Path,
    file: &Path,
    then: impl FnOnce(Option<Retained<EditorTextView>>) + 'static,
) {
    let (folder, file) = (folder.to_path_buf(), file.to_path_buf());
    wait_for(
        move || {
            let controller = window_of(&folder)?;
            editor_in(&controller, &file).or_else(|| {
                controller.tabs().open_file(&file);
                editor_in(&controller, &file)
            })
        },
        then,
    );
}

/// The folder `name` in the run's home, which a scenario fills and opens.
pub(crate) fn folder(name: &str) -> PathBuf {
    ide_core::paths::home().join(name)
}

/// `folder(name)` as the app knows it, with links resolved; the folder itself when it does not exist yet.
pub(crate) fn root(name: &str) -> PathBuf {
    let folder = folder(name);
    folder.canonicalize().unwrap_or(folder)
}

/// Makes the folder `name` with `files`, given by path within it and text, and returns its root.
pub(crate) fn make_project(name: &str, files: &[(&str, &str)]) -> std::io::Result<PathBuf> {
    let folder = folder(name);
    std::fs::create_dir_all(&folder)?;
    for (path, text) in files {
        let file = folder.join(path);
        std::fs::create_dir_all(file.parent().unwrap_or(&folder))?;
        std::fs::write(file, text)?;
    }
    Ok(root(name))
}

/// Makes the folder `name` with `files`, trusts it, opens it as the user does and calls `then` with its window once it
/// shows; when it does not, that is a failed check and the end of `scenario`.
pub(crate) fn open_project(
    scenario: &'static str,
    name: &str,
    files: &[(&str, &str)],
    then: impl FnOnce(Retained<WindowController>) + 'static,
) {
    let root = match make_project(name, files) {
        Ok(root) => root,
        Err(error) => {
            return super::give_up_saying(scenario, "the scenario's folder is made", error.to_string());
        }
    };
    let root = open_trusted(&root);
    wait_for_window(&root.clone(), move |controller| match controller {
        Some(controller) => then(controller),
        None => {
            super::give_up_saying(
                scenario,
                "the scenario's folder opens in a window",
                root.display().to_string(),
            );
        }
    });
}

pub(crate) fn window_of(folder: &Path) -> Option<Retained<WindowController>> {
    let root = folder.canonicalize().ok()?;
    crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().as_ref() == Some(&root))
}

/// Opens `folder` in a window of its own, as "In neuem Fenster öffnen" does, for a scenario that needs two folders
/// side by side; opening it as the user does would replace the folder of the window in front.
pub(crate) fn open_beside(mtm: MainThreadMarker, folder: &Path) {
    let root = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    let cx = crate::window::app();
    crate::probe::list_workspace_at_once(&cx, &root);
    WindowController::open_new(&cx, mtm, Some(root))
        .restoring()
        .open_layout();
}

/// The app's open editors, for what `ide_ui_editor` does with them.
pub(crate) fn editors() -> ide_ui_editor::State {
    crate::window::app().editor().clone()
}

/// The app's language servers, for what `ide_ui_lsp` does with them.
pub(crate) fn servers() -> ide_ui_lsp::LspState {
    crate::window::app().lsp().clone()
}

/// The app's running exports.
pub(crate) fn exports() -> Rc<ide_ui_export::State> {
    crate::window::app().exports().clone()
}

/// The app's dictations.
#[cfg(feature = "dictation")]
pub(crate) fn dictations() -> Rc<ide_ui_dictation::State> {
    crate::window::app().dictation().clone()
}

/// The editor of `path` in a tab of `controller`'s window.
pub(crate) fn editor_in(controller: &WindowController, path: &Path) -> Option<Retained<EditorTextView>> {
    crate::editor::editor_for(controller.context().editor(), controller, path)
}

pub(crate) fn editor(controller: &WindowController, title: &str) -> Option<Retained<EditorTextView>> {
    let id = tab(controller, title)?;
    ide_ui_editor::probe::editors_of(&editors(), controller)
        .into_iter()
        .find_map(|(tab, view)| (tab == id).then_some(view))
}

pub(crate) fn tab(controller: &WindowController, title: &str) -> Option<TabId> {
    let titles = crate::probe::tab_titles(controller);
    let index = titles.iter().position(|t| t == title)?;
    controller.tabs().ids().get(index).copied()
}

/// Selects `range` of `view` and types `text` over it, a character at a time as the keyboard does, then lets an event
/// pass: AppKit closes the undo group of typing once the event loop has handled an event, and without one the next
/// undoable change would join it.
pub(crate) fn type_at(view: &EditorTextView, range: NSRange, text: &str) {
    view.setSelectedRange(range);
    type_chars(view, text);
    post_event();
}

/// Types `text` into `view` where its selection is, a character at a time as the keyboard does.
pub(crate) fn type_chars(view: &EditorTextView, text: &str) {
    for c in text.chars() {
        ide_ui_editor::probe::type_text(view, &c.to_string());
    }
}

/// The UTF-16 offset `into` past where `needle` first stands in the text of `view`.
pub(crate) fn utf16_offset_of(view: &EditorTextView, needle: &str, into: usize) -> Option<usize> {
    let text = text_of(view);
    let byte = text.find(needle)?;
    Some(utf16_len(&text[..byte]) + into)
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(crate) fn text_of(view: &EditorTextView) -> String {
    view.document().text().to_string()
}

/// How often a call waiting for an alert looks for it.
const ALERT_POLL: Duration = Duration::from_millis(50);

/// The calls waiting for an alert, in the order they began to, and the alerts handed to one already.
struct AlertWaits {
    next: u64,
    /// Each waiting call's place in line and the message it waits for, if it waits for one.
    waiting: Vec<(u64, Option<String>)>,
    /// The window numbers of the alerts handed to a call, which ends them.
    handed: Vec<isize>,
}

static ALERT_WAITS: Mutex<AlertWaits> = Mutex::new(AlertWaits {
    next: 0,
    waiting: Vec::new(),
    handed: Vec::new(),
});

/// The messages of the alerts `answer_when_shown` answered, first first.
static ANSWERED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Calls `then` with the alert or panel that runs modal as soon as one shows that says `saying`, any when none, and
/// `then` ends it. Each alert goes to the call that began to wait first among those it suits; one that does not show
/// within `WAIT` leaves `then` uncalled. Run loop timers look for it, which fire also while an alert runs modal and
/// holds up the main dispatch queue.
pub(crate) fn when_alert_shows(saying: Option<String>, then: impl FnOnce(&NSWindow) + 'static) -> AlertWait {
    wait_for_alert(saying, true, Box::new(then))
}

/// `when_alert_shows` for a look at the alert, such as a picture, that leaves it to the next call waiting for it.
pub(crate) fn look_at_alert(saying: Option<String>, then: impl FnOnce(&NSWindow) + 'static) -> AlertWait {
    wait_for_alert(saying, false, Box::new(then))
}

/// A call that waits for an alert, which may show or not.
pub(crate) struct AlertWait(u64);

impl AlertWait {
    /// Stops waiting, once the alert can no longer show, so that the next alert goes to the call waiting after it.
    pub(crate) fn stop(self) {
        ALERT_WAITS
            .lock_ignoring_poison()
            .waiting
            .retain(|(waiting, _)| *waiting != self.0);
    }
}

fn wait_for_alert(saying: Option<String>, takes: bool, then: Box<dyn FnOnce(&NSWindow)>) -> AlertWait {
    let place = {
        let mut waits = ALERT_WAITS.lock_ignoring_poison();
        let place = waits.next;
        waits.next += 1;
        waits.waiting.push((place, saying));
        place
    };
    poll_alert(place, takes, Instant::now() + WAIT, then);
    AlertWait(place)
}

fn poll_alert(place: u64, takes: bool, deadline: Instant, then: Box<dyn FnOnce(&NSWindow)>) {
    in_any_mode_after(ALERT_POLL, move || {
        let shown = MainThreadMarker::new().and_then(shown_alert);
        let waiting = ALERT_WAITS
            .lock_ignoring_poison()
            .waiting
            .iter()
            .any(|(waiting, _)| *waiting == place);
        if !waiting {
            return;
        }
        if let Some(alert) = shown.filter(|alert| first_in_line(place, alert, takes)) {
            then(&alert);
        } else if Instant::now() > deadline {
            ALERT_WAITS
                .lock_ignoring_poison()
                .waiting
                .retain(|(waiting, _)| *waiting != place);
        } else {
            poll_alert(place, takes, deadline, then);
        }
    });
}

/// Whether `alert` goes to the call waiting at `place`, which then leaves the line, marking it handed if it `takes`
/// it: no call waits before it that `alert` suits, and no call took `alert` already.
fn first_in_line(place: u64, alert: &NSWindow, takes: bool) -> bool {
    let number = alert.windowNumber();
    let texts = alert_texts();
    let says = |saying: &Option<String>| saying.as_ref().is_none_or(|message| texts.contains(message));
    let mut waits = ALERT_WAITS.lock_ignoring_poison();
    let first = waits
        .waiting
        .iter()
        .find(|(_, saying)| says(saying))
        .map(|(waiting, _)| *waiting);
    if waits.handed.contains(&number) || first != Some(place) {
        return false;
    }
    waits.waiting.retain(|(waiting, _)| *waiting != place);
    if takes {
        waits.handed.push(number);
    }
    true
}

/// Answers the alert that says `message`, as soon as it shows, with its button `response`; the cell tells whether it
/// did.
pub(crate) fn answer_alert_saying(message: String, response: NSModalResponse) -> Rc<Cell<bool>> {
    answer_alert_when_shown(Some(message), response)
}

/// Answers the next alert, or the one that says `saying`, with its button `response` as soon as it shows; the cell
/// tells whether it did.
pub(crate) fn answer_alert_when_shown(saying: Option<String>, response: NSModalResponse) -> Rc<Cell<bool>> {
    let answered = Rc::new(Cell::new(false));
    let seen = Rc::clone(&answered);
    when_alert_shows(saying, move |_| {
        seen.set(true);
        answer_alert(response);
    });
    answered
}

/// Answers the next alert with `response` as soon as it shows, typing `text` into its field first when given, and
/// notes its message for `answered`.
pub(crate) fn answer_when_shown(response: NSModalResponse, text: Option<&'static str>) {
    when_alert_shows(None, move |alert| {
        if let (Some(text), Some(content)) = (text, alert.contentView()) {
            fill_field(&content, text);
        }
        let message = alert_texts().into_iter().find(|t| !t.is_empty()).unwrap_or_default();
        ANSWERED.lock_ignoring_poison().push(message);
        answer_alert(response);
    });
}

/// The messages of the alerts `answer_when_shown` answered, first first.
pub(crate) fn answered() -> Vec<String> {
    ANSWERED.lock_ignoring_poison().clone()
}

fn fill_field(view: &NSView, text: &str) -> bool {
    if let Some(field) = view.downcast_ref::<NSTextField>()
        && field.isEditable()
    {
        field.setStringValue(&crate::util::ns(text));
        return true;
    }
    view.subviews().iter().any(|child| fill_field(&child, text))
}

/// Takes a picture named `name` of the next alert as soon as it shows, drawn by AppKit: `screencapture` gets an alert
/// panel only as transparent pixels.
pub(crate) fn picture_alert(name: &'static str) {
    look_at_alert(None, move |alert| super::drawn_snapshot(alert, name));
}

/// Runs `then` once, `delay` from now, also while an alert runs modal.
pub(super) fn in_any_mode_after(delay: Duration, then: impl FnOnce() + 'static) {
    let then = Cell::new(Some(then));
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
        if let Some(then) = then.take() {
            then();
        }
    });
    // SAFETY: The main run loop calls the block on the main thread, the only one that touches what it holds.
    let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(delay.as_secs_f64(), false, &block) };
    // SAFETY: The main run loop takes the timer in its common modes, which include the one modal alerts run in.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}

/// Whether no alert is up, so the next one a step opens is the only one.
pub(crate) fn no_alert() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| shown_alert(mtm).is_none())
}

/// The alert in front: one of its own, or a sheet on a window.
fn shown_alert(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    let modal = app.modalWindow();
    modal.or_else(|| app.windows().iter().find_map(|window| window.attachedSheet()))
}

pub(super) fn alert_texts() -> Vec<String> {
    let mut found = Vec::new();
    let mtm = MainThreadMarker::new();
    let alert = mtm.and_then(shown_alert);
    if let Some(content) = alert.and_then(|alert| alert.contentView()) {
        texts_in(&content, &mut found);
    }
    found
}

pub(super) fn texts_in(view: &NSView, out: &mut Vec<String>) {
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        out.push(field.stringValue().to_string());
    }
    for child in view.subviews().iter() {
        texts_in(&child, out);
    }
}

/// Ends the alert in front as a click on its button `response` would.
pub(crate) fn answer_alert(response: NSModalResponse) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    if app.modalWindow().is_none() {
        if let Some(sheet) = shown_alert(mtm)
            && let Some(window) = sheet.sheetParent()
        {
            window.endSheet_returnCode(&sheet, response);
        }
        return;
    }
    app.stopModalWithCode(response);
    // A stop asked for outside the alert's own events takes effect with the next event.
    post_event();
}

/// Puts an empty event in front of the app's event queue.
pub(crate) fn post_event() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::new(0.0, 0.0),
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    );
    if let Some(event) = event {
        NSApplication::sharedApplication(mtm).postEvent_atStart(&event, true);
    }
}

/// For every table in `window`, how far the buttons below it stand from it and the names of their pictures, left to
/// right; tables without buttons below are left out.
pub(crate) fn list_bars(window: &objc2_app_kit::NSWindow) -> Vec<(f64, Vec<String>)> {
    fn collect(
        view: &NSView,
        tables: &mut Vec<Retained<NSView>>,
        buttons: &mut Vec<Retained<objc2_app_kit::NSButton>>,
    ) {
        if view.isHidden() {
            return;
        }
        if let Some(scroll) = view.downcast_ref::<objc2_app_kit::NSScrollView>()
            && scroll
                .documentView()
                .is_some_and(|document| document.downcast_ref::<objc2_app_kit::NSTableView>().is_some())
        {
            tables.push(objc2::Message::retain(view));
            return;
        }
        if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>() {
            buttons.push(objc2::Message::retain(button));
            return;
        }
        for child in view.subviews().iter() {
            collect(&child, tables, buttons);
        }
    }
    let Some(content) = window.contentView() else {
        return Vec::new();
    };
    content.layoutSubtreeIfNeeded();
    let (mut tables, mut buttons) = (Vec::new(), Vec::new());
    collect(&content, &mut tables, &mut buttons);
    let frame = |view: &NSView| view.convertRect_toView(view.bounds(), None);
    tables
        .iter()
        .filter_map(|table| {
            let table = frame(table);
            let mut below: Vec<(objc2_foundation::NSRect, String)> = buttons
                .iter()
                .map(|button| {
                    let name = button
                        .image()
                        .and_then(|image| image.name())
                        .map_or_else(|| button.title().to_string(), |name| name.to_string());
                    (frame(button), name)
                })
                .filter(|(rect, _)| {
                    let gap = table.origin.y - (rect.origin.y + rect.size.height);
                    (-2.0..12.0).contains(&gap)
                        && rect.origin.x >= table.origin.x - 1.0
                        && rect.origin.x < table.origin.x + table.size.width
                })
                .collect();
            below.sort_by(|a, b| a.0.origin.x.total_cmp(&b.0.origin.x));
            let first = below.first()?.0;
            let gap = table.origin.y - (first.origin.y + first.size.height);
            Some((gap, below.into_iter().map(|(_, name)| name).collect()))
        })
        .collect()
}

/// What every AI tab shows instead of a running session, for a check that waited in vain.
pub(crate) fn tabs_said() -> String {
    let said: Vec<String> = ide_ui_agent::all(&ide_ui_agent::state())
        .iter()
        .map(|t| {
            format!(
                "{} {:?}",
                ide_ui_agent::probe::tab(t).agent_name(),
                ide_ui_agent::probe::tab(t).problem_texts()
            )
        })
        .collect();
    said.join(" | ")
}

/// The picture `name` of `window` with the sheet on it, taken from the screen: a capture of a sheet's own window comes
/// out empty.
pub(crate) fn sheet_picture(window: &NSWindow, name: &str) {
    let (Some(path), Some(mtm)) = (super::picture_path(name), MainThreadMarker::new()) else {
        return;
    };
    let Some(screen_height) = objc2_app_kit::NSScreen::screens(mtm)
        .firstObject()
        .map(|s| s.frame().size.height)
    else {
        return gone();
    };
    let frame = window.frame();
    let region = format!(
        "-R{},{},{},{}",
        frame.origin.x,
        screen_height - frame.origin.y - frame.size.height,
        frame.size.width,
        frame.size.height
    );
    super::capture(&[&region], &path);
}

/// Runs `then` once the sheet on `window` has slid in, its frame the same in two looks in a row, and drawn itself;
/// with whether it showed.
pub(crate) fn when_sheet_settled(window: Retained<NSWindow>, then: impl FnOnce(bool) + 'static) {
    let looked = window.clone();
    let last = Cell::new(None);
    let still = move || {
        let frame = (looked.attachedSheet())
            .filter(|sheet| sheet.isVisible())
            .map(|sheet| sheet.frame());
        frame.is_some() && last.replace(frame) == frame
    };
    wait_until(still, move |ok| match window.attachedSheet() {
        Some(sheet) => wait_drawn(&sheet, move || then(ok)),
        None => then(false),
    });
}

/// The recoveries of unsaved texts that wait in the data folder.
pub(crate) fn pending_recoveries() -> Vec<ide_document::recovery::RecoveryId> {
    ide_document::recovery::Recovery::in_data_dir()
        .pending()
        .map(|p| p.into_iter().map(|p| p.id).collect())
        .unwrap_or_default()
}

/// Whether gitleaks lies on the login shell's PATH.
pub(crate) fn gitleaks_installed() -> bool {
    crate::environment::get()
        .and_then(|env| {
            env.iter()
                .find(|(name, _)| name == "PATH")
                .map(|(_, path)| path.clone())
        })
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("gitleaks").is_file()))
}
