//! The window in which the user chooses the chats the central workspace may read, and sees what was asked. It belongs
//! to this program, so neither the server nor an agent changes the choice.

mod cells;
mod layout;
mod menu;
pub mod model;

use std::cell::{OnceCell, RefCell};
use std::sync::Arc;

use ide_core::explain::Explain;
use ide_core::main_thread::{main_soon, marker};
use ide_mac_sources::choice::{Choice, Reach};
use ide_mac_sources::desk::Desk;
use ide_mac_sources::log::Entry;
use ide_mac_sources::wire::{Chat, MessageApp, Refused};
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::build::place_of;
use ide_ui_common::util::{guarded, ns, spawn};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSButton, NSControlStateValueOn, NSControlTextEditingDelegate, NSPopUpButton, NSSearchField,
    NSSearchFieldDelegate, NSSegmentedControl, NSTextFieldDelegate, NSWindow,
};
use objc2_foundation::{NSNotification, NSObjectProtocol};
use splat_i18n::{t, tf};

use layout::Views;
use model::{Chats, Extent, Pane};

/// How many queries the log shows.
const QUERIES: usize = 500;

/// What the window shows now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Chats(MessageApp),
    Log,
}

impl Part {
    const EACH: [Part; 3] = [
        Part::Chats(MessageApp::IMessage),
        Part::Chats(MessageApp::WhatsApp),
        Part::Log,
    ];
}

struct Shown {
    part: Part,
    panes: [Pane; 2],
    choice: Result<Choice, Refused>,
    queries: Vec<Entry>,
}

impl Shown {
    fn pane(&self) -> Option<&Pane> {
        self.panes.iter().find(|pane| Part::Chats(pane.app) == self.part)
    }

    fn pane_mut(&mut self) -> Option<&mut Pane> {
        self.panes.iter_mut().find(|pane| Part::Chats(pane.app) == self.part)
    }
}

