//! The thread screen: an agent thread's history as the Mac last wrote it, the requests that wait for the user, and the
//! bar to send a prompt with images or stop the agent; what the user sends goes to the Mac as a command (E242).

mod ask;
pub(crate) mod attach;
pub(crate) mod bar;
mod card;
mod cells;
mod chip;
mod composer;
mod demo;
mod history;
mod mode;
mod picture_view;
mod pictures;
mod reader;
mod rebind;
mod reply;
mod tasks;
mod unclear;

use std::cell::{OnceCell, RefCell};
use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Action, Role, Task, ThreadView, tail_record, thread_record};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::CGFloat;
use objc2_foundation::{NSIndexPath, NSInteger, NSNotification, NSNotificationCenter, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    UIAction, UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIApplication,
    UIApplicationState, UIButton, UIColor, UIControlEvents, UIImage, UINavigationItemLargeTitleDisplayMode,
    UIResponder, UIScrollView, UIScrollViewDelegate, UITableView, UITableViewCell, UITableViewDataSource,
    UITableViewDelegate, UITextView, UITextViewDelegate, UIViewController,
};
use splat_i18n::t;

use self::attach::Attacher;
use self::bar::Bar;
use self::composer::Composer;
use self::history::History;
use self::pictures::Strips;
use self::reader::Reader;
use self::reply::Asks;
use self::tasks::TaskSheet;
use crate::appearance::{guarded, ns};
use crate::context::with_cloud;
use crate::feed::{Feed, Row};
use crate::link::{self, NotSent};
use crate::signals::{CHANGED, THREAD_PUSHED};
use crate::staleness::footer::{self, Aged, Footer};
use crate::thread_model::chips::Choice;
use crate::thread_model::draft::{Primary, dictated};
use crate::thread_model::heading::Heading;
use crate::thread_model::listing::Listing;
use crate::thread_model::photos::prefer_own;
use crate::thread_model::requests::hint;
use crate::thread_model::rows::{ESTIMATE, Tap};
use crate::view_kit::{activate, later};

