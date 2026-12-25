//! The pieces the Leitstand's views are built from: labels that wrap, code that stays left to right in a right-to-left
//! layout (E3), headings, buttons that carry a command, the shape of a condition, and a page that scrolls from the top.

use std::cell::Cell;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSBoxType, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSImageView,
    NSLayoutAttribute, NSLayoutConstraint, NSLayoutConstraintOrientation, NSLayoutRelation, NSLineBreakMode,
    NSScrollView, NSStackView, NSTableView, NSTextField, NSUserInterfaceLayoutDirection,
    NSUserInterfaceLayoutOrientation, NSView, NSWritingDirection,
};
use objc2_foundation::{NSObjectProtocol, NSSize};

use crate::model::words::Tone;
use ide_ui_common::paint;
use ide_ui_common::scale;
use ide_ui_common::style;
use ide_ui_common::ui_size::{self, Aspect};
use ide_ui_common::util::{ns, set_action, symbol};

define_class!(
    // SAFETY: NSView has no subclassing requirements and `TopDown` does not implement Drop.
    /// A view whose origin is at its top, so a stack in a scroll view starts at the top.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFactoryTopDown"]
    pub(crate) struct TopDown;

    unsafe impl NSObjectProtocol for TopDown {}

    impl TopDown {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl TopDown {
    fn new(mtm: MainThreadMarker) -> Retained<TopDown> {
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        unsafe { msg_send![TopDown::alloc(mtm), init] }
    }
}

/// A vertical stack of `spacing` that lines its views up at the leading edge.
pub(crate) fn column(mtm: MainThreadMarker, spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(spacing);
    scale::follow(&stack);
    stack
}

/// A horizontal stack of `spacing`, centred on its views' middle.
pub(crate) fn row(mtm: MainThreadMarker, spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setAlignment(NSLayoutAttribute::CenterY);
    stack.setSpacing(spacing);
    scale::follow(&stack);
    stack
}

/// `constraint` with its length, drawn for the default interface size, at the user's.
pub(crate) fn sized(constraint: Retained<NSLayoutConstraint>) -> Retained<NSLayoutConstraint> {
    ui_size::follow_length(&constraint, constraint.constant());
    constraint
}

/// `control` with its text and bezel at the interface size.
pub(crate) fn following<T: Message + AsRef<NSView>>(control: Retained<T>) -> Retained<T> {
    scale::follow((*control).as_ref());
    control
}

/// A label of one line at the interface size.
pub(crate) fn label(mtm: MainThreadMarker, words: &str) -> Retained<NSTextField> {
    following(ide_ui_common::util::label(mtm, words))
}

/// Keeps the rows, columns and column titles of `table` at the interface size, wherever the user moved the columns and
/// however wide they made them; `table` is in its scroll view and has its columns.
pub(crate) fn follow_table(table: &NSTableView) {
    ui_size::follow_row_height(table);
    let columns: Vec<_> = (table.tableColumns().iter())
        .map(|column| {
            let (width, font) = (column.width(), column.headerCell().font());
            (column, width, font)
        })
        .collect();
    let shown_at = Cell::new(ui_size::DEFAULT);
    let header = table.headerView().map_or(0.0, |header| header.frame().size.height);
    ui_size::keep(table, Aspect::Layout, move |table| {
        let now = ui_size::current();
        let grown = now / shown_at.replace(now);
        let last = table.tableColumns().lastObject();
        for (column, width, font) in &columns {
            // AppKit stretches the last column to the table's width, so its width now is not one to scale.
            let is_last = last.as_ref() == Some(column);
            column.setWidth(if is_last {
                ui_size::scaled(*width)
            } else {
                column.width() * grown
            });
            if let Some(font) = font {
                column.headerCell().setFont(Some(&ui_size::font_like(font)));
            }
        }
        if let Some(view) = table.headerView() {
            view.setFrameSize(NSSize::new(view.frame().size.width, ui_size::scaled(header)));
            view.setNeedsDisplay(true);
        }
        if let Some(scroll) = table.enclosingScrollView() {
            scroll.tile();
        }
    });
}

/// Runs `fit` on `view`, which lays its parts out at its own width, now and once the parts followed a change of the
/// interface size.
pub(crate) fn fit_after_change<T: Message + MainThreadOnly + 'static>(view: &Retained<T>, fit: fn(&T)) {
    ui_size::keep(&**view, Aspect::Layout, move |view| {
        let weak = Weak::from(view);
        ide_ui_common::util::later_in_modal_too(view.mtm(), move || {
            if let Some(view) = weak.load() {
                fit(&view);
            }
        });
    });
}

/// `content` in a scroll view that starts at its top and makes it as wide as itself.
pub(crate) fn scrolling(mtm: MainThreadMarker, content: &NSView) -> Retained<NSScrollView> {
    let frame = ide_ui_common::style::START_FRAME;
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    let page = TopDown::new(mtm);
    page.addSubview(content);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    page.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setDocumentView(Some(&page));
    let clip = scroll.contentView();
    ide_ui_common::util::activate([
        content.topAnchor().constraintEqualToAnchor(&page.topAnchor()),
        content.leadingAnchor().constraintEqualToAnchor(&page.leadingAnchor()),
        content.trailingAnchor().constraintEqualToAnchor(&page.trailingAnchor()),
        content.bottomAnchor().constraintEqualToAnchor(&page.bottomAnchor()),
        page.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        page.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        page.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor()),
    ]);
    scroll
}

