//! The panel of a rewriting over the text (E571): the field for the instruction, the proposal as a diff to the
//! passage, what is going on, which model writes, and the buttons. What the user does in it goes to the editor as
//! `ideRewriteControl:`, with a tag for each command.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSApplication, NSBackgroundColorAttributeName, NSBezelStyle, NSBox,
    NSBoxType, NSButton, NSColor, NSControl, NSControlTextEditingDelegate, NSCursor, NSEvent, NSEventModifierFlags,
    NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSLayoutAttribute, NSLayoutConstraint,
    NSLayoutConstraintOrientation, NSLineBreakMode, NSMutableParagraphStyle, NSParagraphStyleAttributeName,
    NSScrollView, NSScroller, NSScrollerStyle, NSStackView, NSTextField, NSTextFieldDelegate, NSTextView,
    NSTitlePosition, NSUserInterfaceLayoutDirection, NSUserInterfaceLayoutOrientation, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWorkspace,
};
use objc2_foundation::{
    NSMutableAttributedString, NSNotification, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString,
};
use splat_i18n::t;

use ide_document::merge::LineChange;

use super::diff::Sheet;
use super::flow::{Note, Offers};
use super::place;
use crate::style::code_font;
use crate::util::{activate, auto_layout, constant, framed_field, guarded, label, ns, pin_sides, set_action};
use ide_ui_common::style::{SMALL, space, symbol};
use ide_ui_common::{paint, scale, ui_size};

/// Room between the panel's edge and what is in it.
const PADDING: f64 = space::M;
/// Room above and below the lines of the proposal.
const INSET: f64 = space::XS;
/// The width of the mark beside the passage.
pub(crate) const MARK: f64 = 3.0;

/// What the user can do in the panel, as the tags of its buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Send = 1,
    Stop = 2,
    Accept = 3,
    Drop = 4,
}

impl Command {
    pub(crate) fn of(tag: isize) -> Option<Command> {
        [Command::Send, Command::Stop, Command::Accept, Command::Drop]
            .into_iter()
            .find(|command| *command as isize == tag)
    }
}

pub(crate) struct Views {
    pub(crate) field: Retained<NSTextField>,
    pub(crate) send: Retained<NSButton>,
    pub(crate) stop: Retained<NSButton>,
    pub(crate) proposal: Retained<NSScrollView>,
    pub(crate) note: Retained<NSTextField>,
    pub(crate) model: Retained<NSTextField>,
    pub(crate) discard: Retained<NSButton>,
    pub(crate) accept: Retained<NSButton>,
    /// Everything in the panel, one below the other.
    stack: Retained<NSStackView>,
    proposal_height: Retained<NSLayoutConstraint>,
    /// The bar beside the lines of the passage.
    pub(crate) mark: Retained<NSBox>,
}

pub(crate) struct PanelIvars {
    editor: Weak<NSView>,
    views: RefCell<Option<Views>>,
    /// The proposal on view, for drawing it again in another size or contrast.
    sheet: RefCell<Option<Sheet>>,
    font_size: Cell<f64>,
    /// Whether an instruction can be sent now.
    sends: Cell<bool>,
}

define_class!(
    // SAFETY: NSBox has no subclassing requirements and `Panel` does not implement Drop.
    #[unsafe(super(NSBox))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDERewritePanel"]
    #[ivars = PanelIvars]
    pub(crate) struct Panel;

    unsafe impl NSObjectProtocol for Panel {}

    unsafe impl NSControlTextEditingDelegate for Panel {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, command: Sel) -> bool {
            guarded(false, || self.take_key(command))
        }

        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _notification: &NSNotification) {
            guarded((), || self.follow_field());
        }
    }

    unsafe impl NSTextFieldDelegate for Panel {}

    impl Panel {
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.press(|views| &views.discard));
        }

        /// The panel's shortcut counts while the keyboard is in it or in its editor, not elsewhere in the window.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            // SAFETY: The overridden method with an argument of its type, which objc2 checks in debug builds.
            guarded(false, || self.has_keyboard()) && unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            guarded((), || self.addCursorRect_cursor(self.bounds(), &NSCursor::arrowCursor()));
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // SAFETY: The overridden method without arguments, which objc2 checks in debug builds.
            let () = unsafe { msg_send![super(self), viewDidChangeEffectiveAppearance] };
            guarded((), || self.draw_proposal());
        }
    }
);

