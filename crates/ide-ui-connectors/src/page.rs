//! The page itself: a head that stays, with the server, the topic and the search, and below it the list of services or
//! one connection, drawn anew when what a server says of it changed.

mod detail;
mod list;
mod model_sheet;
mod models;
mod root;
mod sheet;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use ide_connectors::wire::{Call, Connected, List, Listed, ServerModel};
use ide_core::explain::Explained;
use ide_ui_common::alert::{self, Alert, Role};
use ide_ui_common::build::place_of;
use ide_ui_common::util::{guarded, pin_edges};
use ide_ui_settings::form;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSTextField, NSView, NSWindow};
use objc2_foundation::{NSObjectNSDelayedPerforming, NSObjectProtocol};
use splat_i18n::{t, tf};

use crate::found::Found;
use crate::host::{Answer, Server, host};
use crate::models::Check;
use crate::words::{self, Choice};
use list::Head;
use model_sheet::ModelSheet;
pub(crate) use sheet::ConnectSheet;
use sheet::Subject;

/// How often the page reads the server while it shows, as agents use the services meanwhile.
const AGAIN: Duration = Duration::from_secs(10);

/// What the page shows.
#[derive(Default)]
struct Shown {
    servers: Vec<Server>,
    /// The key of the server whose connectors show; none for this Mac's.
    server: Option<String>,
    list: Option<List>,
    found: Vec<Found>,
    /// Whether `found` is what is set up, not just nothing yet.
    has_searched: bool,
    /// The connection whose own view shows.
    looked: Option<Connected>,
    all_uses: bool,
    problem: Option<String>,
    /// The models the server asks by itself, once it answered.
    models: Option<Vec<ServerModel>>,
    /// Why the models could not be read.
    models_problem: Option<String>,
    /// What the user had checked, by the model's id.
    checks: BTreeMap<String, Check>,
}