/// Lets every wrapping label in `view` wrap at the room `width` leaves it, so none holds its container wider.
pub(crate) fn wrap(view: &NSView, width: f64) {
    let width = width.max(MIN_WRAP);
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        if field.cell().is_some_and(|cell| cell.wraps()) {
            field.setPreferredMaxLayoutWidth(width);
            field.setContentCompressionResistancePriority_forOrientation(
                GIVES_WAY,
                NSLayoutConstraintOrientation::Horizontal,
            );
        }
        return;
    }
    if let Some(stack) = view.downcast_ref::<NSStackView>() {
        let insets = stack.edgeInsets();
        let inner = width - insets.left - insets.right;
        let views = stack.arrangedSubviews();
        if stack.orientation() == NSUserInterfaceLayoutOrientation::Horizontal {
            let fixed: f64 = views
                .iter()
                .filter(|v| v.downcast_ref::<NSTextField>().is_none() && v.downcast_ref::<NSStackView>().is_none())
                .map(|v| v.fittingSize().width)
                .sum();
            let gaps = stack.spacing() * f64::from(u32::try_from(views.len().saturating_sub(1)).unwrap_or(0));
            for child in views.iter() {
                wrap(&child, inner - fixed - gaps);
            }
        } else {
            for child in views.iter() {
                wrap(&child, inner);
            }
        }
        return;
    }
    if let Some(card) = view.downcast_ref::<NSBox>() {
        if let Some(content) = card.contentView() {
            wrap(
                &content,
                width - 2.0 * card.contentViewMargins().width - 2.0 * card.borderWidth(),
            );
        }
        return;
    }
    let width = fixed_width(view).map_or(width, |fixed| width.min(fixed));
    for child in view.subviews().iter() {
        wrap(&child, width);
    }
}

/// The width a constraint of `view` alone holds it at, such as a form's grid at its content's width.
fn fixed_width(view: &NSView) -> Option<f64> {
    view.constraints()
        .iter()
        .filter(|c| {
            c.firstAttribute() == NSLayoutAttribute::Width
                && c.secondAttribute() == NSLayoutAttribute::NotAnAttribute
                && c.isActive()
        })
        .filter(|c| c.relation() == NSLayoutRelation::Equal)
        .map(|c| c.constant())
        .reduce(f64::min)
}

/// How firmly a label keeps its width: below the split view's holding priorities, so no text holds the window or the
/// sidebar beside the tab at a width.
pub(crate) const GIVES_WAY: f32 = 200.0;

/// The narrowest a label wraps at, so a very narrow window still shows a few words a line.
const MIN_WRAP: f64 = 120.0;

/// A label of `text` that wraps at `width`, which the user can select and copy.
pub(crate) fn text(mtm: MainThreadMarker, text: &str, width: f64) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    field.setSelectable(true);
    field.setPreferredMaxLayoutWidth(width);
    following(field)
}

