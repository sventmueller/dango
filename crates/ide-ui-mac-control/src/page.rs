//! The page "Mac-Bedienung" of the settings. The server is asked whenever the page comes into view, after every
//! change and when the user returns from System Settings.

mod rows;
#[cfg(feature = "selftest")]
mod selftest_probe;

use std::cell::{OnceCell, RefCell};

use ide_core::explain::Explained;
use ide_mac_control::settings::{Call, MacControl};
use ide_ui_common::build::place_of;
use ide_ui_common::panel::{out_of_view, watch_view};
use ide_ui_common::util::{Observation, guarded, ns, observe};
use ide_ui_settings::{Setup, form};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::NSObjectProtocol;

use crate::host::{Pane, host};
use crate::words::{RIGHTS, pane};

/// What the page shows.
#[derive(Default)]
struct Shown {
    /// None before the page came into view.
    setup: Option<Setup>,
    control: Option<MacControl>,
    problem: Option<String>,
}

impl Shown {
    fn is_on(&self) -> bool {
        self.setup == Some(Setup::On) && self.control.as_ref().is_some_and(|control| control.on)
    }
}

#[derive(Default)]
pub struct Ivars {
    shown: RefCell<Shown>,
    body: OnceCell<Retained<NSView>>,
    watched: OnceCell<[Observation; 2]>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ControlPage` does not implement Drop.
    /// The page's controls, which answer their own actions; the settings window keeps it while it is open.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEMacControlPage"]
    #[ivars = Ivars]
    pub struct ControlPage;

    unsafe impl NSObjectProtocol for ControlPage {}

    impl ControlPage {
        #[unsafe(method(ideControlUse:))]
        fn use_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.switch(form::is_on(sender)));
        }

        #[unsafe(method(ideControlBackground:))]
        fn background_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().open_settings(Pane::Background));
        }

        #[unsafe(method(ideControlRight:))]
        fn right_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(right) = place_of(sender).and_then(|place| RIGHTS.get(place)) {
                    // macOS lists a program there only once it asked.
                    let open = pane(*right);
                    self.ask_then(Call::AskRight { right: *right }, move || host().open_settings(open));
                }
            });
        }

        #[unsafe(method(ideControlForget:))]
        fn forget_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let allowed = place_of(sender).and_then(|place| {
                    let shown = self.ivars().shown.borrow();
                    shown.control.as_ref()?.allowed.get(place).cloned()
                });
                if let Some(allowed) = allowed {
                    self.ask(Call::ForgetApp {
                        project: allowed.project,
                        app: allowed.app,
                    });
                }
            });
        }
    }
);

impl ControlPage {
    pub fn new(mtm: MainThreadMarker) -> Retained<ControlPage> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The page's content for a page of the settings, which it is as wide as.
    pub fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let body = ide_ui_common::util::flipped(mtm);
        ide_ui_common::build::fixed_width(&body, form::WIDTH);
        let _ = self.ivars().body.set(body.clone());
        self.draw();
        let me = Weak::from(self);
        let read = move || {
            if let Some(me) = me.load() {
                me.read();
            }
        };
        let again = {
            let (read, body) = (read.clone(), Weak::from(&*body));
            move || {
                if body.load().is_some_and(|body| !out_of_view(&body)) {
                    read();
                }
            }
        };
        let changed = ns(crate::CHANGED);
        let active = ide_ui_common::constant!(objc2_app_kit::NSApplicationDidBecomeActiveNotification);
        let _ = self.ivars().watched.set([&*changed, active].map(|name| {
            let again = again.clone();
            observe(mtm, name, None, move |_| again())
        }));
        watch_view(&body, read, None);
        form::page(mtm, &body)
    }

    fn read(&self) {
        let me = Weak::from(self);
        host().setup(Box::new(move |setup| {
            if let Some(me) = me.load() {
                me.stands(setup);
            }
        }));
    }

    fn stands(&self, setup: Setup) {
        let is_new = self.ivars().shown.borrow_mut().setup.replace(setup) != Some(setup);
        if setup != Setup::On {
            self.ivars().shown.borrow_mut().control = None;
            return self.draw();
        }
        if is_new {
            self.draw();
        }
        match host().refuses() {
            Some(why) => self.heard(Err(Explained(why))),
            None => self.ask(Call::MacControl {}),
        }
    }

    /// Sets the program up and lets agents use it, or takes both back, the agents' leave first.
    fn switch(&self, on: bool) {
        if on {
            self.set_up(true, |me| me.ask(Call::UseMac { on: true }));
        } else {
            let me = Weak::from(self);
            self.ask_then(Call::UseMac { on: false }, move || {
                if let Some(me) = me.load() {
                    me.set_up(false, |_| {});
                }
            });
        }
    }

    fn set_up(&self, on: bool, then: impl FnOnce(&ControlPage) + 'static) {
        let me = Weak::from(self);
        let done = move |done: Result<(), Explained>| {
            let Some(me) = me.load() else { return };
            let is_done = done.is_ok();
            me.ivars().shown.replace(Shown {
                problem: done.err().map(|why| why.0),
                ..Shown::default()
            });
            if is_done {
                then(&me);
            }
            me.read();
        };
        host().set_up(on, Box::new(done));
    }

    fn ask(&self, call: Call) {
        self.ask_then(call, || {});
    }

    /// Does `then` once the server did what `call` asks for.
    fn ask_then(&self, call: Call, then: impl FnOnce() + 'static) {
        let me = Weak::from(self);
        let answered = move |answer: Result<MacControl, Explained>| {
            let is_done = answer.is_ok();
            if let Some(me) = me.load() {
                me.heard(answer);
            }
            if is_done {
                then();
            }
        };
        host().ask(call, Box::new(answered));
    }

    /// Shows what was answered; without an answer the controls go back to what was said last, below the reason.
    fn heard(&self, answer: Result<MacControl, Explained>) {
        let mut shown = self.ivars().shown.borrow_mut();
        let is_same = matches!(&answer, Ok(new) if shown.control.as_ref() == Some(new) && shown.problem == new.problem);
        match answer {
            Ok(control) => {
                shown.problem.clone_from(&control.problem);
                shown.control = Some(control);
            }
            Err(why) => shown.problem = Some(why.0),
        }
        drop(shown);
        if !is_same {
            self.draw();
        }
    }

    /// Fills the page with what it knows now.
    fn draw(&self) {
        if let Some(body) = self.ivars().body.get() {
            form::redraw(body, &self.views(self.mtm()));
        }
    }
}
