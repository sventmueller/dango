//! The screen of a terminal: its picture, what scrolls and types in it, and the bar of keys below.

mod header;
mod lines;
mod way;
mod write;

use std::cell::{Cell, OnceCell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{NSNotificationCenter, NSObjectProtocol};
use objc2_ui_kit::{
    NSObjectUIAccessibility as _, UIColor, UIGestureRecognizer, UINavigationItemLargeTitleDisplayMode, UIResponder,
    UIScrollView, UIScrollViewContentInsetAdjustmentBehavior, UIScrollViewDelegate, UITapGestureRecognizer, UIView,
    UIViewController,
};
use splat_i18n::t;

use self::header::Header;
pub(crate) use self::header::Place;
use super::bar::{Bar, Pressed};
use super::canvas::Canvas;
use super::frames::{Front, Said};
use super::keys::{BarKey, Layout, Typed};
use super::lines::Lines;
use super::reaching::{Reaching, Way};
use super::stream::Stream;
use super::view::{Scroll, Swipes};
use crate::appearance::{guarded, ns};
use crate::view_kit::activate;

/// The space left and right of the text.
const MARGIN: f64 = 4.0;

struct Parts {
    canvas: Retained<Canvas>,
    /// Lies over the canvas and takes the swipes and taps.
    scroll: Retained<UIScrollView>,
    bar: Bar,
    header: Header,
}

pub(crate) struct Ivars {
    session: String,
    place: Place,
    demo: bool,
    parts: OnceCell<Parts>,
    stream: RefCell<Option<Stream>>,
    reaching: RefCell<Reaching>,
    lines: RefCell<Lines>,
    front: RefCell<Front>,
    /// The command the list of sessions names, which says more than the name of the program in front.
    command: RefCell<Option<String>>,
    /// Ctrl is held for the next key.
    control: Cell<bool>,
    /// The screen shows, and the app is in front.
    visible: Cell<bool>,
    room: Cell<Option<(u16, u16)>>,
    swipes: RefCell<Swipes>,
    /// The scroll view is moved from here rather than by a finger.
    moving: Cell<bool>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `LiveController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionLive"]
    #[ivars = Ivars]
    pub(crate) struct LiveController;

    unsafe impl NSObjectProtocol for LiveController {}

    impl LiveController {
        #[unsafe(method(viewWillAppear:))]
        fn will_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            guarded((), || {
                self.ivars().visible.set(true);
                self.start();
            });
        }

        #[unsafe(method(viewWillDisappear:))]
        fn will_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillDisappear: animated] };
            guarded((), || self.pause());
        }

        #[unsafe(method(viewDidLayoutSubviews))]
        fn laid_out(&self) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidLayoutSubviews] };
            guarded((), || self.fit());
        }

        #[unsafe(method(becameActive:))]
        fn became_active(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let on_screen = self.viewIfLoaded().is_some_and(|view| view.window().is_some());
                self.ivars().visible.set(on_screen);
                self.start();
            });
        }

        #[unsafe(method(textSizeChanged:))]
        fn text_size_changed(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.fit());
        }

        #[unsafe(method(leftFront:))]
        fn left_front(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.pause());
        }

        #[unsafe(method(tapped:))]
        fn tapped(&self, tap: &UIGestureRecognizer) {
            guarded((), || self.tap(tap));
        }
    }

    unsafe impl UIScrollViewDelegate for LiveController {
        #[unsafe(method(scrollViewDidScroll:))]
        fn scrolled(&self, scroll: &UIScrollView) {
            guarded((), || {
                if !self.ivars().moving.get() {
                    self.swiped(scroll);
                }
            });
        }

        #[unsafe(method(scrollViewDidEndDragging:willDecelerate:))]
        fn let_go(&self, _scroll: &UIScrollView, on: bool) {
            guarded((), || {
                if !on {
                    self.place();
                }
            });
        }

        #[unsafe(method(scrollViewDidEndDecelerating:))]
        fn came_to_rest(&self, _scroll: &UIScrollView) {
            guarded((), || self.place());
        }
    }
);

impl LiveController {
    /// The screen of terminal `session` in `place`, titled `title`; `demo` shows the demo's instead of a Mac's.
    pub(crate) fn new(mtm: MainThreadMarker, session: &str, title: &str, place: Place, demo: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            session: session.to_owned(),
            place,
            demo,
            parts: OnceCell::new(),
            stream: RefCell::new(None),
            reaching: RefCell::new(Reaching::new()),
            lines: RefCell::default(),
            front: RefCell::default(),
            command: RefCell::default(),
            control: Cell::new(false),
            visible: Cell::new(false),
            room: Cell::new(None),
            swipes: RefCell::new(Swipes::new()),
            moving: Cell::new(false),
        });
        // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setHidesBottomBarWhenPushed(true);
        this.setTitle(Some(&ns(title)));
        this.navigationItem()
            .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the controller answers the selectors with one argument; the center holds observers weakly.
        unsafe {
            center.addObserver_selector_name_object(
                &this,
                sel!(becameActive:),
                Some(&ns(crate::signals::BECAME_ACTIVE)),
                None,
            );
            center.addObserver_selector_name_object(
                &this,
                sel!(textSizeChanged:),
                Some(objc2_ui_kit::UIContentSizeCategoryDidChangeNotification),
                None,
            );
            center.addObserver_selector_name_object(
                &this,
                sel!(leftFront:),
                Some(objc2_ui_kit::UIApplicationDidEnterBackgroundNotification),
                None,
            );
        }
        this.build(mtm);
        this
    }

    fn build(&self, mtm: MainThreadMarker) {
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        let canvas = Canvas::new(mtm);
        canvas.setIsAccessibilityElement(true, mtm);
        canvas.setAccessibilityLabel(Some(&ns(t("Terminal"))), mtm);
        let weak = Weak::from(self);
        canvas.on_typed(move |typed| {
            if let Some(this) = weak.load() {
                this.typed(&typed);
            }
        });
        let scroll = UIScrollView::new(mtm);
        scroll.setAlwaysBounceVertical(true);
        scroll.setDirectionalLockEnabled(true);
        scroll.setContentInsetAdjustmentBehavior(UIScrollViewContentInsetAdjustmentBehavior::Never);
        // SAFETY: the controller owns the scroll view, so it outlives the view's weak reference to its delegate.
        unsafe { scroll.setDelegate(Some(ProtocolObject::from_ref(self))) };
        // SAFETY: the controller answers `tapped:` with the recognizer and owns the view that holds it.
        let tap = unsafe {
            UITapGestureRecognizer::initWithTarget_action(
                UITapGestureRecognizer::alloc(mtm),
                Some(self),
                Some(sel!(tapped:)),
            )
        };
        scroll.addGestureRecognizer(&tap);
        let weak = Weak::from(self);
        let bar = Bar::new(mtm, move |pressed| {
            if let Some(this) = weak.load() {
                this.pressed(pressed);
            }
        });
        let foot = &bar.root;
        bound_text(foot);
        for part in [&**canvas, &**scroll, &***foot] {
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
            view.addSubview(part);
        }
        let (safe, keyboard) = (view.safeAreaLayoutGuide(), view.keyboardLayoutGuide());
        activate(&[
            canvas.topAnchor().constraintEqualToAnchor(&safe.topAnchor()),
            canvas.bottomAnchor().constraintEqualToAnchor(&foot.topAnchor()),
            (canvas.leadingAnchor()).constraintEqualToAnchor_constant(&safe.leadingAnchor(), MARGIN),
            (canvas.trailingAnchor()).constraintEqualToAnchor_constant(&safe.trailingAnchor(), -MARGIN),
            scroll.topAnchor().constraintEqualToAnchor(&canvas.topAnchor()),
            scroll.bottomAnchor().constraintEqualToAnchor(&canvas.bottomAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
            foot.leadingAnchor().constraintEqualToAnchor(&safe.leadingAnchor()),
            (foot.trailingAnchor()).constraintEqualToAnchor(&safe.trailingAnchor()),
            foot.bottomAnchor().constraintEqualToAnchor(&keyboard.topAnchor()),
        ]);
        let header = Header::new(mtm);
        self.head(&header);
        let _ = self.ivars().parts.set(Parts {
            canvas,
            scroll,
            bar,
            header,
        });
    }

    fn way(&self) -> Way {
        self.ivars().reaching.borrow().way()
    }

    fn canvas(&self) -> Option<&Canvas> {
        self.ivars().parts.get().map(|parts| &*parts.canvas)
    }

    /// Takes in the room there is now, which the keyboard and the iPhone's turns change.
    fn fit(&self) {
        let Some(canvas) = self.canvas() else { return };
        self.arrange();
        canvas.fit();
        let room = canvas.room();
        if room.is_some() && self.ivars().room.replace(room) != room {
            if let Some((columns, rows)) = room {
                self.say(Said::Size(columns, rows));
            }
            if self.way() == Way::Lines || self.ivars().demo {
                self.show_lines();
            }
        }
        canvas.setNeedsDisplay();
        self.place();
        self.start();
    }

    /// Shows the keys of the program in front, as the way and the keyboard allow, and what the terminal is doing.
    fn arrange(&self) {
        let ivars = self.ivars();
        let Some(parts) = ivars.parts.get() else { return };
        let layout = Layout::of(self.way(), self.takes_keys(), parts.canvas.isFirstResponder());
        let front = ivars.front.borrow();
        parts.bar.show(front.program, layout);
        parts.bar.set_control(ivars.control.get());
        parts
            .bar
            .root
            .setHidden(self.way() == Way::Ended || parts.canvas.isHidden());
        drop(front);
        self.name(&parts.header);
    }

    /// Whether swipes go to the program.
    fn scrolls_itself(&self) -> bool {
        self.way() == Way::Live
            && self
                .canvas()
                .is_some_and(|canvas| canvas.screen(|s| s.scrolls_itself()))
    }

    /// Puts the scroll view where the canvas is, unless a finger moves it.
    fn place(&self) {
        let ivars = self.ivars();
        let Some(Parts { canvas, scroll, .. }) = ivars.parts.get() else {
            return;
        };
        if scroll.isDragging() || scroll.isDecelerating() {
            return;
        }
        let size = scroll.bounds().size;
        let itself = self.scrolls_itself();
        let to = if itself {
            Scroll::FREE
        } else {
            let rows = canvas.screen(|screen| screen.history() + screen.rows());
            Scroll::over(rows, canvas.shown(), canvas.first(), canvas.cell().height, size.height)
        };
        ivars.moving.set(true);
        scroll.setShowsVerticalScrollIndicator(!itself);
        // Beyond the text's margins, so a screen that fits does not move sideways.
        let wide = canvas.width() + size.width - canvas.bounds().size.width;
        scroll.setContentSize(CGSize::new(wide.max(size.width), to.height));
        scroll.setContentOffset(CGPoint::new(canvas.left(), to.offset));
        ivars.moving.set(false);
        ivars.swipes.borrow_mut().placed(to.offset);
    }

    /// A finger moved the scroll view.
    fn swiped(&self, scroll: &UIScrollView) {
        let ivars = self.ivars();
        let Some(canvas) = self.canvas() else { return };
        let (offset, cell) = (scroll.contentOffset(), canvas.cell().height);
        canvas.slide(offset.x);
        if self.scrolls_itself() {
            let lines = ivars.swipes.borrow_mut().turn(offset.y, cell);
            if lines != 0 {
                self.input(canvas.screen(|s| s.wheel(lines, s.rows() / 2, s.columns() / 2)));
            }
            return;
        }
        let last = scroll.contentSize().height - scroll.bounds().size.height;
        let first = ivars.swipes.borrow_mut().look(offset.y, last, cell);
        canvas.look(first);
    }

    /// A tap brings the keyboard, and with it there clicks where the program reads the mouse.
    fn tap(&self, tap: &UIGestureRecognizer) {
        let Some(canvas) = self.canvas() else { return };
        match self.way() {
            Way::Lines => self.write(),
            Way::Live if canvas.isFirstResponder() => {
                let (line, column) = canvas.at(tap.locationInView(Some(canvas)));
                self.input(canvas.screen(|screen| screen.click(line, column)));
            }
            Way::Live => self.type_here(true),
            Way::Away | Way::Joining | Way::Ended => {}
        }
    }

    /// Brings the keyboard, with which the terminal takes this iPhone's size, or puts it away.
    fn type_here(&self, on: bool) {
        let Some(canvas) = self.canvas() else { return };
        if on {
            canvas.becomeFirstResponder();
            self.say(Said::Claim);
        } else {
            canvas.resignFirstResponder();
        }
        self.hold(false);
        self.arrange();
    }

    fn pressed(&self, pressed: Pressed) {
        match pressed {
            Pressed::Write => self.write(),
            Pressed::Keyboard => {
                let typing = self.canvas().is_some_and(|canvas| canvas.isFirstResponder());
                self.type_here(!typing);
            }
            Pressed::Key(key) if self.way() == Way::Lines => self.command(key),
            Pressed::Key(BarKey::Control) => self.hold(!self.ivars().control.get()),
            Pressed::Key(key) => self.typed(&Typed::Key(key)),
        }
    }

    fn hold(&self, control: bool) {
        self.ivars().control.set(control);
        if let Some(parts) = self.ivars().parts.get() {
            parts.bar.set_control(control);
        }
    }

    fn typed(&self, typed: &Typed) {
        let Some(canvas) = self.canvas() else { return };
        let modes = canvas.screen(super::screen::Screen::modes);
        let bytes = typed.bytes(self.ivars().control.get(), &modes);
        self.hold(false);
        let away = self.ivars().swipes.borrow_mut().follow();
        if away {
            canvas.look(None);
            self.place();
        }
        self.input(bytes);
    }

    fn input(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            self.say(Said::Input(bytes));
        }
    }

    /// Tells the server, while the terminal streams.
    fn say(&self, said: Said) {
        if self.way() == Way::Live
            && let Some(stream) = &*self.ivars().stream.borrow()
        {
            stream.say(said);
        }
    }
}

/// Keeps the text of `bar`, which has one line of room, from growing beyond it with the size in the settings.
fn bound_text(bar: &UIView) {
    // SAFETY: the category is an immutable string UIKit exports.
    bar.setMaximumContentSizeCategory(Some(unsafe { objc2_ui_kit::UIContentSizeCategoryExtraExtraExtraLarge }));
}
