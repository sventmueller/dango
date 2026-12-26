//! fn dictates as in Lowspeak, hold to talk or a double tap to lock, while the app is active and Lowspeak does not
//! run: Lowspeak owns fn while it runs, and an event tap takes fn from every app, so it lives only while this one is
//! in front. `Hotkey::stop` is final, so each of those times gets a new one.

use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Instant;

use block2::RcBlock;
use lowspeak::app::gesture::{Command, FnGesture, SECOND_TAP_WINDOW};
use lowspeak::dictation::Target;
use lowspeak::hotkey::{Hotkey, Key as Pressed};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{NSApplication, NSRunningApplication, NSWorkspace};
use objc2_application_services::{AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{
    NSDictionary, NSNotification, NSNotificationCenter, NSNotificationName, NSNumber, NSObjectProtocol, NSString, NSURL,
};

use super::engine::LOWSPEAK_APP;
use super::in_selftest;
use ide_ui_common::constant;
use ide_ui_common::util::{main_soon, ns};

/// Where fn stands, for the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FnState {
    /// The setting is off.
    Off,
    /// The permission was never asked for; the first dictation does.
    NotAsked,
    /// Asked for and not given.
    Refused,
    /// Lowspeak runs and has fn.
    LowspeakHasIt,
    /// fn starts a dictation.
    Ready,
}

#[derive(Default)]
pub(super) struct FnKey {
    hotkey: Option<Hotkey>,
    gesture: FnGesture,
    /// The recording fn started.
    recording: Option<Target>,
    lowspeak_runs: bool,
    /// Asked in this run, so the tap waits for the permission instead of counting as refused.
    asked_now: bool,
    setting: Option<bool>,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

fn trusted() -> bool {
    AXIsProcessTrusted()
}

/// Whether fn dictates by the settings, read once and then kept in `state`.
fn setting(state: &super::State) -> bool {
    *state
        .fn_key
        .borrow_mut()
        .setting
        .get_or_insert_with(|| super::host().with_fn())
}

/// Whether the app asked macOS for the Accessibility permission, in this run or an earlier one.
pub(super) fn asked(state: &super::State) -> bool {
    let asked_now = state.fn_key.borrow().asked_now;
    asked_now || super::host().permission_asked()
}

/// Calls `then` for each notification `name` of `center`, the app's own by default, for as long as the app runs. AppKit
/// and NSWorkspace post these on the main thread, and without a queue the call is synchronous, which quitting needs.
pub(super) fn observe(
    state: &Rc<super::State>,
    name: &NSNotificationName,
    center: Option<&NSNotificationCenter>,
    then: fn(&Rc<super::State>, &NSNotification),
) {
    let weak = Rc::downgrade(state);
    let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
        ide_ui_common::util::guarded((), || {
            // SAFETY: The center passes a valid notification for the duration of the call.
            let notification = unsafe { notification.as_ref() };
            if MainThreadMarker::new().is_some()
                && let Some(state) = weak.upgrade()
            {
                then(&state, notification);
            }
        });
    });
    let default = NSNotificationCenter::defaultCenter();
    let center = center.unwrap_or(&default);
    // SAFETY: The block runs on the posting thread and acts only there on the main thread, checked above.
    let observer = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
    state.fn_key.borrow_mut().observers.push(observer);
}

/// After launch: whether Lowspeak runs, the notifications that change what fn does, and the event tap.
pub(super) fn launched(state: &Rc<super::State>) {
    let lowspeak = NSRunningApplication::runningApplicationsWithBundleIdentifier(&ns(LOWSPEAK_APP));
    state.fn_key.borrow_mut().lowspeak_runs = lowspeak.iter().any(|app| !app.isTerminated());
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    observe(
        state,
        constant!(objc2_app_kit::NSWorkspaceDidLaunchApplicationNotification),
        Some(&workspace),
        |state, n| lowspeak_changed(state, n, true),
    );
    observe(
        state,
        constant!(objc2_app_kit::NSWorkspaceDidTerminateApplicationNotification),
        Some(&workspace),
        |state, n| lowspeak_changed(state, n, false),
    );
    observe(
        state,
        constant!(objc2_app_kit::NSApplicationDidBecomeActiveNotification),
        None,
        |state, _| arm(state),
    );
    observe(
        state,
        constant!(objc2_app_kit::NSApplicationDidResignActiveNotification),
        None,
        |state, _| {
            let recording = state.fn_key.borrow_mut().recording.take();
            if let Some(target) = recording {
                super::end_with_fn(state, target);
            }
            arm(state);
        },
    );
    arm(state);
}

fn lowspeak_changed(state: &Rc<super::State>, notification: &NSNotification, runs: bool) {
    let app = notification
        .userInfo()
        .and_then(|info| info.objectForKey(constant!(objc2_app_kit::NSWorkspaceApplicationKey)))
        .and_then(|app| app.downcast::<NSRunningApplication>().ok());
    if app
        .and_then(|app| app.bundleIdentifier())
        .is_some_and(|id| id.to_string() == LOWSPEAK_APP)
    {
        state.fn_key.borrow_mut().lowspeak_runs = runs;
        arm(state);
    }
}

