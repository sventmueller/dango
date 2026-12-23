//! Speaking to the app through OpenAI from the iPhone: an app-wide conversation over the Realtime API (E243), whose
//! model operates the app through functions the app carries out itself (E245), and dictation into one thread's input
//! field (E247). The Mac takes no part in either.

mod audio;
mod bar;
mod dictate;
mod key;
mod push;
mod settings;
mod socket;
mod talk;
mod tools;

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;
use std::rc::Rc;
use std::time::Duration;

pub(crate) use bar::button;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, ffi, msg_send};
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::{
    UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIApplication, UIView,
    UIViewController,
};
pub(crate) use push::dictation_button;
pub(crate) use settings::{key_form, key_stored};
use splat_i18n::t;
use talk::Talk;

use crate::appearance::ns;
use crate::speech::dictating::{self, Tap, Tapped, Worth};
use crate::speech::state::{self, Phase, Shown};

/// The thread of session `old` goes on under the id `new`; a dictation into it stays with it.
pub(crate) fn rebind_dictation(mtm: MainThreadMarker, old: &str, new: &str) {
    hub(mtm).rebind(old, new);
}

/// The send button of thread `session`: ends its dictation and sends the text; whether one was running.
pub(crate) fn send_dictation(mtm: MainThreadMarker, session: &str) -> bool {
    hub(mtm).send(session)
}

/// Thread `session` closed: its dictation is dropped.
pub(crate) fn cancel_dictation(mtm: MainThreadMarker, session: &str) {
    hub(mtm).cancel(session);
}

/// The app went to the background: a dictation's text goes into its field unsent and the microphone closes.
pub(crate) fn backgrounded(mtm: MainThreadMarker) {
    hub(mtm).stop_dictation();
}

/// The iPhone locks: the conversation ends as well, so nothing listens on a locked phone.
pub(crate) fn locked(mtm: MainThreadMarker) {
    let hub = hub(mtm);
    hub.stop_dictation();
    let talk = hub.talk.borrow().clone();
    if let Some(talk) = talk {
        talk.end(Phase::Ended, "");
    }
}

type Dictations = dictating::Dictations<dictate::Recording>;

/// The one conversation of the app, the one dictation, and the buttons that show them.
pub(crate) struct Hub {
    mtm: MainThreadMarker,
    talk: RefCell<Option<Rc<Talk>>>,
    shown: RefCell<Shown>,
    dictations: RefCell<Dictations>,
    bars: RefCell<Vec<Weak<bar::BarButton>>>,
    pushes: RefCell<Vec<Weak<push::PushButton>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `HubHolder` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionVoiceHub"]
    #[ivars = Rc<Hub>]
    struct HubHolder;

    unsafe impl NSObjectProtocol for HubHolder {}
);

/// Only its address is used, as the key of the hub on the application object.
static HUB_KEY: u8 = 0;

/// The app's voice hub, hung on the application object so every screen's button shares it.
pub(crate) fn hub(mtm: MainThreadMarker) -> Rc<Hub> {
    let app = UIApplication::sharedApplication(mtm);
    let app: *const AnyObject = ptr::from_ref::<AnyObject>(app.as_ref());
    let key = ptr::from_ref(&HUB_KEY).cast::<c_void>();
    // SAFETY: the application object is valid and the key is a stable address.
    let found = unsafe { ffi::objc_getAssociatedObject(app, key) };
    // SAFETY: the only object stored under this key is a HubHolder.
    if let Some(holder) = unsafe { found.cast::<HubHolder>().as_ref() } {
        return Rc::clone(holder.ivars());
    }
    let hub = Rc::new(Hub {
        mtm,
        talk: RefCell::new(None),
        shown: RefCell::new(Shown::default()),
        dictations: RefCell::new(Dictations::default()),
        bars: RefCell::new(Vec::new()),
        pushes: RefCell::new(Vec::new()),
    });
    let holder = HubHolder::alloc(mtm).set_ivars(Rc::clone(&hub));
    // SAFETY: `init` is NSObject's designated initializer and the ivars are set.
    let holder: Retained<HubHolder> = unsafe { msg_send![super(holder), init] };
    // SAFETY: the application object outlives the process's use of it; the association retains the holder.
    unsafe {
        ffi::objc_setAssociatedObject(
            app.cast_mut(),
            key,
            Retained::as_ptr(&holder).cast_mut().cast(),
            ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
    }
    hub
}

/// The way back to the hub on the main thread from a system callback's thread.
struct Back(dispatch2::MainThreadBound<std::rc::Weak<Hub>>);

impl Back {
    fn of(hub: &Rc<Hub>) -> Back {
        Back(dispatch2::MainThreadBound::new(Rc::downgrade(hub), hub.mtm))
    }

    fn run(self, f: impl FnOnce(&Rc<Hub>) + Send + 'static) {
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            if let Some(hub) = self.0.get(mtm).upgrade() {
                crate::appearance::guarded((), || f(&hub));
            }
        });
    }
}

