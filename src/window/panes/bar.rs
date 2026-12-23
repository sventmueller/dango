//! The tab bar of a pane, drawn like Xcode's editor tabs (E145). It shows only while a pane of its window tab holds
//! more than one document; a tab selects its document, closes it, and drags it along the bar, into another pane or to
//! a pane's edge.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityRadioButtonRole, NSAccessibilityTabButtonSubrole, NSAccessibilityTabGroupRole,
    NSBezierPath, NSBox, NSBoxType, NSButton, NSColor, NSEvent, NSFont, NSFontManager, NSFontTraitMask, NSImageView,
    NSLayoutConstraint, NSLineBreakMode, NSMenu, NSStackView, NSTextField, NSTrackingArea, NSTrackingAreaOptions,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSNumber, NSObjectProtocol, NSPoint, NSRect};
use splat_i18n::{t, tf};

use super::Side;
use super::strip::Strip;
use crate::util::{activate, constant, guarded, item, ns, pin_sides, separator, set_target, symbol, symbol_button};
use crate::window::tab_status;
use crate::window::tabs::Document;
use crate::window::{TabId, WindowController};
use ide_ui_common::ui_size;
use ide_ui_common::workspace_host::AgentStatus;

/// The height of a pane's bar, the window's own tab bar's: its capsule and the room around it.
pub(super) const BAR_HEIGHT: f64 = 40.0;
/// The height of the capsule that holds the tabs.
const TRACK_HEIGHT: f64 = 30.0;
/// How far the capsule keeps from the bar's top.
const TRACK_TOP: f64 = 4.0;
const TAB_HEIGHT: f64 = 26.0;
const MIN_TAB_WIDTH: f64 = 60.0;
const TITLE_POINTS: f64 = 13.0;
/// The size of a tab's close symbol and of the dot of unsaved changes in its place.
const CLOSE_POINTS: f64 = 9.0;
/// The size of the dot that tells whether an agent works or waits.
const STATUS_POINTS: f64 = 6.0;

pub(crate) struct TabIvars {
    id: TabId,
    target: Weak<WindowController>,
    title: Retained<NSTextField>,
    icon: Retained<NSImageView>,
    close: Retained<NSButton>,
    /// The dot that tells whether an agent works or waits.
    status: Retained<NSImageView>,
    /// What the dot stands for.
    shown_status: Cell<AgentStatus>,
    selected: Cell<bool>,
    hovered: Cell<bool>,
    dirty: Cell<bool>,
    preview: Cell<bool>,
    /// Whether the mouse moved since it went down on the tab, so letting go drops it.
    dragged: Cell<bool>,
    /// Whether the tab's pane is the active one, where its selected tab shows the accent.
    active_bar: Cell<bool>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `PaneTab` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPaneTab"]
    #[ivars = TabIvars]
    pub(crate) struct PaneTab;

    unsafe impl NSObjectProtocol for PaneTab {}

    impl PaneTab {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _rect: NSRect) {
            guarded((), || self.draw_background());
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            guarded((), || {
                self.ivars().dragged.set(false);
                let count = event.clickCount();
                self.with_target(|target, id| target.panes().tab_clicked(id, count));
            });
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            guarded((), || {
                self.ivars().dragged.set(true);
                let point = event.locationInWindow();
                self.with_target(|target, id| target.panes().drag_tab(id, point));
            });
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            guarded((), || {
                if self.ivars().dragged.replace(false) {
                    let point = event.locationInWindow();
                    self.with_target(|target, id| target.panes().drop_tab(id, point));
                }
            });
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, _event: &NSEvent) {
            guarded((), || self.with_target(|target, id| target.tabs().close(id)));
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            guarded((), || self.set_hovered(true));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            guarded((), || self.set_hovered(false));
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            guarded((), || self.track());
            // SAFETY: The superclass's implementation, with this method's signature.
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, _event: &NSEvent) -> Option<Retained<NSMenu>> {
            guarded(None, || Some(self.context_menu()))
        }

        #[unsafe(method(ideKeepThisTab:))]
        fn keep_this(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.with_target(|target, id| target.tabs().keep(id)));
        }

        #[unsafe(method(ideCloseThisTab:))]
        fn close_this(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.with_target(|target, id| target.tabs().close(id)));
        }

        #[unsafe(method(ideCloseOtherTabs:))]
        fn close_others(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.with_target(|target, id| target.panes().close_other_tabs(id)));
        }

        #[unsafe(method(ideSplitTabRight:))]
        fn split_right(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.with_target(|target, id| target.panes().split_off(id, Side::Right)));
        }

        #[unsafe(method(ideSplitTabBelow:))]
        fn split_below(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.with_target(|target, id| target.panes().split_off(id, Side::Below)));
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            guarded(false, || {
                self.with_target(|target, id| target.panes().tab_clicked(id, 1));
                true
            })
        }
    }
);

