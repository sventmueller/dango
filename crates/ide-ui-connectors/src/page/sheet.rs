//! The sheet that connects a service: what it means before anything happens, the user's key where one is needed, the
//! wait for the browser, and in the same place how it ended.

mod app;
mod database;
pub(super) mod fields;
mod mail;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;

use ide_connectors::recipe::SignIn;
use ide_connectors::wire::{Call, Key, Kind, Listed, Offered, OwnClient, Program, Service, Step};
use ide_core::explain::Explained;
use ide_core::main_thread::marker;
use ide_oauth::Returned;
use ide_ui_common::util::guarded;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSControlTextEditingDelegate, NSTextFieldDelegate, NSWindow};
use objc2_foundation::{NSNotification, NSObjectProtocol};
use splat_i18n::{t, tf};

use super::ConnectorsPage;
use crate::browser::{self, NotReturned, Waiting};
use crate::found::Found;
use crate::host::{Answer, host};
use crate::words;
use fields::{Fields, Way};

/// What the sheet connects.
#[derive(Clone)]
pub(super) enum Subject {
    /// A service with a recipe.
    Offered(Offered),
    /// Any web service without an MCP server.
    Web,
    /// The user's mailbox.
    Mail,
    /// An RSS or Atom feed.
    Feed,
    /// A PostgreSQL server or an SQLite file.
    Database,
    /// One the user describes.
    Own,
    /// One set up elsewhere on this Mac.
    Found(Found),
    /// A connected one whose sign-in is renewed.
    Again(Listed),
}

/// How far it got.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Stage {
    #[default]
    Asking,
    /// The server talks to the service.
    Working,
    /// The user signs in in the browser.
    Browser,
    /// It is connected under this id.
    Done(String),
}

pub(crate) struct Ivars {
    page: Weak<ConnectorsPage>,
    server: Option<String>,
    /// What the server is called.
    place: String,
    subject: Subject,
    projects: Vec<PathBuf>,
    fields: OnceCell<Fields>,
    stage: RefCell<Stage>,
    problem: RefCell<Option<String>>,
    /// Whether the service turned out to take a key.
    needs_key: Cell<bool>,
    /// Whether it turned out to take only an app the user registered there.
    needs_client: Cell<bool>,
    /// Whether the server wants the user to agree that it keeps the sign-in in a file.
    needs_consent: Cell<bool>,
    waiting: RefCell<Option<Waiting>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ConnectSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEConnectSheet"]
    #[ivars = Ivars]
    pub(crate) struct ConnectSheet;

    unsafe impl NSObjectProtocol for ConnectSheet {}

    unsafe impl NSControlTextEditingDelegate for ConnectSheet {
        #[unsafe(method(controlTextDidChange:))]
        fn address_changed(&self, _notification: &NSNotification) {
            guarded((), || {
                if matches!(self.way(), Way::Mail | Way::Postgres | Way::Sqlite) {
                    *self.ivars().problem.borrow_mut() = None;
                    self.show();
                }
            });
        }
    }

    unsafe impl NSTextFieldDelegate for ConnectSheet {}

    impl ConnectSheet {
        #[unsafe(method(ideConnectGo:))]
        fn go_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                // Ending the sheet lets go of it.
                let me = self.retain();
                me.go();
            });
        }

        #[unsafe(method(ideConnectCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let me = self.retain();
                me.give_up();
                me.end(None);
            });
        }

        #[unsafe(method(ideConnectFile:))]
        fn file_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(fields) = self.ivars().fields.get() {
                    fields.database.choose_file();
                }
                *self.ivars().problem.borrow_mut() = None;
                self.show();
            });
        }

        #[unsafe(method(ideConnectWritable:))]
        fn writable_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.show());
        }

        #[unsafe(method(ideConnectWay:))]
        fn way_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.ivars().needs_key.set(false);
                self.ivars().needs_client.set(false);
                *self.ivars().problem.borrow_mut() = None;
                self.show();
            });
        }
    }
);

