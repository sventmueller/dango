//! The frame every overlay of an agent tab shares: a dimmed layer over the tab and a card in its middle with a
//! title, a close button, a scrolling list and a row of buttons. The layer keeps clicks beside the card from reaching
//! the tab, Esc closes it from anywhere in it, ⌘F shows a search that filters the list, and VoiceOver reads the card
//! as a modal group.

use std::cell::{Cell, RefCell};
use std::rc::Weak as RcWeak;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSColor, NSEvent, NSLayoutConstraint, NSLayoutConstraintOrientation, NSScrollView,
    NSStackView, NSTextField, NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::listing::{Item, Listing};
use crate::style::{bold, chat, chat_small};
use crate::ui;
use ide_ui_common::paint;
use ide_ui_common::util::{activate, guarded, pin_edges, pin_inset};

/// The card's usual width at the default text size, and the share of the tab's height it may take.
const WIDTH: f64 = 560.0;
const MAX_SHARE: f64 = 0.8;
/// The card's width in a tab too narrow for any overlay.
const NARROWEST: f64 = 240.0;
/// How much a text of a narrow card resists being narrower than it is: less than the buttons beside it.
const GIVES_WAY: f32 = 490.0;
const ESCAPE: u16 = 53;
/// The room around the list, so the scroll view cuts no border or focus ring and its scroller lies beside the controls.
const LIST_INSETS: objc2_foundation::NSEdgeInsets = objc2_foundation::NSEdgeInsets {
    top: 4.0,
    left: 4.0,
    bottom: 8.0,
    right: 16.0,
};

/// The tab under an overlay, as the layer of the overlay reaches it and what stands in it.
pub(crate) trait Covered {
    /// Whether closing the open overlay would lose something the user typed.
    fn holds_input(&self) -> bool;
    fn close_overlay(&self);
    /// Shows the search of the open overlay.
    fn reveal_search(&self);
    /// The user typed into the search of the open overlay.
    fn search_changed(&self);
    /// Shows more rows of the open overlay's list.
    fn show_more(&self);
    /// Runs the action of the button tagged `tag` in the open overlay.
    fn run_action(&self, tag: isize);
}

