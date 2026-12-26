//! The dictations through lowspeak: the registered fields, the running recording and its transcriptions, the keys,
//! and the actions of the microphone buttons and the menu item.

mod ask;
pub mod choices;
mod controls;
mod deliver;
mod desk;
mod engine;
mod fn_key;
mod keys;
mod later;
mod microphone;
mod models;
mod provider_keys;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
#[cfg(test)]
mod tests;

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use lowspeak::audio::recorder::StartError;
use lowspeak::dictation::{Choices, Dictation, Event, Failure, Target, texts_for_locale};
use lowspeak::i18n::Texts;
use lowspeak::models::ApiProvider;
use lowspeak::transcription::error::TranscriptionError;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSBeep, NSMenuItem, NSStackView, NSStackViewGravity, NSTextField, NSTextView};
use objc2_foundation::{NSBundle, NSObjectProtocol};
use splat_i18n::{t, tf};

pub use controls::Mic;
pub use deliver::{is_dictating_in, send_in};
use desk::{Act, Desk, Phase};
pub use engine::EngineError;
pub use fn_key::{FnState, ask_permission as ask_fn_permission, fn_state, setting_changed as fn_setting_changed};
pub use keys::{KeyError, PROVIDERS, Refused, Secrets};
use later::{IN_USE, in_use, later};
pub use models::{cancel_download, download, download_failed, downloading, installed};
use provider_keys::keys_of;
pub use provider_keys::{
    enter_key, has_key, key_loading, lowspeak_has_key, remove_key, take_over_key, when_key_loaded,
};

use crate::DictationField;
use ide_ui_common::back::{Back, Home};
use ide_ui_common::util::{guarded, main_soon, ns};
use ide_ui_common::{build, constant};

/// How long a note under a field stays, such as why a dictation failed.
const NOTE: Duration = Duration::from_secs(8);
/// How long a start the busy microphone refused waits before it asks again, and how often.
const RETRY: Duration = Duration::from_millis(250);
const RETRIES: u32 = 20;
/// How long quitting waits for the local model to let go.
const SHUTDOWN: Duration = Duration::from_secs(3);

/// How the user asked for a dictation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Via {
    Button,
    Menu,
    Fn,
}

#[derive(Clone)]
struct Note {
    text: String,
    error: bool,
    id: u64,
}

struct Place {
    field: Rc<dyn DictationField>,
    text: Weak<NSTextView>,
    mic: Mic,
    line: Weak<NSTextField>,
    note: Option<Note>,
    pulsing: bool,
    /// Whether a dictation into the field ran when its controls were last shown.
    busy: bool,
}

struct Hub {
    desk: Desk,
    places: HashMap<Target, Place>,
    next: Target,
    notes: u64,
    keys: Arc<keys::Keys>,
    dictation: Option<Dictation>,
    asked: HashSet<ApiProvider>,
    retries: HashMap<Target, u32>,
    shortcut: String,
}

/// The dictations and what fn does.
#[derive(Default)]
pub struct State {
    /// What the buttons and the menu item of dictation send their actions to.
    target: OnceCell<Retained<DictationTarget>>,
    /// The way back from other threads; kept here so that the last one never drops there.
    home: Home<State>,
    hub: RefCell<Option<Hub>>,
    /// What lowspeak reported and the hub has yet to take, in its order.
    events: RefCell<VecDeque<Event>>,
    later: later::Later,
    fn_key: RefCell<fn_key::FnKey>,
    models: RefCell<models::Downloads>,
    /// What to call once the keychain answered for a provider's key.
    awaited: RefCell<HashMap<ApiProvider, Box<dyn FnOnce()>>>,
}

/// The app dictation runs in, as far as it needs it.
pub trait Host {
    /// The choices as the app's settings hold them now; lowspeak's threads ask at the start of each dictation.
    fn choices(&self) -> Choices;
    /// Whether fn dictates, as the settings say.
    fn with_fn(&self) -> bool;
    /// Whether the app asked macOS for the Accessibility permission, in an earlier run or this one.
    fn permission_asked(&self) -> bool;
    /// Keeps that the app asked macOS for the Accessibility permission; asking again is the user's choice in the
    /// settings.
    fn remember_permission_asked(&self);
    /// The shortcut of the dictation's action, as macOS writes shortcuts; empty without one.
    fn shortcut(&self) -> String;
    /// Where the app keeps the dictation's keys; the self-test's are in memory.
    fn secrets(&self) -> Arc<dyn Secrets>;
    /// Whether a recording too short to transcribe leaves the note that no speech was recognized.
    fn notes_too_short(&self) -> bool {
        false
    }
    /// Whether the self-test drives the app, which then plays a microphone and an engine instead of lowspeak's.
    fn selftest(&self) -> bool {
        false
    }
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the dictations belong to; once, before the first field registers.
    pub fn install(Host);
    fn host() expects "the app installs its host before the first dictation";
}

