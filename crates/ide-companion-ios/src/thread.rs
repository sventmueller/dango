//! The thread screen: an agent thread's history as the Mac last wrote it, the requests that wait for the user, and the
//! bar to send a prompt with images or stop the agent; what the user sends goes to the Mac as a command (E242).

mod ask;
mod attach;
mod bar;
mod card;
mod cells;
mod chip;
mod load;
mod reply;
mod tasks;
pub(crate) mod text;
mod update;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use ide_companion::{Action, Image, Line, Request, Role, Status, ThreadCopy, image_field, tail_record, thread_record};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGRect};
use objc2_foundation::{NSArray, NSIndexPath, NSInteger, NSNotification, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIAction, UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle,
    UIColor, UIContentUnavailableConfiguration, UIContentUnavailableView, UIControlEvents, UIImage,
    UINavigationItemLargeTitleDisplayMode, UIRefreshControl, UIResponder, UIScrollView, UIScrollViewDelegate,
    UIScrollViewKeyboardDismissMode, UITableView, UITableViewCell, UITableViewCellSeparatorStyle,
    UITableViewDataSource, UITableViewDelegate, UITableViewRowAnimation, UITableViewStyle, UITextView,
    UITextViewDelegate, UIViewController,
};
use splat_i18n::t;

use self::attach::Attacher;
use self::bar::Bar;
use crate::app::with_cloud;
use crate::feed::{Feed, Row, Sending};
use crate::kit::{activate, later};
use crate::link::{self, CHANGED, THREAD_PUSHED};
use crate::look::{agent_name, guarded, lowercase_first, ns, status_word};

/// How long to wait before reading the thread again while it may change.
const POLL: Duration = Duration::from_secs(1);
/// How long after the thread appears it is read as if it changed: a Mac writes a thread only once it learned that this
/// iPhone shows it, which takes up to its idle poll of the presence records and a round through CloudKit.
const CATCH_UP: Duration = Duration::from_secs(20);

pub(crate) struct Ivars {
    session: String,
    demo: bool,
    /// The name of the workspace the thread belongs to, empty when it is not known.
    workspace: String,
    /// The agent's name until the thread has been read.
    agent: RefCell<Option<String>>,
    feed: RefCell<Feed>,
    rows: RefCell<Vec<Row>>,
    /// The heights rows had when they last showed, by index, which spare the rows above a jump as they come in.
    heights: RefCell<HashMap<usize, f64>>,
    /// The thumbnails of the images sent, for their bubbles.
    thumbs: RefCell<HashMap<PathBuf, Retained<UIImage>>>,
    /// The requests the cards show, with the answer sent to each.
    cards: RefCell<Vec<(Request, Option<String>)>>,
    table: OnceCell<Retained<UITableView>>,
    bar: OnceCell<Bar>,
    /// The newest line is in view, so new ones scroll it along.
    stuck: Cell<bool>,
    height: Cell<f64>,
    /// The poll's clock runs.
    polling: Cell<bool>,
    /// When the thread last appeared, which starts its catching up.
    appeared: Cell<Option<Instant>>,
    /// What was read of the thread's record, so a read asks only for what changed.
    copy: RefCell<ThreadCopy>,
    /// A read is under way, and another was asked for meanwhile.
    loading: Cell<bool>,
    again: Cell<bool>,
    attacher: OnceCell<Retained<Attacher>>,
    /// The images attached to the next prompt.
    images: RefCell<Vec<Picked>>,
    /// The microphone records or its text is on the way, so sending takes it along.
    dictating: Cell<bool>,
    /// The sheet of background tasks while it is open.
    sheet: RefCell<Option<Weak<tasks::TasksController>>>,
    /// The panel of the question that waits, while it shows.
    ask: RefCell<Option<Retained<ask::AskController>>>,
    footer: crate::age::footer::Footer,
}

impl Drop for Ivars {
    fn drop(&mut self) {
        for picked in self.images.get_mut().drain(..) {
            let _ = std::fs::remove_file(picked.path);
        }
    }
}