impl Panel {
    /// The panel for `editor`, whose text has `font_size`, with the field asking for `placeholder`.
    pub(crate) fn new(mtm: MainThreadMarker, editor: &NSView, font_size: f64, placeholder: &str) -> Retained<Panel> {
        let this = Self::alloc(mtm).set_ivars(PanelIvars {
            editor: Weak::from(editor),
            views: RefCell::new(None),
            sheet: RefCell::new(None),
            font_size: Cell::new(font_size),
            sends: Cell::new(true),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(place::width(600.0), 100.0));
        // SAFETY: NSBox's designated initializer, called once on the newly allocated object.
        let this: Retained<Panel> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.build(mtm, editor, placeholder);
        this
    }

    fn build(&self, mtm: MainThreadMarker, editor: &NSView, placeholder: &str) {
        let material = NSVisualEffectView::new(mtm);
        material.setMaterial(NSVisualEffectMaterial::Popover);
        material.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
        material.setState(NSVisualEffectState::Active);
        self.setBoxType(NSBoxType::Custom);
        self.setTitlePosition(NSTitlePosition::NoTitle);
        // The box's own ground keeps the code below from shining through the material into the proposal.
        self.setFillColor(&paint::editor());
        self.setBorderColor(&paint::border());
        self.setBorderWidth(1.0);
        self.setCornerRadius(8.0);
        self.setContentViewMargins(NSSize::new(0.0, 0.0));
        self.setContentView(Some(&material));
        self.setAccessibilityElement(true);
        self.setAccessibilityRole(Some(constant!(NSAccessibilityGroupRole)));
        self.setAccessibilityLabel(Some(&ns(t("Mit AI umschreiben"))));
        let views = views(mtm, editor);
        views.field.setPlaceholderString(Some(&ns(placeholder)));
        // SAFETY: The field holds its delegate weakly, and the panel holds the field.
        unsafe { views.field.setDelegate(Some(ProtocolObject::from_ref(self))) };
        material.addSubview(&views.stack);
        auto_layout(&[&views.stack]);
        pin_sides(&views.stack, &material, PADDING);
        activate([views
            .stack
            .topAnchor()
            .constraintEqualToAnchor_constant(&material.topAnchor(), PADDING)]);
        *self.ivars().views.borrow_mut() = Some(views);
        self.follow_fonts();
        self.update(
            Offers {
                send: true,
                stop: false,
                accept: false,
            },
            None,
        );
    }

    /// Runs `f` with its views.
    pub(crate) fn with<R>(&self, f: impl FnOnce(&Views) -> R) -> Option<R> {
        self.ivars().views.borrow().as_ref().map(f)
    }

    /// The instruction in the field, without the blanks around it.
    pub(crate) fn instruction(&self) -> String {
        self.with(|views| views.field.stringValue().to_string().trim().to_string())
            .unwrap_or_default()
    }

    /// Empties the field, which asks for `placeholder` now, unless the user already types something other than `sent`.
    pub(crate) fn ask_anew(&self, sent: &str, placeholder: &str) {
        let same = self.instruction() == sent;
        self.with(|views| {
            views.field.setPlaceholderString(Some(&ns(placeholder)));
            if same {
                views.field.setStringValue(&ns(""));
            }
        });
        self.follow_field();
    }

    /// Says in the panel which model writes.
    pub(crate) fn name_model(&self, text: &str) {
        self.with(|views| {
            views.model.setStringValue(&ns(text));
            views.model.setToolTip(Some(&ns(text)));
        });
    }

    /// Offers and says what `offers` and `note` hold.
    pub(crate) fn update(&self, offers: Offers, note: Option<&Note>) {
        self.ivars().sends.set(offers.send);
        self.with(|views| {
            views.send.setHidden(offers.stop);
            views.stop.setHidden(!offers.stop);
            views.accept.setEnabled(offers.accept);
            views.note.setHidden(note.is_none());
            if let Some(note) = note {
                views.note.setStringValue(&ns(&note.text));
                let color = if note.problem {
                    paint::red()
                } else {
                    paint::text_muted()
                };
                views.note.setTextColor(Some(&color));
            }
        });
        self.follow_field();
    }

    /// Shows `sheet`, or no proposal, from its top, or with `follow` its end while the user has not scrolled away from
    /// it.
    pub(crate) fn show(&self, sheet: Option<Sheet>, follow: bool) {
        let at_end = follow && self.with(|views| at_end(&views.proposal)).unwrap_or(false);
        *self.ivars().sheet.borrow_mut() = sheet.filter(Sheet::changes);
        self.draw_proposal();
        let shown = self.ivars().sheet.borrow().is_some();
        self.with(|views| {
            views.proposal.setHidden(!shown);
            let text = views
                .proposal
                .documentView()
                .and_then(|v| v.downcast::<NSTextView>().ok());
            if let Some(text) = text.filter(|_| shown && (at_end || !follow)) {
                let end = if follow { text.string().length() } else { 0 };
                text.scrollRangeToVisible(NSRange::new(end, 0));
            }
        });
    }

    /// The editor's text has `size` now.
    pub(crate) fn set_font_size(&self, size: f64) {
        self.ivars().font_size.set(size);
        self.follow_fonts();
        self.draw_proposal();
    }

    /// Lays the panel out `width` wide in a text on screen of `height`; its own height.
    pub(crate) fn fit(&self, width: f64, height: f64) -> f64 {
        let size = self.ivars().font_size.get();
        let rows = self.ivars().sheet.borrow().as_ref().map_or(0, |sheet| sheet.rows);
        let fitted = self.with(|views| {
            views.note.setPreferredMaxLayoutWidth(width - 2.0 * (PADDING + 1.0));
            #[expect(clippy::cast_precision_loss, reason = "a proposal has far fewer rows than 2^52")]
            let wanted = rows as f64 * line_height(&code_font(size)) + 2.0 * INSET + scroller_room(self.mtm());
            views.proposal_height.setConstant(0.0);
            let rest = views.stack.fittingSize().height + 2.0 * (PADDING + 1.0);
            views.proposal_height.setConstant(place::proposal(wanted, rest, height));
            views.stack.fittingSize().height
        });
        (fitted.unwrap_or(0.0) + 2.0 * (PADDING + 1.0)).ceil()
    }

    /// Gives the field the keyboard.
    pub(crate) fn focus(&self) {
        if let (Some(window), Some(field)) = (self.window(), self.with(|views| views.field.clone())) {
            window.makeFirstResponder(Some(&field));
        }
    }

    /// Takes the panel and its mark away.
    pub(crate) fn remove(&self) {
        self.with(|views| views.mark.removeFromSuperview());
        self.removeFromSuperview();
    }

    /// Return and Esc in the field are the panel's; whether `command` was one of them.
    fn take_key(&self, command: Sel) -> bool {
        if command == sel!(insertNewline:) {
            self.press(|views| &views.send);
        } else if command == sel!(cancelOperation:) {
            self.press(|views| &views.discard);
        } else {
            return false;
        }
        true
    }

    fn first_responder(&self) -> Option<Retained<NSView>> {
        self.window()?.firstResponder()?.downcast::<NSView>().ok()
    }

    fn has_keyboard(&self) -> bool {
        let editor = self.ivars().editor.load();
        self.first_responder()
            .is_some_and(|view| view.isDescendantOf(self) || editor.is_some_and(|editor| view.isDescendantOf(&editor)))
    }

    /// Offers to send what is in the field, if there is something and it can be sent now.
    fn follow_field(&self) {
        let sends = self.ivars().sends.get() && !self.instruction().is_empty();
        self.with(|views| views.send.setEnabled(sends));
    }

    /// Sends the command of the button `which` names to the editor, as a click on it does, if it is offered.
    pub(crate) fn press(&self, which: impl FnOnce(&Views) -> &Retained<NSButton>) {
        let Some(button) = self.with(|views| which(views).clone()) else {
            return;
        };
        if !button.isEnabled() || button.isHidden() {
            return;
        }
        let Some(action) = button.action() else { return };
        // SAFETY: `set_action` checked that the editor answers the action with the sender as its argument.
        unsafe {
            NSApplication::sharedApplication(self.mtm()).sendAction_to_from(
                action,
                button.target().as_deref(),
                Some(&button),
            )
        };
    }

    fn follow_fonts(&self) {
        let size = self.ivars().font_size.get();
        self.with(|views| {
            views.field.setFont(Some(&NSFont::systemFontOfSize(size)));
        });
    }

    fn draw_proposal(&self) {
        let sheet = self.ivars().sheet.borrow();
        let Some(sheet) = sheet.as_ref() else { return };
        let Some(view) = self
            .with(|views| views.proposal.documentView())
            .flatten()
            .and_then(|view| view.downcast::<NSTextView>().ok())
        else {
            return;
        };
        let text = styled(sheet, &code_font(self.ivars().font_size.get()));
        // SAFETY: The text view made by AppKit owns its text system; asking for the storage keeps TextKit 2.
        if let Some(storage) = unsafe { view.textStorage() } {
            storage.setAttributedString(&text);
        }
    }
}

/// The views of a panel for `editor`, whose buttons send it their commands.
fn views(mtm: MainThreadMarker, editor: &NSView) -> Views {
    let field = NSTextField::textFieldWithString(&ns(""), mtm);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    crate::util::set_label(&field, Some(t("Anweisung zum Umschreiben")));
    field.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    let symbol = |name: &str, description: &str, command: Command| {
        let action = sel!(ideRewriteControl:);
        let button = ui_size::symbol_button(mtm, name, description, symbol::LARGE, Some(editor), action);
        button.setTag(command as isize);
        button
    };
    let send = symbol("arrow.up.circle.fill", t("Anweisung senden"), Command::Send);
    let stop = symbol("stop.circle.fill", t("Stoppen"), Command::Stop);
    let note = NSTextField::wrappingLabelWithString(&ns(""), mtm);
    note.setSelectable(true);
    note.setFont(Some(&NSFont::systemFontOfSize(SMALL)));
    let model = label(mtm, "");
    model.setFont(Some(&NSFont::systemFontOfSize(SMALL)));
    model.setTextColor(Some(&paint::text_muted()));
    model.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    model.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    model.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    let discard = push_button(
        mtm,
        editor,
        t("Verwerfen"),
        t("Vorschlag verwerfen (Esc)"),
        Command::Drop,
    );
    let accept = push_button(
        mtm,
        editor,
        t("Vorschlag übernehmen"),
        t("Vorschlag übernehmen (⌘↩)"),
        Command::Accept,
    );
    accept.setBezelColor(Some(&paint::accent_ground()));
    accept.setKeyEquivalent(&ns("\r"));
    accept.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);

