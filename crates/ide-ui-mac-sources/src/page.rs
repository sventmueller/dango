//! The page "Mac-Quellen" of the settings. The program that reads the sources is asked whenever the page comes into
//! view, after every change and when the user returns from System Settings.

mod rows;
#[cfg(feature = "selftest")]
mod selftest_probe;

use std::cell::{OnceCell, RefCell};

use ide_core::explain::Explained;
use ide_mac_sources::settings::{Call, MacSources, ReachChange};
use ide_mac_sources::wire::Source;
use ide_ui_common::build::place_of;
use ide_ui_common::panel::{out_of_view, watch_view};
use ide_ui_common::util::{Observation, guarded, ns, observe, pin_edges};
use ide_ui_settings::form;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSButton, NSPopUpButton, NSSwitch, NSView, NSWindow};
use objc2_foundation::NSObjectProtocol;

use crate::host::{Pane, Setup, host};
use crate::words::{Step, status};

/// What the page shows.
#[derive(Default)]
struct Shown {
    /// None before the page came into view.
    setup: Option<Setup>,
    sources: Option<MacSources>,
    problem: Option<String>,
}

#[derive(Default)]
pub struct Ivars {
    shown: RefCell<Shown>,
    body: OnceCell<Retained<NSView>>,
    watched: OnceCell<[Observation; 2]>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `SourcesPage` does not implement Drop.
    /// The page's controls, which answer their own actions; the settings window keeps it while it is open.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEMacSourcesPage"]
    #[ivars = Ivars]
    pub struct SourcesPage;

    unsafe impl NSObjectProtocol for SourcesPage {}

    impl SourcesPage {
        #[unsafe(method(ideSourcesUse:))]
        fn use_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.set_up(form::is_on(sender)));
        }

        #[unsafe(method(ideSourcesStep:))]
        fn step_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(source) = place_of(sender).and_then(|place| Source::ALL.get(place)) {
                    self.take_step(*source);
                }
            });
        }

        #[unsafe(method(ideSourcesBackground:))]
        fn background_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().open_settings(Pane::Background));
        }

        #[unsafe(method(ideSourcesDisk:))]
        fn disk_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().open_settings(Pane::FullDiskAccess));
        }

        #[unsafe(method(ideSourcesChoose:))]
        fn choose_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask(Call::ChooseChats {}));
        }

        #[unsafe(method(ideSourcesDates:))]
        fn dates_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                self.let_automations(ReachChange {
                    calendar: Some(form::is_on(sender)),
                    messages: None,
                });
            });
        }

        #[unsafe(method(ideSourcesMessages:))]
        fn messages_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                self.let_automations(ReachChange {
                    calendar: None,
                    messages: Some(form::is_on(sender)),
                });
            });
        }

        #[unsafe(method(ideSourcesDraft:))]
        fn draft_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let draft = place_of(sender).and_then(|place| self.sources(|sources| sources.drafts.get(place).cloned()));
                let window = self.ivars().body.get().and_then(|body| body.window());
                if let (Some(draft), Some(window)) = (draft.flatten(), window) {
                    crate::show_draft(&window, draft);
                }
            });
        }
    }
);

impl SourcesPage {
    pub fn new(mtm: MainThreadMarker) -> Retained<SourcesPage> {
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

    fn sources<R>(&self, read: impl FnOnce(&MacSources) -> R) -> Option<R> {
        self.ivars().shown.borrow().sources.as_ref().map(read)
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
            let mut shown = self.ivars().shown.borrow_mut();
            shown.sources = None;
            drop(shown);
            return self.draw();
        }
        if is_new {
            self.draw();
        }
        match host().refuses() {
            Some(why) => self.heard(Err(Explained(why))),
            None => self.ask(Call::MacSources {}),
        }
    }

    fn set_up(&self, on: bool) {
        let me = Weak::from(self);
        let then = move |done: Result<(), Explained>| {
            let Some(me) = me.load() else { return };
            me.ivars().shown.replace(Shown {
                problem: done.err().map(|why| why.0),
                ..Shown::default()
            });
            me.read();
        };
        host().set_up(on, Box::new(then));
    }

    fn take_step(&self, source: Source) {
        let standing = self.sources(|sources| sources.state.as_ref()?.of(source).map(|state| state.standing));
        match standing.flatten().and_then(|standing| status(source, standing).step) {
            Some(Step::Ask) => self.ask(Call::AskAccess { source }),
            Some(Step::Open(pane)) => host().open_settings(pane),
            None => {}
        }
    }

    /// Asks for the switch the user turned alone, as a change of the other may still be under way.
    fn let_automations(&self, automations: ReachChange) {
        self.ask(Call::LetAutomations { automations });
    }

    fn ask(&self, call: Call) {
        let me = Weak::from(self);
        let then = move |answer| {
            if let Some(me) = me.load() {
                me.heard(answer);
            }
        };
        host().ask(call, Box::new(then));
    }

    /// Shows what was answered; without an answer the controls go back to what was said last, below the reason.
    fn heard(&self, answer: Result<MacSources, Explained>) {
        let mut shown = self.ivars().shown.borrow_mut();
        if shown.setup != Some(Setup::On) {
            return;
        }
        let is_same = matches!(&answer, Ok(new) if shown.sources.as_ref() == Some(new) && shown.problem == new.problem);
        match answer {
            Ok(sources) => {
                shown.problem.clone_from(&sources.problem);
                shown.sources = Some(sources);
            }
            Err(why) => shown.problem = Some(why.0),
        }
        drop(shown);
        if !is_same {
            self.draw();
        }
    }

    /// Fills the page with what it knows now; the control that had the keyboard keeps it.
    fn draw(&self) {
        let Some(body) = self.ivars().body.get() else { return };
        let mtm = self.mtm();
        let focused = focused(body);
        let views = self.views(mtm);
        for old in body.subviews().iter() {
            old.removeFromSuperview();
        }
        let stack = form::stack(mtm, &views);
        ide_ui_common::scale::follow(&stack);
        body.addSubview(&stack);
        pin_edges(&stack, body);
        if let Some((place, window)) = focused
            && let Some(control) = controls(body).get(place)
        {
            window.makeFirstResponder(Some(control));
        }
    }
}

/// Which of the controls in `body` has the keyboard, counted from the top.
fn focused(body: &NSView) -> Option<(usize, Retained<NSWindow>)> {
    let window = body.window()?;
    let focused = window.firstResponder()?.downcast::<NSView>().ok()?;
    let place = controls(body).iter().position(|control| *control == focused)?;
    Some((place, window))
}

/// The switches and buttons in `view`, from the top.
fn controls(view: &NSView) -> Vec<Retained<NSView>> {
    let mut found = Vec::new();
    for part in view.subviews().iter() {
        let takes = part.downcast_ref::<NSSwitch>().is_some()
            || part.downcast_ref::<NSButton>().is_some()
            || part.downcast_ref::<NSPopUpButton>().is_some();
        if takes {
            found.push(part);
        } else {
            found.extend(controls(&part));
        }
    }
    found
}
