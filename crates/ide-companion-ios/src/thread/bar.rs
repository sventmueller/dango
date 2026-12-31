//! The bar under a thread: the cards of open requests above one rounded field. At rest the field is a single line
//! with the "+" button before the text and the push-to-talk and send buttons after it; while the user types, or once
//! there is text or an image, it opens into a card with the images' thumbnails and the text view on top, growing to
//! five lines, and the buttons in a row under it, led by the chips of the model and effort and of the permission mode.
//! The send button stops the agent while nothing is typed or attached.

use std::cell::{Cell, RefCell};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_core_foundation::{CGFloat, CGSize};
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, NSLayoutConstraint, NSObjectUIAccessibility, UIAction, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIColor, UIContentSizeCategoryAdjusting, UIEdgeInsets, UIImage,
    UIImageSymbolConfiguration, UIImageSymbolWeight, UILabel, UILayoutConstraintAxis, UIStackView,
    UIStackViewAlignment, UITextView, UITextViewDelegate, UIView, UIViewAnimationOptions,
};
use splat_i18n::t;

use super::attach;
use super::chip;
use super::mode;
use crate::appearance::ns;
use crate::feed::Chip;
use crate::thread_model::chips::Choice;
use crate::thread_model::draft::{Held, Look};
use crate::view_kit::{Text, activate, label, round, stack};

const LINES: CGFloat = 5.0;
const INSET: CGFloat = 8.0;
/// The gap between the field's edge and the buttons in it, which also sets its height at rest.
const PAD: CGFloat = 7.0;
/// The side of the send button and the push-to-talk button.
const KNOB: CGFloat = 36.0;
/// How far the send button takes touches beyond the circle it draws, so a finger gets 44 pt.
const REACH: CGFloat = 4.0;
const RADIUS: CGFloat = (KNOB + 2.0 * PAD) / 2.0;
const HAIRLINE: CGFloat = 1.0;
/// The side of the remove badge on a thumbnail.
const BADGE: CGFloat = 20.0;

pub(crate) struct Bar {
    pub(crate) root: Retained<UIView>,
    /// How many background tasks run, opening their sheet; hidden while none does.
    pub(super) tasks: Retained<UIButton>,
    pub(super) cards: Retained<UIStackView>,
    pub(super) talk: Retained<UIStackView>,
    pub(crate) text: Retained<UITextView>,
    placeholder: Retained<UILabel>,
    plus: Retained<UIButton>,
    /// The thumbnails of the images attached, above the text.
    thumbs: Retained<UIStackView>,
    pictures: Cell<usize>,
    button: Retained<UIButton>,
    /// Whether the button shows the stop square, once it showed anything.
    knob: Cell<Option<bool>>,
    /// The model and effort, shown in the open field while the thread offers a choice.
    chip: Retained<UIButton>,
    /// The permission mode, shown in the open field while the thread offers modes.
    mode: Retained<UIButton>,
    /// The mode chip's look with its name and its width with it; it shows only its symbol where both chips do not fit.
    mode_full: RefCell<Option<(Retained<UIButtonConfiguration>, CGFloat)>>,
    squeezed: Cell<bool>,
    /// Keeps the mode chip round while it shows only its symbol.
    square: Retained<NSLayoutConstraint>,
    chips: Retained<UIStackView>,
    buttons: Retained<UIStackView>,
    shown: RefCell<Option<Chip>>,
    /// Holds the text view at its text's height, at most five lines, beyond which it scrolls.
    tall: Retained<NSLayoutConstraint>,
    /// The text view beside the buttons, at rest.
    beside: Vec<Retained<NSLayoutConstraint>>,
    /// The text view above the buttons, while the user types or there is text.
    above: Vec<Retained<NSLayoutConstraint>>,
    open: Cell<bool>,
}

