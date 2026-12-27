//! The window of a server on another machine with what it keeps for the user (E574, E575): its automations, each with
//! its schedule, its next and last run and a switch, and the subscriptions its agents work with.

mod rows;
mod sheet;

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use ide_accounts::wire::{AccountList as Accounts, Call as AccountsCall};
use ide_automations::wire::{AutomationList as Automations, Call as AutomationsCall, ListedAutomation};
use ide_core::explain::Explained;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::style;
use ide_ui_common::util::{flipped, guarded, ns, pin_edges};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBackingStoreType, NSMenuItem, NSScrollView, NSTextField, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSObjectNSDelayedPerforming, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSUUID};
use splat_i18n::{t, tf};

use crate::form;
use crate::host::host;
use crate::kept::sheet::AutomationSheet;
use crate::model::kept::{Answer, Ask, Draft};
use crate::state::KeptShown;

const HEIGHT: f64 = 620.0;

/// How often an open window reads the server's lists, whose runs begin and end by themselves.
const AGAIN: Duration = Duration::from_secs(5);

pub(crate) struct Ivars {
    server: String,
    accounts: RefCell<Option<Accounts>>,
    automations: RefCell<Option<Automations>>,
    /// Why the server's lists could not be read last.
    problem: RefCell<Option<String>>,
    views: OnceCell<Views>,
    sheet: RefCell<Option<Retained<AutomationSheet>>>,
}

struct Views {
    window: Retained<NSWindow>,
    document: Retained<NSView>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `KeptWindow` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEKeptWindow"]
    #[ivars = Ivars]
    pub(crate) struct KeptWindow;

    unsafe impl NSObjectProtocol for KeptWindow {}

    impl KeptWindow {
        #[unsafe(method(ideKeptAddAutomation:))]
        fn add_automation_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.add_automation());
        }

        #[unsafe(method(ideKeptSwitch:))]
        fn switch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let place = ide_ui_common::build::place_of(sender);
                let id = place.and_then(|place| self.entries().get(place).map(|entry| entry.automation.id.clone()));
                if let Some(id) = id {
                    let on = form::is_on(sender);
                    self.change(Ask::Automations(AutomationsCall::Switch { id, on }));
                }
            });
        }

        #[unsafe(method(ideKeptRun:))]
        fn run_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(id) = subject(sender) {
                    self.change(Ask::Automations(AutomationsCall::Run { id, once: new_id() }));
                }
            });
        }

        #[unsafe(method(ideKeptOutput:))]
        fn output_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(id) = subject(sender) {
                    self.change(Ask::Automations(AutomationsCall::Output { id }));
                }
            });
        }

        #[unsafe(method(ideKeptEdit:))]
        fn edit_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let entry = subject(sender).and_then(|id| self.entry(&id));
                if let Some(draft) = entry.and_then(|entry| Draft::of(&entry.automation, self.first_agent())) {
                    self.edit(draft, t("Automation bearbeiten"));
                }
            });
        }

        #[unsafe(method(ideKeptRemove:))]
        fn remove_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(entry) = subject(sender).and_then(|id| self.entry(&id)) {
                    let id = entry.automation.id;
                    self.ask_to_remove(
                        &entry.automation.name,
                        t("Der Zeitplan und das Ergebnis des letzten Laufs gehen verloren. Was gerade läuft, läuft zu Ende."),
                        Ask::Automations(AutomationsCall::Remove { id }),
                    );
                }
            });
        }

        #[unsafe(method(ideKeptAutomatic:))]
        fn automatic_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.switch_accounts(form::is_on(sender)));
        }

        #[unsafe(method(ideKeptUse:))]
        fn use_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((agent, account, _)) = self.account(sender) {
                    self.change(Ask::Accounts(AccountsCall::Activate { agent, account }));
                }
            });
        }

        #[unsafe(method(ideKeptRename:))]
        fn rename_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((agent, account, name)) = self.account(sender) {
                    self.ask_name(t("Konto umbenennen"), &name, move |name| {
                        Ask::Accounts(AccountsCall::Rename { agent, account, name })
                    });
                }
            });
        }

        #[unsafe(method(ideKeptForget:))]
        fn forget_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((agent, account, name)) = self.account(sender) {
                    self.ask_to_remove(
                        &name,
                        t("Die Anmeldung wird auf dem Server gelöscht."),
                        Ask::Accounts(AccountsCall::Remove { agent, account }),
                    );
                }
            });
        }

        #[unsafe(method(ideKeptAgain))]
        fn again_action(&self) {
            guarded((), || {
                if self.window().is_some_and(|window| window.isVisible()) {
                    self.read();
                    self.again();
                }
            });
        }

        #[unsafe(method(ideKeptSignIn:))]
        fn sign_in_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let place = ide_ui_common::build::place_of(sender);
                let accounts = self.ivars().accounts.borrow();
                let agent = place.and_then(|place| accounts.as_ref()?.agents.get(place).map(|a| a.agent.clone()));
                drop(accounts);
                if let Some(agent) = agent {
                    self.ask_name(t("Name des Abos"), "", move |name| {
                        Ask::Accounts(AccountsCall::Add { agent, name, once: new_id() })
                    });
                }
            });
        }
    }
);