impl ConnectSheet {
    pub(super) fn new(
        page: &ConnectorsPage,
        server: Option<String>,
        place: &str,
        subject: Subject,
        projects: Vec<PathBuf>,
    ) -> Retained<ConnectSheet> {
        let mtm = page.mtm();
        let needs_key = matches!(&subject, Subject::Web | Subject::Mail)
            || matches!(&subject, Subject::Again(listed) if listed.kind == Kind::Mail)
            || matches!(&subject, Subject::Offered(offered) if offered.sign_in == SignIn::Key);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            page: Weak::from(page),
            server,
            place: place.to_owned(),
            subject,
            projects,
            fields: OnceCell::new(),
            stage: RefCell::default(),
            problem: RefCell::default(),
            needs_key: Cell::new(needs_key),
            needs_client: Cell::new(false),
            needs_consent: Cell::new(false),
            waiting: RefCell::default(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let sheet: Retained<ConnectSheet> = unsafe { msg_send![super(this), init] };
        let _ = sheet.ivars().fields.set(Fields::new(&sheet));
        sheet.show();
        sheet
    }

    pub(super) fn begin(&self, parent: &NSWindow) {
        if let Some(fields) = self.ivars().fields.get() {
            parent.beginSheet_completionHandler(&fields.window, None);
        }
    }

    fn end(&self, id: Option<&str>) {
        if let Some(fields) = self.ivars().fields.get() {
            ide_ui_settings::form::sheet::end(&fields.window);
        }
        if let Some(page) = self.ivars().page.load() {
            page.sheet_ended(id);
        }
    }

    fn give_up(&self) {
        let waiting = self.ivars().waiting.borrow_mut().take();
        if let Some(waiting) = waiting {
            waiting.stop();
            let call = Call::GiveUp { state: waiting.state };
            host().ask(self.ivars().server.as_deref(), call, Box::new(|_| {}));
        }
    }

    fn stage(&self) -> Stage {
        self.ivars().stage.borrow().clone()
    }

    /// Which service the sheet's fields describe now.
    fn way(&self) -> Way {
        match &self.ivars().subject {
            Subject::Web => Way::Web,
            Subject::Mail => Way::Mail,
            Subject::Feed => Way::Feed,
            Subject::Database => (self.ivars().fields.get()).map_or(Way::Postgres, |fields| fields.database.way()),
            Subject::Own => self.ivars().fields.get().map_or(Way::Address, Fields::way),
            Subject::Offered(_) | Subject::Found(_) | Subject::Again(_) => Way::Known,
        }
    }

    /// Whether what the user types to sign in is the password of a mailbox.
    fn is_mail(&self) -> bool {
        match &self.ivars().subject {
            Subject::Mail => true,
            Subject::Again(listed) => listed.kind == Kind::Mail,
            _ => false,
        }
    }

    fn is_database(&self) -> bool {
        match &self.ivars().subject {
            Subject::Database => true,
            Subject::Again(listed) => listed.kind == Kind::Database,
            _ => false,
        }
    }

    /// Whether it is a database that may take a password, which not every server wants.
    fn may_take_password(&self) -> bool {
        match &self.ivars().subject {
            Subject::Database => self.way() == Way::Postgres,
            Subject::Again(listed) => listed.kind == Kind::Database && !words::is_file(listed),
            _ => false,
        }
    }

    fn is_on_this_mac(&self) -> bool {
        self.ivars().server.is_none()
    }

    fn as_field_delegate(&self) -> &ProtocolObject<dyn NSTextFieldDelegate> {
        ProtocolObject::from_ref(self)
    }

    fn show(&self) {
        if let Some(fields) = self.ivars().fields.get() {
            fields.show(self);
        }
    }

    fn go(&self) {
        if let Stage::Done(id) = self.stage() {
            return self.end(Some(&id));
        }
        if self.stage() != Stage::Asking {
            return;
        }
        match self.call() {
            Ok(call) => self.ask(call),
            Err(why) => {
                self.halt(Some(why.0));
                if let Some(fields) = self.ivars().fields.get() {
                    fields.point_out(self);
                }
            }
        }
    }

    /// Goes back to the fields, saying `why` where there is a reason.
    fn halt(&self, why: Option<String>) {
        *self.ivars().stage.borrow_mut() = Stage::Asking;
        *self.ivars().problem.borrow_mut() = why;
        self.show();
    }

    fn ask(&self, call: Call) {
        *self.ivars().stage.borrow_mut() = Stage::Working;
        *self.ivars().problem.borrow_mut() = None;
        self.show();
        let me = Weak::from(self);
        let then = move |answer: Result<Answer, Explained>| {
            // Without the sheet the user gave up; what was connected all the same shows in the list.
            let Some(me) = me.load() else { return };
            match answer {
                Ok(Answer::Step(step)) => me.step(step),
                Ok(_) => me.halt(Some(
                    t("Der Server hat etwas anderes geantwortet als erwartet.").to_owned(),
                )),
                Err(why) => me.halt(Some(why.0)),
            }
        };
        host().ask(self.ivars().server.as_deref(), call, Box::new(then));
    }

    fn step(&self, step: Step) {
        let ivars = self.ivars();
        match step {
            Step::Done { id } => {
                if let Subject::Found(found) = &ivars.subject {
                    host().adopted(found);
                }
                *ivars.stage.borrow_mut() = Stage::Done(id);
                self.show();
            }
            Step::Key { header } => {
                ivars.needs_key.set(true);
                // Its field shows already, so nothing else says what is missing.
                let asked = (self.is_database()).then(|| t("Die Datenbank verlangt ein Passwort.").to_owned());
                self.halt(asked);
                if let Some(fields) = ivars.fields.get() {
                    fields.ask_for_key(&header);
                }
            }
            Step::Client { redirect, or_key } => {
                ivars.needs_client.set(true);
                ivars.needs_key.set(or_key);
                self.halt(None);
                if let Some(fields) = ivars.fields.get() {
                    fields.app.ask(&fields.window, &redirect);
                }
            }
            Step::Confirm => {
                ivars.needs_consent.set(true);
                self.halt(None);
            }
            Step::Browser { address, port, state } => {
                *ivars.stage.borrow_mut() = Stage::Browser;
                let me = dispatch2::MainThreadBound::new(Weak::from(self), self.mtm());
                let waiting = browser::sign_in(address, port, state, move |returned| {
                    if let Some(me) = marker().and_then(|mtm| me.get(mtm).load()) {
                        me.returned(returned);
                    }
                });
                *ivars.waiting.borrow_mut() = Some(waiting);
                self.show();
            }
        }
    }

    fn returned(&self, returned: Result<Returned, NotReturned>) {
        let Some(waiting) = self.ivars().waiting.borrow_mut().take() else {
            return;
        };
        match returned {
            Ok(Returned { code, issuer }) => self.ask(Call::Returned {
                state: waiting.state,
                code,
                issuer,
            }),
            Err(not) => {
                let call = Call::GiveUp { state: waiting.state };
                host().ask(self.ivars().server.as_deref(), call, Box::new(|_| {}));
                self.halt(browser::why(&not));
            }
        }
    }

    /// What the server is asked with what stands in the fields, or what is missing there.
    fn call(&self) -> Result<Call, Explained> {
        let ivars = self.ivars();
        let fields = ivars.fields.get().ok_or_else(|| Explained(String::new()))?;
        let confirmed = ivars.needs_consent.get();
        // What is wrong in the upper fields is said first.
        let mailbox = match self.way() {
            Way::Mail => Some(fields.mailbox()?),
            _ => None,
        };
        let database = match self.way() {
            Way::Postgres | Way::Sqlite => Some(fields.typed_database()?),
            _ => None,
        };
        let client = self.client(fields)?;
        let key = if client.is_some() { None } else { self.key(fields)? };
        let service = match (&ivars.subject, self.way()) {
            (Subject::Again(listed), _) => {
                return Ok(Call::Again {
                    id: listed.id.clone(),
                    key,
                    client,
                    confirmed,
                });
            }
            (Subject::Offered(offered), _) => Service::Recipe(offered.id.clone()),
            (Subject::Found(found), _) => self.recipe_of(found).unwrap_or_else(|| found.service.clone()),
            (Subject::Mail, _) => Service::Mail(mailbox.ok_or_else(|| Explained(String::new()))?),
            (Subject::Database, _) => Service::Database(database.ok_or_else(|| Explained(String::new()))?),
            (_, Way::Feed) => Service::Feed(fields.address()?),
            (_, Way::Web) => Service::Web(fields.address()?),
            (_, Way::Program) => {
                let read = words::command(&fields.command());
                let (command, args) = read.ok_or_else(|| {
                    let hint = t("Schreib den Befehl mit seinen Argumenten; ein geöffnetes Anführungszeichen braucht ein schließendes.");
                    Explained(hint.to_owned())
                })?;
                Service::Program(Program { command, args })
            }
            _ => Service::Address(fields.address()?),
        };
        let variables = match (&ivars.subject, self.way()) {
            (Subject::Found(found), _) => found.variables.clone(),
            (_, Way::Program) => words::variables(&fields.variables())?,
            _ => std::collections::BTreeMap::new(),
        };
        Ok(Call::Connect {
            service,
            name: fields.name(),
            projects: fields.projects(&ivars.projects),
            key,
            client,
            variables,
            confirmed,
        })
    }

    /// The app the user registered at the service; none where a key stands in its place.
    fn client(&self, fields: &Fields) -> Result<Option<OwnClient>, Explained> {
        let ivars = self.ivars();
        if !ivars.needs_client.get() {
            return Ok(None);
        }
        let typed = fields.app.typed();
        if typed.is_none() && (!ivars.needs_key.get() || fields.key().is_none()) {
            return Err(Explained(
                t("Gib die Client-ID der App ein, die du beim Dienst angelegt hast.").to_owned(),
            ));
        }
        Ok(typed)
    }

    fn key(&self, fields: &Fields) -> Result<Option<Key>, Explained> {
        let ivars = self.ivars();
        if self.is_database() && !self.may_take_password() {
            return Ok(None);
        }
        let typed = if self.is_mail() || self.is_database() {
            fields.password()
        } else {
            fields.key()
        };
        if (ivars.needs_key.get() || self.is_database()) && typed.is_some() {
            return Ok(typed);
        }
        if let Subject::Found(found) = &ivars.subject
            && found.key.is_some()
        {
            return Ok(found.key.clone());
        }
        // A web service may take none; everything else that asked for one needs it.
        if self.is_mail() {
            return Err(Explained(t("Gib das Passwort des Postfachs ein.").to_owned()));
        }
        if self.is_database() && ivars.needs_key.get() {
            return Err(Explained(t("Gib das Passwort für die Datenbank ein.").to_owned()));
        }
        if ivars.needs_key.get() && self.way() != Way::Web {
            return Err(Explained(
                t("Gib den Schlüssel ein, den du beim Dienst angelegt hast.").to_owned(),
            ));
        }
        Ok(None)
    }

    /// The server's own recipe for what was found, whose actions it can judge.
    fn recipe_of(&self, found: &Found) -> Option<Service> {
        let page = self.ivars().page.load()?;
        let address = found.address();
        let same = |offered: &&Offered| offered.address.trim_end_matches('/') == address.trim_end_matches('/');
        let id = page.with(|shown| {
            shown
                .list
                .as_ref()?
                .offered
                .iter()
                .find(same)
                .map(|offered| offered.id.clone())
        });
        id.map(Service::Recipe)
    }

    /// The title of the button that goes on, by what it does.
    fn verb(&self) -> String {
        if let Stage::Done(_) = self.stage() {
            return t("Fertig").to_owned();
        }
        if self.ivars().needs_consent.get() {
            return t("Trotzdem verbinden").to_owned();
        }
        match &self.ivars().subject {
            Subject::Offered(offered) if offered.sign_in == SignIn::Oauth => tf("Bei {} anmelden", &[&offered.name]),
            Subject::Again(_) => t("Anmelden").to_owned(),
            Subject::Found(_) => t("Dienst übernehmen").to_owned(),
            Subject::Offered(_) | Subject::Web | Subject::Mail | Subject::Feed | Subject::Database | Subject::Own => {
                t("Verbinden").to_owned()
            }
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