/// Whether the self-test plays the microphone and the engine.
fn in_selftest() -> bool {
    cfg!(feature = "selftest") && HOST.get().is_some_and(|host| host.selftest())
}

/// The way back to `state` for work that leaves the main thread; none on another one, where no state is.
fn back(state: &Rc<State>) -> Option<Back<State>> {
    let mtm = ide_core::main_thread::marker()?;
    Some(state.home.back(state, mtm))
}

/// `f` with the hub of `state`, made on first use; `None` while the hub is in use further up, which a modal session
/// can cause.
fn with_hub<R>(state: &State, f: impl FnOnce(&mut Hub) -> R) -> Option<R> {
    let mut hub = state.hub.try_borrow_mut().ok()?;
    Some(f(hub.get_or_insert_with(Hub::new)))
}

impl Hub {
    fn new() -> Hub {
        Hub {
            desk: Desk::default(),
            places: HashMap::new(),
            next: 1,
            notes: 0,
            keys: Arc::new(keys::Keys::new(host().secrets())),
            dictation: None,
            asked: HashSet::new(),
            retries: HashMap::new(),
            shortcut: String::new(),
        }
    }

    /// Lowspeak's side, made on first use, whose events go to `state`.
    fn engine(&mut self, state: &Rc<State>) -> Option<&Dictation> {
        if self.dictation.is_none() {
            let back = back(state)?;
            let events = move |event| {
                let back = back.clone();
                main_soon(move || {
                    back.with(|state| on_event(state, event));
                });
            };
            self.dictation = Some(engine::dictation(Arc::clone(&self.keys), events));
        }
        self.dictation.as_ref()
    }

    fn text_of(&self, target: Target) -> Option<Retained<NSTextView>> {
        self.places.get(&target)?.text.load()
    }

    /// The fields whose views are gone and that wait for nothing leave the hub.
    fn prune(&mut self) {
        let desk = &self.desk;
        self.places
            .retain(|target, place| place.text.load().is_some() || desk.is_busy(*target));
    }

    fn target_of(&self, view: &NSTextView) -> Option<Target> {
        self.places
            .iter()
            .find(|(_, place)| place.text.load().is_some_and(|v| std::ptr::eq(&*v, view)))
            .map(|(target, _)| *target)
    }

    fn shown(&self, target: Target) -> controls::Shown {
        let phase = self.desk.phase(target);
        let waiting = self.desk.is_waiting(target);
        let transcribing = self.desk.transcribing(target) > 0;
        let note = self.places.get(&target).and_then(|p| p.note.clone());
        let (line, error) = if phase == Phase::Listening {
            (t("Höre zu …").to_string(), false)
        } else if phase != Phase::Idle || waiting {
            (String::new(), false)
        } else if transcribing {
            (t("Transkribiere …").to_string(), false)
        } else {
            note.map_or((String::new(), false), |note| (note.text, note.error))
        };
        controls::Shown {
            phase,
            waiting,
            transcribing,
            line,
            error,
            shortcut: self.shortcut.clone(),
        }
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `DictationTarget` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEDictationTarget"]
    #[ivars = std::rc::Weak<State>]
    pub(crate) struct DictationTarget;

    unsafe impl NSObjectProtocol for DictationTarget {}

    impl DictationTarget {
        #[unsafe(method(ideDictate:))]
        fn dictate(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Ok(target) = Target::try_from(build::tag_of(sender))
                    && let Some(state) = self.ivars().upgrade()
                {
                    press(&state, target, Via::Button);
                }
            });
        }

        #[unsafe(method(ideToggleDictation:))]
        fn toggle(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(state) = self.ivars().upgrade() {
                    toggle_focused(&state, self.mtm(), Via::Menu);
                }
            });
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(false, || self.ivars().upgrade().is_some_and(|state| validate(&state, self.mtm(), item)))
        }
    }
);