impl Hub {
    fn add_bar(&self, button: &bar::BarButton) {
        self.bars.borrow_mut().push(Weak::from(button));
        button.show(self.shown.borrow().phase());
    }

    fn add_push(&self, button: &push::PushButton) {
        self.pushes.borrow_mut().push(Weak::from(button));
        button.show(self.phase_for(&button.session()));
    }

    /// What thread `session`'s dictation button shows.
    fn phase_for(&self, session: &str) -> Phase {
        self.dictations.borrow().standing(session).into()
    }

    fn pushes(&self) -> Vec<Retained<push::PushButton>> {
        self.pushes.borrow_mut().retain(|b| b.load().is_some());
        self.pushes.borrow().iter().filter_map(Weak::load).collect()
    }

    fn show_pushes(&self) {
        for button in self.pushes() {
            button.show(self.phase_for(&button.session()));
        }
    }

    fn show(&self, phase: Phase, reason: &str) {
        self.shown.borrow_mut().show(phase, reason);
        self.bars.borrow_mut().retain(|b| b.load().is_some());
        for button in self.bars.borrow().iter().filter_map(Weak::load) {
            button.show(phase);
        }
    }

    /// Keeps the iPhone from locking by itself while a conversation runs, as locking ends it.
    fn keep_awake(&self, on: bool) {
        UIApplication::sharedApplication(self.mtm).setIdleTimerDisabled(on);
    }