pub struct Ivars {
    desk: Arc<Desk>,
    shown: RefCell<Shown>,
    views: OnceCell<Views>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Chooser` does not implement Drop.
    /// The window's owner, which answers its controls; it lives as long as the program.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEMacSourcesChooser"]
    #[ivars = Ivars]
    pub struct Chooser;

    unsafe impl NSObjectProtocol for Chooser {}

    unsafe impl NSControlTextEditingDelegate for Chooser {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _: &NSNotification) {
            guarded((), || self.search());
        }
    }

    unsafe impl NSTextFieldDelegate for Chooser {}

    unsafe impl NSSearchFieldDelegate for Chooser {}

    impl Chooser {
        #[unsafe(method(ideSourcesPart:))]
        fn part_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let place = sender.and_then(|sender| sender.downcast_ref::<NSSegmentedControl>());
                let place = place.and_then(|control| usize::try_from(control.selectedSegment()).ok());
                if let Some(part) = place.and_then(|place| Part::EACH.get(place)) {
                    self.turn_to(*part);
                }
            });
        }

        #[unsafe(method(ideSourcesExtent:))]
        fn extent_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let popup = sender.and_then(|sender| sender.downcast_ref::<NSPopUpButton>());
                let place = popup.and_then(|popup| usize::try_from(popup.indexOfSelectedItem()).ok());
                if let Some(extent) = place.and_then(|place| Extent::EACH.get(place)) {
                    self.widen(*extent);
                }
            });
        }

        #[unsafe(method(ideSourcesChat:))]
        fn chat_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender.and_then(|sender| sender.downcast_ref::<NSButton>());
                let on = on.is_some_and(|button| button.state() == NSControlStateValueOn);
                if let Some(row) = place_of(sender) {
                    self.turn(row, on);
                }
            });
        }
    }
);

impl Chooser {
    pub fn new(mtm: MainThreadMarker, desk: Arc<Desk>) -> Retained<Chooser> {
        let shown = Shown {
            part: Part::Chats(MessageApp::IMessage),
            panes: MessageApp::ALL.map(Pane::of),
            choice: Ok(Choice::default()),
            queries: Vec::new(),
        };
        let this = Self::alloc(mtm).set_ivars(Ivars {
            desk,
            shown: RefCell::new(shown),
            views: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// Reads everything anew and brings the window to the front.
    pub fn show(&self) {
        let app = NSApplication::sharedApplication(self.mtm());
        if app.mainMenu().is_none() {
            app.setMainMenu(Some(&menu::menu(self.mtm())));
        }
        self.read();
        let views = self.views();
        if !views.window.isVisible() {
            views.window.center();
        }
        views.window.makeKeyAndOrderFront(None);
        app.activate();
    }

    pub fn window(&self) -> &NSWindow {
        &self.views().window
    }

    /// Whether the user has the window open.
    pub fn is_shown(&self) -> bool {
        self.ivars().views.get().is_some_and(|views| views.window.isVisible())
    }

    fn views(&self) -> &Views {
        self.ivars().views.get_or_init(|| Views::new(self))
    }

    /// Reads the choice at once and the chats on threads, for a file of many years takes a while.
    fn read(&self) {
        let desk = &self.ivars().desk;
        {
            let mut shown = self.ivars().shown.borrow_mut();
            shown.choice = desk.choice();
            shown.queries = desk.queries(QUERIES);
        }
        self.draw();
        for app in MessageApp::ALL {
            let me = dispatch2::MainThreadBound::new(objc2::rc::Weak::from(self), self.mtm());
            let desk = Arc::clone(desk);
            let started = spawn("chats", move || {
                let chats = match desk.every_chat(app) {
                    Ok(chats) => Chats::Read(chats),
                    Err(refused) => Chats::Refused(refused),
                };
                main_soon(move || {
                    let me = marker().and_then(|mtm| me.get(mtm).load());
                    if let Some(me) = me {
                        me.came(app, chats);
                    }
                });
            });
            if let Err(why) = started {
                self.came(app, Chats::Refused(Refused::Failed { why: why.0 }));
            }
        }
    }

    fn came(&self, app: MessageApp, chats: Chats) {
        if let Some(pane) = self
            .ivars()
            .shown
            .borrow_mut()
            .panes
            .iter_mut()
            .find(|pane| pane.app == app)
        {
            pane.chats = chats;
        }
        self.draw();
    }

    pub fn turn_to(&self, part: Part) {
        self.ivars().shown.borrow_mut().part = part;
        self.draw();
    }

    fn search(&self) {
        let text = self.views().search.stringValue().to_string();
        if let Some(pane) = self.ivars().shown.borrow_mut().pane_mut() {
            pane.search = text;
        }
        self.draw();
    }

    /// Releases `extent` of the shown app's chats; „alle“ only after the user read what it means.
    fn widen(&self, extent: Extent) {
        let is_wider = {
            let shown = self.ivars().shown.borrow();
            let reach = shown
                .pane()
                .and_then(|pane| shown.choice.as_ref().ok().map(|choice| choice.of(pane.app)));
            extent == Extent::All && !matches!(reach, Some(Reach::All { .. }))
        };
        if !is_wider {
            return self.set_extent(extent);
        }
        let me = objc2::rc::Weak::from(self);
        everything_warning(self.mtm()).sheet(&self.views().window, move |answer| {
            let Some(me) = me.load() else { return };
            if first(answer) {
                me.set_extent(extent);
            } else {
                me.draw();
            }
        });
    }

    fn set_extent(&self, extent: Extent) {
        let next = {
            let mut shown = self.ivars().shown.borrow_mut();
            let Ok(choice) = shown.choice.clone() else { return };
            let Some(pane) = shown.pane_mut() else { return };
            pane.widened(&choice, extent)
        };
        self.choose(next);
    }

    fn turn(&self, row: usize, on: bool) {
        let next = {
            let shown = self.ivars().shown.borrow();
            let (Some(pane), Ok(choice)) = (shown.pane(), &shown.choice) else {
                return;
            };
            pane.shown().get(row).map(|chat| pane.turned(choice, chat, on))
        };
        if let Some(next) = next {
            self.choose(next);
        }
    }

    /// Keeps `choice`; one that could not be kept is not shown as if it were.
    fn choose(&self, choice: Choice) {
        let desk = &self.ivars().desk;
        let kept = desk.choose(&choice);
        self.ivars().shown.borrow_mut().choice = desk.choice();
        self.draw();
        if let Err(refused) = kept {
            Alert::new(self.mtm(), t("Die Auswahl wurde nicht gespeichert."))
                .warning()
                .informative(&refused.explain())
                .sheet(&self.views().window, |_| {});
        }
    }

    fn draw(&self) {
        let views = self.views();
        let shown = self.ivars().shown.borrow();
        let place = Part::EACH
            .iter()
            .position(|part| *part == shown.part)
            .unwrap_or_default();
        views.parts.setSelectedSegment(place.cast_signed());
        let pane = shown.pane();
        views.chats.setHidden(pane.is_none());
        views.log.setHidden(pane.is_some());
        let Some(pane) = pane else {
            views.queries.reloadData();
            views.set_status(&match shown.queries.len() {
                0 => t("Noch keine Abfrage").to_owned(),
                1 => t("1 Abfrage").to_owned(),
                count => tf("{} Abfragen", &[&count.to_string()]),
            });
            return;
        };
        let extent = shown.choice.as_ref().map(|choice| Extent::of(choice.of(pane.app)));
        let extent = extent.unwrap_or(Extent::Nothing);
        views.extent.selectItemAtIndex(extent.place().cast_signed());
        views.extent.setEnabled(shown.choice.is_ok());
        if views.search.stringValue().to_string() != pane.search {
            views.search.setStringValue(&ns(&pane.search));
        }
        views.set_status(&status(&shown, pane));
        // The table asks for its cells while it is told, which borrows once more to read.
        drop(shown);
        views.table.reloadData();
    }

    /// `read` over the shown chat in `row`, whether it is released and whether its tick can be changed.
    fn chat<R>(&self, row: usize, read: impl FnOnce(&Chat, bool, bool) -> R) -> Option<R> {
        let shown = self.ivars().shown.borrow();
        let pane = shown.pane()?;
        let choice = shown.choice.as_ref().ok()?;
        let chat = *pane.shown().get(row)?;
        let reach = choice.of(pane.app);
        Some(read(chat, reach.allows(chat), *reach != Reach::Nothing))
    }

    fn rows(&self) -> usize {
        self.ivars().shown.borrow().pane().map_or(0, |pane| pane.shown().len())
    }

    fn query<R>(&self, row: usize, read: impl FnOnce(&Entry) -> R) -> Option<R> {
        self.ivars().shown.borrow().queries.get(row).map(read)
    }

    fn asked(&self) -> usize {
        self.ivars().shown.borrow().queries.len()
    }

    fn as_search_delegate(&self) -> &ProtocolObject<dyn NSSearchFieldDelegate> {
        ProtocolObject::from_ref(self)
    }
}

/// The line below the list.
fn status(shown: &Shown, pane: &Pane) -> String {
    let choice = match &shown.choice {
        Ok(choice) => choice,
        Err(refused) => return refused.explain(),
    };
    match &pane.chats {
        Chats::Reading => t("Die Chats werden gelesen …").into(),
        Chats::Refused(refused) => refused.explain(),
        Chats::Read(_) => {
            let (released, all) = pane.counted(choice);
            tf(
                "{} von {} Chats freigegeben",
                &[&released.to_string(), &all.to_string()],
            )
        }
    }
}

/// Asks before every chat is released, future ones included.
fn everything_warning(mtm: MainThreadMarker) -> Alert {
    Alert::new(mtm, t("Alle Chats freigeben?"))
        .informative(t(
            "Die Zentrale liest dann jeden Chat, auch künftige. Was sie liest, geht an den Anbieter ihres KI-Modells, auch die Nachrichten der anderen, die nicht zugestimmt haben. Mit einem lokalen Modell bleibt alles auf diesem Mac. Nimm Chats aus, indem du ihr Häkchen entfernst.",
        ))
        .button(t("Alle freigeben"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
}

/// The search field, for the layout.
fn search_field(chooser: &Chooser) -> Retained<NSSearchField> {
    let field = NSSearchField::new(chooser.mtm());
    field.setPlaceholderString(Some(&ns(t("Chats suchen"))));
    // SAFETY: The chooser keeps the field and lives as long as it.
    unsafe { field.setDelegate(Some(chooser.as_search_delegate())) };
    field
}