/// The object the buttons and the menu item of dictation send their actions to.
fn target(state: &Rc<State>, mtm: MainThreadMarker) -> &DictationTarget {
    state.target.get_or_init(|| {
        let this = DictationTarget::alloc(mtm).set_ivars(Rc::downgrade(state));
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    })
}

/// Before the menus are built: macOS's own dictation would add a second "start dictation" to the Edit menu.
pub fn prepare() {
    let defaults = objc2_foundation::NSUserDefaults::standardUserDefaults();
    let yes = objc2_foundation::NSNumber::new_bool(true);
    let value: &AnyObject = &yes;
    let disabled = objc2_foundation::NSDictionary::from_slices(&[&*ns("NSDisabledDictationMenuItem")], &[value]);
    // SAFETY: The registered defaults are a string key with a property-list value.
    unsafe { defaults.registerDefaults(&disabled) };
}

/// After launch: the fn key, and releasing the local model when the app quits.
pub fn launched(state: &Rc<State>) {
    fn_key::launched(state);
    fn_key::observe(
        state,
        constant!(objc2_app_kit::NSApplicationWillTerminateNotification),
        None,
        |state, _| will_terminate(state),
    );
}

/// whisper.cpp fails in its exit-time destructors while a model is loaded; what lowspeak's own app does on quit.
fn will_terminate(state: &Rc<State>) {
    let released = with_hub(state, |hub| hub.dictation.as_ref().is_none_or(|d| d.shutdown(SHUTDOWN))).unwrap_or(true);
    lowspeak::util::filelog::flush_all();
    if !released {
        // SAFETY: Everything the app keeps is written by now; skipping the remaining exit handlers is the point.
        unsafe { libc::_exit(0) };
    }
}

/// The microphone controls of a field, at `points`, to register with `register` once the field is built.
pub fn mic(state: &Rc<State>, mtm: MainThreadMarker, points: f64) -> Mic {
    Mic::new(mtm, points, target(state, mtm), sel!(ideDictate:))
}

/// The line that says what dictation does, beside the field.
pub fn line(mtm: MainThreadMarker) -> Retained<NSTextField> {
    controls::line(mtm)
}

/// Makes `text` a field that dictation can go into, with its controls.
pub fn register(state: &Rc<State>, field: Rc<dyn DictationField>, text: &NSTextView, mic: &Mic, line: &NSTextField) {
    let target = with_hub(state, |hub| {
        hub.prune();
        let target = hub.next;
        hub.next += 1;
        if hub.shortcut.is_empty() {
            hub.shortcut = host().shortcut();
        }
        mic.set_field(isize::try_from(target).unwrap_or(-1));
        hub.places.insert(
            target,
            Place {
                field,
                text: Weak::from(text),
                mic: mic.clone(),
                line: Weak::from(line),
                note: None,
                pulsing: false,
                busy: false,
            },
        );
        target
    });
    if let Some(target) = target {
        show(state, target);
    }
}

/// Puts the microphone and its line into the status bar `stack` of the editor `text`.
pub fn editor_items(state: &Rc<State>, field: Rc<dyn DictationField>, text: &NSTextView, stack: &NSStackView) {
    let mtm = stack.mtm();
    let mic = mic(state, mtm, 12.0);
    let line = line(mtm);
    mic.follow_interface(&line, 12.0);
    stack.addView_inGravity(&line, NSStackViewGravity::Trailing);
    stack.addView_inGravity(&mic.view, NSStackViewGravity::Trailing);
    register(state, field, text, &mic, &line);
}

/// The menu item that starts and ends a dictation in the field with the focus.
pub fn menu_item(state: &Rc<State>, mtm: MainThreadMarker, key: &str) -> Retained<NSMenuItem> {
    let item = ide_ui_common::util::item(mtm, t("Diktat starten"), Some(sel!(ideToggleDictation:)), key);
    ide_ui_common::util::set_target(&item, target(state, mtm));
    item
}

/// The shortcut changed in the settings; the tooltips of fields registered from now on show it.
pub fn shortcut_changed(state: &Rc<State>) {
    if !in_use(state, shortcut_changed) {
        with_hub(state, |hub| hub.shortcut.clear());
    }
}