/// Where fn stands now.
pub fn fn_state(state: &super::State) -> FnState {
    if !setting(state) {
        FnState::Off
    } else if state.fn_key.borrow().lowspeak_runs {
        FnState::LowspeakHasIt
    } else if trusted() {
        FnState::Ready
    } else if asked(state) {
        FnState::Refused
    } else {
        FnState::NotAsked
    }
}

/// Starts the event tap when fn should dictate and stops it when not.
fn arm(state: &Rc<super::State>) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let Some(back) = super::back(state) else { return };
    let wanted = !in_selftest()
        && setting(state)
        && NSApplication::sharedApplication(mtm).isActive()
        && !state.fn_key.borrow().lowspeak_runs
        && (trusted() || state.fn_key.borrow().asked_now);
    let stopped = {
        let mut f = state.fn_key.borrow_mut();
        match (&f.hotkey, wanted) {
            (None, true) => {
                f.gesture.reset();
                f.hotkey = Some(Hotkey::start(move |key| {
                    let back = back.clone();
                    main_soon(move || {
                        back.with(|state| pressed(state, key));
                    });
                }));
                None
            }
            (Some(_), false) => {
                f.gesture.reset();
                f.hotkey.take()
            }
            _ => None,
        }
    };
    if let Some(hotkey) = stopped {
        hotkey.stop();
    }
}

/// The user switched fn in the settings.
pub fn setting_changed(state: &Rc<super::State>, on: bool) {
    state.fn_key.borrow_mut().setting = Some(on);
    arm(state);
}

pub(super) fn pressed(state: &Rc<super::State>, key: Pressed) {
    let now = Instant::now();
    let command = {
        let mut f = state.fn_key.borrow_mut();
        match key {
            Pressed::FnDown { shift } => f.gesture.down(now, shift),
            Pressed::FnUp => f.gesture.up(now),
            Pressed::ShiftDown => f.gesture.shift_down(),
        }
    };
    obey(state, command);
}

/// Does what the gesture of fn asks for.
fn obey(state: &Rc<super::State>, command: Command) {
    match command {
        Command::Start | Command::StartHandsFree => start(state),
        Command::Stop => {
            let recording = state.fn_key.borrow_mut().recording.take();
            if let Some(target) = recording {
                super::end_with_fn(state, target);
            }
        }
        Command::AwaitSecondTap(tap) => super::later(state, SECOND_TAP_WINDOW, move |state| {
            let command = state.fn_key.borrow_mut().gesture.second_tap_missed(tap);
            obey(state, command);
        }),
        Command::Lock | Command::None => {}
    }
}

/// fn went down: a dictation into the field with the focus; elsewhere, such as in a terminal, fn does nothing.
fn start(state: &Rc<super::State>) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let started = super::focused(state, mtm).filter(|target| super::begin_with_fn(state, *target));
    let mut f = state.fn_key.borrow_mut();
    f.recording = started;
    if started.is_none() {
        f.gesture.reset();
        if let Some(hotkey) = &f.hotkey {
            hotkey.reset_fn_state();
        }
    }
}

/// The recording of `target` ended some other way, such as its limit or a click on its button.
pub(super) fn ended(state: &super::State, target: Target) {
    let mut f = state.fn_key.borrow_mut();
    if f.recording == Some(target) {
        f.recording = None;
        f.gesture.reset();
    }
}

/// After the first dictation the app asks for the Accessibility permission that fn needs, once.
pub(super) fn after_dictation(state: &Rc<super::State>) {
    if in_selftest() || !setting(state) || trusted() || asked(state) {
        return;
    }
    request(state, false);
}

/// The settings ask again: macOS may not show its question a second time, so its pane opens as well.
pub fn ask_permission(state: &Rc<super::State>) {
    request(state, true);
}

/// Asks macOS for the Accessibility permission and keeps that it asked, opening its pane with `open_pane`.
fn request(state: &Rc<super::State>, open_pane: bool) {
    super::host().remember_permission_asked();
    state.fn_key.borrow_mut().asked_now = true;
    if in_selftest() {
        return;
    }
    prompt();
    if open_pane
        && let Some(url) = NSURL::URLWithString(&ns(
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        ))
    {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
    arm(state);
}

fn prompt() {
    // SAFETY: A framework constant; CFString and NSString are toll-free bridged.
    let key: &NSString = unsafe { &*std::ptr::from_ref(kAXTrustedCheckOptionPrompt).cast::<NSString>() };
    let yes = NSNumber::new_bool(true);
    let value: &AnyObject = &yes;
    let options = NSDictionary::from_slices(&[key], &[value]);
    // SAFETY: NSDictionary and CFDictionary are toll-free bridged.
    let options: &CFDictionary = unsafe { &*(Retained::as_ptr(&options).cast::<CFDictionary>()) };
    // SAFETY: The options hold the documented key with a boolean value.
    unsafe { AXIsProcessTrustedWithOptions(Some(options)) };
}