/// An image attached to the next prompt: its JPEG file, its name if it had one, and its thumbnail.
struct Picked {
    path: PathBuf,
    name: Option<String>,
    thumb: Retained<UIImage>,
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
                crate::age::footer::pulled(sender);
                self.load();
            });
        }

        #[unsafe(method(threadPushed:))]
        fn thread_pushed(&self, notification: &NSNotification) {
            guarded((), || {
                let record = notification.object();
                let record = record.as_deref().and_then(|record| record.downcast_ref::<NSString>());
                let session = &self.ivars().session;
                if record.is_some_and(|record| {
                    let record = record.to_string();
                    record == thread_record(session) || record == tail_record(session)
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
                    crate::app::shown(self.mtm(), &self.ivars().session, true);
                    self.ivars().appeared.set(Some(Instant::now()));
                }
                self.poll();
                crate::age::footer::keep_current(self);
                self.demo_fill();
            });
        }

        #[unsafe(method(viewDidDisappear:))]
        fn did_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidDisappear: animated] };
            guarded((), || {
                if !self.ivars().demo {
                    crate::app::shown(self.mtm(), &self.ivars().session, false);
                }
                if self.isMovingFromParentViewController() {
                    crate::voice::cancel_dictation(self.mtm(), &self.ivars().session);
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for ThreadController {
        #[unsafe(method(scrollViewDidScroll:))]
        fn scrolled(&self, scroll: &UIScrollView) {
            guarded((), || {
                if scroll.isDragging() || scroll.isDecelerating() {
                    self.ivars().stuck.set(self.at_bottom());
                }
            });
        }

        #[unsafe(method(scrollViewDidEndScrollingAnimation:))]
        fn scrolled_to(&self, _scroll: &UIScrollView) {
            guarded((), || {
                if self.ivars().stuck.get() {
                    self.settle_at_end();
                }
            });
        }
    }

    unsafe impl UITableViewDataSource for ThreadController {
        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, _section: NSInteger) -> NSInteger {
            guarded(0, || NSInteger::try_from(self.ivars().rows.borrow().len()).unwrap_or(0))
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, _table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || {
                let Some(row) = self.row(path) else {
                    return UITableViewCell::new(mtm);
                };
                let expanded = match &row {
                    Row::Line(Line { id, .. }) | Row::Tools { id, .. } => self.ivars().feed.borrow().expanded(*id),
                    Row::Prompt { .. } | Row::Compacting => false,
                };
                cells::cell(mtm, &row, expanded, &self.ivars().thumbs.borrow())
            })
        }
    }

    unsafe impl UITableViewDelegate for ThreadController {
        #[unsafe(method(tableView:shouldHighlightRowAtIndexPath:))]
        fn highlights(&self, _table: &UITableView, path: &NSIndexPath) -> bool {
            guarded(false, || self.row(path).is_some_and(|row| tappable(&row)))
        }

        #[unsafe(method(tableView:willDisplayCell:forRowAtIndexPath:))]
        fn will_display(&self, _table: &UITableView, cell: &UITableViewCell, path: &NSIndexPath) {
            guarded((), || self.shown_height(path, cell.frame().size.height));
        }

        #[unsafe(method(tableView:estimatedHeightForRowAtIndexPath:))]
        fn estimated(&self, _table: &UITableView, path: &NSIndexPath) -> CGFloat {
            guarded(update::ESTIMATE, || self.estimated_height(path))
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

/// Thoughts and groups of tool calls open and close on a tap, a prompt that did not reach the Mac is sent again.
fn tappable(row: &Row) -> bool {
    match row {
        Row::Line(line) => line.role == Role::Thought,
        Row::Tools { .. } => true,
        Row::Prompt { state, .. } => matches!(state, Sending::Failed | Sending::Unanswered),
        Row::Compacting => false,
    }
}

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
            session: session.to_owned(),
            demo,
            workspace: workspace.to_owned(),
            agent: RefCell::new(agent.map(agent_name)),
            feed: RefCell::new(Feed::default()),
            rows: RefCell::new(Vec::new()),
            heights: RefCell::new(HashMap::new()),
            thumbs: RefCell::new(HashMap::new()),
            cards: RefCell::new(Vec::new()),
            table: OnceCell::new(),
            bar: OnceCell::new(),
            stuck: Cell::new(true),
            height: Cell::new(0.0),
            polling: Cell::new(false),
            appeared: Cell::new(None),
            copy: RefCell::new(ThreadCopy::default()),
            loading: Cell::new(false),
            again: Cell::new(false),
            attacher: OnceCell::new(),
            images: RefCell::new(Vec::new()),
            dictating: Cell::new(false),
            sheet: RefCell::new(None),
            ask: RefCell::new(None),
            footer: crate::age::footer::Footer::new(mtm, demo),
        });
        // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setTitle(Some(&ns(title)));
        this.navigationItem()
            .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
        let changes = crate::changes::item(&this, session, demo);
        this.navigationItem().setRightBarButtonItem(Some(&changes));
        this.build(mtm);
        if !demo {
            // SAFETY: the controller answers `refresh:`; the center holds observers weakly since iOS 9.
            unsafe {
                objc2_foundation::NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(refresh:),
                    Some(&ns(CHANGED)),
                    None,
                );
                objc2_foundation::NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(threadPushed:),
                    Some(&ns(THREAD_PUSHED)),
                    None,
                );
                objc2_foundation::NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(refresh:),
                    Some(&ns(link::BECAME_ACTIVE)),
                    None,
                );
            }
        }
        this.redraw();
        this.load();
        this
    }

    /// Adds dictated `text` to what is typed, a blank apart, and sends it all when `send`.
    fn dictated(&self, text: &str, send: bool) {
        let Some(bar) = self.ivars().bar.get() else { return };
        let typed = bar.typed();
        if !text.is_empty() {
            bar.set_typed(&if typed.is_empty() {
                text.to_string()
            } else {
                format!("{typed} {text}")
            });
        }
        self.update_bar();
        if send && !bar.typed().is_empty() {
            self.primary();
        }
    }

    /// The session whose thread this is.
    pub(crate) fn session(&self) -> &str {
        &self.ivars().session
    }

    fn build(&self, mtm: MainThreadMarker) {
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        let table = UITableView::initWithFrame_style(UITableView::alloc(mtm), CGRect::ZERO, UITableViewStyle::Plain);
        table.setSeparatorStyle(UITableViewCellSeparatorStyle::None);
        table.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::Interactive);
        table.setEstimatedRowHeight(64.0);
        // SAFETY: the controller owns the table, so it outlives the table's weak references to it.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        if !self.ivars().demo {
            let control = UIRefreshControl::new(mtm);
            // SAFETY: the controller answers `refresh:` and outlives its own table's control.
            unsafe {
                control.addTarget_action_forControlEvents(Some(self), sel!(refresh:), UIControlEvents::ValueChanged)
            };
            table.setRefreshControl(Some(&control));
        }
        let weak = Weak::from(self);
        let block = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(this) = weak.load() {
                guarded((), || this.primary());
            }
        });
        // SAFETY: the action copies the block, which holds the controller weakly.
        let action = unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), mtm) };
        let attacher = Attacher::new(mtm, self);
        let bar = Bar::new(mtm, &action, ProtocolObject::from_ref(self), &attacher.button());
        let _ = self.ivars().attacher.set(attacher);
        for part in [&*table, &*bar.root] {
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
        let weak = Weak::from(self);
        let open = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(this) = weak.load() {
                guarded((), || this.open_tasks());
            }
        });
        // SAFETY: the action copies the block, which holds the controller weakly.
        let open = unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&open), mtm) };
        bar.tasks
            .addAction_forControlEvents(&open, UIControlEvents::PrimaryActionTriggered);
        let _ = self.ivars().table.set(table);
        let _ = self.ivars().bar.set(bar);
        let weak = Weak::from(self);
        let changed = weak.clone();
        let button = crate::voice::dictation_button(
            mtm,
            self.ivars().session.clone(),
            move |text, send| {
                if let Some(this) = weak.load() {
                    this.dictated(text, send);
                }
            },
            move |dictating| {
                if let Some(this) = changed.load() {
                    this.ivars().dictating.set(dictating);
                    this.update_bar();
                }
            },
        );
        if let Some(bar) = self.ivars().bar.get() {
            bar.set_talk(&button);
        }
    }

    /// Shows the feed as it stands: the history, the title, the request cards and the bar.
    fn redraw(&self) {
        let rows = self.ivars().feed.borrow().rows(link::now());
        self.redraw_with(rows);
    }

    /// Shows the feed with `rows`, the rows it makes now.
    fn redraw_with(&self, rows: Vec<Row>) {
        let Some(table) = self.ivars().table.get() else { return };
        let stuck = self.ivars().stuck.get();
        let had = !self.ivars().rows.borrow().is_empty();
        let changed = *self.ivars().rows.borrow() != rows;
        if changed {
            self.replace_rows(table, rows);
        }
        self.show_title();
        self.show_empty(table);
        self.show_cards();
        self.show_tasks();
        self.update_bar();
        if stuck && changed {
            self.scroll_to_end(had);
        }
    }

    fn show_title(&self) {
        let feed = self.ivars().feed.borrow();
        let Some(view) = feed.view() else { return };
        if !view.title.is_empty() {
            self.setTitle(Some(&ns(&view.title)));
        }
        let agent = agent_name(&view.agent);
        let status = match view.status {
            Status::Running => lowercase_first(t("Arbeitet")),
            other => status_word(other),
        };
        let workspace = &self.ivars().workspace;
        let place = if workspace.is_empty() { &agent } else { workspace };
        let subtitle = if place.is_empty() {
            status.to_owned()
        } else {
            format!("{place} · {status}")
        };
        *self.ivars().agent.borrow_mut() = Some(agent).filter(|a| !a.is_empty());
        let item = self.navigationItem();
        if item.respondsToSelector(sel!(setSubtitle:)) {
            // SAFETY: iOS 26 added `subtitle` to UINavigationItem as an optional string, which the check confirmed.
            let _: () = unsafe { msg_send![&*item, setSubtitle: &*ns(&subtitle)] };
        } else {
            item.setPrompt(Some(&ns(&subtitle)));
        }
    }

    fn show_empty(&self, table: &UITableView) {
        let feed = self.ivars().feed.borrow();
        let mtm = self.mtm();
        let state = if !feed.loaded() || (feed.view().is_none() && self.catching_up()) {
            Some(UIContentUnavailableConfiguration::loadingConfiguration(mtm))
        } else if feed.view().is_none() && self.ivars().rows.borrow().is_empty() {
            let empty = UIContentUnavailableConfiguration::emptyConfiguration(mtm);
            empty.setImage(UIImage::systemImageNamed(&ns("bubble.left.and.bubble.right")).as_deref());
            empty.setText(Some(&ns(t("Kein Verlauf"))));
            Some(empty)
        } else {
            None
        };
        let background = state.map(|state| {
            UIContentUnavailableView::initWithConfiguration(UIContentUnavailableView::alloc(mtm), &state).into_super()
        });
        table.setBackgroundView(background.as_deref());
    }

    fn show_cards(&self) {
        let Some(bar) = self.ivars().bar.get() else { return };
        let feed = self.ivars().feed.borrow();
        let requests = feed.requests();
        let shown: Vec<(Request, Option<String>)> = (requests.iter())
            .map(|r| (r.clone(), feed.answered(r.entry).map(str::to_owned)))
            .collect();
        if *self.ivars().cards.borrow() == shown {
            drop(feed);
            return self.sync_panel();
        }
        *self.ivars().cards.borrow_mut() = shown;
        for old in bar.cards.arrangedSubviews() {
            old.removeFromSuperview();
        }
        let carded: Vec<&Request> = requests.iter().filter(|r| !card::sheet(r)).collect();
        for request in &carded {
            let weak = Weak::from(self);
            let entry = request.entry;
            let choose = move |choice: &str| {
                if let Some(this) = weak.load() {
                    let choice = choice.to_owned();
                    guarded((), || this.chosen(entry, &choice));
                }
            };
            bar.cards
                .addArrangedSubview(&card::card(self.mtm(), request, feed.answered(entry), choose));
        }
        bar.cards.setHidden(carded.is_empty());
        drop(feed);
        self.sync_panel();
    }

    fn update_bar(&self) {
        let Some(bar) = self.ivars().bar.get() else { return };
        let feed = self.ivars().feed.borrow();
        let hint = self.hint();
        let weak = Weak::from(self);
        bar.set_chip(feed.chip(link::now()), move |choice| {
            if let Some(this) = weak.load() {
                this.configure(choice);
            }
        });
        bar.update(feed.working(), feed.stopping(), self.ivars().dictating.get(), &hint);
    }

    fn row(&self, path: &NSIndexPath) -> Option<Row> {
        self.ivars()
            .rows
            .borrow()
            .get(usize::try_from(path.row()).ok()?)
            .cloned()
    }

    fn tapped(&self, path: &NSIndexPath) {
        match self.row(path) {
            Some(Row::Line(line)) if line.role == Role::Thought => {
                self.ivars().feed.borrow_mut().toggle(line.id);
                if let Some(table) = self.ivars().table.get() {
                    let paths = NSArray::from_slice(&[path]);
                    table.reloadRowsAtIndexPaths_withRowAnimation(&paths, UITableViewRowAnimation::Fade);
                }
            }
            Some(Row::Tools { id, .. }) => self.toggle_tools(id, path),
            Some(Row::Prompt {
                text,
                images,
                state: Sending::Failed | Sending::Unanswered,
            }) => {
                self.retry(&text, images);
            }
            _ => {}
        }
    }

    /// Opens or closes the group of tool calls at `path`, fading its calls in or out below it.
    fn toggle_tools(&self, id: u64, path: &NSIndexPath) {
        let Some(table) = self.ivars().table.get() else { return };
        let Ok(at) = usize::try_from(path.row()) else { return };
        let calls = |rows: &[Row]| {
            rows.iter()
                .skip(at + 1)
                .take_while(|r| matches!(r, Row::Line(l) if l.role == Role::Tool))
                .count()
        };
        let before = calls(&self.ivars().rows.borrow());
        self.ivars().feed.borrow_mut().toggle(id);
        *self.ivars().rows.borrow_mut() = self.ivars().feed.borrow().rows(link::now());
        self.ivars().heights.borrow_mut().retain(|row, _| *row <= at);
        let after = calls(&self.ivars().rows.borrow());
        let paths = |count: usize| {
            let paths: Vec<Retained<NSIndexPath>> = (at + 1..at + 1 + count)
                .filter_map(|n| NSInteger::try_from(n).ok())
                .map(|n| NSIndexPath::indexPathForRow_inSection(n, 0))
                .collect();
            NSArray::from_retained_slice(&paths)
        };
        table.beginUpdates();
        table.deleteRowsAtIndexPaths_withRowAnimation(&paths(before), UITableViewRowAnimation::Fade);
        table.insertRowsAtIndexPaths_withRowAnimation(&paths(after), UITableViewRowAnimation::Fade);
        table.reloadRowsAtIndexPaths_withRowAnimation(&NSArray::from_slice(&[path]), UITableViewRowAnimation::None);
        table.endUpdates();
    }

    /// The bar's button: sends what is typed and attached, or stops the agent while nothing is.
    fn primary(&self) {
        if self.ivars().dictating.get() && crate::voice::send_dictation(self.mtm(), &self.ivars().session) {
            return;
        }
        let Some(bar) = self.ivars().bar.get() else { return };
        let text = bar.typed();
        let picked = self.ivars().images.take();
        let mut thumbs = self.ivars().thumbs.borrow_mut();
        thumbs.extend(picked.iter().map(|p| (p.path.clone(), p.thumb.clone())));
        drop(thumbs);
        let images: Vec<(PathBuf, Option<String>)> =
            picked.into_iter().map(|picked| (picked.path, picked.name)).collect();
        if images.is_empty() && self.answer_typed(&text) {
            bar.set_typed("");
        } else if !text.is_empty() || !images.is_empty() {
            bar.set_typed("");
            self.show_images();
            self.prompt(text, images);
        } else if self.ivars().feed.borrow().working() {
            self.stop();
        }
    }

    fn prompt(&self, text: String, images: Vec<(PathBuf, Option<String>)>) {
        let paths: Vec<PathBuf> = images.iter().map(|(path, _)| path.clone()).collect();
        let key = self.ivars().feed.borrow_mut().prompt(&text, paths, link::now());
        self.ivars().stuck.set(true);
        self.redraw();
        let assets: Vec<(String, PathBuf)> = images
            .iter()
            .enumerate()
            .map(|(at, (path, _))| (image_field(at), path.clone()))
            .collect();
        let action = Action::Prompt {
            session: self.ivars().session.clone(),
            text,
            images: images
                .into_iter()
                .enumerate()
                .map(|(at, (_, name))| Image {
                    name,
                    media_type: "image/jpeg".into(),
                    field: image_field(at),
                    data: None,
                })
                .collect(),
        };
        self.send(action, assets, move |this, result| match result {
            Ok(()) => this.poll(),
            Err(_) => {
                this.ivars().feed.borrow_mut().failed(key);
                this.redraw();
            }
        });
    }

    /// Sends the text and images of a prompt that did not reach the Mac once more.
    fn retry(&self, text: &str, images: Vec<PathBuf>) {
        self.ivars().feed.borrow_mut().forget(text, &images);
        self.prompt(text.to_owned(), images.into_iter().map(|path| (path, None)).collect());
    }

    /// How many more images the next prompt takes.
    pub(super) fn room(&self) -> usize {
        attach::room(self.ivars().images.borrow().len())
    }

    /// Attaches the JPEG file at `path`, named `name`, to the next prompt, deleting it when the prompt is full.
    pub(super) fn attach(&self, path: PathBuf, thumb: Retained<UIImage>, name: Option<String>) {
        if self.room() == 0 {
            let _ = std::fs::remove_file(path);
            return;
        }
        self.ivars().images.borrow_mut().push(Picked { path, name, thumb });
        self.show_images();
    }

    fn detach(&self, at: usize) {
        let mut images = self.ivars().images.borrow_mut();
        if at < images.len() {
            let _ = std::fs::remove_file(images.remove(at).path);
        }
        drop(images);
        self.show_images();
    }

    /// Shows the thumbnails of the images attached and what the bar offers with them.
    fn show_images(&self) {
        let Some(bar) = self.ivars().bar.get() else { return };
        let thumbs: Vec<Retained<UIImage>> = self
            .ivars()
            .images
            .borrow()
            .iter()
            .map(|picked| picked.thumb.clone())
            .collect();
        let mtm = self.mtm();
        bar.set_images(&thumbs, |at| {
            let weak = Weak::from(self);
            let block = RcBlock::new(move |_: NonNull<UIAction>| {
                if let Some(this) = weak.load() {
                    guarded((), || this.detach(at));
                }
            });
            // SAFETY: the action copies the block, which holds the controller weakly.
            unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), mtm) }
        });
        self.update_bar();
    }

    /// Has the Mac run the thread with the model or effort chosen in the chip's menu, which shows it at once.
    fn configure(&self, choice: chip::Choice) {
        let (model, effort) = match choice {
            chip::Choice::Model(id) => (Some(id), None),
            chip::Choice::Effort(id) => (None, Some(id)),
        };
        self.ivars()
            .feed
            .borrow_mut()
            .configure(model.as_deref(), effort.as_deref(), link::now());
        self.update_bar();
        let action = Action::Configure {
            session: self.ivars().session.clone(),
            model,
            effort,
        };
        self.send(action, Vec::new(), |this, result| match result {
            Ok(()) => this.poll(),
            Err(why) => {
                this.ivars().feed.borrow_mut().unconfigure();
                this.update_bar();
                this.alert(&why);
            }
        });
    }

    /// Writes `action` as a command for the Mac with the files of `assets` in its record and calls `done` on the main
    /// thread with whether CloudKit stored it; the demo stores nothing and calls nothing.
    fn send(
        &self,
        action: Action,
        assets: Vec<(String, PathBuf)>,
        done: impl FnOnce(&Self, Result<(), String>) + Send + 'static,
    ) {
        if self.ivars().demo {
            return;
        }
        let done = later(self, done);
        let here = crate::app::sender(self.mtm());
        with_cloud(self.mtm(), move |cloud| {
            link::send(cloud, here, action, assets, move |stored| done(stored.map(|_| ())));
        });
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
