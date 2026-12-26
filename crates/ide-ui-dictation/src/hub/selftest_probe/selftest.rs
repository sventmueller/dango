//! What the self-test does with dictation and reads back from it.

use std::rc::Rc;
use std::time::Duration;

use lowspeak::dictation::{Dictation, Target};
pub use lowspeak::hotkey::Key as Pressed;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSAccessibility, NSApplication, NSTextView};

use crate::hub::desk::Phase;
pub use crate::hub::engine::fake::{Answer, Opening, answer, lowspeak_key_readable, open, too_short};
use crate::hub::{State, Via, with_hub};

/// What the controls of a field show.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    /// Whether the field records or waits to.
    pub recording: bool,
    pub listening: bool,
    /// Whether a transcription of the field runs.
    pub transcribing: bool,
    pub spinning: bool,
    /// The line beside the controls.
    pub line: String,
    /// The button's label for VoiceOver.
    pub label: String,
    /// The button's value for VoiceOver.
    pub value: String,
}

/// The field number of `view`.
pub fn target_of(state: &State, view: &NSTextView) -> Option<Target> {
    with_hub(state, |hub| hub.target_of(view)).flatten()
}

/// A click on the microphone of `target`.
pub fn click(state: &Rc<State>, target: Target) {
    crate::hub::press(state, target, Via::Button);
}

/// The menu item, or its shortcut.
pub fn menu(state: &Rc<State>, mtm: MainThreadMarker) {
    crate::hub::toggle_focused(state, mtm, Via::Menu);
}

pub fn seen(state: &State, target: Target) -> Seen {
    with_hub(state, |hub| {
        let phase = hub.desk.phase(target);
        let place = hub.places.get(&target)?;
        Some(Seen {
            recording: phase != Phase::Idle || hub.desk.is_waiting(target),
            listening: phase == Phase::Listening,
            transcribing: hub.desk.transcribing(target) > 0,
            spinning: place.mic.spinning(),
            line: place
                .line
                .load()
                .filter(|line| !line.isHidden())
                .map(|line| line.stringValue().to_string())
                .unwrap_or_default(),
            label: place
                .mic
                .button
                .accessibilityLabel()
                .map(|l| l.to_string())
                .unwrap_or_default(),
            value: place
                .mic
                .button
                .accessibilityValue()
                .and_then(|v| v.downcast::<objc2_foundation::NSString>().ok())
                .map(|v| v.to_string())
                .unwrap_or_default(),
        })
    })
    .flatten()
    .unwrap_or_default()
}

/// The title the menu item shows now, and whether it can be chosen.
pub fn menu_item(state: &Rc<State>, mtm: MainThreadMarker) -> (String, bool) {
    let item = crate::hub::menu_item(state, mtm, "");
    let enabled = crate::hub::validate(state, mtm, &item);
    (item.title().to_string(), enabled)
}

/// How a failure reads in the interface language, the way a field shows it.
pub fn failure_text(failure: &lowspeak::dictation::Failure) -> String {
    crate::hub::describe(failure)
}

/// A click on the microphone button of `target` itself, which sends its action as AppKit does.
pub fn click_button(state: &State, target: Target) {
    let button = with_hub(state, |hub| {
        hub.places.get(&target).map(|place| place.mic.button.clone())
    })
    .flatten();
    if let Some(button) = button {
        // SAFETY: The button is in a window of this app, on the main thread, and its target outlives it.
        unsafe { button.performClick(None) };
    }
}

/// The menu item chosen as the menu bar does: AppKit asks its target whether it applies, then sends its action;
/// whether it applied.
pub fn choose_menu_item(state: &Rc<State>, mtm: MainThreadMarker) -> bool {
    let item = crate::hub::menu_item(state, mtm, "");
    let target = crate::hub::target(state, mtm);
    // SAFETY: `validateMenuItem:` takes a menu item and answers a boolean, as the target defines it.
    let enabled: bool = unsafe { msg_send![target, validateMenuItem: &*item] };
    let sender: &AnyObject = &item;
    if let Some(action) = item.action() {
        let to: &AnyObject = target;
        // SAFETY: The action is the item's own, which the target implements with an optional sender.
        unsafe { NSApplication::sharedApplication(mtm).sendAction_to_from(action, Some(to), Some(sender)) };
    }
    enabled
}

/// fn, or shift with it, as the event tap reports it.
pub fn fn_key(state: &Rc<State>, key: Pressed) {
    crate::hub::fn_key::pressed(state, key);
}

/// Whether the app asked macOS for the Accessibility permission that fn needs.
pub fn fn_asked(state: &State) -> bool {
    crate::hub::fn_key::asked(state)
}

/// Dictations from now on stop recording after `limit`.
pub fn limit(state: &State, limit: Duration) {
    crate::hub::engine::fake::limit(limit);
    with_hub(state, |hub| hub.dictation = None);
}

pub fn view_of(state: &State, target: Target) -> Option<Retained<NSTextView>> {
    with_hub(state, |hub| hub.text_of(target)).flatten()
}

/// Whether macOS has an answer about the microphone for this app, whatever the self-test plays.
pub fn microphone_decided() -> bool {
    !crate::hub::microphone::macos_undecided()
}

/// macOS's microphone question, for a scenario that made sure macOS has its answer and shows nothing.
pub fn ask_microphone(answered: impl FnOnce(bool) + Send + 'static) {
    crate::hub::microphone::ask(answered);
}

/// The handler AVFoundation gets for its answer, called twice from a thread of its own, the first time with `granted`.
pub fn answer_microphone_twice(granted: bool, answered: impl FnOnce(bool) + Send + 'static) {
    let handler = crate::hub::microphone::once_on_main(answered);
    std::thread::spawn(move || {
        handler(objc2::runtime::Bool::new(granted));
        handler(objc2::runtime::Bool::new(!granted));
    });
}

/// The choices the engine starts its next dictation with.
pub fn engine_choices(state: &Rc<State>) -> lowspeak::dictation::Choices {
    with_hub(state, |hub| hub.engine(state).map(Dictation::choices))
        .flatten()
        .unwrap_or_else(crate::hub::choices::defaults)
}

/// Keeps `key` as the app's own, in the self-test's memory, so a dictation asks no question.
pub fn give_key(state: &State, key: &str) -> bool {
    crate::hub::keys_of(state).is_some_and(|keys| keys.save(key).is_ok())
}

/// Whether the app keeps a key for each provider, in their order.
pub fn keys_kept(state: &State) -> Vec<(&'static str, bool)> {
    crate::hub::PROVIDERS
        .iter()
        .map(|provider| (provider.display_name(), crate::hub::has_key(state, *provider)))
        .collect()
}