#[derive(Default)]
pub struct Ivars {
    shown: RefCell<Shown>,
    head: OnceCell<Head>,
    body: OnceCell<Retained<NSView>>,
    sheet: RefCell<Option<Retained<ConnectSheet>>>,
    model_sheet: RefCell<Option<Retained<ModelSheet>>>,
    /// Whether the page asks again after a while.
    asks_again: Cell<bool>,
    /// The heading of the models, while the list shows them.
    models_heading: RefCell<Option<Retained<NSView>>>,
    /// Whether the page is to show the models as soon as all above them is there.
    seeks_models: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ConnectorsPage` does not implement Drop.
    /// The page's controls, which answer their own actions; the settings window keeps it while it is open.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEConnectorsPage"]
    #[ivars = Ivars]
    pub struct ConnectorsPage;

    unsafe impl NSObjectProtocol for ConnectorsPage {}

    impl ConnectorsPage {
        #[unsafe(method(ideConnectorsServer:))]
        fn server_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.turn_to(form::chosen(sender).unwrap_or(0)));
        }

        #[unsafe(method(ideConnectorsQuery:))]
        fn query_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.draw());
        }

        #[unsafe(method(ideConnectorsAgainSoon))]
        fn again_action(&self) {
            guarded((), || {
                self.ivars().asks_again.set(false);
                if self.is_visible() {
                    self.read();
                }
            });
        }

        #[unsafe(method(ideConnectorsLook:))]
        fn look_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(listed) = self.listed(sender) {
                    self.look(&listed.id);
                }
            });
        }

        #[unsafe(method(ideConnectorsBack:))]
        fn back_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.go_back());
        }

        #[unsafe(method(ideConnectorsSignIn:))]
        fn sign_in_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let looked = self.with(|shown| shown.looked.as_ref().map(|looked| looked.listed.clone()));
                if let Some(listed) = looked.or_else(|| self.listed(sender)) {
                    self.open_sheet(Subject::Again(listed));
                }
            });
        }

        #[unsafe(method(ideConnectorsLift:))]
        fn lift_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(id) = self.looked_id().or_else(|| self.listed(sender).map(|listed| listed.id)) {
                    self.do_and_look(Call::LiftPause { id: id.clone() }, id);
                }
            });
        }

        #[unsafe(method(ideConnectorsConnect:))]
        fn connect_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let offered = place_of(sender)
                    .and_then(|place| self.with(|shown| shown.list.as_ref()?.offered.get(place).cloned()));
                if let Some(offered) = offered {
                    self.open_sheet(Subject::Offered(offered));
                }
            });
        }

        #[unsafe(method(ideConnectorsAdopt:))]
        fn adopt_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let found = place_of(sender).and_then(|place| self.with(|shown| shown.found.get(place).cloned()));
                if let Some(found) = found {
                    self.open_sheet(Subject::Found(found));
                }
            });
        }

        #[unsafe(method(ideConnectorsWeb:))]
        fn web_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_sheet(Subject::Web));
        }

        #[unsafe(method(ideConnectorsMail:))]
        fn mail_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_sheet(Subject::Mail));
        }

        #[unsafe(method(ideConnectorsFeed:))]
        fn feed_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_sheet(Subject::Feed));
        }

        #[unsafe(method(ideConnectorsDatabase:))]
        fn database_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_sheet(Subject::Database));
        }

        #[unsafe(method(ideConnectorsOwn:))]
        fn own_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_sheet(Subject::Own));
        }

        #[unsafe(method(ideConnectorsName:))]
        fn name_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let field = sender.and_then(|sender| sender.downcast_ref::<NSTextField>());
                let name = field.map(|field| field.stringValue().to_string().trim().to_owned());
                if let Some(name) = name {
                    self.change(|looked| {
                        let is_new = !name.is_empty() && name != looked.listed.name;
                        is_new.then(|| looked.listed.name = name)
                    });
                }
            });
        }

        #[unsafe(method(ideConnectorsReach:))]
        fn reach_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let all = form::chosen(sender) == Some(0);
                let projects = self.projects();
                self.change(|looked| {
                    looked.listed.projects = (!all).then_some(projects);
                    Some(())
                });
            });
        }

        #[unsafe(method(ideConnectorsProject:))]
        fn project_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let project = place_of(sender).and_then(|place| self.projects().get(place).cloned());
                let on = form::is_on(sender);
                self.change(|looked| {
                    let (project, projects) = (project?, looked.listed.projects.as_mut()?);
                    projects.retain(|one| *one != project);
                    if on {
                        projects.push(project);
                    }
                    Some(())
                });
            });
        }

        #[unsafe(method(ideConnectorsSetting:))]
        fn setting_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let (place, chosen) = (place_of(sender), form::chosen(sender));
                self.change(|looked| {
                    let action = looked.actions.get_mut(place?)?;
                    let choice = *Choice::of(action).get(chosen?)?;
                    action.setting = choice.setting(action);
                    Some(())
                });
            });
        }

        #[unsafe(method(ideConnectorsForget:))]
        fn forget_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(id) = self.looked_id() {
                    self.do_and_look(Call::Forget { id: id.clone() }, id);
                }
            });
        }

        #[unsafe(method(ideConnectorsTakeFrom:))]
        fn take_from_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let place = place_of(sender);
                let permit = place.and_then(|place| self.with(|shown| shown.looked.as_ref()?.permits.get(place).cloned()));
                let taken = permit.and_then(|permit| Some((permit.server?.id, permit.action)));
                if let (Some((server, action)), Some(id)) = (taken, self.looked_id()) {
                    let call = Call::TakeFrom { id: id.clone(), server, action };
                    self.do_and_look(call, id);
                }
            });
        }

        #[unsafe(method(ideConnectorsAllUses:))]
        fn all_uses_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.ivars().shown.borrow_mut().all_uses = true;
                self.draw();
            });
        }

        #[unsafe(method(ideConnectorsDisconnect:))]
        fn disconnect_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask_to_disconnect());
        }

        #[unsafe(method(ideConnectorsModelAdd:))]
        fn model_add_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_model(None));
        }

        #[unsafe(method(ideConnectorsModelEdit:))]
        fn model_edit_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(model) = self.model(sender) {
                    self.open_model(Some(model));
                }
            });
        }

        #[unsafe(method(ideConnectorsModelCheck:))]
        fn model_check_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(model) = self.model(sender) {
                    self.check_model(model.id);
                }
            });
        }

        #[unsafe(method(ideConnectorsModelRemove:))]
        fn model_remove_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(model) = self.model(sender) {
                    self.ask_to_remove_model(model);
                }
            });
        }
    }
);

impl ConnectorsPage {
    pub fn new(mtm: MainThreadMarker) -> Retained<ConnectorsPage> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The page's content for a page of the settings, which it is as wide as.
    pub fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        self.ivars().shown.borrow_mut().servers = host().servers();
        let head = Head::new(self);
        let body = ide_ui_common::util::flipped(mtm);
        ide_ui_common::build::fixed_width(&body, form::WIDTH);
        let content = root::root(self, &head.row, &body);
        let _ = self.ivars().head.set(head);
        let _ = self.ivars().body.set(body);
        self.draw();
        form::page(mtm, &content)
    }

    fn with<R>(&self, read: impl FnOnce(&Shown) -> R) -> R {
        read(&self.ivars().shown.borrow())
    }

    fn window(&self) -> Option<Retained<NSWindow>> {
        self.ivars().body.get()?.window()
    }

    fn is_visible(&self) -> bool {
        let shows = |body: &Retained<NSView>| !body.isHiddenOrHasHiddenAncestor();
        self.ivars().body.get().is_some_and(shows) && self.window().is_some_and(|window| window.isVisible())
    }

    /// Reads everything when the page comes into view.
    fn appeared(&self) {
        let servers = host().servers();
        let is_new = self.with(|shown| shown.servers != servers);
        if is_new {
            let mut shown = self.ivars().shown.borrow_mut();
            let is_there = servers.iter().any(|server| server.key == shown.server);
            shown.servers = servers;
            if !is_there {
                (shown.server, shown.list, shown.looked) = (None, None, None);
                shown.forget_models();
            }
            drop(shown);
            if let Some(head) = self.ivars().head.get() {
                self.with(|shown| head.offer(&shown.servers, shown.server.as_deref()));
            }
        }
        self.read();
        self.find();
    }

    fn find(&self) {
        let me = Weak::from(self);
        host().find(Box::new(move |found| {
            let Some(me) = me.load() else { return };
            let is_new = me.with(|shown| shown.found != found);
            me.ivars().shown.borrow_mut().has_searched = true;
            if is_new {
                me.ivars().shown.borrow_mut().found = found;
                me.draw();
            } else {
                me.reach_models();
            }
        }));
    }

    /// Shows the connectors of the server with `key`, none for this Mac's.
    pub fn show_server(&self, key: Option<&str>) {
        let place = self.with(|shown| shown.servers.iter().position(|server| server.key.as_deref() == key));
        if let Some(place) = place {
            self.turn_to(place);
            if let Some(head) = self.ivars().head.get() {
                self.with(|shown| head.offer(&shown.servers, shown.server.as_deref()));
            }
        }
    }

    /// Shows the models of the server with `key`, none for this Mac's, which stand below the whole list.
    pub fn show_models_of(&self, key: Option<&str>) {
        self.show_server(key);
        if let Some(head) = self.ivars().head.get() {
            head.show_all();
        }
        self.ivars().shown.borrow_mut().looked = None;
        self.ivars().seeks_models.set(true);
        self.draw();
    }

    fn turn_to(&self, place: usize) {
        let mut shown = self.ivars().shown.borrow_mut();
        let Some(server) = shown.servers.get(place).map(|server| server.key.clone()) else {
            return;
        };
        if server == shown.server {
            return;
        }
        shown.server = server;
        (shown.list, shown.looked, shown.problem) = (None, None, None);
        shown.forget_models();
        drop(shown);
        self.draw();
        self.read();
    }

    /// Asks the server that shows; an answer that comes after the user turned to another is dropped.
    fn ask(&self, call: Call, then: impl FnOnce(&ConnectorsPage, Result<Answer, Explained>) + 'static) {
        let server = self.with(|shown| shown.server.clone());
        let (me, asked) = (Weak::from(self), server.clone());
        let then = move |answer| {
            if let Some(me) = me.load().filter(|me| me.with(|shown| shown.server == asked)) {
                then(&me, answer);
            }
        };
        host().ask(server.as_deref(), call, Box::new(then));
    }

    fn read(&self) {
        self.read_again_soon();
        let server = self.with(|shown| shown.server.clone());
        if let Some(why) = host().refuses(server.as_deref()) {
            return self.failed(why);
        }
        self.ask(Call::List {}, |me, answer| match answer {
            Ok(answer) => me.heard(answer),
            Err(why) => me.failed(why.0),
        });
        self.read_models();
        if let Some(id) = self.looked_id() {
            self.look_on(id);
        }
    }

    fn read_again_soon(&self) {
        if self.ivars().asks_again.replace(true) {
            return;
        }
        let object: &NSObject = self;
        let wait = AGAIN.as_secs_f64();
        // SAFETY: A selector without arguments that this class answers; the run loop retains the object until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideConnectorsAgainSoon), None, wait) };
    }

    fn failed(&self, why: String) {
        let is_new = self.with(|shown| shown.problem.as_ref() != Some(&why));
        if is_new {
            self.ivars().shown.borrow_mut().problem = Some(why);
            self.draw();
        }
    }

    /// Shows what the server answered; the same again leaves the rows and an open menu as they are.
    fn heard(&self, answer: Answer) {
        let mut shown = self.ivars().shown.borrow_mut();
        let mut is_new = shown.problem.take().is_some();
        match answer {
            Answer::List(list) => {
                is_new |= shown.list.as_ref() != Some(&list);
                shown.list = Some(list);
            }
            Answer::Connected(looked) => {
                is_new |= shown.looked.as_ref() != Some(&*looked);
                shown.looked = Some(*looked);
            }
            Answer::Step(_) | Answer::Models(_) => {}
        }
        drop(shown);
        if is_new {
            self.draw();
        }
    }

    /// Fills the page with what it knows now.
    fn draw(&self) {
        let (Some(head), Some(body)) = (self.ivars().head.get(), self.ivars().body.get()) else {
            return;
        };
        let mtm = self.mtm();
        let views = {
            let shown = self.ivars().shown.borrow();
            head.row.setHidden(shown.looked.is_some());
            match &shown.looked {
                Some(looked) => self.detail(&shown, looked),
                None => self.list(&shown, &head.query()),
            }
        };
        let had_focus = self.has_focus(body);
        for old in body.subviews().iter() {
            old.removeFromSuperview();
        }
        let stack = form::stack(mtm, &views);
        ide_ui_common::scale::follow(&stack);
        body.addSubview(&stack);
        pin_edges(&stack, body);
        self.relink(body, had_focus);
        self.reach_models();
    }

    fn has_focus(&self, body: &NSView) -> bool {
        let focused = self.window().and_then(|window| window.firstResponder());
        focused
            .and_then(|focused| focused.downcast::<NSView>().ok())
            .is_some_and(|focused| focused.isDescendantOf(body))
    }

    /// Links what was drawn into the order Tab follows, which AppKit makes only as the window opens, and gives the focus
    /// back to a keyboard user whose control is gone.
    fn relink(&self, body: &NSView, had_focus: bool) {
        let Some(window) = self.window() else { return };
        // The order goes by where the views are.
        body.layoutSubtreeIfNeeded();
        window.recalculateKeyViewLoop();
        if had_focus {
            // SAFETY: The loop was made from the views that are in the window now.
            let first = unsafe { body.nextValidKeyView() };
            window.makeFirstResponder(first.as_deref().map(|first| &**first));
        }
    }

    fn listed(&self, sender: Option<&AnyObject>) -> Option<Listed> {
        let place = place_of(sender)?;
        self.with(|shown| shown.list.as_ref()?.connections.get(place).cloned())
    }

    fn looked_id(&self) -> Option<String> {
        self.with(|shown| shown.looked.as_ref().map(|looked| looked.listed.id.clone()))
    }

    /// Opens the view of the connection `id`.
    fn look(&self, id: &str) {
        self.ivars().shown.borrow_mut().all_uses = false;
        self.ask(Call::Look { id: id.to_owned() }, |me, answer| match answer {
            Ok(answer) => me.heard(answer),
            Err(why) => me.said_no(&why.0),
        });
    }

    fn go_back(&self) {
        self.ivars().shown.borrow_mut().looked = None;
        self.draw();
        self.read();
    }

    /// The projects a connection can be for: those of the server and those it is for already.
    fn projects(&self) -> Vec<PathBuf> {
        self.with(|shown| {
            let mut projects = host().projects(shown.server.as_deref());
            let own = shown.looked.iter().filter_map(|looked| looked.listed.projects.as_ref());
            projects.extend(own.flatten().cloned());
            projects.sort_by_key(|project| (words::project_name(project).to_lowercase(), project.clone()));
            projects.dedup();
            projects
        })
    }

    /// Has the server take over what `change` does to the shown connection, unless it does nothing.
    fn change(&self, change: impl FnOnce(&mut Connected) -> Option<()>) {
        let Some(mut looked) = self.with(|shown| shown.looked.clone()) else {
            return;
        };
        if change(&mut looked).is_none() {
            return;
        }
        let id = looked.listed.id;
        let settings = looked.actions.into_iter().map(|action| (action.name, action.setting));
        let call = Call::Change {
            id: id.clone(),
            name: looked.listed.name,
            projects: looked.listed.projects,
            settings: settings.collect(),
        };
        self.do_and_look(call, id);
    }

    /// Has the server do `call` and shows the connection `id` as it is then, also where it said no.
    fn do_and_look(&self, call: Call, id: String) {
        self.ask(call, move |me, answer| {
            match answer {
                Ok(answer) => me.heard(answer),
                Err(why) => {
                    me.said_no(&why.0);
                    // What the control shows did not come to be.
                    me.draw();
                }
            }
            me.look_on(id);
        });
    }

    /// Reads the shown connection `id` again.
    fn look_on(&self, id: String) {
        self.ask(Call::Look { id }, |me, answer| match answer {
            // The user may have gone back or on to another meanwhile.
            Ok(Answer::Connected(looked)) if me.looked_id().as_deref() == Some(&looked.listed.id) => {
                me.heard(Answer::Connected(looked));
            }
            Ok(_) => {}
            Err(why) => me.failed(why.0),
        });
    }

    fn said_no(&self, why: &str) {
        let Some(window) = self.window() else { return };
        Alert::new(self.mtm(), t("Das hat der Server nicht ausgeführt"))
            .warning()
            .informative(why)
            .button(t("Schließen"), Role::Plain)
            .sheet(&window, |_| {});
    }

    fn ask_to_disconnect(&self) {
        let looked = self.with(|shown| shown.looked.as_ref().map(|looked| looked.listed.clone()));
        let (Some(listed), Some(window)) = (looked, self.window()) else {
            return;
        };
        let me = Weak::from(self);
        alert::confirm_delete(
            &window,
            &tf("„{}“ trennen?", &[&listed.name]),
            t(
                "Agenten können den Dienst danach nicht mehr nutzen. Anmeldung, Freigaben und Liste der Aufrufe werden gelöscht.",
            ),
            t("Dienst trennen"),
            move || {
                let Some(me) = me.load() else { return };
                me.ask(Call::Disconnect { id: listed.id }, |me, answer| match answer {
                    Ok(answer) => {
                        me.go_back();
                        me.heard(answer);
                    }
                    Err(why) => me.said_no(&why.0),
                });
            },
        );
    }

    fn open_sheet(&self, subject: Subject) {
        let Some(window) = self.window().filter(|window| window.attachedSheet().is_none()) else {
            return;
        };
        let server = self.with(|shown| shown.server.clone());
        let name = server.clone().unwrap_or_else(|| t("Dieser Mac").to_owned());
        let projects = host().projects(server.as_deref());
        let sheet = ConnectSheet::new(self, server, &name, subject, projects);
        sheet.begin(&window);
        *self.ivars().sheet.borrow_mut() = Some(sheet);
    }

    /// The sheet is through; `id` is what it connected.
    fn sheet_ended(&self, id: Option<&str>) {
        self.ivars().sheet.borrow_mut().take();
        self.read();
        self.find();
        if let Some(id) = id {
            self.look(id);
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
