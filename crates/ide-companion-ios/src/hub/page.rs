//! What the pages beside the conversation share: a list that reads one thing of the server, follows it while it shows,
//! and has the server change it one step after another.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use ide_companion::deliver::Failure;
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    UIApplication, UIApplicationState, UIColor, UIListContentConfiguration, UINavigationItemLargeTitleDisplayMode,
};
use splat_i18n::t;

use super::Opens;
use crate::appearance::{ns, symbol as image};
use crate::hub_link::pages::{self, Asker};
use crate::hub_model::pages::Reading;
use crate::later;
use crate::list::{ListController, Row, Screen, Section};
use crate::ui_helpers::{alert, front};
use crate::view_kit::Text;

const EVERY: Duration = Duration::from_secs(5);

/// The server whose central workspace a page is of, and what opens an entry that leads into a project.
#[derive(Clone)]
pub(super) struct At {
    pub(super) prefix: String,
    pub(super) opens: Rc<dyn Opens>,
}

/// What a page asks of the server, away from the main thread.
pub(super) type Ask<T> = Box<dyn FnOnce(&mut Asker<'_>) -> Result<T, Failure> + Send>;

/// Hears what became of a change before the page shows it.
type Then<B> = Box<dyn FnOnce(&Page<B>, &ListController, Result<(), &Failure>)>;

/// A change that waits for the one before it.
type Queued<B> = (Ask<<B as Body>::What>, Then<B>);

/// The symbol, the title and the words of an empty page.
pub(super) type Nothing = (&'static str, &'static str, Option<&'static str>);

pub(super) trait Body: Sized + 'static {
    /// All the page reads, which each of its changes answers, too.
    type What: PartialEq + Send + 'static;
    /// Whether a change waits for the one before it. Otherwise it is dropped, as a second tap on the same button.
    const QUEUES: bool = false;
    const FOLLOWS: bool = true;

    fn asks(&self) -> Ask<Self::What>;
    /// The page of `what`; without a section it is empty.
    fn sections(&self, page: &Page<Self>, what: &Self::What, list: &ListController) -> Vec<Section>;
    fn nothing(&self) -> Nothing;
    /// Whether `what` stays as it is, so the page need not look again.
    fn rests(&self, what: &Self::What) -> bool {
        let _ = what;
        false
    }
    /// The server said `what`, which the page is about to show.
    fn takes(&self, what: &Self::What) {
        let _ = what;
    }
    /// Whether the page as it is drawn shows `what` already, so the user can go on writing in it.
    fn stands(&self, what: &Self::What) -> bool {
        let _ = what;
        false
    }
    /// Does what comes before the page is read again; whether that reads it, too.
    fn first(&self, page: &Page<Self>, list: &ListController) -> bool {
        let _ = (page, list);
        false
    }
    fn left(&self, page: &Page<Self>, list: &ListController) {
        let _ = (page, list);
    }
}

pub(super) struct Page<B: Body>(Rc<Inner<B>>);

pub(super) struct Inner<B: Body> {
    pub(super) at: At,
    pub(super) body: B,
    reading: RefCell<Reading<B::What>>,
    busy: Cell<bool>,
    /// The page was drawn while the server was away.
    drew_away: Cell<bool>,
    waiting: RefCell<VecDeque<Queued<B>>>,
    /// Counts the times the page came and went, so only the latest keeps looking.
    round: Cell<u64>,
}

impl<B: Body> Clone for Page<B> {
    fn clone(&self) -> Page<B> {
        Page(self.0.clone())
    }
}

/// A page as what it holds itself knows it.
pub(super) struct WeakPage<B: Body>(std::rc::Weak<Inner<B>>);

impl<B: Body> WeakPage<B> {
    pub(super) fn load(&self) -> Option<Page<B>> {
        self.0.upgrade().map(Page)
    }
}

impl<B: Body> std::ops::Deref for Page<B> {
    type Target = Inner<B>;

    fn deref(&self) -> &Inner<B> {
        &self.0
    }
}

impl<B: Body> Screen for Page<B> {
    fn load(&self, list: &ListController) {
        if self.busy.get() || self.body.first(self, list) {
            return self.rest(list);
        }
        let turn = self.reading.borrow_mut().begin();
        let (page, weak) = (self.clone(), Weak::from(list));
        pages::ask(list.mtm(), &self.at.prefix, self.body.asks(), move |_, found| {
            if let Some(list) = weak.load() {
                page.took(&list, turn, found);
            }
        });
    }

    fn shows(&self, list: &ListController, there: bool) {
        let round = self.round.get() + 1;
        self.round.set(round);
        if !there {
            return self.body.left(self, list);
        }
        if self.reading.borrow().what().is_some() {
            self.load(list);
        }
        self.follow(list, round);
    }
}

impl<B: Body> Page<B> {
    /// The page of `body` titled `title`.
    pub(super) fn open(mtm: MainThreadMarker, title: &str, at: &At, body: B) -> (Page<B>, Retained<ListController>) {
        let page = Page(Rc::new(Inner {
            at: at.clone(),
            body,
            reading: RefCell::default(),
            busy: Cell::new(false),
            drew_away: Cell::new(false),
            waiting: RefCell::default(),
            round: Cell::new(0),
        }));
        let list = ListController::new(mtm, title, page.clone());
        (page, list)
    }

    pub(super) fn weak(&self) -> WeakPage<B> {
        WeakPage(Rc::downgrade(&self.0))
    }

    /// Reads the page again after a while for as long as `round` lasts.
    fn follow(&self, list: &ListController, round: u64) {
        if !B::FOLLOWS {
            return;
        }
        let (page, weak) = (self.clone(), Weak::from(list));
        later::after(list.mtm(), EVERY, move |mtm| {
            let Some(list) = weak.load().filter(|_| page.round.get() == round) else {
                return;
            };
            let rests = page.is_current() && page.with(|what| page.body.rests(what)) == Some(true);
            if !rests && UIApplication::sharedApplication(mtm).applicationState() == UIApplicationState::Active {
                page.load(&list);
            }
            page.follow(&list, round);
        });
    }

    fn took(&self, list: &ListController, turn: u64, found: Result<B::What, Failure>) {
        let new = self.reading.borrow_mut().take(turn, found);
        if self.is_current() {
            self.with(|what| self.body.takes(what));
        }
        if new {
            self.show(list);
        } else {
            self.rest(list);
        }
    }

    /// Ends the wheel of a pull where nothing is drawn.
    fn rest(&self, list: &ListController) {
        if let Some(table) = list.tableView() {
            crate::screen::refreshed(&table);
        }
    }

    /// Draws the page anew, also where only a control shows something else than the server has.
    pub(super) fn draw(&self, list: &ListController) {
        self.drew_away.set(true);
        self.show(list);
    }

    /// Draws the page as it is now, unless it stands so.
    pub(super) fn show(&self, list: &ListController) {
        let reading = self.reading.borrow();
        let Some(what) = reading.what() else {
            if let Some(why) = reading.away() {
                list.fail_because(why);
            }
            return;
        };
        let away = reading.away().is_some();
        if !self.drew_away.replace(away) && !away && list.has_rows() && self.body.stands(what) {
            return self.rest(list);
        }
        let mut sections = self.body.sections(self, what, list);
        if sections.is_empty() && !away {
            let (symbol, title, words) = self.body.nothing();
            return list.nothing(symbol, title, words);
        }
        if let Some(why) = reading.away() {
            let words = t("Das ist der letzte Stand. Ändern kannst du hier erst wieder etwas, wenn der Mac antwortet.");
            let rows = vec![Row::plain(entry(
                list.mtm(),
                ("wifi.slash", &UIColor::secondaryLabelColor()),
                t("Keine Antwort vom Mac"),
                why,
            ))];
            let away = Section {
                footer: Some(words.to_owned()),
                rows,
                ..Section::default()
            };
            sections.insert(0, away);
        }
        list.show(sections);
    }

    fn draw_unless(&self, list: &ListController, stands: bool) {
        if stands {
            self.show(list);
        } else {
            self.draw(list);
        }
    }

    /// Whether what shows is what the server has, so the user may change it.
    pub(super) fn is_current(&self) -> bool {
        self.reading.borrow().is_current()
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy.get()
    }

    /// Runs `read` with what the server said last.
    pub(super) fn with<T>(&self, read: impl FnOnce(&B::What) -> T) -> Option<T> {
        self.reading.borrow().what().map(read)
    }

    /// Has the server do `ask`, whose answer the page shows; `then` hears of it before.
    pub(super) fn alter(
        &self,
        list: &ListController,
        ask: impl FnOnce(&mut Asker<'_>) -> Result<B::What, Failure> + Send + 'static,
        then: impl FnOnce(&Page<B>, &ListController, Result<(), &Failure>) + 'static,
    ) {
        if !self.is_current() {
            let why = self.reading.borrow().away().unwrap_or_default().to_owned();
            tell(list, t("Keine Antwort vom Mac"), &why);
            return self.draw(list);
        }
        if self.busy.get() {
            if B::QUEUES {
                self.waiting.borrow_mut().push_back((Box::new(ask), Box::new(then)));
            }
            return;
        }
        self.run(list, Box::new(ask), Box::new(then));
    }

    fn run(&self, list: &ListController, ask: Ask<B::What>, then: Then<B>) {
        self.busy.set(true);
        let turn = self.reading.borrow_mut().begin();
        let (page, weak) = (self.clone(), Weak::from(list));
        pages::alter(list.mtm(), &self.at.prefix, ask, move |_, done| {
            page.busy.set(false);
            let Some(list) = weak.load() else { return };
            let refused = done.as_ref().err().cloned();
            if let Ok(what) = done {
                page.body.takes(&what);
                page.reading.borrow_mut().take(turn, Ok(what));
            }
            then(&page, &list, refused.as_ref().map_or(Ok(()), Err));
            page.draw_unless(&list, refused.is_none());
            if let Some(why) = &refused {
                page.waiting.borrow_mut().clear();
                let (title, words) = explained(why);
                tell(&list, title, &words);
                return page.load(&list);
            }
            let next = page.waiting.borrow_mut().pop_front();
            if let Some((ask, then)) = next {
                page.run(&list, ask, then);
            }
        });
    }
}

/// Shows an alert over whatever the app shows, which may be a sheet of `list`.
pub(super) fn tell(list: &ListController, title: &str, words: &str) {
    match front(list.mtm()) {
        Some(front) => alert(&front, title, words),
        None => alert(list, title, words),
    }
}

/// What the user reads of a change that failed: that nothing happened, or that nobody knows.
pub(super) fn explained(why: &Failure) -> (&'static str, String) {
    match why {
        Failure::Refused(why) => (t("Nicht ausgeführt"), why.clone()),
        Failure::Unclear(why) | Failure::Lost(why) => {
            let then = t("Ob der Mac es noch erhalten hat, zeigt die Zentrale, sobald er wieder antwortet.");
            (t("Keine Antwort vom Mac"), format!("{why}\n\n{then}"))
        }
    }
}

/// A row of `title` with `below` under it, all of both, behind a symbol in its colour.
pub(super) fn entry(
    mtm: MainThreadMarker,
    (name, tint): (&str, &UIColor),
    title: &str,
    below: &str,
) -> Retained<UIListContentConfiguration> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(title)));
    content.textProperties().setNumberOfLines(0);
    if !below.is_empty() {
        content.setSecondaryText(Some(&ns(below)));
    }
    let second = content.secondaryTextProperties();
    second.setColor(&UIColor::secondaryLabelColor());
    second.setFont(&Text::Subheadline.font());
    second.setNumberOfLines(0);
    if !name.is_empty() {
        image(&content, name, tint);
    }
    content
}

/// A row that does something, in the colour of a button; red where it destroys.
pub(super) fn deed(mtm: MainThreadMarker, title: &str, destroys: bool) -> Retained<UIListContentConfiguration> {
    let content = UIListContentConfiguration::cellConfiguration(mtm);
    content.setText(Some(&ns(title)));
    let colour = if destroys {
        UIColor::systemRedColor()
    } else {
        UIColor::tintColor()
    };
    content.textProperties().setColor(&colour);
    content
}

/// A title of its own in the bar of a page that opened from another one.
pub(super) fn small_title(list: &ListController) {
    list.navigationItem()
        .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
}