    let asking = row(mtm, &[&send, &stop], space::S);
    let ending = row(mtm, &[&model, &discard, &accept], space::M);
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(space::S);
    for part in [&**asking, &**note, &**ending] {
        stack.addArrangedSubview(part);
    }
    scale::follow(&stack);
    // After the rest follows the interface size, as the instruction and the code have the editor's.
    asking.insertArrangedSubview_atIndex(&framed_field(&field, 6.0), 0);
    let proposal = proposal_view(mtm);
    let proposal_height = proposal.heightAnchor().constraintEqualToConstant(0.0);
    proposal_height.setActive(true);
    stack.insertArrangedSubview_atIndex(&proposal, 1);
    for part in [&**asking, &**proposal, &**ending] {
        activate([part.widthAnchor().constraintEqualToAnchor(&stack.widthAnchor())]);
    }
    chain(&[&field, &send, &proposal, &discard, &accept]);
    Views {
        field,
        send,
        stop,
        proposal,
        note,
        model,
        discard,
        accept,
        stack,
        proposal_height,
        mark: mark(mtm),
    }
}

/// Has Tab go through `views` in their order and from the last to the first.
fn chain(views: &[&NSView]) {
    for (view, next) in views.iter().zip(views.iter().cycle().skip(1)) {
        // SAFETY: The views live in one panel, which leaves the window as a whole.
        unsafe { view.setNextKeyView(Some(next)) };
    }
}