/// What the menu item or button `sender` is about.
fn subject(sender: Option<&AnyObject>) -> Option<String> {
    let about = sender?.downcast_ref::<NSMenuItem>()?.representedObject()?;
    about.downcast::<NSString>().ok().map(|text| text.to_string())
}

fn new_id() -> String {
    NSUUID::UUID().UUIDString().to_string()
}

/// The window of `server`, not shown yet.
pub(crate) fn window(server: &str, mtm: MainThreadMarker) -> Rc<dyn KeptShown> {
    let ivars = Ivars {
        server: server.to_owned(),
        accounts: RefCell::default(),
        automations: RefCell::default(),
        problem: RefCell::default(),
        views: OnceCell::new(),
        sheet: RefCell::default(),
    };
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let kept: Retained<KeptWindow> = unsafe { msg_send![super(KeptWindow::alloc(mtm).set_ivars(ivars)), init] };
    let _ = kept.ivars().views.set(Views::new(mtm, server));
    kept.draw();
    Rc::new(Shown(kept))
}

struct Shown(Retained<KeptWindow>);

impl KeptShown for Shown {
    fn server(&self) -> &str {
        &self.0.ivars().server
    }

    fn show(&self) {
        let Some(window) = self.0.window() else { return };
        let shows = window.isVisible();
        window.makeKeyAndOrderFront(None);
        self.0.read();
        if !shows {
            self.0.again();
        }
    }

    #[cfg(feature = "selftest")]
    fn built(&self) -> &KeptWindow {
        &self.0
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        if let Some(window) = self.0.window() {
            window.close();
        }
    }
}

impl Views {
    fn new(mtm: MainThreadMarker, server: &str) -> Views {
        let size = NSSize::new(
            ide_ui_common::ui_size::scaled(form::WIDTH + 2.0 * form::MARGIN + 16.0),
            ide_ui_common::ui_size::scaled(HEIGHT),
        );
        // SAFETY: NSWindow's designated initializer on a newly allocated window.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), size),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back; the state owns it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&ns(&tf("Automationen und Abos – {}", &[server])));
        window.setContentMinSize(NSSize::new(size.width, 300.0));
        let document = flipped(mtm);
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&document));
        document
            .widthAnchor()
            .constraintEqualToAnchor(&scroll.contentView().widthAnchor())
            .setActive(true);
        window.setContentView(Some(&scroll));
        window.center();
        Views { window, document }
    }
}

impl KeptWindow {
    fn window(&self) -> Option<Retained<NSWindow>> {
        self.ivars().views.get().map(|views| views.window.clone())
    }

    fn entries(&self) -> Vec<ListedAutomation> {
        (self.ivars().automations.borrow().as_ref()).map_or_else(Vec::new, |listed| listed.automations.clone())
    }

    fn entry(&self, id: &str) -> Option<ListedAutomation> {
        self.entries().into_iter().find(|entry| entry.automation.id == id)
    }

