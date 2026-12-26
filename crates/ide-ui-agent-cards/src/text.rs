//! Read-only rich text in a card: a TextKit 1 text view that is as tall as its text at the width it is given, so a
//! card can be measured before it is shown.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSLayoutManager, NSTextContainer, NSTextStorage, NSTextView, NSUserInterfaceLayoutDirection, NSView,
    NSViewNoIntrinsicMetric,
};
use objc2_foundation::{NSAttributedString, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString, NSURL};

use ide_ui_agent_kit::figures::Figures;
use ide_ui_common::util::{guarded, ns, with_editing};

/// The class of the timeline a card is in, which the agent tab defines.
const TIMELINE: &std::ffi::CStr = c"IDEAgentTimelineTable";

pub struct TextIvars {
    /// Owns the text system; a text view made from a container does not retain its storage.
    storage: RefCell<Option<Retained<NSTextStorage>>>,
    width: Cell<f64>,
    height: Cell<f64>,
    /// Whether AppKit is resizing the view, during which it must not scroll the timeline.
    resizing: Cell<bool>,
    streaming: RefCell<Option<super::markdown::Streaming>>,
}

define_class!(
    // SAFETY: NSTextView has no subclassing requirements and `CardText` does not implement Drop.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentCardText"]
    #[ivars = TextIvars]
    pub struct CardText;

    unsafe impl NSObjectProtocol for CardText {}

    impl CardText {
        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            NSSize::new(constant_no_metric(), self.ivars().height.get())
        }

        // Tab leaves read-only text for the view after the timeline, and ⇧Tab goes back to the timeline.
        #[unsafe(method(insertTab:))]
        fn insert_tab(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.window() {
                    window.selectNextKeyView(Some(self));
                }
            });
        }

        #[unsafe(method(insertBacktab:))]
        fn insert_backtab(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.window() {
                    window.selectPreviousKeyView(Some(self));
                }
            });
        }

        #[unsafe(method_id(nextValidKeyView))]
        fn next_valid_key_view(&self) -> Option<Retained<NSView>> {
            guarded(None, || {
                let table = self.timeline()?;
                // SAFETY: The timeline answers this message, which takes nothing and returns a view or nil.
                unsafe { msg_send![&*table, ideAgentFollowingKeyView] }
            })
        }

        #[unsafe(method_id(previousValidKeyView))]
        fn previous_valid_key_view(&self) -> Option<Retained<NSView>> {
            guarded(None, || self.timeline())
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // NSTextView scrolls its selection into view as it resizes, which would pull the timeline away from its end.
            let outer = self.ivars().resizing.get();
            self.ivars().resizing.set(true);
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.ivars().resizing.set(outer);
            guarded((), || {
                if (size.width - self.ivars().width.get()).abs() > 0.5 && size.width > 1.0 {
                    self.ivars().width.set(size.width);
                    self.measure();
                    self.invalidateIntrinsicContentSize();
                }
            });
        }

        #[unsafe(method(clickedOnLink:atIndex:))]
        fn clicked_on_link(&self, link: &AnyObject, index: usize) {
            if guarded(false, || self.open_link(link)) {
                return;
            }
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), clickedOnLink: link, atIndex: index] };
        }

        #[unsafe(method(scrollRectToVisible:))]
        fn scroll_rect_to_visible(&self, rect: NSRect) -> Bool {
            if self.ivars().resizing.get() {
                return Bool::NO;
            }
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            unsafe { msg_send![super(self), scrollRectToVisible: rect] }
        }
    }
);

fn constant_no_metric() -> f64 {
    // SAFETY: AppKit sets its constants when it loads.
    unsafe { NSViewNoIntrinsicMetric }
}

impl CardText {
    /// The text as one of the views of a card.
    pub fn as_view(&self) -> Retained<NSView> {
        let view: &NSView = self;
        view.retain()
    }