impl Bar {
    /// The bar with `plus` at its leading end; its button runs `action`, the text view tells `delegate` about edits.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        action: &UIAction,
        delegate: &ProtocolObject<dyn UITextViewDelegate>,
        plus: &UIButton,
    ) -> Bar {
        let (text, placeholder) = text_view(mtm, delegate);
        let tall = text.heightAnchor().constraintEqualToConstant(0.0);
        let button = UIButton::buttonWithConfiguration_primaryAction(
            &UIButtonConfiguration::filledButtonConfiguration(mtm),
            Some(action),
        );
        let talk = stack(
            mtm,
            &[],
            UILayoutConstraintAxis::Horizontal,
            0.0,
            UIStackViewAlignment::Center,
        );
        talk.setHidden(true);
        let (chip, mode, chips) = chips(mtm);
        let square = mode.widthAnchor().constraintEqualToConstant(KNOB);
        let buttons = stack(
            mtm,
            &[&talk, &button],
            UILayoutConstraintAxis::Horizontal,
            8.0 - REACH,
            UIStackViewAlignment::Center,
        );
        let thumbs = thumbs(mtm);
        let column = stack(
            mtm,
            &[&thumbs, &text],
            UILayoutConstraintAxis::Vertical,
            0.0,
            UIStackViewAlignment::Fill,
        );
        let (field, fill) = field(mtm);
        let parts: [&UIView; 4] = [&column, &buttons, plus, &chips];
        for view in parts {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            fill.addSubview(view);
        }
        activate(&[
            button.widthAnchor().constraintEqualToConstant(KNOB + 2.0 * REACH),
            button.heightAnchor().constraintEqualToConstant(KNOB + 2.0 * REACH),
            chip.heightAnchor().constraintEqualToConstant(KNOB),
            mode.heightAnchor().constraintEqualToConstant(KNOB),
            chips
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&plus.trailingAnchor(), 8.0),
            chips.centerYAnchor().constraintEqualToAnchor(&plus.centerYAnchor()),
            chips
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&buttons.leadingAnchor(), -8.0),
            text.heightAnchor().constraintGreaterThanOrEqualToConstant(KNOB),
            column
                .topAnchor()
                .constraintEqualToAnchor_constant(&fill.topAnchor(), PAD),
            plus.leadingAnchor()
                .constraintEqualToAnchor_constant(&fill.leadingAnchor(), PAD),
            plus.bottomAnchor()
                .constraintEqualToAnchor_constant(&fill.bottomAnchor(), -PAD),
            buttons
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&fill.trailingAnchor(), REACH - PAD),
            buttons
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&fill.bottomAnchor(), REACH - PAD),
            buttons
                .topAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&fill.topAnchor(), PAD - REACH),
        ]);
        let (beside, above) = modes(&column, &buttons, plus, &fill);
        activate(&beside);
        let (root, tasks, cards) = column_of(mtm, &field);
        Bar {
            root,
            tasks,
            cards,
            talk,
            text,
            placeholder,
            plus: plus.retain(),
            thumbs,
            pictures: Cell::new(0),
            button,
            knob: Cell::new(None),
            chip,
            mode,
            mode_full: RefCell::new(None),
            squeezed: Cell::new(false),
            square,
            chips,
            buttons,
            shown: RefCell::new(None),
            tall,
            beside,
            above,
            open: Cell::new(false),
        }
    }

    /// Shows `running`, the count of background tasks that run, or hides the button while none does.
    pub(super) fn set_tasks(&self, running: Option<&str>) {
        if let (Some(text), Some(config)) = (running, self.tasks.configuration()) {
            config.setTitle(Some(&ns(text)));
            self.tasks.setConfiguration(Some(&config));
        }
        self.tasks.setHidden(running.is_none());
    }

    /// What is typed, without the blanks around it.
    pub(crate) fn typed(&self) -> String {
        self.text.text().to_string().trim().to_owned()
    }

    pub(crate) fn set_typed(&self, text: &str) {
        self.text.setText(Some(&ns(text)));
    }

    pub(crate) fn held(&self, dictating: bool) -> Held {
        Held {
            typed: !self.text.text().is_empty(),
            words: !self.typed().is_empty(),
            focused: self.text.isFirstResponder(),
            pictures: self.pictures.get(),
            dictating,
        }
    }

    /// Shows the bar as `look` says, and `hint` while nothing is typed; the user types only where the thread `takes`
    /// prompts, which a closed or locked tab does not.
    pub(crate) fn update(&self, look: Look, takes: bool, hint: &str) {
        self.placeholder.setText(Some(&ns(hint)));
        self.placeholder.setHidden(!self.text.text().is_empty());
        if self.knob.replace(Some(look.stop)) != Some(look.stop) {
            knob(&self.button, look.stop);
        }
        self.button.setEnabled(look.enabled);
        self.plus.setEnabled(look.attaches);
        self.set_open(look.open);
        self.reveal();
        self.fit();
        self.text.setEditable(takes);
        if !takes {
            self.text.resignFirstResponder();
        }
    }

    /// Has the chips show `chip`, calling `choose` with what the user picks; `None` hides them.
    pub(super) fn set_chip(&self, chip: Option<Chip>, choose: impl Fn(Choice) + Clone + 'static) {
        if *self.shown.borrow() == chip {
            return;
        }
        if let Some(chip) = &chip {
            if chip.settings() {
                chip::show(&self.chip, chip, choose.clone());
            }
            if !chip.modes.is_empty() {
                mode::show(&self.mode, &chip.modes, choose);
                let width = self.mode.intrinsicContentSize().width;
                *self.mode_full.borrow_mut() = self.mode.configuration().map(|config| (config, width));
                self.squeezed.set(false);
                self.square.setActive(false);
            }
        }
        *self.shown.borrow_mut() = chip;
        self.reveal();
    }

    /// Shows only the mode chip's symbol while the room between the "+" and the buttons cannot hold both chips whole.
    fn squeeze(&self) {
        let Some((full, wide)) = self.mode_full.borrow().clone() else {
            return;
        };
        let room = self.buttons.frame().origin.x - 8.0 - self.chips.frame().origin.x;
        if self.mode.isHidden() || room <= 0.0 {
            return;
        }
        let model = if self.chip.isHidden() {
            0.0
        } else {
            self.chip.intrinsicContentSize().width + self.chips.spacing()
        };
        let squeezed = model + wide > room;
        if squeezed != self.squeezed.replace(squeezed) {
            let config = if squeezed { mode::symbol_only(&full) } else { full };
            self.mode.setConfiguration(Some(&config));
            self.square.setActive(squeezed);
            self.chips.setNeedsLayout();
        }
    }

    /// Shows each chip while the field is open and the thread offers what it chooses.
    fn reveal(&self) {
        let open = self.open.get();
        let shown = self.shown.borrow();
        let settings = shown.as_ref().is_some_and(Chip::settings);
        let modes = shown.as_ref().is_some_and(|c| !c.modes.is_empty());
        self.chip.setHidden(!open || !settings);
        self.mode.setHidden(!open || !modes);
    }

    /// Shows the thumbnails of `images`, each with a badge that runs the action `remove` makes for its index.
    pub(super) fn set_images(&self, images: &[Retained<UIImage>], remove: impl Fn(usize) -> Retained<UIAction>) {
        let mtm = self.text.mtm();
        let tiles = (images.iter().enumerate())
            .map(|(at, image)| removable(mtm, &attach::tile(mtm, image), &remove(at)))
            .collect::<Vec<_>>();
        let spacer = UIView::new(mtm);
        spacer.setContentHuggingPriority_forAxis(1.0, UILayoutConstraintAxis::Horizontal);
        let views: Vec<&UIView> = tiles.iter().map(|tile| &**tile).chain([&*spacer]).collect();
        self.set_above(&views, images.len());
    }

    /// Puts `views`, which stand for `count` files, above the text.
    pub(crate) fn set_above(&self, views: &[&UIView], count: usize) {
        for old in self.thumbs.arrangedSubviews() {
            old.removeFromSuperview();
        }
        for view in views {
            self.thumbs.addArrangedSubview(view);
        }
        self.thumbs.setHidden(count == 0);
        self.pictures.set(count);
    }

    /// Has the send button turn a wheel while what it sent is on its way.
    pub(crate) fn set_busy(&self, busy: bool) {
        if let Some(config) = self.button.configuration()
            && config.showsActivityIndicator() != busy
        {
            config.setShowsActivityIndicator(busy);
            self.button.setConfiguration(Some(&config));
        }
    }

    /// Moves the text view above the buttons or beside them, animated once the bar is on screen.
    fn set_open(&self, open: bool) {
        if open == self.open.replace(open) {
            return;
        }
        let (off, on) = if open {
            (&self.beside, &self.above)
        } else {
            (&self.above, &self.beside)
        };
        NSLayoutConstraint::deactivateConstraints(
            &objc2_foundation::NSArray::from_retained_slice(off),
            self.text.mtm(),
        );
        activate(on);
        if self.root.window().is_none() {
            return;
        }
        let Some(screen) = self.root.superview() else { return };
        let lay = RcBlock::new(move || screen.layoutIfNeeded());
        UIView::animateWithDuration_delay_usingSpringWithDamping_initialSpringVelocity_options_animations_completion(
            0.35,
            0.0,
            0.9,
            0.0,
            UIViewAnimationOptions::BeginFromCurrentState | UIViewAnimationOptions::AllowUserInteraction,
            &lay,
            None::<&block2::DynBlock<dyn Fn(Bool)>>,
            self.text.mtm(),
        );
    }

    /// Lets the text view grow with its text up to five lines, and scroll beyond.
    pub(crate) fn fit(&self) {
        self.squeeze();
        let width = self.text.bounds().size.width;
        if width <= 0.0 {
            return;
        }
        let font = Text::Body.font();
        // SAFETY: reading the line height of a font UIKit just made.
        let most = unsafe { font.lineHeight() } * LINES + 2.0 * INSET;
        let needs = self.text.sizeThatFits(CGSize {
            width,
            height: CGFloat::MAX,
        });
        let scrolls = needs.height > most;
        // A text view that scrolled keeps lacking its intrinsic height once scrolling is off, so the bar would grow
        // over the thread; the height is therefore always set here.
        self.tall.setConstant(needs.height.min(most).max(KNOB));
        self.tall.setActive(true);
        if scrolls != self.text.isScrollEnabled() {
            self.text.setScrollEnabled(scrolls);
        }
    }

    /// Puts `button` beside the send button, in place of one put there before.
    pub(crate) fn set_talk(&self, button: &UIButton) {
        for old in self.talk.arrangedSubviews() {
            old.removeFromSuperview();
        }
        self.talk.addArrangedSubview(button);
        self.talk.setHidden(false);
    }
}