pub(crate) struct ShadeIvars {
    tab: RcWeak<dyn Covered>,
    card: RefCell<Option<Retained<NSBox>>>,
    /// The card's width, a number rather than a share of the layer's, so the card never makes the window wider.
    width: RefCell<Option<Retained<NSLayoutConstraint>>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Shade` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentDialogShade"]
    #[ivars = ShadeIvars]
    pub(crate) struct Shade;

    unsafe impl NSObjectProtocol for Shade {}

    impl Shade {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            guarded((), || {
                NSColor::blackColor().colorWithAlphaComponent(0.18).setFill();
                objc2_app_kit::NSBezierPath::fillRect(self.bounds());
            });
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The overridden method with arguments of its types.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || self.fit_card());
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            // SAFETY: The overridden method, which takes nothing.
            let () = unsafe { msg_send![super(self), layout] };
            guarded((), || self.wrap_texts());
        }

        /// Clicks on the card reach its controls; clicks beside it stop here. The layer fills its superview from
        /// its origin, so `point`, in the superview's coordinates, is the same in the layer's.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let on_card = guarded(false, || {
                let card = self.ivars().card.borrow().clone();
                card.is_some_and(|card| {
                    let local = card.convertPoint_fromView(point, Some(self));
                    objc2_foundation::NSPointInRect(local, card.bounds())
                })
            });
            if on_card {
                // SAFETY: The overridden method with arguments of its types.
                return unsafe { msg_send![super(self), hitTest: point] };
            }
            Some(self.retain().into_super())
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        /// A click beside the card closes the overlay, as clicking beside a popover does, unless something typed into
        /// it would be lost.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            guarded((), || {
                if !self.ivars().tab.upgrade().is_some_and(|tab| tab.holds_input()) {
                    self.close();
                }
            });
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if event.keyCode() == ESCAPE {
                guarded((), || self.close());
            } else {
                // SAFETY: The overridden method with arguments of its types.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        /// Esc in a text field of the card reaches the layer as this.
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }

        #[unsafe(method(ideDialogClose:))]
        fn close_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }

        /// ⌘F of the menu's Find item, while the overlay has the keyboard focus.
        #[unsafe(method(performTextFinderAction:))]
        fn find(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(tab) = self.ivars().tab.upgrade() {
                    tab.reveal_search();
                }
            });
        }

        #[unsafe(method(ideDialogSearch:))]
        fn search(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(tab) = self.ivars().tab.upgrade() {
                    tab.search_changed();
                }
            });
        }

        #[unsafe(method(ideDialogMore:))]
        fn more(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(tab) = self.ivars().tab.upgrade() {
                    tab.show_more();
                }
            });
        }

        #[unsafe(method(ideDialogAction:))]
        fn action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let tag = crate::ui::tag(sender);
                if let Some(tab) = self.ivars().tab.upgrade() {
                    tab.run_action(tag);
                }
            });
        }
    }
);

impl Shade {
    fn new(mtm: MainThreadMarker, tab: RcWeak<dyn Covered>) -> Retained<Shade> {
        let this = Self::alloc(mtm).set_ivars(ShadeIvars {
            tab,
            card: RefCell::new(None),
            width: RefCell::new(None),
        });
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// Makes the card as wide as an overlay is, or as the tab has room for.
    fn fit_card(&self) {
        if let Some(width) = self.ivars().width.borrow().as_ref() {
            width.setConstant((self.bounds().size.width - 32.0).clamp(NARROWEST, chat(WIDTH)));
        }
    }

    /// Wraps the texts of a card narrower than usual where their rows end, beside buttons that keep their width.
    fn wrap_texts(&self) {
        let narrow = (self.ivars().width.borrow().as_ref()).is_some_and(|width| width.constant() < chat(WIDTH));
        if narrow && let Some(card) = self.ivars().card.borrow().as_ref() {
            // AppKit lays the rows out only after the layer, and a text wrapped anew moves the ones beside it.
            for _ in 0..3 {
                card.layoutSubtreeIfNeeded();
                if !wrap_in(card) {
                    break;
                }
            }
        }
    }

    fn close(&self) {
        if let Some(tab) = self.ivars().tab.upgrade() {
            tab.close_overlay();
        }
    }
}

/// Wraps the texts under `view` at the width they have; whether one changed.
fn wrap_in(view: &NSView) -> bool {
    let mut changed = false;
    for sub in view.subviews().iter() {
        let object: &AnyObject = &sub;
        match object.downcast_ref::<NSTextField>() {
            Some(text) if text.preferredMaxLayoutWidth() > 0.0 => {
                let across = NSLayoutConstraintOrientation::Horizontal;
                if text.contentCompressionResistancePriorityForOrientation(across) != GIVES_WAY {
                    text.setContentCompressionResistancePriority_forOrientation(GIVES_WAY, across);
                    changed = true;
                }
                let width = text.frame().size.width;
                if width > 0.0 && text.preferredMaxLayoutWidth() > width + 1.0 {
                    text.setPreferredMaxLayoutWidth(width);
                    changed = true;
                }
            }
            _ => changed |= wrap_in(&sub),
        }
    }
    changed
}

/// The views of an open overlay.
pub(crate) struct Frame {
    pub(crate) shade: Retained<Shade>,
    title: String,
    /// The rows in the scrolling list.
    pub(crate) list: Retained<NSStackView>,
    /// The line above the list that says what keeps it waiting or what went wrong.
    notice: Retained<NSTextField>,
    /// The line that says the agent waits for an answer in the conversation, with the way there.
    asking: Retained<NSStackView>,
    /// The search over the list's rows, shown by ⌘F.
    search: Retained<objc2_app_kit::NSSearchField>,
    /// The row of buttons below the list.
    footer: Retained<NSStackView>,
    scroll: Retained<NSScrollView>,
    /// The rows that are built only once they show; empty while the list holds plain views.
    listing: Listing,
    /// The line at the end of the list that says the search finds none of its rows.
    nothing: RefCell<Option<Retained<NSView>>>,
    /// Whether the list shows a form, which the search leaves alone.
    form: Cell<bool>,
    /// Whether the rows on show stand for a moment longer, until the overlay that fills itself again has new ones.
    stale: Cell<bool>,
    /// The notice when the overlay began to fill itself again, such as that a change runs, which the new rows take away.
    passing: RefCell<String>,
}

impl Frame {
    /// A frame over `tab`, not shown until `show`.
    pub(crate) fn new(mtm: MainThreadMarker, tab: RcWeak<dyn Covered>, title: &str, symbol: &str) -> Frame {
        let shade = Shade::new(mtm, tab);
        let heading = ui::label(mtm, title, &bold(chat(13.0)), &paint::text());
        let close = ui::symbol_button(
            mtm,
            "xmark",
            t("Schließen"),
            chat(12.0),
            &shade,
            sel!(ideDialogClose:),
            0,
        );
        close.setTitle(&ide_ui_common::util::ns(""));
        ide_ui_common::util::set_label(&close, Some(t("Schließen")));
        let head = ui::row(
            mtm,
            8.0,
            &[
                &ui::icon(mtm, symbol, title, chat(14.0), &paint::text_muted()),
                &heading,
                &ui::spacer(mtm),
                &close,
            ],
        );
        let notice = ui::wrapping(mtm, "", &chat_small(), &paint::text_muted(), chat(WIDTH - 40.0));
        notice.setHidden(true);
        let asking = asking_line(mtm, &shade);
        let search = objc2_app_kit::NSSearchField::new(mtm);
        ui::size_control(&search, objc2_app_kit::NSControlSize::Regular);
        search.setPlaceholderString(Some(&ide_ui_common::util::ns(t("Filtern"))));
        ide_ui_common::util::set_label(&search, Some(t("Filtern")));
        // SAFETY: The shade outlives the field, which it holds through the card.
        unsafe {
            search.setTarget(Some(&shade));
            search.setAction(Some(sel!(ideDialogSearch:)));
        }
        search.setHidden(true);
        let list = ui::column(mtm, 8.0, &[]);
        let (scroll, document) = scrolling(mtm, &list);
        let footer = ui::row(mtm, 8.0, &[&ui::spacer(mtm)]);
        let column = ui::column(
            mtm,
            10.0,
            &[&head, &ui::separator(mtm), &search, &asking, &notice, &scroll, &footer],
        );
        let card = ui::framed(
            mtm,
            &column,
            &paint::border(),
            Some(&paint::window()),
            12.0,
            ui::insets(14.0, 16.0, 14.0, 16.0),
        );
        card.setAccessibilityElement(true);
        card.setAccessibilityRole(Some(ide_ui_common::constant!(objc2_app_kit::NSAccessibilityGroupRole)));
        card.setAccessibilityLabel(Some(&ide_ui_common::util::ns(title)));
        card.setAccessibilityModal(true);
        shade.addSubview(&card);
        *shade.ivars().card.borrow_mut() = Some(card.clone());
        let fits = card
            .heightAnchor()
            .constraintLessThanOrEqualToAnchor_multiplier(&shade.heightAnchor(), MAX_SHARE);
        let wide = card.widthAnchor().constraintEqualToConstant(chat(WIDTH));
        *shade.ivars().width.borrow_mut() = Some(wide.clone());
        let tall = scroll.heightAnchor().constraintEqualToAnchor(&document.heightAnchor());
        // Below the window's own size (NSLayoutPriorityWindowSizeStayPut, 500), so a long list scrolls instead of
        // making the window taller.
        tall.setPriority(490.0);
        let constraints: [Retained<NSLayoutConstraint>; 5] = [
            card.centerXAnchor().constraintEqualToAnchor(&shade.centerXAnchor()),
            card.centerYAnchor().constraintEqualToAnchor(&shade.centerYAnchor()),
            wide,
            fits,
            tall,
        ];
        activate(constraints);
        let over = objc2::rc::Weak::from(&*shade);
        crate::rescale::keep(&card, move |_| {
            if let Some(shade) = over.load() {
                shade.fit_card();
                shade.setNeedsLayout(true);
            }
        });
        Frame {
            shade,
            title: title.to_string(),
            list,
            notice,
            asking,
            search,
            footer,
            scroll,
            listing: Listing::default(),
            nothing: RefCell::new(None),
            form: Cell::new(false),
            stale: Cell::new(false),
            passing: RefCell::new(String::new()),
        }
    }

    /// Lays the frame over `root` and moves the keyboard focus into it.
    pub(crate) fn show(&self, root: &NSView) {
        root.addSubview(&self.shade);
        pin_edges(&self.shade, root);
        if let Some(window) = root.window() {
            window.makeFirstResponder(Some(&self.shade));
        }
        crate::in_view::announce(self.shade.mtm(), &self.title);
    }

    pub(crate) fn hide(&self) {
        self.shade.removeFromSuperview();
    }

    /// Shows `text` above the list, or nothing.
    pub(crate) fn set_notice(&self, text: Option<&str>) {
        self.notice
            .setStringValue(&ide_ui_common::util::ns(text.unwrap_or_default()));
        self.notice.setTextColor(Some(&paint::text_muted()));
        self.notice.setHidden(text.is_none());
    }

    /// Shows above the list what went wrong or what a form lacks, which VoiceOver hears.
    pub(crate) fn set_problem(&self, text: &str) {
        self.set_notice(Some(text));
        self.notice.setTextColor(Some(&paint::red()));
        crate::in_view::announce(self.shade.mtm(), text);
    }

    /// Shows or hides the line that says the agent waits for an answer; VoiceOver hears it when it appears.
    pub(crate) fn set_asking(&self, waits: bool) {
        if self.asking.isHidden() == !waits {
            return;
        }
        self.asking.setHidden(!waits);
        if waits {
            crate::in_view::announce(self.shade.mtm(), t("Der Agent wartet auf deine Antwort."));
        }
    }

    /// Shows a spinner in the list until its rows arrive; an overlay that fills itself again keeps the ones it has.
    pub(crate) fn set_waiting(&self) {
        if !self.stale.get() {
            self.set_rows(&[super::lines::waiting(self.shade.mtm())]);
        }
    }

    /// Keeps rows, search and place on show until the overlay, which fills itself again, has new rows.
    pub(crate) fn keep_until_filled(&self) {
        self.stale.set(true);
        *self.passing.borrow_mut() = self.notice.stringValue().to_string();
    }

    /// Puts `rows` in the list in place of the ones before.
    pub(crate) fn set_rows(&self, rows: &[Retained<NSView>]) {
        self.listing.set(Vec::new());
        self.fill(rows, false);
    }

    /// Shows the search without ⌘F over rows that list `count` entries, if these are many.
    pub(crate) fn offer_search(&self, count: usize) {
        if count >= super::listing::SEARCHED_FROM {
            self.search.setHidden(false);
        }
    }

    /// Puts the fields of a form in the list, which the search does not hide.
    pub(crate) fn set_form(&self, rows: &[Retained<NSView>]) {
        self.listing.set(Vec::new());
        self.fill(rows, true);
    }

    /// Puts `items` in the list, which builds only the rows it shows, with a search above when there are many.
    pub(crate) fn set_items(&self, items: Vec<Item>) {
        self.listing.set(items);
        self.fill(&[], false);
    }

    fn fill(&self, rows: &[Retained<NSView>], form: bool) {
        let refilled = self.stale.take();
        let from_form = self.form.replace(form);
        if refilled {
            self.set_buttons(&[]);
            if self.notice.stringValue().to_string() == *self.passing.borrow() {
                self.set_notice(None);
            }
        }
        let place = (refilled && !from_form).then(|| self.scroll.contentView().bounds().origin);
        let searching = !self.search.stringValue().to_string().is_empty();
        self.search
            .setHidden(form || !(self.listing.is_long() || searching || (refilled && !self.search.isHidden())));
        self.keeping_focus(|| {
            if self.listing.is_empty() {
                self.replace(rows);
                self.filter();
            } else {
                self.build_listing();
            }
        });
        self.shade.layoutSubtreeIfNeeded();
        let top = NSPoint::new(0.0, 0.0);
        self.scroll_to(place.unwrap_or(top));
    }

    /// Scrolls the list to `place`, or as far down as it goes.
    fn scroll_to(&self, place: NSPoint) {
        let clip = self.scroll.contentView();
        let tallest = self
            .scroll
            .documentView()
            .map_or(0.0, |document| document.frame().size.height - clip.bounds().size.height);
        clip.scrollToPoint(NSPoint::new(place.x, place.y.min(tallest.max(0.0))));
        self.scroll.reflectScrolledClipView(&clip);
    }

    fn replace(&self, rows: &[Retained<NSView>]) {
        *self.nothing.borrow_mut() = None;
        for old in self.list.arrangedSubviews().iter() {
            self.list.removeArrangedSubview(&old);
            old.removeFromSuperview();
        }
        for row in rows {
            ui::add_full_width(&self.list, row);
        }
    }

    /// Builds the rows of the listing that the search finds, up to its limit, and a button for more.
    fn build_listing(&self) {
        let mtm = self.shade.mtm();
        let (mut views, more) = self.listing.views(&self.search.stringValue().to_string());
        if views.is_empty() {
            views.push(super::lines::text(mtm, t("Nichts gefunden")));
        }
        if more > 0 {
            let title = tf("Weitere anzeigen ({})", &[&more.to_string()]);
            let button = ui::button(mtm, &title, &self.shade, sel!(ideDialogMore:), 0);
            views.push(ui::view(&ui::row(mtm, 0.0, &[&button, &ui::spacer(mtm)])));
        }
        self.replace(&views);
    }

    /// Runs `change`, and gives the keyboard focus to the overlay when the control that had it went away, so Esc and
    /// ⌘F still reach it.
    fn keeping_focus(&self, change: impl FnOnce()) {
        let focused = || {
            let responder = self.shade.window()?.firstResponder()?;
            let object: &AnyObject = &responder;
            Some(object.downcast_ref::<NSView>()?.isDescendantOf(&self.shade))
        };
        let had = focused() == Some(true);
        change();
        if had
            && focused() != Some(true)
            && let Some(window) = self.shade.window()
        {
            window.makeFirstResponder(Some(&self.shade));
        }
    }

    pub(crate) fn show_more(&self) {
        self.listing.show_more();
        self.keeping_focus(|| self.build_listing());
    }

    /// Scrolls to the end of the list, where a conversation goes on.
    pub(crate) fn scroll_to_end(&self) {
        self.shade.layoutSubtreeIfNeeded();
        self.scroll_to(NSPoint::new(0.0, f64::MAX));
    }

    /// Shows what the search finds now.
    pub(crate) fn search_changed(&self) {
        if self.listing.is_empty() {
            return self.filter();
        }
        self.listing.rewind();
        self.build_listing();
        self.shade.layoutSubtreeIfNeeded();
        self.scroll_to(NSPoint::new(0.0, 0.0));
    }

    /// Shows the search and moves the keyboard focus into it.
    pub(crate) fn reveal_search(&self) {
        if self.form.get() {
            return;
        }
        self.search.setHidden(false);
        if let Some(window) = self.shade.window() {
            window.makeFirstResponder(Some(&self.search));
        }
    }

    /// Hides the rows whose texts do not hold what the search holds, in any case, and the headings over none.
    fn filter(&self) {
        if self.form.get() {
            return;
        }
        let query = self.search.stringValue().to_string().to_lowercase();
        let query = query.trim();
        if let Some(nothing) = self.nothing.take() {
            self.list.removeArrangedSubview(&nothing);
            nothing.removeFromSuperview();
        }
        let rows = self.list.arrangedSubviews();
        let found: Vec<(bool, bool)> = rows
            .iter()
            .map(|row| {
                let mut texts = Vec::new();
                texts_of(&row, &mut texts);
                let heading = row
                    .identifier()
                    .is_some_and(|id| id.to_string() == super::lines::HEADING);
                (heading, texts.iter().any(|text| text.to_lowercase().contains(query)))
            })
            .collect();
        let shown = super::listing::shown(&found);
        for (row, shown) in rows.iter().zip(&shown) {
            row.setHidden(!query.is_empty() && !shown);
        }
        if !query.is_empty() && !shown.contains(&true) {
            let nothing = super::lines::text(self.shade.mtm(), t("Nichts gefunden"));
            ui::add_full_width(&self.list, &nothing);
            *self.nothing.borrow_mut() = Some(nothing);
        }
    }

    /// Puts `buttons` in the footer, right-aligned, in place of the ones before.
    pub(crate) fn set_buttons(&self, buttons: &[Retained<NSView>]) {
        for old in self.footer.arrangedSubviews().iter().skip(1) {
            self.footer.removeArrangedSubview(&old);
            old.removeFromSuperview();
        }
        for button in buttons {
            self.footer.addArrangedSubview(button);
        }
    }

    /// The target of the frame's buttons.
    pub(crate) fn target(&self) -> &AnyObject {
        &self.shade
    }
}

/// `list` in a scroll view that grows with it up to the card's room, with the list's top at the top.
fn scrolling(mtm: MainThreadMarker, list: &NSStackView) -> (Retained<NSScrollView>, Retained<NSView>) {
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    let document = ide_ui_common::util::flipped(mtm);
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    document.addSubview(list);
    scroll.setDocumentView(Some(&document));
    pin_inset(list, &document, ui::chat_insets(LIST_INSETS));
    activate([document
        .widthAnchor()
        .constraintEqualToAnchor(&scroll.contentView().widthAnchor())]);
    (scroll, document)
}

/// The line for a request of the agent that waits while the overlay is open: what it says, and a button that closes
/// the overlay to answer it.
fn asking_line(mtm: MainThreadMarker, shade: &Shade) -> Retained<NSStackView> {
    let said = ui::label(
        mtm,
        t("Der Agent wartet auf deine Antwort."),
        &bold(chat(12.0)),
        &paint::orange(),
    );
    let go = ui::button(mtm, t("Zur Anfrage"), shade, sel!(ideDialogClose:), 0);
    let line = ui::row(mtm, 8.0, &[&said, &ui::spacer(mtm), &go]);
    line.setHidden(true);
    line
}

/// The texts of the labels and buttons under `view`.
fn texts_of(view: &NSView, into: &mut Vec<String>) {
    let object: &AnyObject = view;
    if let Some(field) = object.downcast_ref::<NSTextField>() {
        into.push(field.stringValue().to_string());
    } else if let Some(button) = object.downcast_ref::<objc2_app_kit::NSButton>() {
        into.push(button.title().to_string());
    }
    for sub in view.subviews().iter() {
        texts_of(&sub, into);
    }
}
