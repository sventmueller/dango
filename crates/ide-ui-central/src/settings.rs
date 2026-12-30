//! The page "Zentrale" of the settings, and the sheet that asks for the same things the first time: who answers, and
//! what the central agent may see. The server keeps every choice, so the page reads them whenever it comes into view
//! and after every change.

mod choice;
mod quiet;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod sheet;
mod turns;
mod views;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;

use ide_central::model::operator::{Offered, turned};
use ide_central::wire::{Call, CentralSettings, CentralSources, Operator, Operators, SignInLine};
use ide_core::explain::Explained;
use ide_ui_common::alert::confirm_delete;
use ide_ui_common::build::place_of;
use ide_ui_common::constant;
use ide_ui_common::panel::{out_of_view, watch_view};
use ide_ui_common::util::{Observation, guarded, ns, observe, pin_edges};
use ide_ui_settings::form;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSView, NSWindow, NSWindowDidBecomeKeyNotification};
use objc2_foundation::{NSObjectProtocol, NSString};
use serde::de::DeserializeOwned;
use splat_i18n::{t, tf};

use crate::host::{ask, host};
use choice::{Reach, terms};
pub(crate) use sheet::set_up;
use turns::{Edit, Turns};

/// Where the controls stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Purpose {
    /// On the page of the settings, where every change counts at once.
    #[default]
    Page,
    /// In the sheet of the first set-up, which chooses who answers with its last button.
    SetUp,
}

/// What the page shows.
#[derive(Default, Clone, PartialEq)]
struct Shown {
    settings: Option<CentralSettings>,
    operators: Option<Operators>,
    sources: Option<CentralSources>,
    /// Who shall answer, as the sheet's menus say until it is through.
    pending: Option<Operator>,
    problem: Option<String>,
}

impl Shown {
    fn offered(&self) -> Option<Offered> {
        let operators = self.operators.as_ref()?;
        Some(Offered::of(operators, self.pending.as_ref()))
    }

    /// Whether the controls of `other` stand for the same things at the same places.
    fn has_rows_of(&self, other: &Shown) -> bool {
        let projects = |shown: &Shown| -> Option<Vec<String>> {
            let choices = shown.settings.as_ref()?.choices.iter();
            Some(choices.map(|choice| choice.workspace.clone()).collect())
        };
        let sources = |shown: &Shown| -> Option<(Vec<String>, Vec<PathBuf>)> {
            let sources = shown.sources.as_ref()?;
            let services = sources.choices.iter().map(|choice| choice.connection.clone());
            let folders = sources.folders.iter().map(|one| one.folder.clone());
            Some((services.collect(), folders.collect()))
        };
        projects(self) == projects(other) && sources(self) == sources(other)
    }
}

#[derive(Default)]
pub struct Ivars {
    purpose: Cell<Purpose>,
    shown: RefCell<Shown>,
    /// The user's changes to what the server keeps.
    turns: RefCell<Turns>,
    /// The controls say what the user wants by now, not yet what `shown` holds.
    is_ahead: Cell<bool>,
    body: OnceCell<Retained<NSView>>,
    changes: OnceCell<[Observation; 2]>,
    /// The user went to a terminal to sign an agent in, of whose end nothing tells the page.
    signs_in: Cell<bool>,
    quiet: quiet::Times,
    /// The server on another machine whose settings it shows.
    server: RefCell<Option<String>>,
    /// The sheet it stands in.
    sheet: OnceCell<sheet::Sheet>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `CentralPage` does not implement Drop.
    /// The page's controls, which answer their own actions; the settings window keeps it while it is open.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralPage"]
    #[ivars = Ivars]
    pub struct CentralPage;

    unsafe impl NSObjectProtocol for CentralPage {}

