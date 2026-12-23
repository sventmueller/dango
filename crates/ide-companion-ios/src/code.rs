//! A text fetched from a Mac in the monospaced font: a diff with its added and removed lines tinted, a log or a file;
//! markdown files set as text. Lines never wrap, the text scrolls sideways.

mod edit;
mod text;

use std::cell::{Cell, OnceCell, RefCell};

use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use ide_companion::{Action, Detail, DiffLine, Want};
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{NSArray, NSObjectProtocol};
use objc2_ui_kit::{
    UIBarButtonItem, UIColor, UINavigationItemLargeTitleDisplayMode, UIResponder, UIScrollView, UIView,
    UIViewController,
};
use splat_i18n::t;

use crate::appearance::{guarded, ns};
use crate::on_view::OnView;
use crate::screen;
use crate::view_kit::{Text, activate};

/// An action the screen offers in its toolbar, such as having an agent fix a failed job.
pub(crate) struct Tool {
    pub(crate) title: String,
    pub(crate) action: Action,
    pub(crate) prominent: bool,
    /// Said once the Mac carried it out; without, the text is fetched again.
    pub(crate) done: Option<String>,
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
}

pub(crate) struct Ivars {
    want: Want,
    demo: bool,
    tools: Vec<Tool>,
    scroll: OnceCell<Retained<UIScrollView>>,
    content: RefCell<Option<Retained<UIView>>>,
    loaded: Cell<bool>,
    /// Counts the fetches, so an older one answering late does not replace a newer text.
    fetch: Cell<u64>,
    /// What the content shows or is being set to show, so a fetch that brings the same keeps it.
    last: RefCell<Option<(Body, Option<&'static str>, bool)>>,
    /// Counts the texts set off the main thread, so only the newest is shown.
    builds: Cell<u64>,
    /// The monospaced text while it is the content, reused for the next text.
    mono: RefCell<Option<text::Mono>>,
    on_view: RefCell<OnView>,
    /// What waits until the text is before the user.
    when_on_view: OnceCell<Box<dyn Fn()>>,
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
                self.show_tools(animated);
            });
        }

        #[unsafe(method(viewDidAppear:))]
        fn did_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            guarded((), || self.look(|on_view| on_view.front(true)));
        }

        #[unsafe(method(viewWillDisappear:))]
        fn will_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillDisappear: animated] };
            guarded((), || {
                self.look(|on_view| on_view.front(false));
                if let Some(navigation) = self.navigationController() {
                    navigation.setToolbarHidden_animated(true, animated);
                }
            });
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
            loaded: Cell::new(false),
            fetch: Cell::new(0),
            last: RefCell::new(None),
            builds: Cell::new(0),
            mono: RefCell::new(None),
            on_view: RefCell::default(),
            when_on_view: OnceCell::new(),
        });
        // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setTitle(Some(&ns(title)));
        this.navigationItem()
            .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
        edit::offer(&this, None);
        this.build(mtm);
        this.load(true);
        this
    }

    /// Calls `then` once the text is before the user, which a text that fails to load never is; the first `then` counts.
    pub(crate) fn when_on_view(&self, then: impl Fn() + 'static) {
        let _ = self.ivars().when_on_view.set(Box::new(then));
    }

    /// Takes in what `change` says and tells who waits for the text once it is on view.
    fn look(&self, change: impl FnOnce(&mut OnView) -> bool) {
        let first = change(&mut self.ivars().on_view.borrow_mut());
        if let Some(then) = self.ivars().when_on_view.get().filter(|_| first) {
            then();
        }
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
        let fetch = self.ivars().fetch.get() + 1;
        self.ivars().fetch.set(fetch);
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
                self.show_tools(true);
                return screen::empty(self, "doc.text.magnifyingglass", &reason, None);
            }
        };
        screen::clear(self);
        self.show_tools(true);
        let Some(scroll) = self.ivars().scroll.get() else {
            return;
        };
        // A toolbar shown just now enters the scroll view's insets only with the next layout.
        if let Some(root) = self.navigationController().and_then(|navigation| navigation.view()) {
            root.layoutIfNeeded();
        }
        let Shown { body, note, tail } = shown;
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
        self.look(|on_view| on_view.text(true));
    }

    fn show_markdown(&self, mtm: MainThreadMarker, scroll: &UIScrollView, markdown: &str, note: Option<&str>) {
        let column = crate::message_text::message(mtm, markdown, Text::Body, &UIColor::labelColor());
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
        self.look(|on_view| on_view.text(true));
    }

    fn set_content(&self, view: Option<Retained<UIView>>) {
        let ivars = self.ivars();
        if view.is_none() {
            ivars.last.replace(None);
            ivars.builds.set(ivars.builds.get() + 1);
            self.look(|on_view| on_view.text(false));
        }
        ivars.mono.replace(None);
        if let Some(old) = ivars.content.replace(view) {
            old.removeFromSuperview();
        }
        if let Some(scroll) = self.ivars().scroll.get() {
            scroll.setContentSize(CGSize::ZERO);
        }
    }

    /// Shows the tools in the toolbar once the text is there, hiding it when there are none.
    fn show_tools(&self, animated: bool) {
        let mtm = self.mtm();
        let loaded = self.ivars().loaded.get();
        let mut items: Vec<Retained<UIBarButtonItem>> = Vec::new();
        for (n, tool) in self.ivars().tools.iter().enumerate() {
            if !loaded {
                break;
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

    /// Has the Mac carry out tool `n`.
    fn run(&self, n: usize) {
        let Some(tool) = self.ivars().tools.get(n) else { return };
        let done = tool.done.clone();
        screen::perform(
            self,
            tool.action.clone(),
            self.ivars().demo,
            move |this: &Self, ok| match done {
                Some(done) if ok => screen::alert(this, t("Erledigt"), &done),
                Some(_) => {}
                None => this.load(false),
            },
        );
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
        | Detail::Picture(_)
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