/// The constraints that put the text beside the buttons, and those that put it above them.
fn modes(
    column: &UIView,
    buttons: &UIView,
    plus: &UIView,
    fill: &UIView,
) -> (Vec<Retained<NSLayoutConstraint>>, Vec<Retained<NSLayoutConstraint>>) {
    let beside = vec![
        column.leadingAnchor().constraintEqualToAnchor(&plus.trailingAnchor()),
        column
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&buttons.leadingAnchor(), -4.0),
        column
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&fill.bottomAnchor(), -PAD),
    ];
    let above = vec![
        column
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&fill.leadingAnchor(), 4.0),
        column
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&fill.trailingAnchor(), -4.0),
        buttons
            .topAnchor()
            .constraintEqualToAnchor_constant(&column.bottomAnchor(), -REACH),
    ];
    (beside, above)
}

/// The chip of the model and effort and that of the permission mode, in a row.
fn chips(mtm: MainThreadMarker) -> (Retained<UIButton>, Retained<UIButton>, Retained<UIStackView>) {
    let chip = chip::chip(mtm);
    let mode = chip::chip(mtm);
    let row = stack(
        mtm,
        &[&chip, &mode],
        UILayoutConstraintAxis::Horizontal,
        8.0,
        UIStackViewAlignment::Center,
    );
    (chip, mode, row)
}