    impl CentralPage {
        #[unsafe(method(ideCentralSwitch:))]
        fn switch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.edit(Edit::Switch(form::is_on(sender))));
        }

        #[unsafe(method(ideCentralAgent:))]
        fn agent_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let operator = form::chosen(sender).and_then(|place| {
                    let shown = self.ivars().shown.borrow();
                    turned(shown.operators.as_ref()?, place, shown.offered()?.picked.as_ref())
                });
                self.pick(operator);
            });
        }

        #[unsafe(method(ideCentralModel:))]
        fn model_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let operator = form::chosen(sender).and_then(|place| {
                    let offered = self.ivars().shown.borrow().offered()?;
                    let model = offered.models.get(place)?.0.clone();
                    Some(Operator { model, ..offered.picked? })
                });
                self.pick(operator);
            });
        }

        #[unsafe(method(ideCentralSignIn:))]
        fn sign_in_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.sign_in(sender));
        }

        #[unsafe(method(ideCentralSignOut:))]
        fn sign_out_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.sign_out(sender));
        }

        #[unsafe(method(ideCentralServers:))]
        fn servers_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_servers());
        }

        #[unsafe(method(ideCentralModels:))]
        fn models_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.close_sheet();
                host().show_models();
            });
        }

        #[unsafe(method(ideCentralConnect:))]
        fn connect_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.close_sheet();
                host().show_services();
            });
        }

        #[unsafe(method(ideCentralSetUp:))]
        fn set_up_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.window() {
                    set_up(&window);
                }
            });
        }

        #[unsafe(method(ideCentralReach:))]
        fn reach_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(reach) = form::chosen(sender).and_then(|place| Reach::BOTH.get(place)) {
                    self.edit(Edit::Reach(*reach));
                }
            });
        }

        #[unsafe(method(ideCentralProject:))]
        fn project_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let workspace = place_of(sender).and_then(|place| {
                    self.settings(|settings| Some(settings.choices.get(place)?.workspace.clone()))
                });
                if let Some(workspace) = workspace.flatten() {
                    self.edit(Edit::Project { workspace, on: form::is_on(sender) });
                }
            });
        }

        #[unsafe(method(ideCentralServices:))]
        fn services_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(reach) = form::chosen(sender).and_then(|place| Reach::BOTH.get(place)) {
                    self.edit(Edit::Services(*reach));
                }
            });
        }

        #[unsafe(method(ideCentralService:))]
        fn service_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let connection = place_of(sender).and_then(|place| {
                    self.sources(|sources| Some(sources.choices.get(place)?.connection.clone()))
                });
                if let Some(connection) = connection.flatten() {
                    self.edit(Edit::Service { connection, on: form::is_on(sender) });
                }
            });
        }

        #[unsafe(method(ideCentralAddFolder:))]
        fn add_folder_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.add_folders());
        }

        #[unsafe(method(ideCentralDropFolder:))]
        fn drop_folder_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let folder = place_of(sender).and_then(|place| {
                    self.sources(|sources| Some(sources.folders.get(place)?.folder.clone()))
                });
                if let Some(folder) = folder.flatten() {
                    self.edit(Edit::DropFolder(folder));
                }
            });
        }

        #[unsafe(method(ideCentralKeep:))]
        fn keep_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let now = self.sources(|sources| sources.days);
                let days = form::chosen(sender).zip(now).and_then(|(place, now)| terms(now).get(place).copied());
                if let (Some(days), Some(now)) = (days, now) {
                    self.keep(days, now);
                }
            });
        }

        #[unsafe(method(ideCentralClear:))]
        fn clear_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.clear());
        }

        #[unsafe(method(ideCentralQuiet:))]
        fn quiet_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.turn_quiet(form::is_on(sender)));
        }

        #[unsafe(method(ideCentralQuietTimes:))]
        fn quiet_times_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.quiet_soon());
        }

        #[unsafe(method(ideCentralKeepQuiet))]
        fn keep_quiet_action(&self) {
            guarded((), || self.keep_quiet());
        }

        #[unsafe(method(ideCentralMemory:))]
        fn memory_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.window() {
                    crate::memory::show(&window);
                }
            });
        }

        #[unsafe(method(ideCentralDone:))]
        fn done_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.finish());
        }

        #[unsafe(method(ideCentralCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close_sheet());
        }
    }
);

impl CentralPage {
    pub fn new(mtm: MainThreadMarker) -> Retained<CentralPage> {
        CentralPage::for_purpose(mtm, Purpose::Page)
    }