fn row(mtm: MainThreadMarker, views: &[&NSView], spacing: f64) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(spacing);
    for view in views {
        row.addArrangedSubview(view);
    }
    row
}

fn push_button(mtm: MainThreadMarker, editor: &NSView, title: &str, tip: &str, command: Command) -> Retained<NSButton> {
    // SAFETY: A nil target until `set_action` below, which checks that the editor answers the action.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    button.setBezelStyle(NSBezelStyle::Push);
    button.setToolTip(Some(&ns(tip)));
    button.setTag(command as isize);
    set_action(&button, editor, sel!(ideRewriteControl:));
    button
}

/// The scrolling, read-only text the proposal shows in, whose lines do not wrap.
fn proposal_view(mtm: MainThreadMarker) -> Retained<NSScrollView> {
    let scroll = NSTextView::scrollablePlainDocumentContentTextView(mtm);
    scroll.setAutohidesScrollers(true);
    scroll.setHidden(true);
    ide_ui_common::ground::see_through(&scroll);
    if let Some(text) = scroll.documentView().and_then(|v| v.downcast::<NSTextView>().ok()) {
        text.setEditable(false);
        text.setSelectable(true);
        text.setTextContainerInset(NSSize::new(0.0, INSET));
        text.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
        text.setAccessibilityLabel(Some(&ns(t("Vorschlag als Unterschied zum bisherigen Text"))));
    }
    scroll
}