/// The menu action and its shortcut: the field with the focus starts or ends; without one, a recording elsewhere ends.
pub fn toggle(state: &Rc<State>, mtm: MainThreadMarker) {
    toggle_focused(state, mtm, Via::Menu);
}

/// What the menu action would do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuState {
    /// A dictation records, which the action would end.
    pub recording: bool,
    /// The action can run: a recording runs, or the field with the focus takes dictation.
    pub enabled: bool,
}

pub fn menu_state(state: &State, mtm: MainThreadMarker) -> MenuState {
    let recording = with_hub(state, |hub| hub.desk.recording()).flatten().is_some();
    MenuState {
        recording,
        enabled: recording || focused(state, mtm).is_some(),
    }
}

/// Esc in `view`: ends its recording without text and drops its transcriptions; whether it had any.
pub fn cancel_in(state: &Rc<State>, view: &NSTextView) -> bool {
    let cancelled = with_hub(state, |hub| {
        let target = hub.target_of(view)?;
        if !hub.desk.cancel(target) {
            return None;
        }
        hub.retries.remove(&target);
        if let Some(dictation) = &hub.dictation {
            dictation.cancel(target);
        }
        Some(target)
    })
    .flatten();
    if let Some(target) = cancelled {
        fn_key::ended(state, target);
        show(state, target);
    }
    cancelled.is_some()
}

/// The field with the keyboard focus in the key window, if dictation can go there.
fn focused(state: &State, mtm: MainThreadMarker) -> Option<Target> {
    let app = NSApplication::sharedApplication(mtm);
    // An app in the background has no key window, as in the self-test; its front window stands in.
    let window = app
        .keyWindow()
        .or_else(|| app.mainWindow())
        .or_else(|| app.orderedWindows().iter().find(|w| w.isVisible()))?;
    let responder = window.firstResponder()?;
    let view = responder.downcast_ref::<NSTextView>()?;
    with_hub(state, |hub| hub.target_of(view)).flatten()
}

/// The menu item and the shortcut: the field with the focus starts or ends; without one, a recording elsewhere ends.
fn toggle_focused(state: &Rc<State>, mtm: MainThreadMarker, via: Via) {
    let recording = with_hub(state, |hub| hub.desk.recording()).flatten();
    match (focused(state, mtm), recording) {
        (Some(field), _) => press(state, field, via),
        (None, Some(running)) => press(state, running, via),
        (None, None) => NSBeep(),
    }
}

fn validate(state: &State, mtm: MainThreadMarker, item: &NSMenuItem) -> bool {
    if item.action() != Some(sel!(ideToggleDictation:)) {
        return true;
    }
    let MenuState { recording, enabled } = menu_state(state, mtm);
    item.setTitle(&ns(if recording {
        t("Diktat beenden")
    } else {
        t("Diktat starten")
    }));
    enabled
}

/// A start or a stop for the field `target`.
fn press(state: &Rc<State>, target: Target, via: Via) {
    if in_use(state, move |state| press(state, target, via)) {
        return;
    }
    let running = with_hub(state, |hub| hub.desk.recording() == Some(target)).unwrap_or(false);
    if running {
        let acts = with_hub(state, |hub| hub.desk.toggle(target)).unwrap_or_default();
        return run(state, acts);
    }
    begin(state, target, via);
}

/// fn pressed with the focus in `target`: a recording of its own there is kept rather than ended.
fn begin_with_fn(state: &Rc<State>, target: Target) -> bool {
    let running = with_hub(state, |hub| hub.desk.recording() == Some(target)).unwrap_or(false);
    if !running {
        begin(state, target, Via::Fn);
    }
    with_hub(state, |hub| hub.desk.recording() == Some(target)).unwrap_or(false)
}

/// fn released: ends the recording of `target` if it still runs.
fn end_with_fn(state: &Rc<State>, target: Target) {
    if with_hub(state, |hub| hub.desk.recording() == Some(target)).unwrap_or(false) {
        press(state, target, Via::Fn);
    }
}

