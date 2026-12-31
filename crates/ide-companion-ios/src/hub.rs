//! The start page of the app while a paired Mac has a central workspace (docs/phase-43.md, E632): what waits for the
//! user, the conversation with the central agent and the field to write to it. `cells` draws the rows, `menus` offers what a swipe and a long press do,
//! `writing` is the field; what they show comes from `hub_model`, and `hub_link` talks to the server. `areas` opens the
//! pages beside the conversation, which stand on `page`.

mod areas;
mod cells;
mod draft;
mod drafts;
mod end;
mod files;
mod inputs;
mod memory;
mod menus;
mod page;
mod plan;
mod plan_form;
mod plans;
mod run;
mod runs;
mod search;
mod settings;
mod speaking;
mod tasks;
mod writing;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use block2::StackBlock;
use ide_central::model::{SYMBOL, Written};
use ide_central::wire::{Call, EntryPlace};
use ide_companion::deliver::Failure;
use ide_companion::server_target;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::CGPoint;
use objc2_foundation::{
    NSArray, NSCalendar, NSDate, NSDateFormatter, NSDateFormatterStyle, NSIndexPath, NSInteger, NSNotificationCenter,
    NSObjectProtocol, NSString,
};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIApplication, UIApplicationState, UIBarButtonItem, UIColor,
    UIContentSizeCategoryDidChangeNotification, UIContextMenuConfiguration, UINavigationController,
    UINavigationItemLargeTitleDisplayMode, UIResponder, UIScrollView, UIScrollViewDelegate,
    UIScrollViewKeyboardDismissMode, UISwipeActionsConfiguration, UITableView, UITableViewCell, UITableViewDataSource,
    UITableViewDelegate, UITableViewRowAnimation, UITableViewScrollPosition, UITableViewStyle, UITextView,
    UITextViewDelegate, UIView, UIViewController,
};
use splat_i18n::t;

use self::cells::Hand;
use self::end::End;
use self::page::At;
use self::speaking::Speaking;
use self::writing::Writing;
use crate::appearance::{agent_name, guarded, ns};
use crate::hub_model::cards::CardView;
use crate::hub_model::pages::Area;
use crate::hub_model::rows::{self, Change, PAGE, Row, Section, Seen, To};
use crate::outbox::going::Storing;
use crate::preview::{Origin, PreviewController};
use crate::ui_helpers::{alert, front};
use crate::view_kit::activate;
use crate::{clock, deliver, hub_link, later, prompts, screen, write_sheet};

/// How often the page looks for what is new while it shows, and while the agent works.
const LOOK: Duration = Duration::from_secs(2);
const LOOK_WORKING: Duration = Duration::from_secs(1);
/// What the field's dictation counts as among those of the threads.
const DICTATION: &str = "hub";
/// Until a sheet that closes is gone, as UIKit shows no alert before.
const CLOSED: Duration = Duration::from_millis(600);

/// Shows what an entry of the hub is about, which only the list of workspaces knows.
pub(crate) trait Opens {
    /// Pushes what `place` on the server of `prefix` names onto `onto`; `false` where the iPhone knows nothing of it.
    fn open(&self, place: &EntryPlace, prefix: &str, onto: &UINavigationController) -> bool;
    /// Pushes the settings of the app onto `onto`.
    fn settings(&self, onto: &UINavigationController);
}

/// What a button of a card does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tap {
    Go,
    Discard,
    /// Makes the card one for the workspace of this id.
    Project(String),
}

