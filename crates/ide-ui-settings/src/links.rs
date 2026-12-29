//! The part of the Server page about servers that are connected with each other (E634, E635, E650): a box for each two
//! with what either may do at the other, how they stand and what they showed last, and the way to connect more.

mod central;
mod connect;
mod moving;
mod pair;
mod root;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;

use ide_core::explain::Explained;
use ide_peering::wire::{Right, ServerGrant};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::build;
use ide_ui_common::util::{guarded, ns, pin_edges};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{NSAlertSecondButtonReturn, NSButton, NSControl, NSView, NSWindow};
use objc2_foundation::{NSObjectNSDelayedPerforming, NSObjectProtocol};
use splat_i18n::{t, tf};

use self::connect::ConnectSheet;
use self::moving::MovingSheet;
use crate::form;
use crate::host::LinksHost;
use crate::model::links::{self, Pair, Place, Untold};
use crate::model::moving::Deed;
use crate::model::named;

/// How often the page asks the servers again while it shows, in seconds.
const AGAIN: f64 = 10.0;

/// What a control of a pair's box changes; the pair by its id.
#[derive(Debug, Clone, PartialEq)]
enum Act {
    Right(Asked, Right),
    Project(Asked, Right, String),
    Part((String, String)),
    Central(Deed),
}

/// The server of a pair that a direction leads to, which decides about it.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    pair: (String, String),
    side: usize,
}

/// A change of what `server` may do at the place `key`, on its way there.
struct Change {
    key: Option<String>,
    server: String,
    allowed: Vec<ServerGrant>,
}

#[derive(Default)]
struct Shown {
    /// None until the servers answered.
    places: Option<Vec<Place>>,
    problem: Option<String>,
    /// The rights the user switched on without having chosen a project yet.
    opened: Vec<(Asked, Right)>,
}

pub(crate) struct Ivars {
    body: OnceCell<Retained<NSView>>,
    connect: OnceCell<Retained<NSButton>>,
    shown: RefCell<Shown>,
    /// What each control does, at the place its tag names.
    controls: RefCell<Vec<(Act, Retained<NSControl>)>>,
    /// Sent one after the other, as the last one has to win.
    changes: RefCell<VecDeque<Change>>,
    sends: Cell<bool>,
    /// Counts what the user did, as an answer from before that is old.
    acted: Cell<u64>,
    reads: Cell<bool>,
    asks_again: Cell<bool>,
    sheet: RefCell<Option<Retained<ConnectSheet>>>,
    moving: RefCell<Option<Retained<MovingSheet>>>,
    #[cfg(feature = "selftest")]
    stand_in: OnceCell<Box<dyn LinksHost>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `LinksSection` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerLinksSection"]
    #[ivars = Ivars]
    pub(crate) struct LinksSection;

    unsafe impl NSObjectProtocol for LinksSection {}

    impl LinksSection {
        #[unsafe(method(ideLinksSwitch:))]
        fn switch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(act) = self.act_of(sender) {
                    self.turn(act, form::is_on(sender));
                }
            });
        }

        #[unsafe(method(ideLinksPart:))]
        fn part_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(Act::Part(pair)) = self.act_of(sender) {
                    self.ask_to_part(&pair);
                }
            });
        }

        #[unsafe(method(ideLinksCentral:))]
        fn central_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(Act::Central(deed)) = self.act_of(sender) {
                    self.decide(deed);
                }
            });
        }

        #[unsafe(method(ideLinksConnect:))]
        fn connect_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_sheet());
        }

        #[unsafe(method(ideLinksAgainSoon))]
        fn again_action(&self) {
            guarded((), || {
                self.ivars().asks_again.set(false);
                if self.is_visible() {
                    self.read();
                }
            });
        }
    }
);