/// The bar's root: the tasks button and the cards above `field`.
fn column_of(mtm: MainThreadMarker, field: &UIView) -> (Retained<UIView>, Retained<UIButton>, Retained<UIStackView>) {
    let cards = stack(
        mtm,
        &[],
        UILayoutConstraintAxis::Vertical,
        8.0,
        UIStackViewAlignment::Fill,
    );
    cards.setHidden(true);
    let tasks = tasks_button(mtm);
    let root = frame(
        mtm,
        &stack(
            mtm,
            &[&tasks, &cards, field],
            UILayoutConstraintAxis::Vertical,
            8.0,
            UIStackViewAlignment::Fill,
        ),
    );
    (root, tasks, cards)
}

/// The row of thumbnails, inset to line up with the text.
fn thumbs(mtm: MainThreadMarker) -> Retained<UIStackView> {
    let row = stack(
        mtm,
        &[],
        UILayoutConstraintAxis::Horizontal,
        8.0,
        UIStackViewAlignment::Center,
    );
    row.setLayoutMarginsRelativeArrangement(true);
    row.setDirectionalLayoutMargins(NSDirectionalEdgeInsets {
        top: 4.0,
        leading: 8.0,
        bottom: 2.0,
        trailing: 8.0,
    });
    row.setHidden(true);
    row
}