    fn first_agent(&self) -> String {
        let automations = self.ivars().automations.borrow();
        let first = automations.as_ref().and_then(|listed| listed.agents.first());
        first.map_or_else(|| "claude".to_owned(), |agent| agent.id.clone())
    }

    /// The agent, id and name of the account the menu item `sender` is about.
    fn account(&self, sender: Option<&AnyObject>) -> Option<(String, String, String)> {
        let about = subject(sender)?;
        let (agent, id) = about.split_once('\n')?;
        let accounts = self.ivars().accounts.borrow();
        let group = accounts.as_ref()?.agents.iter().find(|group| group.agent == agent)?;
        let account = group.accounts.iter().find(|account| account.id == id)?;
        Some((agent.to_owned(), id.to_owned(), account.name.clone()))
    }

    /// Reads the lists the server offers.
    fn read(&self) {
        let Some(offers) = host().offers(&self.ivars().server) else {
            return self.failed_to_read(t("Der Server ist nicht erreichbar.").to_owned());
        };
        let mut asks = Vec::new();
        if offers.automations {
            asks.push(Ask::Automations(AutomationsCall::List {}));
        }
        if offers.accounts {
            asks.push(Ask::Accounts(AccountsCall::List {}));
        }
        for ask in asks {
            self.ask(ask, |me, answer| match answer {
                Ok(answer) => me.heard(answer),
                Err(why) => me.failed_to_read(why.0),
            });
        }
    }

    /// Reads the lists every now and then while the window shows.
    fn again(&self) {
        let object: &NSObject = self;
        // SAFETY: Cancels only this window's own wait, whose selector takes no argument.
        unsafe { NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(object, sel!(ideKeptAgain), None) };
        // SAFETY: A selector without arguments that this class answers; the run loop retains the object until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideKeptAgain), None, AGAIN.as_secs_f64()) };
    }

    fn failed_to_read(&self, why: String) {
        if self.ivars().problem.borrow().as_ref() != Some(&why) {
            *self.ivars().problem.borrow_mut() = Some(why);
            self.draw();
        }
    }

    fn ask(&self, ask: Ask, then: impl FnOnce(&KeptWindow, Result<Answer, Explained>) + 'static) {
        let me = Weak::from(self);
        let then = move |answer| {
            if let Some(me) = me.load() {
                then(&me, answer);
            }
        };
        host().ask_kept(&self.ivars().server, ask, Box::new(then));
    }

    /// Has the server do what the user asked, or tells why it did not.
    fn change(&self, ask: Ask) {
        self.ask(ask, |me, answer| match answer {
            Ok(answer) => me.heard(answer),
            Err(why) => {
                me.draw();
                if let Some(window) = me.window() {
                    Alert::new(me.mtm(), t("Das hat der Server nicht ausgeführt"))
                        .warning()
                        .informative(&why.0)
                        .button(t("OK"), Role::Plain)
                        .sheet(&window, |_| {});
                }
            }
        });
    }

    /// Shows what the server answered; the same lists again leave the rows and an open menu as they are.
    fn heard(&self, answer: Answer) {
        let ivars = self.ivars();
        let mut changed = ivars.problem.borrow_mut().take().is_some();
        match answer {
            Answer::Accounts(listed) => {
                changed |= ivars.accounts.replace(Some(listed.clone())) != Some(listed);
            }
            Answer::Automations(listed) => {
                changed |= ivars.automations.replace(Some(listed.clone())) != Some(listed);
            }
            Answer::Added(added) => {
                host().sign_in_on(&ivars.server, &added.sign_in);
                self.read();
            }
            Answer::Run(run) => self.show_output(&run.output),
        }
        if changed {
            self.draw();
        }
    }

    /// Fills the window with the lists as they are now.
    fn draw(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let mtm = self.mtm();
        for old in views.document.subviews().iter() {
            old.removeFromSuperview();
        }
        let page = form::page(mtm, &form::stack(mtm, &self.sections()));
        ide_ui_common::scale::follow(&page);
        views.document.addSubview(&page);
        pin_edges(&page, &views.document);
    }