impl LinksSection {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<LinksSection> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            body: OnceCell::new(),
            connect: OnceCell::new(),
            shown: RefCell::default(),
            controls: RefCell::default(),
            changes: RefCell::default(),
            sends: Cell::new(false),
            acted: Cell::new(0),
            reads: Cell::new(false),
            asks_again: Cell::new(false),
            sheet: RefCell::new(None),
            moving: RefCell::new(None),
            #[cfg(feature = "selftest")]
            stand_in: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The section's heading, boxes and button, for the page's column.
    pub(crate) fn sections(&self) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let body = root::root(self);
        let connect = build::button(mtm, t("Server verbinden …"), self, sel!(ideLinksConnect:));
        let mut sections = form::section(
            mtm,
            t("Verbundene Server"),
            t(
                "Server, die einander über Tailscale direkt erreichen, auch ohne geöffnete App. Jeder entscheidet selbst, was der andere darf.",
            ),
        );
        sections.push(body.clone());
        sections.push(form::trailing(mtm, &connect));
        let _ = self.ivars().body.set(body);
        let _ = self.ivars().connect.set(connect);
        self.draw();
        sections
    }

    fn with_host<R>(&self, ask: impl FnOnce(&dyn LinksHost) -> R) -> R {
        #[cfg(feature = "selftest")]
        if let Some(stand_in) = self.ivars().stand_in.get() {
            return ask(&**stand_in);
        }
        ask(crate::host::host())
    }

    fn window(&self) -> Option<Retained<NSWindow>> {
        self.ivars().body.get()?.window()
    }

    fn is_visible(&self) -> bool {
        let shows = |body: &Retained<NSView>| !body.isHiddenOrHasHiddenAncestor();
        self.ivars().body.get().is_some_and(shows) && self.window().is_some_and(|window| window.isVisible())
    }

    /// Asks every server, and again after a while as long as the page shows.
    fn read(&self) {
        let ivars = self.ivars();
        if ivars.reads.replace(true) {
            return;
        }
        let acted = ivars.acted.get();
        let me = Weak::from(self);
        let then = move |places| {
            let Some(me) = me.load() else { return };
            me.ivars().reads.set(false);
            if me.ivars().acted.get() == acted && !me.ivars().sends.get() {
                me.take(places);
            }
            me.read_again_soon();
        };
        self.with_host(|host| host.read_links(Box::new(then)));
    }

    fn read_again_soon(&self) {
        if self.ivars().asks_again.replace(true) {
            return;
        }
        let object: &NSObject = self;
        // SAFETY: A selector without arguments that this class answers; the run loop retains the object until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideLinksAgainSoon), None, AGAIN) };
    }

    /// Shows what the servers answered; the same again leaves the controls as they are.
    fn take(&self, places: Vec<Place>) {
        let is_new = self.ivars().shown.borrow().places.as_ref() != Some(&places);
        if is_new {
            self.ivars().shown.borrow_mut().places = Some(places);
            self.draw();
        }
    }

    fn fail(&self, why: Option<String>) {
        if let Some(why) = &why {
            ide_ui_common::panel::announce(self.mtm(), why);
        }
        self.ivars().shown.borrow_mut().problem = why;
        self.draw();
    }

    fn act_of(&self, sender: Option<&AnyObject>) -> Option<Act> {
        let place = build::place_of(sender)?;
        self.ivars().controls.borrow().get(place).map(|(act, _)| act.clone())
    }

    /// The control `control` does `act` from now on.
    fn hold(&self, act: Act, control: &NSControl) {
        let mut controls = self.ivars().controls.borrow_mut();
        control.setTag(isize::try_from(controls.len()).unwrap_or(-1));
        controls.push((act, control.retain()));
    }

    fn pair(&self, id: &(String, String)) -> Option<Pair> {
        let shown = self.ivars().shown.borrow();
        links::pairs(shown.places.as_ref()?)
            .into_iter()
            .find(|pair| pair.id() == *id)
    }

    fn turn(&self, act: Act, on: bool) {
        let (asked, right, project) = match act {
            Act::Right(asked, right) => (asked, right, None),
            Act::Project(asked, right, project) => (asked, right, Some(project)),
            Act::Part(_) | Act::Central(_) => return,
        };
        let Some(pair) = self.pair(&asked.pair) else { return };
        let side = &pair.sides[asked.side];
        let opened = (asked, right);
        let allowed = {
            let opens = &mut self.ivars().shown.borrow_mut().opened;
            opens.retain(|open| *open != opened);
            match &project {
                Some(project) => {
                    // The right stays open with its last project gone, so another one can be chosen.
                    opens.push(opened.clone());
                    Some(side.with(project, &opened.1, on))
                }
                None if on => {
                    opens.push(opened.clone());
                    None
                }
                None => Some(side.without(&opened.1)),
            }
        };
        let Some((allowed, Some(key))) = allowed.map(|allowed| (allowed, side.place.clone())) else {
            return self.draw();
        };
        self.change(Change {
            key,
            server: pair.sides[1 - opened.0.side].id.clone(),
            allowed,
        });
    }

    /// Shows `change` at once and has it sent.
    fn change(&self, change: Change) {
        let ivars = self.ivars();
        ivars.acted.set(ivars.acted.get() + 1);
        {
            let mut shown = ivars.shown.borrow_mut();
            shown.problem = None;
            let mut places = shown.places.iter_mut().flatten();
            let told = places
                .find(|place| place.key == change.key)
                .and_then(|place| place.told.as_mut().ok());
            let known = told.and_then(|told| told.known.iter_mut().find(|known| known.server == change.server));
            if let Some(known) = known {
                known.allowed.clone_from(&change.allowed);
            }
        }
        ivars.changes.borrow_mut().push_back(change);
        self.draw();
        self.send();
    }

    fn send(&self) {
        let ivars = self.ivars();
        if ivars.sends.get() {
            return;
        }
        let Some(change) = ivars.changes.borrow_mut().pop_front() else {
            return self.read();
        };
        ivars.sends.set(true);
        let me = Weak::from(self);
        let then = move |sent: Result<(), Explained>| {
            let Some(me) = me.load() else { return };
            me.ivars().sends.set(false);
            if let Err(Explained(why)) = sent {
                me.fail(Some(why));
            }
            me.send();
        };
        self.with_host(|host| host.allow_server(change.key.as_deref(), &change.server, change.allowed, Box::new(then)));
    }

    fn ask_to_part(&self, id: &(String, String)) {
        let (Some(pair), Some(window)) = (self.pair(id), self.window()) else {
            return;
        };
        let [one, other] = &pair.sides;
        let alert = Alert::new(self.mtm(), &named::part_question(&one.named(), &other.named()))
            .warning()
            .informative(t(
                "Beide sehen ab sofort nichts mehr voneinander und nutzen nichts mehr beim anderen. Was einer für den anderen gerade tut, hält an und wartet auf dich. Um sie wieder zu verbinden, legst du die Rechte neu fest.",
            ))
            .button(t("Abbrechen"), Role::CancelOnReturn)
            .button(t("Server trennen"), Role::Destructive);
        let me = Weak::from(self);
        alert.sheet(&window, move |response| {
            if response == NSAlertSecondButtonReturn
                && let Some(me) = me.load()
            {
                me.part(&pair);
            }
        });
    }

    fn part(&self, pair: &Pair) {
        let ivars = self.ivars();
        ivars.acted.set(ivars.acted.get() + 1);
        let [one, other] = &pair.sides;
        let ends = [(one, other), (other, one)]
            .into_iter()
            .filter(|(side, _)| side.is_ours());
        let ends = ends
            .filter_map(|(side, other)| Some((side.place.clone()?, other.id.clone())))
            .collect();
        let me = Weak::from(self);
        let then = move |parted: Result<(), Explained>| {
            if let Some(me) = me.load() {
                me.fail(parted.err().map(|Explained(why)| why));
                me.read();
            }
        };
        self.with_host(|host| host.part_servers(ends, Box::new(then)));
    }

    fn open_sheet(&self) {
        let Some(window) = self.window().filter(|window| window.attachedSheet().is_none()) else {
            return;
        };
        let places = self.ivars().shown.borrow().places.clone().unwrap_or_default();
        if let Some(sheet) = ConnectSheet::new(self, places) {
            sheet.begin(&window);
            *self.ivars().sheet.borrow_mut() = Some(sheet);
        }
    }

    /// The sheet closed; `connected` where it connected two servers.
    fn sheet_ended(&self, connected: bool) {
        self.ivars().sheet.borrow_mut().take();
        if connected {
            self.ivars().acted.set(self.ivars().acted.get() + 1);
            self.fail(None);
            self.read();
        }
    }

    fn draw(&self) {
        let ivars = self.ivars();
        let Some(body) = ivars.body.get() else { return };
        let mtm = self.mtm();
        let focused = self.focused();
        ivars.controls.borrow_mut().clear();
        for view in &body.subviews() {
            view.removeFromSuperview();
        }
        let shown = ivars.shown.borrow();
        let mut views = Vec::new();
        if let Some(why) = &shown.problem {
            let problem = form::problem(mtm);
            problem.setStringValue(&ns(why));
            problem.setHidden(false);
            views.push(problem.into_super().into_super());
        }
        let can_connect = match &shown.places {
            None => {
                views.push(form::note(mtm, t("Lädt …")));
                false
            }
            Some(places) => {
                views.extend(self.told(places, &shown.opened));
                links::first_partners(&links::ready(places)).is_some()
            }
        };
        let stack = form::stack(mtm, &views);
        ide_ui_common::scale::follow(&stack);
        body.addSubview(&stack);
        pin_edges(&stack, body);
        if let Some(connect) = ivars.connect.get() {
            connect.setEnabled(can_connect);
        }
        drop(shown);
        self.focus(focused);
    }

    /// The boxes of the pairs, and what stands in the way of the other servers.
    fn told(&self, places: &[Place], opened: &[(Asked, Right)]) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let pairs = links::pairs(places);
        let mut views: Vec<_> = pairs.iter().flat_map(|pair| self.pair_views(pair, opened)).collect();
        if pairs.is_empty() {
            let words = if places.len() < 2 {
                t("Füge zuerst einen weiteren Server hinzu, um ihn mit diesem Mac zu verbinden.")
            } else {
                t("Noch keine Server verbunden.")
            };
            views.push(form::note(mtm, words));
        }
        views.extend(self.central_views(places));
        for place in places {
            let words = match &place.told {
                Ok(_) => continue,
                Err(Untold::TooOld) => place.named().say(
                    t("Der Server auf diesem Mac ist zu alt, um sich mit anderen Servern zu verbinden. Aktualisiere ihn."),
                    |name| {
                        tf(
                            "{} ist zu alt, um sich mit anderen Servern zu verbinden. Aktualisiere den Server.",
                            &[name],
                        )
                    },
                ),
                Err(Untold::Because(why)) => format!("{}: {why}", place.name),
            };
            views.push(form::note(mtm, &words));
        }
        views
    }

    fn focused(&self) -> Option<Act> {
        let focused = self.window()?.firstResponder()?;
        let controls = self.ivars().controls.borrow();
        let is_it = |control: &NSControl| std::ptr::addr_eq(Retained::as_ptr(&focused), std::ptr::from_ref(control));
        let found = controls.iter().find(|(_, control)| is_it(control));
        found.map(|(act, _)| act.clone())
    }

    fn focus(&self, act: Option<Act>) {
        let (Some(body), Some(window)) = (self.ivars().body.get(), self.window()) else {
            return;
        };
        // AppKit makes the order Tab follows only as the window opens, by where the views are.
        body.layoutSubtreeIfNeeded();
        window.recalculateKeyViewLoop();
        let Some(act) = act else { return };
        let controls = self.ivars().controls.borrow();
        let found = (controls.iter())
            .find(|(of, _)| *of == act)
            .map(|(_, control)| control.clone());
        drop(controls);
        if let Some(control) = found {
            window.makeFirstResponder(Some(&control));
        }
    }
}