/// Starts a dictation into `target`, after asking for a missing key once.
fn begin(state: &Rc<State>, target: Target, via: Via) {
    let Some(view) = with_hub(state, |hub| hub.text_of(target)).flatten() else {
        return;
    };
    let Some(window) = view.window().filter(|_| view.isEditable()) else {
        NSBeep();
        return;
    };
    if microphone::undecided() {
        let Some(back) = back(state) else { return };
        microphone::ask(move |granted| {
            // fn came up while macOS asked, so the recording it asked for is over.
            if granted && via != Via::Fn {
                back.with(|state| begin(state, target, via));
            }
        });
        return;
    }
    let question = with_hub(state, |hub| {
        // A key the keychain has not given yet is no missing key; the dictation reads it off the main thread.
        let missing = hub
            .engine(state)
            .and_then(Dictation::missing_key)
            .filter(|provider| !hub.keys.pending(*provider));
        keys::question(missing, &mut hub.asked, engine::lowspeak_has_key)
    })
    .flatten();
    if let Some(question) = question {
        if let Some(keys) = keys_of(state) {
            ask::ask(question, &keys);
        }
        if via == Via::Fn {
            // fn came up while the question was open, so the recording it asked for is over.
            return;
        }
    }
    if via == Via::Button {
        window.makeFirstResponder(Some(&view));
    }
    let acts = with_hub(state, |hub| hub.desk.toggle(target)).unwrap_or_default();
    run(state, acts);
}

/// Carries out the acts of the desk, and the acts they lead to.
fn run(state: &Rc<State>, acts: Vec<Act>) {
    if acts.is_empty() {
        return;
    }
    if state.hub.try_borrow_mut().is_err() {
        later(state, IN_USE, move |state| run(state, acts));
        return;
    }
    for act in acts {
        match act {
            Act::Start(target) => {
                let taken = with_hub(state, |hub| {
                    hub.engine(state).is_some_and(|engine| engine.start(target).is_ok())
                })
                .unwrap_or(false);
                let more = with_hub(state, |hub| {
                    if taken {
                        hub.retries.remove(&target);
                    }
                    hub.desk.started(target, taken)
                });
                run(state, more.unwrap_or_default());
            }
            Act::Stop(target) => {
                with_hub(state, |hub| {
                    if let Some(engine) = hub.engine(state) {
                        engine.stop(target);
                    }
                });
                fn_key::ended(state, target);
            }
            Act::Retry(target) => later(state, RETRY, move |state| retry(state, target)),
            Act::Insert(target, text) => deliver::insert(state, target, &text),
            Act::Send(target) => deliver::send(state, target),
            Act::Failed(target, failure) => note(state, target, describe(&failure), true),
            Act::NoSpeech(target) => note(state, target, t("Keine Sprache erkannt").to_string(), false),
            Act::TooShort(target) if host().notes_too_short() => {
                note(state, target, t("Keine Sprache erkannt").to_string(), false);
            }
            Act::TooShort(target) => show(state, target),
            Act::LimitReached(target) => {
                note(
                    state,
                    target,
                    t("Die Aufnahme hat ihre Höchstdauer erreicht.").to_string(),
                    false,
                );
                fn_key::ended(state, target);
            }
            Act::Ended(target) => {
                fn_key::ended(state, target);
                fn_key::after_dictation(state);
            }
            Act::Show(target) => show(state, target),
        }
    }
}

/// Asks lowspeak again for a start the busy microphone refused, a limited number of times.
fn retry(state: &Rc<State>, target: Target) {
    if in_use(state, move |state| retry(state, target)) {
        return;
    }
    let again = with_hub(state, |hub| {
        if !hub.desk.retry_due(target) {
            return false;
        }
        let tries = hub.retries.entry(target).or_default();
        *tries += 1;
        if *tries <= RETRIES {
            return true;
        }
        hub.retries.remove(&target);
        hub.desk.cancel(target);
        false
    })
    .unwrap_or(false);
    if again {
        run(state, vec![Act::Start(target)]);
    } else {
        show(state, target);
    }
}

fn on_event(state: &Rc<State>, event: Event) {
    state.events.borrow_mut().push_back(event);
    take_events(state);
}

fn take_events(state: &Rc<State>) {
    while !state.events.borrow().is_empty() {
        if in_use(state, take_events) {
            return;
        }
        let event = state.events.borrow_mut().pop_front();
        let Some(event) = event else { return };
        let acts = with_hub(state, |hub| hub.desk.event(event)).unwrap_or_default();
        run(state, acts);
    }
}

