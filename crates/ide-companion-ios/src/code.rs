//! A text fetched from a Mac in the monospaced font: a diff with its added and removed lines tinted, a log, a
//! terminal's last lines or a file; markdown files set as text. Lines never wrap, the text scrolls sideways.

mod edit;
mod text;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier, MainThreadBound};
use ide_companion::{Action, Detail, DiffLine, Want};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{NSArray, NSNotificationCenter, NSObjectProtocol};
use objc2_ui_kit::{
    UIApplication, UIApplicationState, UIBarButtonItem, UIColor, UINavigationItemLargeTitleDisplayMode, UIResponder,
    UIScrollView, UIView, UIViewController,
};
use splat_i18n::t;

use crate::app::with_cloud;
use crate::appearance::{guarded, ns};
use crate::link;
use crate::screen;
use crate::view_kit::{Text, activate};

/// How often a text's lines are fetched again while it runs a command and the screen shows, and a terminal's, whose
/// live record the Mac has not written yet, as an older Mac does not.
const FOLLOW: Duration = Duration::from_secs(3);
/// How often a terminal's live record is read while it runs a command and the screen shows (E269).
const LIVE: Duration = Duration::from_secs(1);
/// How often a terminal is fetched by command while its live record is read, which keeps the Mac writing it: half of
/// [`ide_companion::LIVE_WATCH_MS`].
const RENEW: Duration = Duration::from_secs(10);
/// How long after a line was typed the terminal's lines are fetched again, so its output is there.
const AFTER_TYPING: Duration = Duration::from_millis(1500);

/// An action the screen offers in its toolbar, such as stopping a terminal's command.
pub(crate) struct Tool {
    pub(crate) title: String,
    pub(crate) does: Does,
    pub(crate) prominent: bool,
    pub(crate) when: When,
    /// Said once the Mac carried it out; without, the text is fetched again.
    pub(crate) done: Option<String>,
}

/// What a tool has the Mac do.
pub(crate) enum Does {
    Send(Action),
    /// Asks for a line first, then sends what `make` builds from it and the command the text names as running.
    Ask(Ask),
}

/// The alert that asks for a tool's line.
pub(crate) struct Ask {
    pub(crate) message: String,
    pub(crate) placeholder: String,
    pub(crate) confirm: String,
    pub(crate) make: Rc<dyn Fn(String, Option<String>) -> Action>,
}

/// When a tool is offered.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum When {
    Always,
    /// While the text names a running command, as Ctrl-C.
    Running,
    /// While it names none, as a terminal's shell waits.
    Idle,
}

/// What the screen shows of a detail.
#[derive(Clone, PartialEq)]
enum Body {
    Lines(Vec<String>),
    Diff(Vec<DiffLine>),
    Markdown(String),
}

/// A detail ready to be shown: its body, a note on what was left out, and whether it shows the end first.
struct Shown {
    body: Body,
    note: Option<&'static str>,
    /// It is the end of a longer text: the note goes above it and the screen opens on its last line.
    tail: bool,
    running: Option<String>,
}