pub(crate) struct Ivars {
    opens: Rc<dyn Opens>,
    areas: OnceCell<Retained<UIBarButtonItem>>,
    table: OnceCell<Retained<UITableView>>,
    writing: Writing,
    end: End,
    /// The app's own voice control, as above the list of workspaces.
    voice: OnceCell<Retained<UIBarButtonItem>>,
    speaking: Speaking,
    sections: RefCell<Vec<Section>>,
    hand: RefCell<Hand>,
    busy: RefCell<Option<(u64, Tap)>>,
    storing: Storing,
    /// How many entries show at most.
    most: Cell<usize>,
    /// The card to show once the earlier entries are there.
    sought: Cell<Option<u64>>,
    fetching: Cell<bool>,
    /// The user just wrote something, so the list goes to its end.
    follow: Cell<bool>,
    /// Counts the times the page came and went, so only the latest keeps looking.
    round: Cell<u64>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `HubController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionHub"]
    #[ivars = Ivars]
    pub(crate) struct HubController;

    unsafe impl NSObjectProtocol for HubController {}

    impl HubController {
        #[unsafe(method(viewDidLoad))]
        fn did_load(&self) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            guarded((), || self.build());
        }

        #[unsafe(method(viewWillAppear:))]
        fn will_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            guarded((), || {
                let round = self.ivars().round.get() + 1;
                self.ivars().round.set(round);
                self.show();
                self.look(round);
            });
        }

        #[unsafe(method(viewDidDisappear:))]
        fn did_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidDisappear: animated] };
            self.ivars().round.set(self.ivars().round.get() + 1);
            guarded((), || {
                crate::voice::leave_hub(self.mtm());
                crate::voice::cancel_dictation(self.mtm(), DICTATION);
            });
        }

        #[unsafe(method(viewDidLayoutSubviews))]
        fn did_layout(&self) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidLayoutSubviews] };
            guarded((), || {
                self.fit_field();
                self.keep_end();
            });
        }

        #[unsafe(method(hubChanged:))]
        fn hub_changed(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.show());
        }

        #[unsafe(method(sizeChanged:))]
        fn size_changed(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(table) = self.ivars().table.get() {
                    table.reloadData();
                }
                self.settle();
            });
        }
    }

    unsafe impl UIScrollViewDelegate for HubController {
        #[unsafe(method(scrollViewDidScroll:))]
        fn did_scroll(&self, _scroll: &UIScrollView) {
            guarded((), || self.scrolled());
        }

        #[unsafe(method(scrollViewDidEndScrollingAnimation:))]
        fn scrolled_there(&self, _scroll: &UIScrollView) {
            guarded((), || self.settle());
        }

        #[unsafe(method(scrollViewDidScrollToTop:))]
        fn scrolled_to_top(&self, _scroll: &UIScrollView) {
            guarded((), || self.leave_end());
        }
    }

    unsafe impl UITextViewDelegate for HubController {
        #[unsafe(method(textViewDidChange:))]
        fn typed(&self, text: &UITextView) {
            guarded((), || {
                if !text.text().is_empty() {
                    hub_link::stay(self.mtm());
                }
                self.update_field();
            });
        }
    }

    unsafe impl UITableViewDataSource for HubController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || self.ivars().sections.borrow().len().cast_signed())
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || {
                let sections = self.ivars().sections.borrow();
                let section = sections.get(section.cast_unsigned());
                section.map_or(0, |section| section.rows.len()).cast_signed()
            })
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                let sections = self.ivars().sections.borrow();
                sections.get(section.cast_unsigned())?.title.map(ns)
            })
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, _table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || match self.row_at(path) {
                Some(row) => cells::cell(self, &row, &self.ivars().hand.borrow()),
                None => UITableViewCell::new(mtm),
            })
        }
    }

    unsafe impl UITableViewDelegate for HubController {
        #[unsafe(method(tableView:shouldHighlightRowAtIndexPath:))]
        fn highlights(&self, _table: &UITableView, path: &NSIndexPath) -> bool {
            guarded(false, || {
                let row = self.row_at(path);
                matches!(
                    row,
                    Some(Row::Lead { .. } | Row::File { .. } | Row::All(_) | Row::Earlier)
                )
            })
        }

        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                match self.row_at(path) {
                    Some(Row::Lead { to, .. }) => self.lead(&to),
                    Some(Row::All(area)) => self.show_area(area, None, true),
                    Some(Row::File { id, file, name, .. }) => self.show_file(id, &file, &name),
                    Some(Row::Earlier) => self.earlier(),
                    _ => {}
                }
            });
        }

        #[unsafe(method_id(tableView:trailingSwipeActionsConfigurationForRowAtIndexPath:))]
        fn swipes(&self, _table: &UITableView, path: &NSIndexPath) -> Option<Retained<UISwipeActionsConfiguration>> {
            guarded(None, || screen::swipes(self.mtm(), &self.swipes_of(&self.row_at(path)?)))
        }

        #[unsafe(method_id(tableView:contextMenuConfigurationForRowAtIndexPath:point:))]
        fn menu(
            &self,
            _table: &UITableView,
            path: &NSIndexPath,
            _point: CGPoint,
        ) -> Option<Retained<UIContextMenuConfiguration>> {
            guarded(None, || screen::menu(self.mtm(), self.menu_of(&self.row_at(path)?)))
        }
    }
);

impl HubController {
    pub(crate) fn new(mtm: MainThreadMarker, opens: Rc<dyn Opens>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            opens,
            areas: OnceCell::new(),
            table: OnceCell::new(),
            writing: Writing::default(),
            end: End::default(),
            voice: OnceCell::new(),
            speaking: Speaking::new(mtm),
            sections: RefCell::default(),
            hand: RefCell::default(),
            busy: RefCell::default(),
            storing: Storing::default(),
            most: Cell::new(PAGE),
            sought: Cell::new(None),
            fetching: Cell::new(false),
            follow: Cell::new(false),
            round: Cell::new(0),
        });
        // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let weak = Weak::from(&*this);
        let settings = screen::bar_item(mtm, t("Einstellungen"), Some("gearshape"), false, move || {
            if let Some(this) = weak.load()
                && let Some(navigation) = this.navigationController()
            {
                this.ivars().opens.settings(&navigation);
            }
        });
        this.navigationItem().setLeftBarButtonItem(Some(&settings));
        this.setTitle(Some(&ns(t("Zentrale"))));
        this.navigationItem()
            .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Always);
        // SAFETY: the controller answers both selectors; the center holds observers weakly since iOS 9.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &this,
                sel!(hubChanged:),
                Some(&ns(crate::signals::HUB_CHANGED)),
                None,
            );
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &this,
                sel!(sizeChanged:),
                Some(UIContentSizeCategoryDidChangeNotification),
                None,
            );
        }
        let weak = Weak::from(&*this);
        deliver::watch(mtm, move |_, _| match weak.load() {
            Some(this) => {
                // The outbox tells of an answer before it let go of what arrived.
                let weak = Weak::from(&*this);
                later::after(this.mtm(), Duration::ZERO, move |_| {
                    if let Some(this) = weak.load() {
                        this.show();
                    }
                });
                true
            }
            None => false,
        });
        this
    }

    fn build(&self) {
        let mtm = self.mtm();
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemGroupedBackgroundColor()));
        let table =
            UITableView::initWithFrame_style(UITableView::alloc(mtm), view.bounds(), UITableViewStyle::InsetGrouped);
        table.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::Interactive);
        // SAFETY: the controller owns the table, so it outlives the table's weak references to it.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        let weak = Weak::from(self);
        screen::refresher(&table, move || {
            if let Some(this) = weak.load() {
                hub_link::refresh(this.mtm(), true);
                this.end_refresh();
            }
        });
        let root = self.field();
        let strip = &self.ivars().speaking.strip;
        self.ivars().speaking.follow(mtm);
        let parts: [&UIView; 3] = [&table, strip, &root];
        for part in parts {
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
            view.addSubview(part);
        }
        activate(&[
            table.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            table.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            table.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
            table.bottomAnchor().constraintEqualToAnchor(&strip.topAnchor()),
            strip.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            strip.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
            strip.bottomAnchor().constraintEqualToAnchor(&root.topAnchor()),
            root.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            root.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
            root.bottomAnchor()
                .constraintEqualToAnchor(&view.keyboardLayoutGuide().topAnchor()),
        ]);
        let _ = self.ivars().table.set(table);
    }

    /// The pull's own spinner goes soon, as the page keeps looking anyway.
    fn end_refresh(&self) {
        let weak = Weak::from(self);
        later::after(self.mtm(), LOOK_WORKING, move |_| {
            if let Some(table) = weak.load().and_then(|this| this.ivars().table.get().cloned()) {
                screen::refreshed(&table);
            }
        });
    }

    /// Looks for what is new, and again after a while for as long as `round` lasts.
    fn look(&self, round: u64) {
        let mtm = self.mtm();
        if self.ivars().round.get() != round {
            return;
        }
        if UIApplication::sharedApplication(mtm).applicationState() == UIApplicationState::Active {
            hub_link::refresh(mtm, false);
        }
        let again = if self.works() { LOOK_WORKING } else { LOOK };
        let weak = Weak::from(self);
        later::after(mtm, again, move |_| {
            if let Some(this) = weak.load() {
                this.look(round);
            }
        });
    }

    fn works(&self) -> bool {
        hub_link::with_hub(self.mtm(), |hub| {
            hub.is_current() && hub.held().is_some_and(|held| held.works)
        }) == Some(true)
    }

    /// The prefix of the server whose hub shows.
    fn prefix(&self) -> Option<String> {
        hub_link::with_hub(self.mtm(), |hub| hub.held().map(|held| held.prefix.clone())).flatten()
    }

    fn row_at(&self, path: &NSIndexPath) -> Option<Row> {
        let sections = self.ivars().sections.borrow();
        let section = sections.get(path.section().cast_unsigned())?;
        section.rows.get(path.row().cast_unsigned()).cloned()
    }

    /// Shows the hub as it is now, changing only the rows that read differently.
    fn show(&self) {
        let (mtm, ivars) = (self.mtm(), self.ivars());
        let Some(table) = ivars.table.get() else { return };
        let outbox = (self.prefix()).map_or_else(Vec::new, |prefix| prompts::said_to(mtm, &server_target(&prefix)));
        let made = hub_link::with_hub(mtm, |hub| {
            let seen = Seen {
                outbox: &outbox,
                sending: &|id| prompts::is_sending(mtm, id),
                most: ivars.most.get(),
                now: now(),
                written: &written,
                named: &|agent| agent_name(agent).to_string(),
            };
            (rows::sections(hub, &seen), hub.is_current())
        });
        let Some((sections, current)) = made else { return };
        let hand = Hand {
            current,
            busy: ivars.busy.borrow().clone(),
        };
        let same_hand = *ivars.hand.borrow() == hand;
        let change = match rows::change(&ivars.sections.borrow(), &sections) {
            Change::None | Change::Rows { .. } if !same_hand => Change::Whole,
            change => change,
        };
        ivars.hand.replace(hand);
        self.set(table, sections, &change);
        self.show_head();
        self.update_field();
        let grew = matches!(&change, Change::Whole) || matches!(&change, Change::Rows { new, .. } if !new.is_empty());
        if grew && (ivars.follow.replace(false) || self.is_stuck()) {
            self.scroll_to_end(true);
        } else if !matches!(change, Change::None) {
            self.settle();
        }
    }

    fn set(&self, table: &UITableView, sections: Vec<Section>, change: &Change) {
        let set = |sections: Vec<Section>| {
            self.ivars().sections.replace(sections);
        };
        match change {
            Change::None => {}
            Change::Rows { changed, new } if table.window().is_some() => {
                let (changed, new) = (paths(changed), paths(new));
                let sections = Cell::new(Some(sections));
                let updates = StackBlock::new(|| {
                    if let Some(sections) = sections.take() {
                        set(sections);
                    }
                    table.reloadRowsAtIndexPaths_withRowAnimation(&changed, UITableViewRowAnimation::None);
                    table.insertRowsAtIndexPaths_withRowAnimation(&new, UITableViewRowAnimation::Fade);
                });
                table.performBatchUpdates_completion(Some(&updates), None);
            }
            Change::Rows { .. } | Change::Whole => {
                set(sections);
                table.reloadData();
            }
        }
    }

    /// Shows which server's hub this is where there are several, and a waiting state while none is there.
    fn show_head(&self) {
        let mtm = self.mtm();
        let state = hub_link::with_hub(mtm, |hub| {
            let shown = hub.held().map(|held| (held.prefix.clone(), held.name.clone()));
            (shown, hub.servers().to_vec())
        });
        let Some((shown, servers)) = state else { return };
        let item = self.navigationItem();
        let voice = self.ivars().voice.get_or_init(|| crate::voice::button(mtm)).clone();
        let several = servers.len() > 1;
        let name = shown.as_ref().filter(|_| several).map(|(_, name)| name.as_str());
        screen::subtitle(&item, name);
        match &shown {
            Some((prefix, _)) => {
                screen::clear(self);
                let menu = several.then(|| menus::servers(mtm, prefix, &servers));
                let areas = self.ivars().areas.get_or_init(|| menus::areas(self)).clone();
                let items: Vec<_> = [Some(voice), Some(areas), menu, self.ivars().speaking.button(mtm)]
                    .into_iter()
                    .flatten()
                    .collect();
                item.setRightBarButtonItems(Some(&NSArray::from_retained_slice(&items)));
            }
            None => {
                item.setRightBarButtonItem(Some(&voice));
                screen::loading(self);
            }
        }
    }

    fn scroll_to(&self, at: (usize, usize), position: UITableViewScrollPosition, animated: bool) {
        if let Some(table) = self.ivars().table.get() {
            table.scrollToRowAtIndexPath_atScrollPosition_animated(&path(at), position, animated);
        }
    }

    /// Shows the entries before the first, those held or, where there are none, the server's.
    fn earlier(&self) {
        let mtm = self.mtm();
        let held = hub_link::with_hub(mtm, |hub| {
            hub.held().map_or((0, false), |held| (held.entries.len(), held.earlier))
        });
        let Some((held, more)) = held else { return };
        let most = self.ivars().most.get();
        self.ivars().most.set(most.saturating_add(PAGE));
        if most < held || !more {
            return self.show();
        }
        if self.ivars().fetching.replace(true) {
            return;
        }
        let weak = Weak::from(self);
        hub_link::earlier(mtm, move |_, found| {
            let Some(this) = weak.load() else { return };
            this.ivars().fetching.set(false);
            if let Err(why) = &found {
                this.ivars().sought.set(None);
                alert(&this, t("Nicht geladen"), why.reason());
            }
            this.show();
            if let Some(card) = this.ivars().sought.get() {
                this.seek(card);
            }
        });
    }

    /// Scrolls to the card of entry `id`, fetching the entries before until it is there.
    pub(crate) fn seek(&self, id: u64) {
        let ivars = self.ivars();
        ivars.sought.set(None);
        let found = rows::find(&ivars.sections.borrow(), id);
        if let Some(at) = found {
            self.leave_end();
            return self.scroll_to(at, UITableViewScrollPosition::Top, true);
        }
        let more = hub_link::with_hub(self.mtm(), |hub| {
            let shown = ivars.most.get();
            hub.held()
                .is_some_and(|held| held.earlier || held.entries.len() > shown)
        });
        if more != Some(true) {
            return alert(
                self,
                t("Nicht gefunden"),
                t("Diese Karte steht nicht mehr im Gespräch."),
            );
        }
        ivars.sought.set(Some(id));
        self.earlier();
        if !ivars.fetching.get() {
            self.seek(id);
        }
    }

    fn lead(&self, to: &To) {
        match to {
            To::Place(place) => self.open(place),
            To::Area(area, id) => self.show_area(*area, id.as_deref(), true),
            To::Told(why) => alert(self, t("Am Mac erledigen"), why),
        }
    }

    /// Pushes the page of `area`, or what of it has the id `id`.
    pub(crate) fn show_area(&self, area: Area, id: Option<&str>, animated: bool) {
        let (Some(prefix), Some(navigation)) = (self.prefix(), self.navigationController()) else {
            return;
        };
        let at = At {
            prefix,
            opens: self.ivars().opens.clone(),
        };
        navigation.pushViewController_animated(&areas::page(self.mtm(), &at, area, id), animated);
    }

    /// Shows the file `file` of what the user said in entry `id`, as Quick Look does.
    fn show_file(&self, id: u64, file: &str, name: &str) {
        let (Some(prefix), Some(navigation)) = (self.prefix(), self.navigationController()) else {
            return;
        };
        let call = Call::ReadSaidFile {
            entry: id,
            file: file.to_owned(),
        };
        let page = PreviewController::new(self.mtm(), name, Origin::Hub(prefix, Box::new(call)));
        navigation.pushViewController_animated(&page, true);
    }

    fn open(&self, place: &EntryPlace) {
        if let Some(card) = place.card {
            return self.seek(card);
        }
        let (Some(prefix), Some(navigation)) = (self.prefix(), self.navigationController()) else {
            return;
        };
        let at = At {
            prefix: prefix.clone(),
            opens: self.ivars().opens.clone(),
        };
        if let Some(page) = areas::automation(self.mtm(), &at, place) {
            return navigation.pushViewController_animated(&page, true);
        }
        if !self.ivars().opens.open(place, &prefix, &navigation) {
            let why = t("Das iPhone kennt diesen Arbeitsbereich noch nicht, oder er ist am Mac nicht mehr offen.");
            alert(self, t("Nicht gefunden"), why);
        }
    }

    /// Decides on `card` as it showed when the user tapped.
    pub(crate) fn decide(&self, card: &CardView, tap: &Tap) {
        let call = match tap {
            Tap::Go => Some(card.decide(true)),
            Tap::Discard => Some(card.decide(false)),
            Tap::Project(project) => card.for_project(project),
        };
        if let Some(call) = call {
            self.change_card(&card.server, call, (card.id, tap.clone()));
        }
    }

    /// Sends `call` about a card to its `server`, one at a time and only while what shows is what that one has.
    fn change_card(&self, server: &str, call: Call, by: (u64, Tap)) {
        let mtm = self.mtm();
        if hub_link::with_hub(mtm, |hub| hub.shows(server)) != Some(true) {
            let weak = Weak::from(self);
            return later::after(mtm, CLOSED, move |_| {
                if let Some(this) = weak.load() {
                    this.failed(&hub_link::elsewhere());
                }
            });
        }
        let current = hub_link::with_hub(mtm, crate::hub_model::Hub::is_current) == Some(true);
        if !current || self.ivars().busy.borrow().is_some() {
            return;
        }
        self.ivars().busy.replace(Some(by));
        self.show();
        let weak = Weak::from(self);
        hub_link::change(mtm, server, call, move |_, done| {
            let Some(this) = weak.load() else { return };
            this.ivars().busy.replace(None);
            if let Err(why) = &done {
                this.failed(why);
            }
        });
    }

    fn failed(&self, why: &Failure) {
        let (title, words) = page::explained(why);
        self.tell(title, &words);
    }

    /// Shows an alert over whatever the app shows, as the page may have left with its server.
    fn tell(&self, title: &str, message: &str) {
        match front(self.mtm()) {
            Some(front) => alert(&front, title, message),
            None => alert(self, title, message),
        }
    }

    fn reword(&self, card: &CardView) {
        let weak = Weak::from(self);
        let shown = card.clone();
        let texts = (
            t("Auftrag bearbeiten"),
            t("Der Agent bekommt genau diesen Text, sobald du die Karte bestätigst."),
            t("Übernehmen"),
        );
        write_sheet::present_draft(self, texts, &card.text, move |text| {
            if let (Some(this), Some(call)) = (weak.load(), shown.reword(&text)) {
                this.change_card(&shown.server, call, (shown.id, Tap::Project(String::new())));
            }
        });
    }

    /// Whether the text of `card` may be changed now.
    fn may_reword(&self, card: &CardView) -> bool {
        let hand = self.ivars().hand.borrow();
        hand.current && hand.busy.is_none() && card.can_change()
    }
}

/// The settings of the central workspace, while the app shows one.
pub(crate) fn settings_page(mtm: MainThreadMarker) -> Option<Retained<UIViewController>> {
    let prefix = hub_link::with_hub(mtm, |hub| hub.held().map(|held| held.prefix.clone())).flatten()?;
    let at = At {
        prefix,
        opens: Rc::new(areas::Nowhere),
    };
    Some(areas::page(mtm, &at, Area::Settings, None))
}

/// The item of the hub in the tab bar: its name and symbol.
pub(crate) fn tab() -> (&'static str, &'static str) {
    (t("Zentrale"), SYMBOL)
}

fn path((section, row): (usize, usize)) -> Retained<NSIndexPath> {
    NSIndexPath::indexPathForRow_inSection(row.cast_signed(), section.cast_signed())
}

fn paths(at: &[(usize, usize)]) -> Retained<NSArray<NSIndexPath>> {
    let paths: Vec<Retained<NSIndexPath>> = at.iter().map(|at| path(*at)).collect();
    NSArray::from_retained_slice(&paths)
}

/// In seconds since 1970.
fn now() -> u64 {
    Duration::from_secs_f64(clock::now().max(0.0) / 1000.0).as_secs()
}

/// `at`, in seconds since 1970, as the user's locale writes it.
fn written(at: u64) -> Written {
    let date = NSDate::dateWithTimeIntervalSince1970(Duration::from_secs(at).as_secs_f64());
    let formatted = |day: NSDateFormatterStyle, time: NSDateFormatterStyle| {
        let formatter = NSDateFormatter::new();
        formatter.setDateStyle(day);
        formatter.setTimeStyle(time);
        formatter.stringFromDate(&date).to_string()
    };
    let calendar = NSCalendar::currentCalendar();
    let days = match () {
        () if calendar.isDateInToday(&date) => 0,
        () if calendar.isDateInYesterday(&date) => -1,
        () if calendar.isDateInTomorrow(&date) => 1,
        () if at > now() => 2,
        () => -2,
    };
    Written {
        days,
        time: formatted(NSDateFormatterStyle::NoStyle, NSDateFormatterStyle::ShortStyle),
        date: formatted(NSDateFormatterStyle::ShortStyle, NSDateFormatterStyle::ShortStyle),
        day: formatted(NSDateFormatterStyle::MediumStyle, NSDateFormatterStyle::NoStyle),
    }
}