/// Brings the controls of `target` up to date, and keeps its button pulsing while it listens.
fn show(state: &Rc<State>, target: Target) {
    if in_use(state, move |state| show(state, target)) {
        return;
    }
    let seen = with_hub(state, |hub| {
        let shown = hub.shown(target);
        let busy = hub.desk.is_busy(target);
        let place = hub.places.get_mut(&target)?;
        place.mic.show(&shown);
        if let Some(line) = place.line.load() {
            controls::show_line(&line, &shown);
        }
        let start = shown.phase == Phase::Listening && !place.pulsing && !controls::reduce_motion();
        place.pulsing |= start;
        let changed = std::mem::replace(&mut place.busy, busy) != busy;
        Some((start, changed.then(|| Rc::clone(&place.field))))
    })
    .flatten();
    let Some((pulse, changed)) = seen else { return };
    if pulse {
        later(state, controls::PULSE, move |state| pulse_step(state, target, false));
    }
    if let Some(field) = changed {
        field.changed();
    }
}

fn pulse_step(state: &Rc<State>, target: Target, bright: bool) {
    if in_use(state, move |state| pulse_step(state, target, bright)) {
        return;
    }
    let going = with_hub(state, |hub| {
        let listening = hub.desk.phase(target) == Phase::Listening;
        let place = hub.places.get_mut(&target)?;
        place.pulsing = listening;
        if listening {
            place.mic.pulse(bright);
        } else {
            place.mic.button.setAlphaValue(1.0);
        }
        Some(listening)
    })
    .flatten();
    if going == Some(true) {
        later(state, controls::PULSE, move |state| pulse_step(state, target, !bright));
    }
}

/// Shows `text` under the field for a while.
fn note(state: &Rc<State>, target: Target, text: String, error: bool) {
    let id = with_hub(state, |hub| {
        hub.notes += 1;
        let id = hub.notes;
        if let Some(place) = hub.places.get_mut(&target) {
            place.note = Some(Note { text, error, id });
        }
        id
    });
    show(state, target);
    let Some(id) = id else { return };
    later(state, NOTE, move |state| end_note(state, target, id));
}

fn end_note(state: &Rc<State>, target: Target, id: u64) {
    if in_use(state, move |state| end_note(state, target, id)) {
        return;
    }
    with_hub(state, |hub| {
        if let Some(place) = hub.places.get_mut(&target)
            && place.note.as_ref().is_some_and(|n| n.id == id)
        {
            place.note = None;
        }
    });
    show(state, target);
}

/// The texts of lowspeak in the language of the interface texts the app loaded.
fn texts() -> &'static Texts {
    let language = NSBundle::mainBundle().preferredLocalizations().firstObject();
    texts_for_locale(&language.map_or_else(|| "en".to_string(), |l| l.to_string()))
}

/// Why a dictation failed, in the interface language. Lowspeak's texts name its own menu and app where the user acts,
/// so those few are the app's own.
fn describe(failure: &Failure) -> String {
    match failure {
        Failure::Microphone(StartError::PermissionDenied) => tf(
            "{} hat keinen Zugriff auf das Mikrofon. Erlaube ihn in den Systemeinstellungen unter Datenschutz & Sicherheit > Mikrofon.",
            &[&ide_core::identity::identity().name],
        ),
        Failure::Transcription(TranscriptionError::NoApiKey(provider)) => tf(
            "Kein API-Schlüssel für {}. Trage ihn in den Einstellungen unter Diktat ein.",
            &[provider.display_name()],
        ),
        Failure::Transcription(TranscriptionError::ModelNotAvailable) => {
            t("Das lokale Modell ist nicht installiert. Lade es in den Einstellungen unter Diktat.").to_string()
        }
        Failure::Transcription(TranscriptionError::ModelRetired(model)) => tf(
            "{} bietet {} nicht mehr an. Wähle in den Einstellungen unter Diktat ein anderes Modell.",
            &[model.provider().display_name(), model.name()],
        ),
        other => other.describe(texts()),
    }
}

/// Lowspeak's choices as its menu left them, for the settings to offer taking them over.
pub fn lowspeak_choices() -> lowspeak::dictation::Choices {
    engine::lowspeak_choices()
}

/// The input devices connected now, for the settings.
pub fn microphones() -> Vec<lowspeak::audio::recorder::Microphone> {
    engine::microphones()
}

/// Lowspeak's texts in the interface language, for the settings' names of its choices.
pub fn lowspeak_texts() -> &'static Texts {
    texts()
}