/// `tile` with a small dark (x) badge in its corner that runs `remove`.
pub(crate) fn removable(mtm: MainThreadMarker, tile: &UIView, remove: &UIAction) -> Retained<UIView> {
    let configuration = UIButtonConfiguration::filledButtonConfiguration(mtm);
    configuration.setImage(UIImage::systemImageNamed(&ns("xmark")).as_deref());
    configuration.setPreferredSymbolConfigurationForImage(Some(
        &UIImageSymbolConfiguration::configurationWithPointSize_weight(9.0, UIImageSymbolWeight::Bold),
    ));
    configuration.setBaseBackgroundColor(Some(&UIColor::colorWithWhite_alpha(0.0, 0.6)));
    configuration.setBaseForegroundColor(Some(&UIColor::whiteColor()));
    configuration.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    configuration.setContentInsets(NSDirectionalEdgeInsets {
        top: 0.0,
        leading: 0.0,
        bottom: 0.0,
        trailing: 0.0,
    });
    let badge = UIButton::buttonWithConfiguration_primaryAction(&configuration, Some(remove));
    badge.setAccessibilityLabel(Some(&ns(t("Entfernen"))), mtm);
    badge.setTranslatesAutoresizingMaskIntoConstraints(false);
    let holder = UIView::new(mtm);
    tile.setUserInteractionEnabled(false);
    for view in [tile, &*badge] {
        holder.addSubview(view);
    }
    activate(&[
        tile.topAnchor().constraintEqualToAnchor(&holder.topAnchor()),
        tile.bottomAnchor().constraintEqualToAnchor(&holder.bottomAnchor()),
        tile.leadingAnchor().constraintEqualToAnchor(&holder.leadingAnchor()),
        tile.trailingAnchor().constraintEqualToAnchor(&holder.trailingAnchor()),
        badge.widthAnchor().constraintEqualToConstant(BADGE),
        badge.heightAnchor().constraintEqualToConstant(BADGE),
        badge
            .topAnchor()
            .constraintEqualToAnchor_constant(&holder.topAnchor(), 4.0),
        badge
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&holder.trailingAnchor(), -4.0),
    ]);
    holder
}

/// The text view without a background of its own, and the placeholder in it.
fn text_view(
    mtm: MainThreadMarker,
    delegate: &ProtocolObject<dyn UITextViewDelegate>,
) -> (Retained<UITextView>, Retained<UILabel>) {
    let text = UITextView::new(mtm);
    // SAFETY: the font is a valid object the view retains; the delegate outlives the bar it owns.
    unsafe {
        text.setFont(Some(&Text::Body.font()));
        text.setDelegate(Some(delegate));
    }
    text.setAdjustsFontForContentSizeCategory(true);
    text.setBackgroundColor(Some(&UIColor::clearColor()));
    text.setTextContainerInset(UIEdgeInsets {
        top: INSET,
        left: 8.0,
        bottom: INSET,
        right: 8.0,
    });
    text.setScrollEnabled(false);
    let placeholder = label(mtm, "", &Text::Body.font(), &UIColor::placeholderTextColor(), 1);
    placeholder.setTranslatesAutoresizingMaskIntoConstraints(false);
    text.addSubview(&placeholder);
    let frame = text.frameLayoutGuide();
    activate(&[
        placeholder
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&frame.leadingAnchor(), 13.0),
        placeholder
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&frame.trailingAnchor(), -13.0),
        placeholder
            .topAnchor()
            .constraintEqualToAnchor_constant(&frame.topAnchor(), INSET),
    ]);
    (text, placeholder)
}