    fn for_purpose(mtm: MainThreadMarker, purpose: Purpose) -> Retained<CentralPage> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            purpose: Cell::new(purpose),
            ..Ivars::default()
        });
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
        let name = NSString::from_str(crate::CHANGED);
        let changed = observe(mtm, &name, None, {
            let (read, body) = (read.clone(), Weak::from(&*body));
            move |_| {
                if body.load().is_some_and(|body| !out_of_view(&body)) {
                    read();
                }
            }
        });
        let me = Weak::from(self);
        let key = constant!(NSWindowDidBecomeKeyNotification);
        let returned = observe(mtm, key, None, move |_| {
            let me = me.load().filter(|me| me.ivars().signs_in.get());
            if let Some(me) = me.filter(|me| me.window().is_some_and(|window| window.isKeyWindow())) {
                me.read();
            }
        });
        let _ = self.ivars().changes.set([changed, returned]);
        watch_view(&body, read, None);
        form::page(mtm, &body)
    }

    fn window(&self) -> Option<Retained<NSWindow>> {
        self.ivars().body.get()?.window()
    }

    fn settings<R>(&self, read: impl FnOnce(&CentralSettings) -> R) -> Option<R> {
        self.ivars().shown.borrow().settings.as_ref().map(read)
    }

    fn sources<R>(&self, read: impl FnOnce(&CentralSources) -> R) -> Option<R> {
        self.ivars().shown.borrow().sources.as_ref().map(read)
    }

    fn read(&self) {
        let server = host().server_name();
        if host().is_away() || *self.ivars().server.borrow() != server {
            self.ivars().shown.take();
            self.ivars().turns.borrow_mut().begin_anew();
            self.ivars().server.replace(server);
            self.draw();
        }
        if host().is_away() || host().is_sought() {
            return;
        }
        if let Some(why) = host().refuses() {
            return self.fail(why);
        }
        self.read_part(Call::CentralSettings {}, |shown, settings| {
            shown.settings = Some(settings)
        });
        self.ask(Call::Operators {}, |shown, operators| shown.operators = Some(operators));
        self.read_part(Call::CentralSources {}, |shown, sources| shown.sources = Some(sources));
    }

    /// Reads with `call` what the user's changes begin from, again where one of them came between.
    fn read_part<T: DeserializeOwned + 'static>(&self, call: Call, put: fn(&mut Shown, T)) {
        let turn = self.ivars().turns.borrow().turn();
        let me = Weak::from(self);
        ask(call, move |answer: Result<T, Explained>| {
            let Some(me) = me.load() else { return };
            if me.ivars().turns.borrow_mut().holds(turn) {
                me.answered(answer, put);
            } else {
                me.read_missed();
            }
        });
    }

    fn read_missed(&self) {
        let again = self.ivars().turns.borrow_mut().reads_again();
        if again {
            self.read();
        }
    }

    /// Has the server take `edit` once it answered to those before.
    fn edit(&self, edit: Edit) {
        self.ivars().turns.borrow_mut().add(edit);
        self.go_on();
    }

    fn go_on(&self) {
        let next = {
            let shown = self.ivars().shown.borrow();
            let mut turns = self.ivars().turns.borrow_mut();
            turns.next(shown.settings.as_ref(), shown.sources.as_ref())
        };
        let Some((turn, call)) = next else {
            return self.read_missed();
        };
        let is_of_sources = matches!(
            call,
            Call::ChooseConnections { .. } | Call::ChooseFolders { .. } | Call::KeepTalk { .. }
        );
        if is_of_sources {
            self.ask_in(turn, (call, Call::CentralSources {}), |shown, sources| {
                shown.sources = sources
            });
        } else {
            self.ask_in(turn, (call, Call::CentralSettings {}), |shown, settings| {
                shown.settings = settings;
            });
        }
    }

    /// Asks `call` as the change of `turn`. After a failure nobody knows what the server has, so `read` asks for that
    /// before the next change, and without an answer nothing shows that one could begin from.
    fn ask_in<T: DeserializeOwned + 'static>(
        &self,
        turn: u64,
        (call, read): (Call, Call),
        put: fn(&mut Shown, Option<T>),
    ) {
        // Kept until all is through, as the user can close the page or its sheet right after a change.
        let me = self.retain();
        ask(call, move |answer: Result<T, Explained>| match answer {
            Ok(answer) => {
                if me.ivars().turns.borrow_mut().answered(turn) {
                    me.change(move |shown| {
                        put(shown, Some(answer));
                        shown.problem = None;
                    });
                    me.go_on();
                }
            }
            Err(why) => {
                if !me.ivars().turns.borrow_mut().failed(turn) {
                    return;
                }
                ask(read, move |answer: Result<T, Explained>| {
                    if me.ivars().turns.borrow_mut().answered(turn) {
                        put(&mut me.ivars().shown.borrow_mut(), answer.ok());
                        me.fail(why.0);
                        me.go_on();
                    }
                });
            }
        });
    }

    /// Asks `call` and shows its answer; without one the controls go back to what the server said last, below the reason.
    fn ask<T: DeserializeOwned + 'static>(&self, call: Call, put: fn(&mut Shown, T)) {
        let me = Weak::from(self);
        ask(call, move |answer: Result<T, Explained>| {
            if let Some(me) = me.load() {
                me.answered(answer, put);
            }
        });
    }

    fn answered<T: 'static>(&self, answer: Result<T, Explained>, put: fn(&mut Shown, T)) {
        match answer {
            Ok(answer) => self.change(move |shown| {
                put(shown, answer);
                shown.problem = None;
            }),
            Err(why) => self.fail(why.0),
        }
    }

    fn fail(&self, why: String) {
        self.ivars().shown.borrow_mut().problem = Some(why);
        self.draw();
    }

    /// Changes what is shown and draws it where it reads differently then. While more of the user's changes wait, the
    /// controls keep saying what the user wants, as far as they still stand for the same things.
    fn change(&self, change: impl FnOnce(&mut Shown)) {
        let before = self.ivars().shown.borrow().clone();
        change(&mut self.ivars().shown.borrow_mut());
        let looks_same = {
            let shown = self.ivars().shown.borrow();
            *shown == before || self.ivars().quiet.shows(&before, &shown)
        };
        let waits = !self.ivars().turns.borrow().is_settled() && self.ivars().shown.borrow().has_rows_of(&before);
        if waits {
            self.ivars().is_ahead.set(self.ivars().is_ahead.get() || !looks_same);
        } else if !looks_same || self.ivars().is_ahead.get() {
            self.draw();
        }
    }

    /// Takes who shall answer: at once on the page, with the last button in the sheet.
    fn pick(&self, operator: Option<Operator>) {
        match (operator, self.ivars().purpose.get()) {
            (Some(operator), Purpose::Page) => {
                self.ask(Call::ChooseOperator { operator }, |shown, operators| {
                    shown.operators = Some(operators);
                });
            }
            (Some(operator), Purpose::SetUp) => self.change(|shown| shown.pending = Some(operator)),
            (None, _) => self.draw(),
        }
    }

    /// The agent whose row `sender` is in, by id and name.
    fn agent_of(&self, sender: Option<&AnyObject>) -> Option<(String, String)> {
        let place = place_of(sender)?;
        let shown = self.ivars().shown.borrow();
        let agent = shown.operators.as_ref()?.agents.get(place)?;
        Some((agent.id.clone(), agent.name.clone()))
    }

    /// Opens the terminal in which the user signs the agent in; coming back to the page reads whether it went through.
    fn sign_in(&self, sender: Option<&AnyObject>) {
        let Some((agent, name)) = self.agent_of(sender) else {
            return;
        };
        let me = Weak::from(self);
        let asked = host().seat();
        ask(
            Call::SignInOperator { agent },
            move |answer: Result<SignInLine, Explained>| {
                // Nobody waits for the terminal any more once the page is gone.
                let Some(me) = me.load() else { return };
                match (answer, &asked) {
                    // The line is a command of the server that was asked and must run on no other.
                    (Ok(answer), Ok(server)) if host().seat() == asked => {
                        me.ivars().signs_in.set(true);
                        host().sign_in(&name, &answer.line, server.as_deref());
                    }
                    (Ok(_), _) => {
                        me.fail(t("Der Server hat inzwischen gewechselt. Melde dich noch einmal an.").to_owned())
                    }
                    (Err(why), _) => me.fail(why.0),
                }
            },
        );
    }

    fn sign_out(&self, sender: Option<&AnyObject>) {
        let (Some((agent, name)), Some(window)) = (self.agent_of(sender), self.window()) else {
            return;
        };
        let me = Weak::from(self);
        confirm_delete(
            &window,
            &tf("{} in der Zentrale abmelden?", &[&name]),
            t(
                "Antwortet die Zentrale mit diesem Abo, musst du danach ein anderes Modell wählen. Deine Threads bleiben angemeldet.",
            ),
            t("Abmelden"),
            move || {
                if let Some(me) = me.load() {
                    me.ask(Call::SignOutOperator { agent }, |shown, operators| {
                        shown.operators = Some(operators);
                    });
                }
            },
        );
    }

    /// Chooses who answers and closes the sheet once the server took it.
    fn finish(&self) {
        let picked = self.ivars().shown.borrow().offered().and_then(|offered| offered.picked);
        let Some(operator) = picked else { return };
        let me = Weak::from(self);
        ask(
            Call::ChooseOperator { operator },
            move |answer: Result<Operators, Explained>| {
                let Some(me) = me.load() else { return };
                match answer {
                    Ok(_) => {
                        me.close_sheet();
                        crate::changed();
                    }
                    Err(why) => me.fail(why.0),
                }
            },
        );
    }

    fn close_sheet(&self) {
        if let Some(sheet) = self.ivars().sheet.get() {
            sheet.close();
        }
    }

    fn add_folders(&self) {
        if host().server_name().is_some() {
            let Some(window) = self.window() else { return };
            let me = Weak::from(self);
            let picked = move |folder| {
                if let Some(me) = me.load() {
                    me.add(vec![folder]);
                }
            };
            return host().pick_folder(&window, Box::new(picked));
        }
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setAllowsMultipleSelection(true);
        panel.setPrompt(Some(&ns(t("Hinzufügen"))));
        panel.setMessage(Some(&ns(t(
            "Wähle Ordner, in denen die Zentrale lesen darf. Sie ändert dort nichts.",
        ))));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let picked = panel.URLs();
        let picked = picked.iter().filter_map(|url| url.path());
        self.add(picked.map(|path| PathBuf::from(path.to_string())).collect());
    }

    fn add(&self, picked: Vec<PathBuf>) {
        self.edit(Edit::AddFolders(picked));
    }

    /// Keeps the conversation for `days` in place of `now`, after a question where that deletes some of it.
    fn keep(&self, days: u32, now: u32) {
        if days >= now {
            return self.edit(Edit::Keep(days));
        }
        let Some(window) = self.window() else { return };
        // The menu shows what is kept until the user agreed.
        self.draw();
        let me = Weak::from(self);
        confirm_delete(
            &window,
            t("Älteren Verlauf löschen?"),
            t("Was älter ist als die neue Frist, wird sofort gelöscht. Das lässt sich nicht widerrufen."),
            t("Löschen"),
            move || {
                if let Some(me) = me.load() {
                    me.edit(Edit::Keep(days));
                }
            },
        );
    }

    fn clear(&self) {
        let Some(window) = self.window() else { return };
        let me = Weak::from(self);
        confirm_delete(
            &window,
            t("Den ganzen Verlauf der Zentrale löschen?"),
            t(
                "Das Gespräch wird mit allen Karten gelöscht. Notizen und Anweisungen bleiben, laufende Threads auch. Das lässt sich nicht widerrufen.",
            ),
            t("Verlauf löschen"),
            move || {
                crate::host::ask_talk(Call::ClearTalk {}, move |done| {
                    if let (Some(me), Err(why)) = (me.load(), done) {
                        me.fail(why.0);
                    }
                });
            },
        );
    }

    /// Fills the page with what it knows now; the control that had the keyboard keeps it.
    fn draw(&self) {
        let Some(body) = self.ivars().body.get() else { return };
        self.ivars().is_ahead.set(false);
        let mtm = self.mtm();
        let views = {
            let shown = self.ivars().shown.borrow();
            views::of(mtm, self, &shown, self.ivars().purpose.get())
        };
        crate::focus::keeping(body, || {
            for old in body.subviews().iter() {
                old.removeFromSuperview();
            }
            let stack = form::stack(mtm, &views);
            ide_ui_common::scale::follow(&stack);
            body.addSubview(&stack);
            pin_edges(&stack, body);
        });
        if let Some(sheet) = self.ivars().sheet.get() {
            let shown = self.ivars().shown.borrow();
            sheet.may_finish(shown.offered().is_some_and(|offered| offered.picked.is_some()));
        }
    }
}