pub(crate) struct Ivars {
    /// The thread's session id, which changes only where its server renames the thread.
    session: RefCell<String>,
    demo: bool,
    /// What the snapshots say of the thread's session.
    listing: RefCell<Listing>,
    heading: RefCell<Heading>,
    feed: RefCell<Feed>,
    reader: Reader,
    history: OnceCell<History>,
    /// The pictures of the agent's tools and of the user's messages.
    strips: Strips,
    bar: OnceCell<Bar>,
    asks: Asks,
    sheet: TaskSheet,
    composer: Composer,
    attacher: OnceCell<Retained<Attacher>>,
    footer: Footer,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `ThreadController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionThread"]
    #[ivars = Ivars]
    pub(crate) struct ThreadController;

    unsafe impl NSObjectProtocol for ThreadController {}

    impl ThreadController {
        #[unsafe(method(refresh:))]
        fn refresh(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                footer::pulled(sender);
                self.load();
            });
        }

        #[unsafe(method(threadPushed:))]
        fn thread_pushed(&self, notification: &NSNotification) {
            guarded((), || {
                let record = notification.object();
                let record = record.as_deref().and_then(|record| record.downcast_ref::<NSString>());
                let session = self.session();
                if record.is_some_and(|record| {
                    let record = record.to_string();
                    record == thread_record(&session) || record == tail_record(&session)
                }) {
                    self.load();
                }
            });
        }

        #[unsafe(method(viewDidLayoutSubviews))]
        fn did_layout(&self) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidLayoutSubviews] };
            guarded((), || self.laid_out());
        }

        #[unsafe(method(viewDidAppear:))]
        fn did_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            guarded((), || {
                if !self.ivars().demo {
                    crate::presence::shown(self.mtm(), &self.session(), true);
                    self.ivars().reader.appeared();
                }
                self.poll();
                footer::keep_current(self);
                if self.ivars().demo {
                    demo::fill(self);
                }
            });
        }

        #[unsafe(method(viewDidDisappear:))]
        fn did_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidDisappear: animated] };
            guarded((), || {
                if !self.ivars().demo {
                    crate::presence::shown(self.mtm(), &self.session(), false);
                }
                if self.isMovingFromParentViewController() {
                    crate::voice::cancel_dictation(self.mtm(), &self.session());
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for ThreadController {
        #[unsafe(method(scrollViewDidScroll:))]
        fn scrolled(&self, _scroll: &UIScrollView) {
            guarded((), || {
                self.with_history(History::scrolled);
            });
        }

        #[unsafe(method(scrollViewDidEndScrollingAnimation:))]
        fn scrolled_to(&self, _scroll: &UIScrollView) {
            guarded((), || {
                self.with_history(|history| {
                    if history.stuck() {
                        history.settle_at_end();
                    }
                });
            });
        }
    }

    unsafe impl UITableViewDataSource for ThreadController {
        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, _section: NSInteger) -> NSInteger {
            guarded(0, || {
                let count = self.with_history(History::count).unwrap_or(0);
                NSInteger::try_from(count).unwrap_or(0)
            })
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, _table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || {
                let row = self.with_history(|history| history.row(path)).flatten();
                row.map_or_else(|| UITableViewCell::new(mtm), |row| self.cell(&row))
            })
        }
    }

    unsafe impl UITableViewDelegate for ThreadController {
        #[unsafe(method(tableView:shouldHighlightRowAtIndexPath:))]
        fn highlights(&self, _table: &UITableView, path: &NSIndexPath) -> bool {
            guarded(false, || self.with_history(|history| history.tap(path)).flatten().is_some())
        }

        #[unsafe(method(tableView:willDisplayCell:forRowAtIndexPath:))]
        fn will_display(&self, _table: &UITableView, cell: &UITableViewCell, path: &NSIndexPath) {
            guarded((), || {
                self.with_history(|history| history.showed(path, cell.frame().size.height));
            });
        }

        #[unsafe(method(tableView:estimatedHeightForRowAtIndexPath:))]
        fn estimated(&self, _table: &UITableView, path: &NSIndexPath) -> CGFloat {
            guarded(ESTIMATE, || self.with_history(|history| history.height(path)).unwrap_or(ESTIMATE))
        }

        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                self.tapped(path);
            });
        }
    }

    unsafe impl UITextViewDelegate for ThreadController {
        #[unsafe(method(textViewDidChange:))]
        fn changed(&self, _text: &UITextView) {
            guarded((), || self.update_bar());
        }

        #[unsafe(method(textViewDidBeginEditing:))]
        fn began(&self, _text: &UITextView) {
            guarded((), || self.update_bar());
        }

        #[unsafe(method(textViewDidEndEditing:))]
        fn ended(&self, _text: &UITextView) {
            guarded((), || self.update_bar());
        }
    }
);

impl ThreadController {
    /// The thread of session `session` in workspace `workspace`, titled `title` and named after `agent` until it has
    /// been read; `demo` shows the demo's thread instead of the Mac's.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        session: &str,
        workspace: &str,
        title: &str,
        agent: Option<&str>,
        demo: bool,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            session: RefCell::new(session.to_owned()),
            demo,
            listing: RefCell::default(),
            heading: RefCell::new(Heading::new(workspace, agent)),
            feed: RefCell::default(),
            reader: Reader::default(),
            history: OnceCell::new(),
            strips: Strips::default(),
            bar: OnceCell::new(),
            asks: Asks::default(),
            sheet: TaskSheet::default(),
            composer: Composer::default(),
            attacher: OnceCell::new(),
            footer: Footer::new(mtm, demo),
        });
        // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setHidesBottomBarWhenPushed(true);
        this.setTitle(Some(&ns(title)));
        this.navigationItem()
            .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
        let changes = crate::changes::item(&this, session, demo);
        this.navigationItem().setRightBarButtonItem(Some(&changes));
        this.build(mtm);
        if !demo {
            Composer::take_outbox(&this);
            this.observe();
        }
        this.redraw();
        this.load();
        this
    }

    /// Reads the thread again when the app hears that it changed or comes to the front.
    fn observe(&self) {
        let center = NSNotificationCenter::defaultCenter();
        for (selector, name) in [
            (sel!(refresh:), CHANGED),
            (sel!(threadPushed:), THREAD_PUSHED),
            (sel!(refresh:), crate::signals::BECAME_ACTIVE),
        ] {
            // SAFETY: the controller answers both selectors; the center holds observers weakly since iOS 9.
            unsafe { center.addObserver_selector_name_object(self, selector, Some(&ns(name)), None) };
        }
    }

    pub(crate) fn session(&self) -> String {
        self.ivars().session.borrow().clone()
    }

    fn with_history<T>(&self, f: impl FnOnce(&History) -> T) -> Option<T> {
        self.ivars().history.get().map(f)
    }

    fn build(&self, mtm: MainThreadMarker) {
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        let history = History::new(mtm, self, !self.ivars().demo);
        let attacher = Attacher::new(mtm, self);
        let primary = action(self, Self::primary);
        let bar = Bar::new(mtm, &primary, ProtocolObject::from_ref(self), &attacher.button());
        let table = &history.table;
        for part in [&**table, &*bar.root] {
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
            view.addSubview(part);
        }
        activate(&[
            table.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            table.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            table.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
            table.bottomAnchor().constraintEqualToAnchor(&bar.root.topAnchor()),
            bar.root.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            bar.root
                .trailingAnchor()
                .constraintEqualToAnchor(&view.trailingAnchor()),
            bar.root
                .bottomAnchor()
                .constraintEqualToAnchor(&view.keyboardLayoutGuide().topAnchor()),
        ]);
        let open = action(self, |this| this.ivars().sheet.open(this, this.tasks()));
        bar.tasks
            .addAction_forControlEvents(&open, UIControlEvents::PrimaryActionTriggered);
        bar.set_talk(&self.dictation_button(mtm));
        let _ = self.ivars().attacher.set(attacher);
        let _ = self.ivars().history.set(history);
        let _ = self.ivars().bar.set(bar);
    }

    fn dictation_button(&self, mtm: MainThreadMarker) -> Retained<UIButton> {
        let weak = Weak::from(self);
        let changed = weak.clone();
        crate::voice::dictation_button(
            mtm,
            self.session(),
            move |text, send| {
                if let Some(this) = weak.load() {
                    this.dictated(text, send);
                }
            },
            move |dictating| {
                if let Some(this) = changed.load() {
                    this.ivars().composer.draft.borrow_mut().dictating = dictating;
                    this.update_bar();
                }
            },
        )
    }

    /// Adds dictated `text` to what is typed and sends it all when `send`.
    fn dictated(&self, text: &str, send: bool) {
        let Some(bar) = self.ivars().bar.get() else { return };
        if !text.is_empty() {
            bar.set_typed(&dictated(&bar.typed(), text));
        }
        self.update_bar();
        if send && !bar.typed().is_empty() {
            self.primary();
        }
    }

    fn cell(&self, row: &Row) -> Retained<UITableViewCell> {
        let (mtm, composer) = (self.mtm(), &self.ivars().composer);
        let expanded = match row {
            Row::Pictures { all, sent } => {
                return cells::pictures(mtm, &self.ivars().strips.strip(self, all, *sent));
            }
            Row::Line(line) => {
                if line.role == Role::User {
                    composer.cache_photos(line);
                }
                self.ivars().feed.borrow().expanded(line.id)
            }
            Row::Tools { id, .. } => self.ivars().feed.borrow().expanded(*id),
            Row::Prompt { .. } | Row::Compacting | Row::Trimmed => false,
        };
        cells::cell(mtm, row, expanded, &composer.photos.borrow())
    }

    /// Reads the thread, from the demo or from the Mac.
    fn load(&self) {
        if self.ivars().demo {
            self.show(demo::view(self));
        } else {
            self.ivars().reader.load(self);
        }
    }

    /// Has the thread read on its own from now on while it is on screen.
    fn poll(&self) {
        self.ivars().reader.poll(self);
    }

    /// Whether the thread is read on its own: it is the Mac's, on screen, and its tab was not closed.
    fn reads_on(&self) -> bool {
        !self.ivars().demo && self.on_screen() && !self.ivars().listing.borrow().closed()
    }

    /// Whether the thread shows: its view is in a window and the app is in front, as a window stays in the
    /// background.
    fn on_screen(&self) -> bool {
        let active = UIApplication::sharedApplication(self.mtm()).applicationState() == UIApplicationState::Active;
        active && self.viewIfLoaded().is_some_and(|view| view.window().is_some())
    }

    /// Shows `found`, or keeps what is shown when it is `None`, drawing only what changed.
    fn show(&self, mut found: Option<ThreadView>) {
        let ivars = self.ivars();
        if let (Some(found), Some(folder)) = (&mut found, crate::sent_images::folder()) {
            prefer_own(found, &ivars.feed.borrow(), &folder);
        }
        self.with_history(History::end_refreshing);
        let (first, same) = {
            let feed = ivars.feed.borrow();
            let same = found.as_ref().is_none_or(|found| feed.view() == Some(found));
            (!feed.loaded(), same)
        };
        if let Some(found) = found.as_ref().filter(|_| first || !same) {
            let tokens = found.requests.iter().map(|request| request.token.clone()).collect();
            crate::notify::withdraw(vec![(found.session.clone(), tokens)]);
        }
        let arrived = ivars.feed.borrow_mut().show(found, crate::clock::now());
        ivars.composer.keep_photos(arrived.images);
        if !ivars.demo {
            crate::prompts::settle(&arrived.commands);
        }
        let rows = ivars.feed.borrow().rows(crate::clock::now());
        if first || !same || self.with_history(|history| history.shows(&rows)) != Some(true) {
            self.redraw_with(rows);
        }
        self.poll();
        footer::keep_current(self);
    }

    /// Shows the feed as it stands: the history, the title, the request cards and the bar.
    fn redraw(&self) {
        let rows = self.ivars().feed.borrow().rows(crate::clock::now());
        self.redraw_with(rows);
    }

    fn redraw_with(&self, rows: Vec<Row>) {
        let ivars = self.ivars();
        let (Some(history), Some(bar)) = (ivars.history.get(), ivars.bar.get()) else {
            return;
        };
        let (stuck, had) = (history.stuck(), !history.is_empty());
        let changed = history.show(rows);
        self.show_titles();
        history.set_behind(ivars.reader.behind(self, !history.is_empty()));
        ivars.asks.show(self, bar);
        ivars.sheet.show(bar, self.tasks());
        self.update_bar();
        if stuck && changed {
            history.scroll_to_end(had);
        }
    }

    fn show_titles(&self) {
        let ivars = self.ivars();
        let titles = {
            let feed = ivars.feed.borrow();
            let tab = ivars.listing.borrow().word(feed.view().map(|view| view.status));
            ivars.heading.borrow_mut().update(feed.view(), tab)
        };
        if let Some(title) = titles.title {
            self.setTitle(Some(&ns(&title)));
        }
        let Some(subtitle) = titles.subtitle else { return };
        let item = self.navigationItem();
        if item.respondsToSelector(sel!(setSubtitle:)) {
            // SAFETY: iOS 26 added `subtitle` to UINavigationItem as an optional string, which the check confirmed.
            let _: () = unsafe { msg_send![&*item, setSubtitle: &*ns(&subtitle)] };
        } else {
            item.setPrompt(Some(&ns(&subtitle)));
        }
    }

    /// Shows the history and the bar, or hides them behind the question's panel.
    fn show_history(&self, visible: bool) {
        self.with_history(|history| history.table.setHidden(!visible));
        if let Some(bar) = self.ivars().bar.get() {
            bar.root.setHidden(!visible);
        }
    }

    /// Keeps the newest line in view from the next redraw on.
    fn stick_to_end(&self) {
        self.with_history(|history| history.set_stuck(true));
    }

    fn laid_out(&self) {
        if let Some(bar) = self.ivars().bar.get() {
            bar.fit();
        }
        self.with_history(History::laid_out);
    }

    fn tasks(&self) -> Vec<Task> {
        (self.ivars().feed.borrow().view()).map_or_else(Vec::new, |view| view.tasks.clone())
    }

    fn update_bar(&self) {
        let ivars = self.ivars();
        let Some(bar) = ivars.bar.get() else { return };
        let feed = ivars.feed.borrow();
        let weak = Weak::from(self);
        bar.set_chip(feed.chip(crate::clock::local()), move |choice| {
            if let Some(this) = weak.load() {
                this.configure(choice);
            }
        });
        let takes = ivars.listing.borrow().takes_prompts();
        let held = bar.held(ivars.composer.draft.borrow().dictating);
        let hint = hint(&feed, ivars.heading.borrow().agent());
        bar.update(held.look(feed.working(), feed.stopping(), takes), takes, &hint);
    }

    /// Shows the thumbnails of the images attached and what the bar offers with them.
    fn show_images(&self) {
        let Some(bar) = self.ivars().bar.get() else { return };
        let thumbs: Vec<Retained<UIImage>> = self.ivars().composer.draft.borrow().thumbs().cloned().collect();
        bar.set_images(&thumbs, |at| {
            action(self, move |this| {
                this.ivars().composer.draft.borrow_mut().detach(at);
                this.show_images();
            })
        });
        self.update_bar();
    }

    fn tapped(&self, path: &NSIndexPath) {
        let Some(tap) = self.with_history(|history| history.tap(path)).flatten() else {
            return;
        };
        let feed = &self.ivars().feed;
        match tap {
            Tap::Thought(id) => {
                feed.borrow_mut().toggle(id);
                self.with_history(|history| history.fade(path));
            }
            Tap::Tools(id) => {
                feed.borrow_mut().toggle(id);
                let rows = feed.borrow().rows(crate::clock::now());
                self.with_history(|history| history.toggle(path, rows));
            }
            Tap::Offer(id) => unclear::offer(self, &id, path),
            Tap::Retry(id) => Composer::retry(self, &id),
            Tap::Recall(id) => self.ivars().composer.recall(self, &id),
        }
    }

    /// The bar's button: sends what is typed and attached, or stops the agent while nothing is.
    fn primary(&self) {
        let ivars = self.ivars();
        let Some(bar) = ivars.bar.get() else { return };
        if !ivars.listing.borrow().takes_prompts() {
            return;
        }
        let dictating = ivars.composer.draft.borrow().dictating;
        if dictating && crate::voice::send_dictation(self.mtm(), &self.session()) {
            return;
        }
        let text = bar.typed();
        let does = ivars.composer.draft.borrow().primary(&text, &ivars.feed.borrow());
        match does {
            Primary::Nothing => {}
            Primary::Answer => {
                Asks::answer_typed(self, text);
                bar.set_typed("");
            }
            Primary::Prompt => {
                bar.set_typed("");
                ivars.composer.send(self, text);
            }
            Primary::Stop => self.stop(),
        }
    }

    /// Puts the typed answer `text` the Mac refused back into the input, unless the user typed something else since.
    fn give_back(&self, text: &str) {
        let Some(bar) = self.ivars().bar.get() else { return };
        if bar.typed().is_empty() {
            bar.set_typed(text);
            self.update_bar();
        }
    }

    fn stop(&self) {
        self.ivars().feed.borrow_mut().set_stopping(true);
        self.update_bar();
        let action = Action::Stop {
            session: self.session(),
        };
        self.send(action, |this, result| match result {
            Ok(()) => this.poll(),
            Err(why) => {
                this.ivars().feed.borrow_mut().set_stopping(false);
                this.update_bar();
                this.alert(&why.to_string());
            }
        });
    }

    /// Has the Mac run the thread with the model, effort or permission mode chosen in a chip's menu, which shows it at
    /// once.
    fn configure(&self, choice: Choice) {
        let session = self.session();
        let action = choice.note(session, &mut self.ivars().feed.borrow_mut(), crate::clock::local());
        self.update_bar();
        self.send(action, |this, result| match result {
            Ok(()) => this.poll(),
            Err(why) => {
                this.ivars().feed.borrow_mut().unconfigure();
                this.update_bar();
                this.alert(&why.to_string());
            }
        });
    }

    /// Writes `action` as a command for the Mac and calls `done` on the main thread with whether it was stored; the demo
    /// stores nothing and calls nothing.
    fn send(&self, action: Action, done: impl FnOnce(&Self, Result<(), NotSent>) + Send + 'static) {
        if self.ivars().demo {
            return;
        }
        let mut unsent = Some((later(self, done), action));
        let here = crate::context::sender(self.mtm());
        with_cloud(self.mtm(), |cloud| {
            let Some((done, action)) = unsent.take() else { return };
            link::send(cloud, here, action, Vec::new(), move |stored| {
                done(stored.map(drop));
            });
        });
        if let Some((done, _)) = unsent {
            let why = t("iCloud hat den Befehl nicht angenommen.").to_owned();
            done(Err(NotSent::Silent(why)));
        }
    }

    fn alert(&self, why: &str) {
        let mtm = self.mtm();
        let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            Some(&ns(t("Nicht gesendet"))),
            Some(&ns(why)),
            UIAlertControllerStyle::Alert,
            mtm,
        );
        alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("OK"))),
            UIAlertActionStyle::Default,
            None,
            mtm,
        ));
        self.presentViewController_animated_completion(&alert, true, None);
    }
}

impl Aged for ThreadController {
    fn footer(&self) -> &Footer {
        &self.ivars().footer
    }

    fn show_age(&self) -> bool {
        self.with_history(|history| history.show_age(&self.ivars().footer));
        self.on_screen()
    }
}

/// An action that runs `f` with `thread` while it exists.
fn action(thread: &ThreadController, f: impl Fn(&ThreadController) + 'static) -> Retained<UIAction> {
    let weak = Weak::from(thread);
    let block = RcBlock::new(move |_: NonNull<UIAction>| {
        if let Some(thread) = weak.load() {
            guarded((), || f(&thread));
        }
    });
    // SAFETY: the action copies the block, which holds the controller weakly.
    unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), thread.mtm()) }
}