/// The rounded field: a line in the second system grey around a fill that holds the text view and the buttons.
fn field(mtm: MainThreadMarker) -> (Retained<UIView>, Retained<UIView>) {
    let field = UIView::new(mtm);
    field.setBackgroundColor(Some(&UIColor::systemGray2Color()));
    round(&field, RADIUS + HAIRLINE);
    let fill = UIView::new(mtm);
    fill.setBackgroundColor(Some(&UIColor::tertiarySystemBackgroundColor()));
    round(&fill, RADIUS);
    fill.setTranslatesAutoresizingMaskIntoConstraints(false);
    field.addSubview(&fill);
    activate(&[
        fill.topAnchor()
            .constraintEqualToAnchor_constant(&field.topAnchor(), HAIRLINE),
        fill.bottomAnchor()
            .constraintEqualToAnchor_constant(&field.bottomAnchor(), -HAIRLINE),
        fill.leadingAnchor()
            .constraintEqualToAnchor_constant(&field.leadingAnchor(), HAIRLINE),
        fill.trailingAnchor()
            .constraintEqualToAnchor_constant(&field.trailingAnchor(), -HAIRLINE),
    ]);
    (field, fill)
}

/// The bar's own view, on the screen's background, with `column` inset from its edges.
fn frame(mtm: MainThreadMarker, column: &UIView) -> Retained<UIView> {
    let root = UIView::new(mtm);
    root.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
    column.setTranslatesAutoresizingMaskIntoConstraints(false);
    // The table's cells take the system's side margins (16 or 20 pt by device), which the root takes on this way.
    root.setPreservesSuperviewLayoutMargins(true);
    root.addSubview(column);
    let margins = root.layoutMarginsGuide();
    activate(&[
        column
            .topAnchor()
            .constraintEqualToAnchor_constant(&root.topAnchor(), 6.0),
        column
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&root.bottomAnchor(), -8.0),
        column.leadingAnchor().constraintEqualToAnchor(&margins.leadingAnchor()),
        column
            .trailingAnchor()
            .constraintEqualToAnchor(&margins.trailingAnchor()),
    ]);
    root
}

/// A plain button with a trailing chevron that leads the bar, like the line of running work in Claude's app.
fn tasks_button(mtm: MainThreadMarker) -> Retained<UIButton> {
    let config = UIButtonConfiguration::plainButtonConfiguration(mtm);
    config.setImage(UIImage::systemImageNamed(&ns("chevron.right")).as_deref());
    config.setImagePlacement(objc2_ui_kit::NSDirectionalRectEdge::Trailing);
    config.setImagePadding(6.0);
    config.setPreferredSymbolConfigurationForImage(Some(
        &UIImageSymbolConfiguration::configurationWithPointSize_weight(12.0, UIImageSymbolWeight::Semibold),
    ));
    config.setBaseForegroundColor(Some(&UIColor::secondaryLabelColor()));
    config.setContentInsets(NSDirectionalEdgeInsets {
        top: 4.0,
        leading: 0.0,
        bottom: 4.0,
        trailing: 0.0,
    });
    let button = UIButton::buttonWithConfiguration_primaryAction(&config, None);
    button.setContentHorizontalAlignment(objc2_ui_kit::UIControlContentHorizontalAlignment::Leading);
    button.setHidden(true);
    button
}

/// Has `button` show the stop square while `stop`, else the send arrow.
fn knob(button: &UIButton, stop: bool) {
    let (name, size, title) = if stop {
        ("stop.fill", 12.0, t("Stoppen"))
    } else {
        ("arrow.up", 15.0, t("Senden"))
    };
    let mtm = button.mtm();
    let config = UIButtonConfiguration::filledButtonConfiguration(mtm);
    config.setImage(UIImage::systemImageNamed(&ns(name)).as_deref());
    config.setPreferredSymbolConfigurationForImage(Some(
        &UIImageSymbolConfiguration::configurationWithPointSize_weight(size, UIImageSymbolWeight::Semibold),
    ));
    let background = config.background();
    background.setBackgroundInsets(NSDirectionalEdgeInsets {
        top: REACH,
        leading: REACH,
        bottom: REACH,
        trailing: REACH,
    });
    background.setCornerRadius(KNOB / 2.0);
    config.setBackground(&background);
    config.setCornerStyle(UIButtonConfigurationCornerStyle::Fixed);
    config.setContentInsets(NSDirectionalEdgeInsets {
        top: 0.0,
        leading: 0.0,
        bottom: 0.0,
        trailing: 0.0,
    });
    if stop {
        config.setBaseBackgroundColor(Some(&UIColor::labelColor()));
        config.setBaseForegroundColor(Some(&UIColor::systemBackgroundColor()));
    }
    button.setConfiguration(Some(&config));
    button.setAccessibilityLabel(Some(&ns(title)), mtm);
}