fn mark(mtm: MainThreadMarker) -> Retained<NSBox> {
    let mark = NSBox::new(mtm);
    mark.setBoxType(NSBoxType::Custom);
    mark.setTitlePosition(NSTitlePosition::NoTitle);
    mark.setFillColor(&paint::accent());
    mark.setBorderWidth(0.0);
    mark.setCornerRadius(MARK / 2.0);
    mark.setAccessibilityElement(false);
    mark
}

fn line_height(font: &NSFont) -> f64 {
    (font.ascender() - font.descender() + font.leading()).ceil()
}

/// What a scroller that does not lie over the text takes of its height.
fn scroller_room(mtm: MainThreadMarker) -> f64 {
    match NSScroller::preferredScrollerStyle(mtm) {
        NSScrollerStyle::Legacy => space::SECTION,
        _ => 0.0,
    }
}

fn at_end(scroll: &NSScrollView) -> bool {
    let visible = scroll.contentView().bounds();
    let height = scroll.documentView().map_or(0.0, |text| text.frame().size.height);
    visible.origin.y + visible.size.height >= height - INSET - 1.0
}

/// `sheet` in `font`, with the grounds of the comparison tab: the lines in red and green, the changed words stronger.
fn styled(sheet: &Sheet, font: &NSFont) -> Retained<NSMutableAttributedString> {
    let text = NSMutableAttributedString::from_nsstring(&ns(&sheet.text));
    let set = |key: &NSString, value: &AnyObject, range: NSRange| {
        // SAFETY: Each key is AppKit's attribute key for a value of the type passed with it.
        unsafe { text.addAttribute_value_range(key, value, range) };
    };
    let whole = NSRange::new(0, text.length());
    let lines = NSMutableParagraphStyle::new();
    lines.setLineBreakMode(NSLineBreakMode::ByClipping);
    lines.setMinimumLineHeight(line_height(font));
    lines.setMaximumLineHeight(line_height(font));
    set(constant!(NSFontAttributeName), font, whole);
    set(constant!(NSParagraphStyleAttributeName), &lines, whole);
    set(constant!(NSForegroundColorAttributeName), &paint::editor_text(), whole);
    let range = |range: &std::ops::Range<usize>| NSRange::new(range.start, range.len());
    for left_out in &sheet.left_out {
        set(
            constant!(NSForegroundColorAttributeName),
            &paint::text_muted(),
            range(left_out),
        );
    }
    let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    let alpha = if strong { 0.32 } else { 0.16 };
    let ground = |color: Retained<NSColor>| color.colorWithAlphaComponent(alpha);
    let (removed, added) = (ground(paint::red()), ground(paint::green()));
    for (line, change) in &sheet.changed {
        let color = if *change == LineChange::Added { &added } else { &removed };
        set(constant!(NSBackgroundColorAttributeName), color, range(line));
    }
    crate::diff_marks::apply(&text, &sheet.marked);
    text
}