impl PaneTab {
    fn new(mtm: MainThreadMarker, target: &WindowController, id: TabId) -> Retained<PaneTab> {
        let title = NSTextField::labelWithString(&ns(""), mtm);
        title.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        title.setContentCompressionResistancePriority_forOrientation(
            200.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        let close = symbol_button(
            mtm,
            "xmark",
            t("Schließen"),
            CLOSE_POINTS,
            Some(target),
            sel!(ideCloseTabButton:),
        );
        close.setTag(id.tag());
        let status = NSImageView::new(mtm);
        status.setImage(symbol("circle.fill", "").as_deref());
        status.setHidden(true);
        let icon = NSImageView::new(mtm);
        crate::util::hide_from_voiceover(&icon);
        crate::util::hide_from_voiceover(&status);
        let ivars = TabIvars {
            id,
            target: Weak::from(target),
            title,
            icon,
            close,
            status,
            shown_status: Cell::default(),
            selected: Cell::new(false),
            hovered: Cell::new(false),
            dirty: Cell::new(false),
            preview: Cell::new(false),
            dragged: Cell::new(false),
            active_bar: Cell::new(false),
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.lay_out();
        ui_size::keep(&*this, ui_size::Aspect::Layout, |tab| tab.size_parts());
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(constant!(NSAccessibilityRadioButtonRole)));
        this.setAccessibilitySubrole(Some(constant!(NSAccessibilityTabButtonSubrole)));
        this.speak_selected(false);
        this
    }

    /// The icon, title and state in the middle, the close button at the leading edge, as the window's own tabs have
    /// them.
    fn lay_out(&self) {
        let ivars = self.ivars();
        let stack = NSStackView::new(self.mtm());
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        ui_size::follow_spacing(&stack, ide_ui_common::style::space::SNUG);
        for view in [&*ivars.icon as &NSView, &ivars.title, &ivars.status] {
            stack.addArrangedSubview(view);
        }
        for view in [&*stack as &NSView, &ivars.close] {
            self.addSubview(view);
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
        }
        let centred = stack.centerXAnchor().constraintEqualToAnchor(&self.centerXAnchor());
        centred.setPriority(700.0);
        let height = self.heightAnchor().constraintEqualToConstant(TAB_HEIGHT);
        let width = self.widthAnchor().constraintGreaterThanOrEqualToConstant(MIN_TAB_WIDTH);
        ui_size::follow_length(&height, TAB_HEIGHT);
        ui_size::follow_length(&width, MIN_TAB_WIDTH);
        activate([
            ivars
                .close
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&self.leadingAnchor(), 8.0),
            ivars
                .close
                .centerYAnchor()
                .constraintEqualToAnchor(&self.centerYAnchor()),
            stack.centerYAnchor().constraintEqualToAnchor(&self.centerYAnchor()),
            centred,
            stack
                .leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&ivars.close.trailingAnchor(), 4.0),
            stack
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&self.trailingAnchor(), -8.0),
            height,
            width,
        ]);
    }

    /// Gives the title, the close symbol and the dot their sizes at the interface size.
    fn size_parts(&self) {
        let ivars = self.ivars();
        ivars.title.setFont(Some(&self.title_font()));
        let points = |size: f64| {
            objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(
                ui_size::scaled(size),
                constant!(objc2_app_kit::NSFontWeightRegular),
            )
        };
        ivars.close.setSymbolConfiguration(Some(&points(CLOSE_POINTS)));
        ivars.status.setSymbolConfiguration(Some(&points(STATUS_POINTS)));
    }

    /// The title's font: italic for the preview.
    fn title_font(&self) -> Retained<NSFont> {
        let regular = ui_size::system(TITLE_POINTS);
        if self.ivars().preview.get() {
            NSFontManager::sharedFontManager(self.mtm())
                .convertFont_toHaveTrait(&regular, NSFontTraitMask::ItalicFontMask)
        } else {
            regular
        }
    }

    pub(super) fn id(&self) -> TabId {
        self.ivars().id
    }

    /// Shows what `document` is: its icon, title, unsaved changes, whether it is the preview, and its state.
    fn show(&self, document: &Document, selected: bool, active: bool) {
        let ivars = self.ivars();
        let title = document.title();
        if ivars.title.stringValue().to_string() != title {
            ivars.title.setStringValue(&ns(&title));
            let close = tf("{} schließen", &[&title]);
            ivars.close.setToolTip(Some(&ns(&close)));
            crate::util::set_label(&ivars.close, Some(&close));
        }
        ivars.icon.setImage(document.icon().as_deref());
        ivars.dirty.set(document.dirty());
        let preview = document.is_preview();
        if ivars.preview.replace(preview) != preview {
            ivars.title.setFont(Some(&self.title_font()));
        }
        ivars.shown_status.set(document.status());
        let color = tab_status::colour(document.status());
        ivars.status.setHidden(color.is_none());
        ivars.status.setContentTintColor(color.as_deref());
        ivars.selected.set(selected);
        ivars.active_bar.set(active);
        self.speak_selected(selected);
        self.describe();
        self.refresh();
    }

    fn with_target(&self, f: impl FnOnce(&WindowController, TabId)) {
        if let Some(target) = self.ivars().target.load() {
            f(&target, self.ivars().id);
        }
    }

    fn set_hovered(&self, hovered: bool) {
        self.ivars().hovered.set(hovered);
        self.refresh();
    }

    /// VoiceOver reads a tab as on or off from its value, as it reads AppKit's own tabs.
    fn speak_selected(&self, selected: bool) {
        self.setAccessibilitySelected(selected);
        // SAFETY: A radio button's value is a number, the type AppKit expects of it.
        unsafe { self.setAccessibilityValue(Some(&NSNumber::new_bool(selected))) };
    }

    /// The tab's words for VoiceOver: its title, what its dot means while one shows, and whether it is a preview.
    fn describe(&self) {
        let ivars = self.ivars();
        let mut title = ivars.title.stringValue().to_string();
        if let Some(words) = tab_status::words(ivars.shown_status.get()) {
            title = format!("{title}, {words}");
        }
        if ivars.preview.get() {
            self.setAccessibilityLabel(Some(&ns(&tf("{}, Vorschau", &[&title]))));
            self.setToolTip(Some(&ns(t(
                "Vorschau: Die nächste Datei, die du mit einem Klick öffnest, ersetzt diesen Tab. Ein Doppelklick behält ihn.",
            ))));
        } else {
            self.setAccessibilityLabel(Some(&ns(&title)));
            self.setToolTip(None);
        }
    }

    /// The close symbol shows on hover; a dot stands for unsaved changes otherwise; the title is fainter when the tab
    /// is in the background.
    fn refresh(&self) {
        let ivars = self.ivars();
        let (name, visible) = match (ivars.hovered.get(), ivars.dirty.get()) {
            (true, _) => ("xmark", true),
            (false, true) => ("circle.fill", true),
            (false, false) => ("xmark", false),
        };
        ivars.close.setImage(symbol(name, t("Schließen")).as_deref());
        ivars.close.setHidden(!visible);
        ivars.close.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        let color = if ivars.selected.get() {
            NSColor::labelColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        ivars.title.setTextColor(Some(&color));
        self.setNeedsDisplay(true);
    }

    /// The tab in front of its pane on a raised plate, as the window's own tab bar draws it, fainter in a pane that is
    /// not the active one; a tab under the pointer slightly shaded.
    fn draw_background(&self) {
        let ivars = self.ivars();
        let bounds = self.bounds();
        let radius = bounds.size.height / 2.0;
        let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, radius, radius);
        if ivars.selected.get() {
            let plate = NSColor::controlBackgroundColor();
            let plate = if ivars.active_bar.get() {
                plate
            } else {
                plate.colorWithAlphaComponent(0.6)
            };
            plate.setFill();
            path.fill();
            NSColor::separatorColor().setStroke();
            path.setLineWidth(0.5);
            path.stroke();
        } else if ivars.hovered.get() {
            NSColor::quaternarySystemFillColor().setFill();
            path.fill();
        }
    }

    fn track(&self) {
        for area in self.trackingAreas().iter() {
            self.removeTrackingArea(&area);
        }
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: The tracking area sends its events to this view, which answers them, and lives as long as the view.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                self.bounds(),
                options,
                Some(self),
                None,
            )
        };
        self.addTrackingArea(&area);
    }

    fn context_menu(&self) -> Retained<NSMenu> {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let add = |title: &str, action, enabled: bool| {
            let entry = item(mtm, title, Some(action), "");
            set_target(&entry, self);
            entry.setEnabled(enabled);
            menu.addItem(&entry);
        };
        if self.ivars().preview.get() {
            add(t("Tab behalten"), sel!(ideKeepThisTab:), true);
            menu.addItem(&separator(mtm));
        }
        let several = self
            .ivars()
            .target
            .load()
            .is_some_and(|target| target.panes().holds_more(self.ivars().id));
        add(t("Tab schließen"), sel!(ideCloseThisTab:), true);
        add(t("Andere Tabs schließen"), sel!(ideCloseOtherTabs:), several);
        menu.addItem(&separator(mtm));
        add(t("Rechts teilen"), sel!(ideSplitTabRight:), several);
        add(t("Unten teilen"), sel!(ideSplitTabBelow:), several);
        menu
    }
}