/// Grey text in the small size, wrapped at `width`.
pub(crate) fn note(mtm: MainThreadMarker, words: &str, width: f64) -> Retained<NSTextField> {
    let field = text(mtm, words, width);
    ui_size::set_font(&field, &style::small_system());
    field.setTextColor(Some(&paint::text_muted()));
    field
}

/// Code or a log, monospaced and left to right even where the layout runs right to left (E3).
pub(crate) fn code(mtm: MainThreadMarker, words: &str, width: f64) -> Retained<NSTextField> {
    let field = text(mtm, words, width);
    ui_size::set_font(&field, &style::mono(style::CODE));
    field.setBaseWritingDirection(NSWritingDirection::LeftToRight);
    field.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    field.setAlignment(objc2_app_kit::NSTextAlignment::Left);
    field
}

/// A section's heading in a tab.
pub(crate) fn heading(mtm: MainThreadMarker, words: &str) -> Retained<NSTextField> {
    let field = label(mtm, words);
    ui_size::set_font(&field, &style::bold(style::HEADING));
    field.setAccessibilityRole(Some(ide_ui_common::constant!(
        objc2_app_kit::NSAccessibilityStaticTextRole
    )));
    field
}

/// A heading inside a section, smaller and grey beside the section's own.
pub(crate) fn subheading(mtm: MainThreadMarker, words: &str) -> Retained<NSTextField> {
    let field = label(mtm, words);
    ui_size::set_font(&field, &style::medium(style::LABEL));
    field.setTextColor(Some(&paint::text_muted()));
    field.setAccessibilityRole(Some(ide_ui_common::constant!(
        objc2_app_kit::NSAccessibilityStaticTextRole
    )));
    field
}

/// A thin line between two sections of a tab.
pub(crate) fn rule(mtm: MainThreadMarker) -> Retained<NSBox> {
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    line
}

/// A tab's title.
pub(crate) fn title(mtm: MainThreadMarker, words: &str) -> Retained<NSTextField> {
    let field = label(mtm, words);
    ui_size::set_font(&field, &style::bold(style::PAGE_HEADING));
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field
}

pub(crate) fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &AnyObject,
    action: Sel,
    tag: isize,
) -> Retained<NSButton> {
    // SAFETY: A nil target sends nothing until `set_action` sets the target that answers the action.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, target, action);
    button.setTag(tag);
    following(button)
}

/// The symbol of `tone`, red for a wait and named by its word for VoiceOver (E101).
pub(crate) fn tone_image(mtm: MainThreadMarker, tone: Tone) -> Retained<NSImageView> {
    let image = NSImageView::new(mtm);
    set_tone(&image, tone);
    image
}

/// Shows `tone` in `image`, one [`tone_image`] made.
pub(crate) fn set_tone(image: &NSImageView, tone: Tone) {
    ui_size::follow_symbol_image(image, tone.symbol(), tone.word());
    image.setContentTintColor(Some(&tone_color(tone)));
    image.setAccessibilityLabel(Some(&ns(tone.word())));
}

/// The colour of `tone`, which goes with its shape and word, never alone.
pub(crate) fn tone_color(tone: Tone) -> Retained<NSColor> {
    match tone {
        Tone::Waiting | Tone::Failed => paint::red(),
        Tone::Running => paint::green(),
        Tone::Done => paint::accent(),
        Tone::Paused | Tone::Aborted => paint::text_muted(),
    }
}

/// The small red dot of an order in the panel's list that waits for the user (E71), at the interface size, which
/// VoiceOver skips as the row says "wartet".
pub(crate) fn dot(mtm: MainThreadMarker) -> Retained<NSImageView> {
    let image = NSImageView::new(mtm);
    image.setImage(symbol("circle.fill", "").as_deref());
    image.setContentTintColor(Some(&paint::red()));
    ui_size::follow_image_symbol(&image, style::symbol::TAB_CLOSE);
    image.setAccessibilityElement(false);
    image
}

/// Whether `view` shows: in the tab in front of its window and not hidden.
pub(crate) fn on_screen(view: &NSView) -> bool {
    !view.isHiddenOrHasHiddenAncestor() && view.window().is_some_and(|w| ide_ui_common::panel::in_front(&w))
}

pub(crate) fn clear(stack: &NSStackView) {
    for view in stack.arrangedSubviews().iter() {
        stack.removeArrangedSubview(&view);
        view.removeFromSuperview();
    }
}