pub(crate) struct Ivars {
    want: Want,
    demo: bool,
    tools: Vec<Tool>,
    scroll: OnceCell<Retained<UIScrollView>>,
    content: RefCell<Option<Retained<UIView>>>,
    /// The command the text names as running.
    running: RefCell<Option<String>>,
    loaded: Cell<bool>,
    /// The screen shows, so a running command's lines are followed.
    visible: Cell<bool>,
    /// Counts the fetches, so only the newest schedules the next one.
    round: Cell<u64>,
    /// Whether the toolbar was built for a running command, so a fetch that changes nothing keeps its buttons.
    tools_for: Cell<Option<bool>>,
    /// When the text was last fetched by command.
    fetched: Cell<Option<Instant>>,
    /// When the Mac wrote the terminal's live record last shown, in milliseconds since 1970; zero before one.
    live_at: Cell<f64>,
    /// Counts the fetches by command, so an older one answering late does not replace a newer text.
    fetch: Cell<u64>,
    /// What the content shows or is being set to show, so a fetch that brings the same keeps it.
    last: RefCell<Option<(Body, Option<&'static str>, bool)>>,
    /// Counts the texts set off the main thread, so only the newest is shown.
    builds: Cell<u64>,
    /// The monospaced text while it is the content, reused for the next text.
    mono: RefCell<Option<text::Mono>>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `CodeController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionCode"]
    #[ivars = Ivars]
    pub(crate) struct CodeController;

    unsafe impl NSObjectProtocol for CodeController {}

    impl CodeController {
        #[unsafe(method(viewWillAppear:))]
        fn will_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            guarded((), || {
                self.ivars().visible.set(true);
                self.show_tools(animated);
                self.follow();
            });
        }

        #[unsafe(method(viewWillDisappear:))]
        fn will_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillDisappear: animated] };
            guarded((), || {
                self.ivars().visible.set(false);
                if let Some(navigation) = self.navigationController() {
                    navigation.setToolbarHidden_animated(true, animated);
                }
            });
        }

        #[unsafe(method(becameActive:))]
        fn became_active(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.follow());
        }
    }
);

impl CodeController {
    /// The text `want` fetches, titled `title`, with `tools` in its toolbar; `demo` asks the demo instead of a Mac.
    pub(crate) fn new(mtm: MainThreadMarker, title: &str, want: Want, demo: bool, tools: Vec<Tool>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            want,
            demo,
            tools,
            scroll: OnceCell::new(),
            content: RefCell::new(None),
            running: RefCell::new(None),
            loaded: Cell::new(false),
            visible: Cell::new(false),
            round: Cell::new(0),
            tools_for: Cell::new(None),
            fetched: Cell::new(None),
            live_at: Cell::new(0.0),
            fetch: Cell::new(0),
            last: RefCell::new(None),
            builds: Cell::new(0),
            mono: RefCell::new(None),
        });
        // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setTitle(Some(&ns(title)));
        this.navigationItem()
            .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
        edit::offer(&this, None);
        // SAFETY: the controller answers `becameActive:`; the center holds observers weakly since iOS 9.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &this,
                sel!(becameActive:),
                Some(&ns(link::BECAME_ACTIVE)),
                None,
            );
        }
        this.build(mtm);
        this.load(true);
        this
    }

    fn build(&self, mtm: MainThreadMarker) {
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        let scroll = UIScrollView::new(mtm);
        scroll.setAlwaysBounceVertical(true);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.addSubview(&scroll);
        activate(&[
            scroll.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            scroll.bottomAnchor().constraintEqualToAnchor(&view.bottomAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
        ]);
        let weak = objc2::rc::Weak::from(self);
        screen::refresher(&scroll, move || {
            if let Some(this) = weak.load() {
                this.load(false);
            }
        });
        let _ = self.ivars().scroll.set(scroll);
    }

    /// Fetches the text again; `cover` shows the waiting state over what is there, as the pull's spinner does not.
    fn load(&self, cover: bool) {
        if cover {
            screen::loading(self);
        }
        self.ivars().round.set(self.ivars().round.get() + 1);
        let fetch = self.ivars().fetch.get() + 1;
        self.ivars().fetch.set(fetch);
        self.ivars().fetched.set(Some(Instant::now()));
        let demo = self.ivars().demo;
        screen::load(
            self,
            self.mtm(),
            self.ivars().want.clone(),
            demo,
            move |this: &Self, found| {
                if let Some(scroll) = this.ivars().scroll.get() {
                    screen::refreshed(scroll);
                }
                if this.ivars().fetch.get() != fetch {
                    return;
                }
                this.ivars().loaded.set(true);
                match found {
                    Ok(detail) => this.show(detail),
                    Err(why) => {
                        this.set_content(None);
                        let weak = objc2::rc::Weak::from(this);
                        screen::failed(this, &why, move || {
                            if let Some(this) = weak.load() {
                                this.load(true);
                            }
                        });
                    }
                }
            },
        );
    }

    fn show(&self, detail: Detail) {
        if let Detail::File(file) = &detail {
            edit::offer(self, Some(file.clone()));
        }
        let shown = match shown(detail) {
            Ok(shown) => shown,
            Err(reason) => {
                self.set_content(None);
                self.ivars().running.replace(None);
                self.update_tools();
                return screen::empty(self, "doc.text.magnifyingglass", &reason, None);
            }
        };
        screen::clear(self);
        screen::subtitle(
            &self.navigationItem(),
            shown.running.as_deref().map(|r| format!("$ {r}")).as_deref(),
        );
        self.ivars().running.replace(shown.running.clone());
        let toolbar_changed = self.update_tools();
        self.follow();
        let Some(scroll) = self.ivars().scroll.get() else {
            return;
        };
        // A toolbar shown just now enters the scroll view's insets only with the next layout.
        if toolbar_changed && let Some(root) = self.navigationController().and_then(|navigation| navigation.view()) {
            root.layoutIfNeeded();
        }
        let Shown { body, note, tail, .. } = shown;
        let key = (body, note, tail);
        let ivars = self.ivars();
        if ivars.content.borrow().is_some() && ivars.last.borrow().as_ref() == Some(&key) {
            return;
        }
        let build = ivars.builds.get() + 1;
        ivars.builds.set(build);
        ivars.last.replace(Some(key.clone()));
        let (body, note, tail) = key;
        if let Body::Markdown(markdown) = &body {
            return self.show_markdown(self.mtm(), scroll, markdown, note);
        }
        let job = text::Job::new(body, note, tail);
        let done = crate::view_kit::later(self, move |this: &Self, built: text::Built| {
            this.apply(build, &built, tail)
        });
        DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::UserInitiated))
            .exec_async(move || done(text::build(&job)));
    }

    /// Shows text `built` of build `build` unless a newer one came, keeping the reader's place; `tail` opens it on
    /// its last line.
    fn apply(&self, build: u64, built: &text::Built, tail: bool) {
        let ivars = self.ivars();
        let Some(scroll) = ivars.scroll.get().filter(|_| ivars.builds.get() == build) else {
            return;
        };
        let mtm = self.mtm();
        let width = scroll.bounds().size.width;
        let width = if width > 0.0 { width } else { 390.0 };
        let before = ivars.content.borrow().is_some().then(|| place(scroll));
        if ivars.mono.borrow().is_none() {
            let mono = text::Mono::new(mtm);
            scroll.addSubview(&mono.holder);
            self.set_content(Some(mono.holder.clone()));
            ivars.mono.replace(Some(mono));
        }
        let Some(size) = ivars.mono.borrow().as_ref().map(|mono| mono.set(mtm, built, width)) else {
            return;
        };
        scroll.setContentSize(size);
        scroll.layoutIfNeeded();
        let inset = scroll.adjustedContentInset();
        let end = (size.height - scroll.bounds().size.height + inset.bottom).max(-inset.top);
        let offset = match before {
            Some(Place { offset, at_end }) if !(tail && at_end) => CGPoint {
                x: offset.x,
                y: offset.y.min(end),
            },
            Some(Place { offset, .. }) => CGPoint { x: offset.x, y: end },
            None if tail => CGPoint { x: -inset.left, y: end },
            None => CGPoint {
                x: -inset.left,
                y: -inset.top,
            },
        };
        scroll.setContentOffset_animated(offset, false);
    }

    fn show_markdown(&self, mtm: MainThreadMarker, scroll: &UIScrollView, markdown: &str, note: Option<&str>) {
        let column = crate::thread::text::message(mtm, markdown, Text::Body, &UIColor::labelColor());
        if let Some(note) = note {
            column.addArrangedSubview(&crate::view_kit::label(
                mtm,
                note,
                &Text::Footnote.font(),
                &UIColor::secondaryLabelColor(),
                0,
            ));
        }
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll.addSubview(&column);
        let content = scroll.contentLayoutGuide();
        let frame = scroll.frameLayoutGuide();
        activate(&[
            column
                .topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 16.0),
            column
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&content.bottomAnchor(), -24.0),
            column
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 20.0),
            column
                .widthAnchor()
                .constraintEqualToAnchor_constant(&frame.widthAnchor(), -40.0),
        ]);
        self.set_content(Some(column.into_super()));
    }

    fn set_content(&self, view: Option<Retained<UIView>>) {
        let ivars = self.ivars();
        if view.is_none() {
            ivars.last.replace(None);
            ivars.builds.set(ivars.builds.get() + 1);
        }
        ivars.mono.replace(None);
        if let Some(old) = ivars.content.replace(view) {
            old.removeFromSuperview();
        }
        if let Some(scroll) = self.ivars().scroll.get() {
            scroll.setContentSize(CGSize::ZERO);
        }
    }

    /// Builds the toolbar again when whether a command runs changed since it was built; whether it did.
    fn update_tools(&self) -> bool {
        let running = self.ivars().running.borrow().is_some();
        let changed = self.ivars().tools_for.get() != Some(running);
        if changed {
            self.show_tools(true);
        }
        changed
    }

    /// Shows the tools the text allows now in the toolbar, hiding it when there are none.
    fn show_tools(&self, animated: bool) {
        let mtm = self.mtm();
        let running = self.ivars().running.borrow().is_some();
        let loaded = self.ivars().loaded.get();
        if loaded {
            self.ivars().tools_for.set(Some(running));
        }
        let mut items: Vec<Retained<UIBarButtonItem>> = Vec::new();
        for (n, tool) in self.ivars().tools.iter().enumerate() {
            let offered = match tool.when {
                When::Always => true,
                When::Running => running,
                When::Idle => !running,
            };
            if !loaded || !offered {
                continue;
            }
            let weak = objc2::rc::Weak::from(self);
            items.push(UIBarButtonItem::flexibleSpaceItem(mtm));
            items.push(screen::bar_item(mtm, &tool.title, None, tool.prominent, move || {
                if let Some(this) = weak.load() {
                    this.run(n);
                }
            }));
        }
        let any = !items.is_empty();
        if any {
            items.push(UIBarButtonItem::flexibleSpaceItem(mtm));
        }
        self.setToolbarItems_animated(Some(&NSArray::from_retained_slice(&items)), animated);
        if let Some(navigation) = self.navigationController() {
            navigation.setToolbarHidden_animated(!any, animated);
        }
    }

    fn run(&self, n: usize) {
        let Some(tool) = self.ivars().tools.get(n) else { return };
        match &tool.does {
            Does::Send(action) => self.send(action.clone(), tool.done.clone(), false),
            Does::Ask(ask) => self.ask(&tool.title, ask, tool.done.clone()),
        }
    }

    /// Has the Mac carry out `action`; `typed` waits a moment before fetching the text again, so its output is there.
    fn send(&self, action: Action, done: Option<String>, typed: bool) {
        screen::perform(self, action, self.ivars().demo, move |this: &Self, ok| match done {
            Some(done) if ok => screen::alert(this, t("Erledigt"), &done),
            Some(_) => {}
            None if typed => {
                let weak = objc2::rc::Weak::from(this);
                crate::remote::after(this.mtm(), AFTER_TYPING, move |_| {
                    if let Some(this) = weak.load() {
                        this.load(false);
                    }
                });
            }
            None => this.load(false),
        });
    }

    /// Asks for the line of tool `title` in an alert, then sends what `ask` makes of it.
    fn ask(&self, title: &str, ask: &Ask, done: Option<String>) {
        let weak = objc2::rc::Weak::from(self);
        let make = Rc::clone(&ask.make);
        screen::ask_line(self, title, &ask.message, &ask.placeholder, &ask.confirm, move |line| {
            let Some(this) = weak.load() else { return };
            let running = this.ivars().running.borrow().clone();
            this.send(make(line, running), done.clone(), true);
        });
    }

    /// Fetches the text again in a moment while it names a running command, the screen shows and the app is in front;
    /// a terminal's lines come from its live record, and by command only every [`RENEW`]. Each call starts a new
    /// round, ending the one before, so a screen shown again or a fetch answering does not run a second.
    fn follow(&self) {
        let ivars = self.ivars();
        if !self.following() {
            return;
        }
        let round = ivars.round.get() + 1;
        ivars.round.set(round);
        let live = self.live_session().is_some();
        let weak = Weak::from(self);
        crate::remote::after(self.mtm(), if live { LIVE } else { FOLLOW }, move |_| {
            let Some(this) = weak.load() else { return };
            if this.ivars().round.get() != round || !this.following() {
                return;
            }
            if live && !this.renew_due() {
                this.read_live(round);
            } else {
                this.load(false);
            }
        });
    }

    /// Whether the text is followed: the screen shows, a command runs and the app is in front.
    fn following(&self) -> bool {
        let ivars = self.ivars();
        ivars.visible.get()
            && ivars.running.borrow().is_some()
            && UIApplication::sharedApplication(self.mtm()).applicationState() == UIApplicationState::Active
    }

    /// The terminal whose live record the screen reads, outside the demo.
    fn live_session(&self) -> Option<&str> {
        match &self.ivars().want {
            Want::Terminal { session } if !self.ivars().demo => Some(session),
            _ => None,
        }
    }

    /// Whether the next look fetches by command: every [`RENEW`], or every [`FOLLOW`] while no live record came.
    fn renew_due(&self) -> bool {
        let every = if self.ivars().live_at.get() > 0.0 {
            RENEW
        } else {
            FOLLOW
        };
        self.ivars().fetched.get().is_none_or(|at| at.elapsed() >= every)
    }

    /// Reads the terminal's live record for round `round` and shows it when the Mac wrote it after the one shown.
    fn read_live(&self, round: u64) {
        let Some(session) = self.live_session() else { return };
        let mtm = self.mtm();
        let this = MainThreadBound::new(Weak::from(self), mtm);
        let mut asked = false;
        with_cloud(mtm, |cloud| {
            asked = true;
            link::live(cloud, session, move |found| {
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || this.read_live_done(round, found));
                    }
                });
            });
        });
        if !asked {
            self.follow();
        }
    }

    fn read_live_done(&self, round: u64, found: Option<(f64, Detail)>) {
        let ivars = self.ivars();
        if ivars.round.get() != round {
            return;
        }
        match found {
            Some((at, detail)) if at > ivars.live_at.get() => {
                ivars.live_at.set(at);
                self.show(detail);
            }
            _ => self.follow(),
        }
    }
}

/// What of `detail` the screen shows, or why it shows nothing.
fn shown(detail: Detail) -> Result<Shown, String> {
    match detail {
        Detail::Diff(diff) => {
            if let Some(reason) = diff.reason {
                return Err(reason);
            }
            if diff.lines.is_empty() {
                return Err(t("Keine Änderungen in dieser Datei.").to_owned());
            }
            Ok(Shown {
                note: diff.truncated.then(|| t("Der Diff ist gekürzt.")),
                tail: false,
                running: None,
                body: Body::Diff(diff.lines),
            })
        }
        Detail::Text(tail) => {
            if let Some(reason) = tail.reason {
                return Err(reason);
            }
            if tail.lines.is_empty() {
                return Err(t("Noch keine Ausgabe.").to_owned());
            }
            Ok(Shown {
                note: tail.truncated.then(|| t("Frühere Zeilen sind ausgelassen.")),
                tail: true,
                running: tail.running,
                body: Body::Lines(tail.lines),
            })
        }
        Detail::File(file) => {
            if let Some(reason) = file.reason {
                return Err(reason);
            }
            if file.text.is_empty() {
                return Err(t("Die Datei ist leer.").to_owned());
            }
            let note = file.truncated.then(|| t("Der Rest der Datei ist ausgelassen."));
            let markdown = file.path.to_ascii_lowercase().ends_with(".md");
            Ok(Shown {
                note,
                tail: false,
                running: None,
                body: if markdown {
                    Body::Markdown(file.text)
                } else {
                    Body::Lines(file.text.lines().map(str::to_owned).collect())
                },
            })
        }
        Detail::Changes(_)
        | Detail::Git(_)
        | Detail::Ci(_)
        | Detail::Folder(_)
        | Detail::Folders(_)
        | Detail::Busy(_)
        | Detail::Order(_)
        | Detail::Preview(_) => Err(t("Nichts zu zeigen.").to_owned()),
    }
}

/// Where the reader stands in the text: the scroll offset, and whether the end of the text is in view.
#[derive(Clone, Copy)]
struct Place {
    offset: CGPoint,
    at_end: bool,
}

/// Where `scroll` stands now; a reload keeps it, so a terminal's new lines carry the reader along only from the end.
fn place(scroll: &UIScrollView) -> Place {
    let offset = scroll.contentOffset();
    let inset = scroll.adjustedContentInset();
    let shown_to = offset.y + scroll.bounds().size.height - inset.bottom;
    Place {
        offset,
        at_end: shown_to >= scroll.contentSize().height - END_SLACK,
    }
}

/// How close to the end, in points, still counts as at the end.
const END_SLACK: f64 = 24.0;