    /// The conversation is over; an ended one shows so for a moment, a failed one until the user looks.
    fn finished(self: &Rc<Self>, phase: Phase, reason: &str) {
        self.talk.borrow_mut().take();
        self.keep_awake(false);
        if phase == Phase::Failed {
            eprintln!("companion: voice failed: {reason}");
        }
        self.show(phase, reason);
        if phase == Phase::Ended {
            let me = dispatch2::MainThreadBound::new(Rc::downgrade(self), self.mtm);
            let when =
                dispatch2::DispatchTime::try_from(Duration::from_secs(3)).unwrap_or(dispatch2::DispatchTime::NOW);
            let _ = DispatchQueue::main().after(when, move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                if let Some(hub) = me.get(mtm).upgrade()
                    && hub.shown.borrow().phase() == Phase::Ended
                {
                    hub.show(Phase::Idle, "");
                }
            });
        }
    }

    /// The app-wide button: starts a conversation, ends the running one, or explains a failure.
    fn toggle(self: &Rc<Self>, from: &UIView) {
        let running = self.talk.borrow().clone();
        let tapped = (self.shown.borrow()).tapped(running.is_some(), self.dictations.borrow().runs(), key::load);
        let secret = match tapped {
            state::Tapped::End => {
                if let Some(talk) = running {
                    talk.end(Phase::Ended, "");
                }
                return;
            }
            state::Tapped::Explain(reason) => {
                self.show(Phase::Idle, "");
                return self.explain(from, t("Das Gespräch ist fehlgeschlagen"), &reason);
            }
            state::Tapped::AskKey => return settings::present(from),
            state::Tapped::Ignored => return,
            state::Tapped::Begin(secret) => secret,
        };
        self.show(Phase::Connecting, "");
        let back = Back::of(self);
        audio::permitted(move |granted| back.run(move |hub| hub.permitted(granted, &secret)));
    }

    fn permitted(self: &Rc<Self>, granted: bool, secret: &str) {
        if !granted {
            self.finished(
                Phase::Failed,
                t("Die App darf das Mikrofon nicht benutzen. Erlaube es in den Einstellungen."),
            );
            return;
        }
        if self.talk.borrow().is_some() {
            return;
        }
        match Talk::start(self.mtm, self, secret) {
            Ok(talk) => {
                *self.talk.borrow_mut() = Some(talk);
                self.keep_awake(true);
                self.show(Phase::Connecting, "");
            }
            Err(why) => self.finished(Phase::Failed, &why),
        }
    }

    /// Thread `session`'s dictation button was tapped: the first tap opens the microphone, ending a conversation that
    /// holds it, the second takes the text into the input field.
    fn tap(self: &Rc<Self>, from: &UIView, session: &str) {
        let tapped = self.dictations.borrow_mut().tapped(session);
        match tapped {
            Tapped::Finish => return self.finish(false),
            Tapped::Cancel => return self.cancel(session),
            Tapped::Ignored => return,
            Tapped::Explain(reason) => {
                self.show_pushes();
                return self.explain(from, t("Die Spracheingabe ist fehlgeschlagen"), &reason);
            }
            Tapped::Begin => {}
        }
        let Some(key) = key::load() else {
            settings::present(from);
            return;
        };
        let talk = self.talk.borrow().clone();
        if let Some(talk) = talk {
            talk.end(Phase::Ended, "");
        }
        self.dictations.borrow_mut().begin(session, key);
        self.show_pushes();
        let back = Back::of(self);
        audio::permitted(move |granted| back.run(move |hub| hub.may_record(granted)));
    }

    fn may_record(self: &Rc<Self>, granted: bool) {
        if !self.dictations.borrow().runs() {
            return;
        }
        if !granted {
            self.dictation_failed(t(
                "Die App darf das Mikrofon nicht benutzen. Erlaube es in den Einstellungen.",
            ));
            return;
        }
        let back = std::sync::Mutex::new(Some(Back::of(self)));
        let full = move || {
            if let Some(back) = back.lock().ok().and_then(|mut back| back.take()) {
                back.run(Hub::full);
            }
        };
        match dictate::Recording::start(full) {
            Ok(recording) => {
                self.dictations.borrow_mut().listens(recording);
                self.show_pushes();
            }
            Err(why) => self.dictation_failed(&why),
        }
    }

    /// A recording reached its longest: it ends as a second tap would.
    fn full(self: &Rc<Self>) {
        let full = (self.dictations.borrow().recording()).is_some_and(dictate::Recording::is_full);
        if full {
            self.finish(false);
        }
    }

    /// Ends the dictation without sending: what was heard goes into the field, one still connecting is dropped.
    fn stop_dictation(self: &Rc<Self>) {
        let stopped = self.dictations.borrow().stopped();
        match stopped {
            Some((_, Tapped::Finish)) => self.finish(false),
            Some((session, Tapped::Cancel)) => self.cancel(&session),
            _ => {}
        }
    }

    /// The thread of session `old` goes on under the id `new`, and so do its button and its dictation.
    fn rebind(&self, old: &str, new: &str) {
        self.dictations.borrow_mut().rebind(old, new);
        for button in self.pushes().iter().filter(|b| b.session() == old) {
            button.set_session(new);
        }
        self.show_pushes();
    }

    /// The thread's send button while it dictates: the text goes into the field and out at once. Whether a dictation
    /// took the tap; one whose microphone is not open yet heard nothing and is dropped, so what is typed goes out.
    fn send(self: &Rc<Self>, session: &str) -> bool {
        let tap = self.dictations.borrow_mut().send(session);
        match tap {
            Tap::Finish => self.finish(true),
            Tap::Drop => self.cancel(session),
            Tap::Typed | Tap::Waits => {}
        }
        matches!(tap, Tap::Finish | Tap::Waits)
    }

    /// Thread `session` went away: its dictation stops and is dropped.
    fn cancel(&self, session: &str) {
        let recording = self.dictations.borrow_mut().cancel(session);
        if let Some(recording) = recording {
            let _ = recording.finish();
        }
        self.show_pushes();
    }

    /// The microphone closes and what it heard goes to OpenAI, to be sent on when `send`; a slip is dropped.
    fn finish(self: &Rc<Self>, send: bool) {
        let recording = self.dictations.borrow_mut().finish(send);
        let Some(recording) = recording else { return };
        let (ran, pcm) = recording.finish();
        match dictating::worth(ran, pcm.len()) {
            Worth::Slip => return self.transcribed(Ok(String::new())),
            Worth::Nothing => return self.dictation_failed(t("Das Mikrofon hat nichts aufgenommen.")),
            Worth::Speech => {}
        }
        let key = self.dictations.borrow_mut().thinks();
        let Some(key) = key else { return };
        self.show_pushes();
        let back = Back::of(self);
        dictate::transcribe(&key, &pcm, move |result| back.run(move |hub| hub.transcribed(result)));
    }

    fn transcribed(&self, result: Result<String, String>) {
        match result {
            Ok(text) => {
                let dictated = self.dictations.borrow_mut().transcribed(text);
                self.show_pushes();
                let Some(dictated) = dictated else { return };
                for button in self.pushes().iter().filter(|b| b.session() == dictated.session) {
                    button.deliver(&dictated.text, dictated.send);
                }
            }
            Err(why) => self.dictation_failed(&why),
        }
    }

    fn dictation_failed(&self, why: &str) {
        eprintln!("companion: dictation failed: {why}");
        self.dictations.borrow_mut().fail(why);
        self.show_pushes();
    }

    /// Shows why the last conversation or dictation failed, under `title`, offering to change the key.
    fn explain(&self, from: &UIView, title: &str, reason: &str) {
        let mtm = self.mtm;
        let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            Some(&ns(title)),
            Some(&ns(reason)),
            UIAlertControllerStyle::Alert,
            mtm,
        );
        let anchor = Weak::from(from);
        let change = RcBlock::new(move |_| {
            if let Some(view) = anchor.load() {
                settings::present(&view);
            }
        });
        alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Schlüssel ändern"))),
            UIAlertActionStyle::Default,
            Some(&change),
            mtm,
        ));
        alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("OK"))),
            UIAlertActionStyle::Cancel,
            None,
            mtm,
        ));
        present(from, &alert);
    }
}

/// Presents `controller` over whatever `from`'s window shows on top.
fn present(from: &UIView, controller: &UIViewController) {
    let Some(mut top) = from.window().and_then(|w| w.rootViewController()) else {
        return;
    };
    while let Some(next) = top.presentedViewController() {
        top = next;
    }
    top.presentViewController_animated_completion(controller, true, None);
}