/// Draws `button` as the view's main action or as an ordinary one: tinted glass from macOS 26 on, which ignores a
/// bezel colour, else the accent colour as its bezel.
pub(crate) fn prominent(button: &NSButton, main: bool) {
    if button.respondsToSelector(objc2::sel!(setTintProminence:)) {
        button.setTintProminence(if main {
            objc2_app_kit::NSTintProminence::Primary
        } else {
            objc2_app_kit::NSTintProminence::Automatic
        });
    } else {
        button.setBezelColor(main.then(paint::accent_ground).as_deref());
    }
}

/// A disclosure triangle with `words` beside it, shown open or closed, that sends `action` to `target` when clicked.
pub(crate) fn disclosure(
    mtm: MainThreadMarker,
    words: &str,
    open: bool,
    target: &AnyObject,
    action: Sel,
) -> Retained<NSStackView> {
    let toggle = button(mtm, "", target, action, 0);
    toggle.setBezelStyle(objc2_app_kit::NSBezelStyle::Disclosure);
    toggle.setButtonType(objc2_app_kit::NSButtonType::PushOnPushOff);
    toggle.setTitle(&ns(""));
    toggle.setState(if open {
        objc2_app_kit::NSControlStateValueOn
    } else {
        objc2_app_kit::NSControlStateValueOff
    });
    ide_ui_common::util::set_label(&toggle, Some(words));
    let line = row(mtm, style::space::XS);
    line.addArrangedSubview(&toggle);
    line.addArrangedSubview(&label(mtm, words));
    line
}

/// The section "Entwürfe" of the panel and the Software Factory tab (E219): a button per draft that sends `action`
/// to `target` with the draft's id as its identifier; hidden while there is none.
pub(crate) fn drafts(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let stack = column(mtm, style::space::XS);
    stack.setHidden(true);
    stack
}

/// Shows `drafts` in a section [`drafts`] made, each a button that sends `action` to `target`.
pub(crate) fn show_drafts(stack: &NSStackView, drafts: &[crate::model::draft::Draft], target: &AnyObject, action: Sel) {
    let mtm = stack.mtm();
    clear(stack);
    stack.setHidden(drafts.is_empty());
    if drafts.is_empty() {
        return;
    }
    stack.addArrangedSubview(&subheading(mtm, splat_i18n::t("Entwürfe")));
    for draft in drafts {
        let open = button(mtm, &draft.label(), target, action, 0);
        open.setBordered(false);
        open.setImage(symbol("square.and.pencil", splat_i18n::t("Entwurf")).as_deref());
        open.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageLeading);
        objc2_app_kit::NSUserInterfaceItemIdentification::setIdentifier(&*open, Some(&ns(draft.id())));
        stack.addArrangedSubview(&open);
    }
}

/// The id of the draft whose button `sender` is.
pub(crate) fn draft_of(sender: Option<&AnyObject>) -> Option<String> {
    let button = sender?.downcast_ref::<NSButton>()?;
    objc2_app_kit::NSUserInterfaceItemIdentification::identifier(button).map(|id| id.to_string())
}

/// A box of `views` under `title` across the whole width, for what waits for the user.
pub(crate) fn card(mtm: MainThreadMarker, body: &NSStackView, title: &str, views: &[&NSView]) {
    let card = titled_box(mtm);
    card.setTitle(&ns(title));
    let column = column(mtm, style::space::S);
    for view in views {
        column.addArrangedSubview(view);
    }
    card.setContentView(Some(&column));
    body.addArrangedSubview(&card);
    card.widthAnchor()
        .constraintEqualToAnchor(&body.widthAnchor())
        .setActive(true);
    scale::set_room_after(body, style::space::SECTION, &card);
}

/// An empty box whose title follows the interface size.
pub(crate) fn titled_box(mtm: MainThreadMarker) -> Retained<NSBox> {
    let card = NSBox::new(mtm);
    let font = card.titleFont();
    ui_size::keep(&*card, Aspect::Font, move |card| {
        card.setTitleFont(&ui_size::font_like(&font))
    });
    card
}

/// The state of a radio button.
pub(crate) fn state(on: bool) -> isize {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}