    /// `text`, laid out `width` points wide; selectable unless `selectable` is off.
    pub fn new(mtm: MainThreadMarker, text: &NSAttributedString, width: f64, selectable: bool) -> Retained<CardText> {
        let width = width.max(40.0);
        let storage = NSTextStorage::new();
        storage.setAttributedString(text);
        let layout = NSLayoutManager::new();
        storage.addLayoutManager(&layout);
        let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(width, 1.0e7));
        container.setLineFragmentPadding(0.0);
        container.setWidthTracksTextView(true);
        layout.addTextContainer(&container);
        let ivars = TextIvars {
            storage: RefCell::new(Some(storage)),
            width: Cell::new(width),
            height: Cell::new(0.0),
            resizing: Cell::new(false),
            streaming: RefCell::new(None),
        };
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, 20.0));
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSTextView's designated initializer, called once on the newly allocated object, with a container
        // that belongs to a layout manager of a storage this view keeps.
        let view: Retained<CardText> =
            unsafe { msg_send![super(this), initWithFrame: frame, textContainer: &*container] };
        // Laid out before `setSelectable`, which otherwise lays out the whole text itself and `measure` again after.
        view.measure();
        view.setEditable(false);
        view.setSelectable(selectable);
        view.setDrawsBackground(false);
        view.setRichText(true);
        view.setTextContainerInset(NSSize::new(0.0, 0.0));
        view.setVerticallyResizable(false);
        view.setHorizontallyResizable(false);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.measure();
        view
    }

    /// Text that is still arriving, such as the live answer, keeps its parser, rendered blocks and TextKit storage
    /// between updates.
    pub fn streaming(
        mtm: MainThreadMarker,
        asked: &Rc<Figures>,
        markdown: &str,
        width: f64,
        tone: super::markdown::Tone,
    ) -> Retained<CardText> {
        let (streaming, text) = super::markdown::Streaming::start(mtm, asked, markdown, width, tone);
        let view = Self::new(mtm, &text, width, true);
        *view.ivars().streaming.borrow_mut() = Some(streaming);
        view
    }

    /// Shows `text` instead, keeping as much of the user's selection as it still holds.
    pub fn set_text(&self, text: &NSAttributedString) {
        let storage = self.ivars().storage.borrow();
        let Some(storage) = storage.as_ref() else { return };
        let selected = self.selectedRange();
        with_editing(storage, || storage.setAttributedString(text));
        let start = selected.location.min(storage.length());
        self.setSelectedRange(NSRange::new(start, selected.length.min(storage.length() - start)));
        self.measure();
        self.invalidateIntrinsicContentSize();
    }

    /// How tall the text is laid out at its width.
    pub fn text_height(&self) -> f64 {
        self.ivars().height.get()
    }

    /// Replaces the affected tail while preserving the user's text selection.
    pub fn update_markdown(&self, markdown: &str) -> bool {
        let mut streaming = self.ivars().streaming.borrow_mut();
        let Some(streaming) = streaming.as_mut() else {
            return false;
        };
        let Some((text, prefix)) = streaming.render(self.mtm(), markdown, self.ivars().width.get()) else {
            return false;
        };
        let storage = self.ivars().storage.borrow();
        let Some(storage) = storage.as_ref() else { return false };
        let selected = self.selectedRange();
        with_editing(storage, || {
            storage
                .replaceCharactersInRange_withAttributedString(NSRange::new(prefix, storage.length() - prefix), &text);
        });
        let start = selected.location.min(storage.length());
        self.setSelectedRange(NSRange::new(start, selected.length.min(storage.length() - start)));
        self.measure();
        self.invalidateIntrinsicContentSize();
        true
    }

    /// Whether the text still follows an answer that is arriving.
    pub fn is_streaming(&self) -> bool {
        self.ivars().streaming.borrow().is_some()
    }

    /// Takes `markdown`, the whole of what streamed in, and stops following it, so a finished card can show the text
    /// as it is; whether it could, which it cannot once it stopped or at another width than `width`.
    pub fn finish(&self, markdown: &str, width: f64) -> bool {
        if !self.is_streaming() || (self.ivars().width.get() - width.max(40.0)).abs() >= 0.5 {
            return false;
        }
        self.update_markdown(markdown);
        if let Some(streaming) = self.ivars().streaming.borrow_mut().take() {
            streaming.want_figures(self.mtm());
        }
        true
    }

    /// Opens a link of the text as its tab does; `false` for one AppKit opens.
    fn open_link(&self, link: &AnyObject) -> bool {
        let address = match link.downcast_ref::<NSURL>() {
            Some(url) => url.absoluteString().map(|address| address.to_string()),
            None => link.downcast_ref::<NSString>().map(ToString::to_string),
        };
        let Some(address) = address else { return false };
        self.timeline().is_some_and(|table| {
            // SAFETY: The timeline answers this message, which takes the address and returns whether it opened it.
            let opened: Bool = unsafe { msg_send![&*table, ideAgentOpenLink: &*ns(&address)] };
            opened.as_bool()
        })
    }

    /// The timeline the card is in.
    fn timeline(&self) -> Option<Retained<NSView>> {
        let timeline = AnyClass::get(TIMELINE)?;
        // SAFETY: A view's superview outlives the walk, which holds each one retained.
        let mut next = unsafe { self.superview() };
        while let Some(view) = next {
            if view.isKindOfClass(timeline) {
                return Some(view);
            }
            // SAFETY: The getter only reads, and the returned superview is retained before the walk goes on.
            next = unsafe { view.superview() };
        }
        None
    }

    pub fn left_to_right(&self) {
        self.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    }

    fn measure(&self) {
        let storage = self.ivars().storage.borrow();
        let Some(storage) = storage.as_ref() else { return };
        let layouts = storage.layoutManagers();
        let Some(layout) = layouts.firstObject() else { return };
        let containers = layout.textContainers();
        let Some(container) = containers.firstObject() else {
            return;
        };
        let size = NSSize::new(self.ivars().width.get(), 1.0e7);
        // A new size invalidates the layout of the whole text, so a streamed tail at the same width lays out only
        // itself.
        if container.size() != size {
            container.setSize(size);
        }
        layout.ensureLayoutForTextContainer(&container);
        let used = layout.usedRectForTextContainer(&container);
        self.ivars().height.set(used.size.height.ceil().max(1.0));
    }
}