/// The accent over the part of a pane, or the bar, a dragged tab would drop into.
pub(super) fn drop_highlight(mtm: MainThreadMarker) -> Retained<NSBox> {
    let drop = NSBox::new(mtm);
    drop.setBoxType(NSBoxType::Custom);
    drop.setBorderWidth(0.0);
    drop.setCornerRadius(6.0);
    drop.setFillColor(&NSColor::controlAccentColor().colorWithAlphaComponent(0.18));
    drop.setTitlePosition(objc2_app_kit::NSTitlePosition::NoTitle);
    drop.setHidden(true);
    drop
}

pub(super) struct PaneBar {
    pub(super) view: Retained<NSView>,
    /// The "+" that opens a new tab in the pane.
    pub(super) plus: Retained<NSButton>,
    strip: Retained<Strip>,
    items: RefCell<Vec<Retained<PaneTab>>>,
    drop: Retained<NSBox>,
    height: Retained<NSLayoutConstraint>,
}

impl PaneBar {
    /// The bar of the pane numbered `number`, whose × closes the pane and whose "+" opens a new tab in it: a capsule
    /// of tabs of equal width between them, drawn like the window's own tab bar, with a line below.
    pub(super) fn new(mtm: MainThreadMarker, number: usize) -> PaneBar {
        let view = NSView::new(mtm);
        view.setAccessibilityElement(true);
        view.setAccessibilityRole(Some(constant!(NSAccessibilityTabGroupRole)));
        view.setAccessibilityLabel(Some(&ns(t("Tabs"))));
        let close = ui_size::symbol_button(mtm, "xmark", t("Bereich schließen"), 11.0, None, sel!(ideClosePane:));
        close.setTag(isize::try_from(number).unwrap_or(0));
        close.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        crate::util::set_label(&close, Some(t("Bereich schließen")));
        let plus = ui_size::symbol_button(mtm, "plus", t("Neuer Tab …"), 13.0, None, sel!(ideNewTabInPane:));
        plus.setTag(isize::try_from(number).unwrap_or(0));
        plus.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        crate::util::set_label(&plus, Some(t("Neuer Tab …")));
        let track = NSBox::new(mtm);
        track.setBoxType(NSBoxType::Custom);
        track.setBorderWidth(0.0);
        ui_size::keep(&*track, ui_size::Aspect::Layout, |track| {
            track.setCornerRadius(ui_size::scaled(TRACK_HEIGHT) / 2.0);
        });
        track.setFillColor(&NSColor::quaternarySystemFillColor());
        track.setTitlePosition(objc2_app_kit::NSTitlePosition::NoTitle);
        track.setContentViewMargins(objc2_foundation::NSSize::new(0.0, 0.0));
        let strip = Strip::new(mtm, MIN_TAB_WIDTH);
        let line = NSBox::new(mtm);
        line.setBoxType(NSBoxType::Separator);
        let drop = drop_highlight(mtm);
        for part in [&*drop as &NSView, &close, &track, &strip, &plus, &line] {
            view.addSubview(part);
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
        }
        let height = view.heightAnchor().constraintEqualToConstant(0.0);
        ui_size::keep(&*height, ui_size::Aspect::Length, |height| {
            if height.constant() > 0.0 {
                height.setConstant(ui_size::scaled(BAR_HEIGHT));
            }
        });
        let track_top = track
            .topAnchor()
            .constraintEqualToAnchor_constant(&view.topAnchor(), TRACK_TOP);
        let track_height = track.heightAnchor().constraintEqualToConstant(TRACK_HEIGHT);
        ui_size::follow_length(&track_top, TRACK_TOP);
        ui_size::follow_length(&track_height, TRACK_HEIGHT);
        let inset = (TRACK_HEIGHT - TAB_HEIGHT) / 2.0;
        pin_sides(&strip, &track, inset);
        pin_sides(&line, &view, 0.0);
        activate([
            drop.leadingAnchor().constraintEqualToAnchor(&track.leadingAnchor()),
            drop.trailingAnchor().constraintEqualToAnchor(&track.trailingAnchor()),
            drop.topAnchor().constraintEqualToAnchor(&track.topAnchor()),
            drop.bottomAnchor().constraintEqualToAnchor(&track.bottomAnchor()),
            close
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&view.leadingAnchor(), 10.0),
            close.centerYAnchor().constraintEqualToAnchor(&track.centerYAnchor()),
            track
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&close.trailingAnchor(), 8.0),
            track
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&plus.leadingAnchor(), -8.0),
            plus.trailingAnchor()
                .constraintEqualToAnchor_constant(&view.trailingAnchor(), -10.0),
            plus.centerYAnchor().constraintEqualToAnchor(&track.centerYAnchor()),
            track_top,
            track_height,
            strip.centerYAnchor().constraintEqualToAnchor(&track.centerYAnchor()),
            line.bottomAnchor().constraintEqualToAnchor(&view.bottomAnchor()),
            height.clone(),
        ]);
        view.setHidden(true);
        PaneBar {
            view,
            plus,
            strip,
            items: RefCell::new(Vec::new()),
            drop,
            height,
        }
    }

    /// Shows the bar, or folds it away to no height.
    pub(super) fn set_shown(&self, shown: bool) {
        if self.view.isHidden() == shown {
            self.view.setHidden(!shown);
            self.height
                .setConstant(if shown { ui_size::scaled(BAR_HEIGHT) } else { 0.0 });
        }
    }

    /// Names the bar for VoiceOver, such as "Bereich 2 von 3".
    pub(super) fn set_label(&self, label: &str) {
        self.view.setAccessibilityLabel(Some(&ns(label)));
    }

    /// Gives the bar a tab for each of `documents`, in their order, `selected` the one in front; `active` for the
    /// active pane of several.
    pub(super) fn show(&self, target: &WindowController, documents: &[Rc<Document>], selected: usize, active: bool) {
        let mut items = self.items.borrow_mut();
        let same = items.len() == documents.len() && items.iter().zip(documents).all(|(item, doc)| item.id() == doc.id);
        if !same {
            for item in items.iter() {
                self.strip.tabs().removeArrangedSubview(item);
            }
            let mut kept: Vec<Retained<PaneTab>> = Vec::with_capacity(documents.len());
            for doc in documents {
                let found = items.iter().position(|item| item.id() == doc.id);
                let item = match found {
                    Some(index) => items.remove(index),
                    None => PaneTab::new(target.mtm(), target, doc.id),
                };
                kept.push(item);
            }
            for gone in items.drain(..) {
                gone.removeFromSuperview();
            }
            for item in &kept {
                self.strip.tabs().addArrangedSubview(item);
            }
            *items = kept;
        }
        for (index, (item, doc)) in items.iter().zip(documents).enumerate() {
            item.show(doc, index == selected, active);
        }
        self.strip.show(items.get(selected).map(|item| &**item as &NSView));
    }

    /// Shows or hides the accent that tells a dragged tab would drop into this bar.
    pub(super) fn highlight(&self, on: bool) {
        self.drop.setHidden(!on);
    }

    /// Whether `point`, in window coordinates, lies on the bar while it shows.
    pub(super) fn holds(&self, point: NSPoint) -> bool {
        let local = self.view.convertPoint_fromView(point, None);
        !self.view.isHidden() && objc2_foundation::NSPointInRect(local, self.view.bounds())
    }

    /// Where among the tabs one dropped at `point`, in window coordinates, goes, leaving out the tab `id`.
    pub(super) fn index_at(&self, point: NSPoint, id: TabId) -> usize {
        let x = self.strip.tabs().convertPoint_fromView(point, None).x;
        self.items
            .borrow()
            .iter()
            .filter(|item| item.id() != id)
            .filter(|item| {
                let frame = item.frame();
                x > frame.origin.x + frame.size.width / 2.0
            })
            .count()
    }
}