    fn show_output(&self, output: &str) {
        let Some(window) = self.window() else { return };
        let mtm = self.mtm();
        let text = if output.trim().is_empty() {
            t("Keine Ausgabe.")
        } else {
            output
        };
        let font = style::mono(style::SMALL);
        let size = NSSize::new(480.0, 260.0);
        let field = ide_ui_common::alert::text::field(mtm, size, &font, text, Some(t("Ausgabe")));
        Alert::new(mtm, t("Ergebnis des letzten Laufs"))
            .accessory(&field)
            .button(t("OK"), Role::Plain)
            .sheet(&window, |_| {});
    }

    fn add_automation(&self) {
        let places = host().places(&self.ivars().server);
        let Some(first) = places.first() else {
            return self.tell(
                t("Der Server hat keinen Arbeitsbereich"),
                t("Eine Automation läuft im Ordner eines Arbeitsbereichs. Lege zuerst einen auf dem Server an."),
            );
        };
        let draft = Draft::new(new_id(), first.id.clone(), self.first_agent());
        self.edit(draft, t("Automation hinzufügen"));
    }

    fn tell(&self, message: &str, detail: &str) {
        if let Some(window) = self.window() {
            Alert::new(self.mtm(), message)
                .informative(detail)
                .button(t("OK"), Role::Plain)
                .sheet(&window, |_| {});
        }
    }

    /// Shows the sheet with `draft`, which stays open until the server took it.
    fn edit(&self, draft: Draft, title: &str) {
        let Some(window) = self.window() else { return };
        let (offset, agents) = (self.ivars().automations.borrow().as_ref())
            .map_or((0, Vec::new()), |listed| (listed.offset, listed.agents.clone()));
        let me = Weak::from(self);
        let about = sheet::About {
            server: self.ivars().server.clone(),
            title: title.to_owned(),
            offset,
            places: host().places(&self.ivars().server),
            agents,
        };
        let closed = move |listed: Option<Automations>| {
            if let Some(me) = me.load() {
                me.ivars().sheet.take();
                if let Some(listed) = listed {
                    me.heard(Answer::Automations(listed));
                }
            }
        };
        let sheet = sheet::show(&window, about, draft, Box::new(closed));
        *self.ivars().sheet.borrow_mut() = Some(sheet);
    }

    fn ask_to_remove(&self, name: &str, detail: &str, ask: Ask) {
        let Some(window) = self.window() else { return };
        let me = Weak::from(self);
        ide_ui_common::alert::confirm_delete(
            &window,
            &tf("„{}“ entfernen?", &[name]),
            detail,
            t("Entfernen"),
            move || {
                if let Some(me) = me.load() {
                    me.change(ask);
                }
            },
        );
    }

    fn ask_name(&self, title: &str, current: &str, ask: impl FnOnce(String) -> Ask + 'static) {
        let Some(window) = self.window() else { return };
        let mtm = self.mtm();
        let field = NSTextField::textFieldWithString(&ns(current), mtm);
        ide_ui_common::scale::follow(&field);
        let scaled = ide_ui_common::ui_size::scaled;
        field.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(scaled(300.0), scaled(24.0)),
        ));
        let me = Weak::from(self);
        Alert::new(mtm, title)
            .button(t("OK"), Role::Plain)
            .button(t("Abbrechen"), Role::CancelOnEscape)
            .accessory(&field)
            .focus(&field)
            .sheet(&window, {
                let field = field.clone();
                move |response| {
                    let name = field.stringValue().to_string().trim().to_owned();
                    if let Some(me) = me.load().filter(|_| first(response) && !name.is_empty()) {
                        me.change(ask(name));
                    }
                }
            });
    }

    /// Turns the switch at a limit off, or on once the user read what the providers' terms say of it.
    fn switch_accounts(&self, on: bool) {
        if !on {
            return self.change(Ask::Accounts(AccountsCall::SetAutomatic { on }));
        }
        let Some(window) = self.window() else { return };
        let me = Weak::from(self);
        ide_ui_agent::about_switching(self.mtm()).sheet(&window, move |response| {
            let Some(me) = me.load() else { return };
            if first(response) {
                me.change(Ask::Accounts(AccountsCall::SetAutomatic { on }));
            } else {
                me.draw();
            }
        });
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
