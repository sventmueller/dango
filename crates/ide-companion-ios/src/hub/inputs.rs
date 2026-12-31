//! The fields, switches and menus of the pages, each telling what the user did with it.

use std::ptr::NonNull;

use block2::RcBlock;
use ide_automations::Moment;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSDate, NSObjectProtocol, NSTimeZone};
use objc2_ui_kit::{
    NSObjectUIAccessibility, NSTextContainer, UIAction, UIApplication, UIButton, UIButtonConfiguration, UIColor,
    UIContentSizeCategoryAdjusting, UIContentSizeCategoryIsAccessibilityCategory, UIControlEvents, UIDatePicker,
    UIDatePickerMode, UIDatePickerStyle, UIEdgeInsets, UIKeyboardType, UILabel, UILayoutConstraintAxis, UIMenu,
    UIMenuElement, UIMenuElementAttributes, UIMenuElementState, UIResponder, UIScrollView, UIScrollViewDelegate,
    UIStackViewAlignment, UISwitch, UITextAutocapitalizationType, UITextAutocorrectionType, UITextField, UITextView,
    UITextViewDelegate, UIView,
};

use crate::appearance::{guarded, ns};
use crate::screen;
use crate::ui_helpers::set_traits;
use crate::view_kit::{Text, activate, hug, label, stack};

const MINUTE: f64 = 60.0;
/// The least height of what takes a finger.
const TOUCH: f64 = 44.0;

pub(super) struct Ivars {
    changed: Box<dyn Fn(String)>,
    hint: Retained<UILabel>,
}

define_class!(
    // SAFETY: UITextView has no subclassing requirements beyond its initializer and `WritingField` does not implement
    // Drop.
    #[unsafe(super(UITextView, UIScrollView, UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionWritingField"]
    #[ivars = Ivars]
    pub(super) struct WritingField;

    unsafe impl NSObjectProtocol for WritingField {}

    unsafe impl UIScrollViewDelegate for WritingField {}

    unsafe impl UITextViewDelegate for WritingField {
        #[unsafe(method(textViewDidChange:))]
        fn typed(&self, text: &UITextView) {
            guarded((), || {
                let text = text.text().to_string();
                self.ivars().hint.setHidden(!text.is_empty());
                (self.ivars().changed)(text);
            });
        }
    }
);

/// A field for a longer text that grows with it; VoiceOver calls it `title`, which stands in it while it is empty.
pub(super) fn long_text(
    mtm: MainThreadMarker,
    title: &str,
    text: &str,
    changed: impl Fn(String) + 'static,
) -> Retained<WritingField> {
    let hint = label(mtm, title, &Text::Body.font(), &UIColor::placeholderTextColor(), 1);
    hint.setAdjustsFontForContentSizeCategory(true);
    hint.setIsAccessibilityElement(false, mtm);
    hint.setHidden(!text.is_empty());
    let this = WritingField::alloc(mtm).set_ivars(Ivars {
        changed: Box::new(changed),
        hint: hint.clone(),
    });
    let container: Option<&NSTextContainer> = None;
    // SAFETY: `initWithFrame:textContainer:` is UITextView's designated initializer and the ivars are set.
    let this: Retained<WritingField> =
        unsafe { msg_send![super(this), initWithFrame: CGRect::ZERO, textContainer: container] };
    this.setFont(Some(&Text::Body.font()));
    this.setAdjustsFontForContentSizeCategory(true);
    this.setBackgroundColor(Some(&UIColor::clearColor()));
    this.setScrollEnabled(false);
    this.setTextContainerInset(UIEdgeInsets {
        top: 4.0,
        left: 0.0,
        bottom: 4.0,
        right: 0.0,
    });
    this.textContainer().setLineFragmentPadding(0.0);
    this.setText(Some(&ns(text)));
    this.setAccessibilityLabel(Some(&ns(title)), mtm);
    // SAFETY: the view is its own delegate, which it holds weakly.
    unsafe { this.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
    hint.setTranslatesAutoresizingMaskIntoConstraints(false);
    this.addSubview(&hint);
    activate(&[
        hint.leadingAnchor().constraintEqualToAnchor(&this.leadingAnchor()),
        hint.topAnchor()
            .constraintEqualToAnchor_constant(&this.topAnchor(), 4.0),
        this.heightAnchor().constraintGreaterThanOrEqualToConstant(TOUCH),
    ]);
    this
}

impl WritingField {
    pub(super) fn put(&self, text: &str) {
        self.setText(Some(&ns(text)));
        self.ivars().hint.setHidden(!text.is_empty());
    }
}

/// What a line is for, by which the keyboard helps.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Words,
    Addresses,
    Number,
}

/// A field for a line.
pub(super) fn line(
    mtm: MainThreadMarker,
    title: &str,
    text: &str,
    kind: Kind,
    changed: impl Fn(String) + 'static,
) -> Retained<UITextField> {
    let field = UITextField::new(mtm);
    field.setFont(Some(&Text::Body.font()));
    field.setAdjustsFontForContentSizeCategory(true);
    field.setText(Some(&ns(text)));
    field.setAccessibilityLabel(Some(&ns(title)), mtm);
    if kind != Kind::Words {
        let keyboard = if kind == Kind::Number {
            UIKeyboardType::NumberPad
        } else {
            UIKeyboardType::EmailAddress
        };
        set_traits(
            &*field,
            &[
                (sel!(setKeyboardType:), keyboard.0),
                (sel!(setAutocapitalizationType:), UITextAutocapitalizationType::None.0),
                (sel!(setAutocorrectionType:), UITextAutocorrectionType::No.0),
            ],
        );
    }
    let weak = Weak::from(&*field);
    let typed = act(mtm, move || {
        if let Some(field) = weak.load() {
            changed(field.text().map(|text| text.to_string()).unwrap_or_default());
        }
    });
    field.addAction_forControlEvents(&typed, UIControlEvents::EditingChanged);
    activate(&[field
        .heightAnchor()
        .constraintGreaterThanOrEqualToConstant(TOUCH - 16.0)]);
    field
}

fn act(mtm: MainThreadMarker, f: impl Fn() + 'static) -> Retained<UIAction> {
    let block = RcBlock::new(move |_: NonNull<UIAction>| guarded((), &f));
    // SAFETY: the action copies the block, which owns everything it calls.
    unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), mtm) }
}

/// `title` before `view`, or above it where the user reads very large text.
pub(super) fn labelled(mtm: MainThreadMarker, title: &str, view: &UIView, fills: bool) -> Retained<UIView> {
    let large = UIContentSizeCategoryIsAccessibilityCategory(
        &UIApplication::sharedApplication(mtm).preferredContentSizeCategory(),
    );
    let colour = if fills {
        UIColor::secondaryLabelColor()
    } else {
        UIColor::labelColor()
    };
    let title = label(mtm, title, &Text::Body.font(), &colour, 0);
    title.setIsAccessibilityElement(false, mtm);
    if large {
        let axis = UILayoutConstraintAxis::Vertical;
        let alignment = if fills {
            UIStackViewAlignment::Fill
        } else {
            UIStackViewAlignment::Leading
        };
        return stack(mtm, &[&title, view], axis, 4.0, alignment).into_super();
    }
    if fills {
        hug(&title);
    } else {
        hug(view);
    }
    let axis = UILayoutConstraintAxis::Horizontal;
    stack(mtm, &[&title, view], axis, 12.0, UIStackViewAlignment::Center).into_super()
}

/// A switch that VoiceOver calls `title`.
pub(super) fn switch(
    mtm: MainThreadMarker,
    title: &str,
    on: bool,
    changed: Option<Box<dyn Fn(bool)>>,
) -> Retained<UIView> {
    let switch = UISwitch::new(mtm);
    switch.setOn(on);
    switch.setAccessibilityLabel(Some(&ns(title)), mtm);
    switch.setEnabled(changed.is_some());
    if let Some(changed) = changed {
        let weak = Weak::from(&*switch);
        let turned = act(mtm, move || {
            if let Some(switch) = weak.load() {
                changed(switch.isOn());
            }
        });
        switch.addAction_forControlEvents(&turned, UIControlEvents::ValueChanged);
    }
    switch.into_super().into_super()
}

/// An entry of a menu, and whether it can be picked.
pub(super) type Choice = (String, bool);

/// A row titled `title` with a menu of `choices` whose button names the one at `chosen`.
pub(super) fn menu(
    mtm: MainThreadMarker,
    title: &str,
    choices: &[Choice],
    chosen: Option<usize>,
    changed: Option<Box<dyn Fn(usize)>>,
) -> Retained<UIView> {
    let enabled = changed.is_some();
    let changed = std::rc::Rc::new(changed);
    let actions = choices.iter().enumerate().map(|(place, (name, can))| {
        let changed = changed.clone();
        let action = screen::action(mtm, name, None, move || {
            if let Some(changed) = &*changed {
                changed(place);
            }
        });
        if chosen == Some(place) {
            action.setState(UIMenuElementState::On);
        }
        if !can {
            action.setAttributes(UIMenuElementAttributes::Disabled);
        }
        Retained::into_super(action)
    });
    let actions: Vec<Retained<UIMenuElement>> = actions.collect();
    let button =
        UIButton::buttonWithConfiguration_primaryAction(&UIButtonConfiguration::plainButtonConfiguration(mtm), None);
    let options = UIMenu::menuWithTitle_children(&ns(""), &NSArray::from_retained_slice(&actions), mtm);
    button.setMenu(Some(&options));
    button.setShowsMenuAsPrimaryAction(true);
    button.setChangesSelectionAsPrimaryAction(chosen.is_some());
    button.setEnabled(enabled);
    let value = chosen
        .and_then(|chosen| choices.get(chosen))
        .map_or("", |(name, _)| name);
    button.setAccessibilityLabel(Some(&ns(title)), mtm);
    button.setAccessibilityValue(Some(&ns(value)), mtm);
    labelled(mtm, title, &button, false)
}

/// A row titled `title` that picks a time of the day.
pub(super) fn time(
    mtm: MainThreadMarker,
    title: &str,
    at: Moment,
    changed: impl Fn(Moment) + 'static,
) -> Retained<UIView> {
    // In a zone without summer time every time of the day exists.
    let picker = picker(mtm, title, UIDatePickerMode::Time);
    picker.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(0)));
    picker.setDate(&NSDate::dateWithTimeIntervalSince1970(f64::from(at.0) * MINUTE));
    picked(&picker, move |seconds| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "minutes of a day"
        )]
        let minutes = (seconds / MINUTE).floor().rem_euclid(24.0 * MINUTE) as u16;
        changed(Moment(minutes));
    });
    labelled(mtm, title, &picker, false)
}

/// A row titled `title` that picks a day and a time, in seconds since 1970.
pub(super) fn date(mtm: MainThreadMarker, title: &str, at: u64, changed: impl Fn(u64) + 'static) -> Retained<UIView> {
    let picker = picker(mtm, title, UIDatePickerMode::DateAndTime);
    picker.setDate(&NSDate::dateWithTimeIntervalSince1970(
        std::time::Duration::from_secs(at).as_secs_f64(),
    ));
    picked(&picker, move |seconds| {
        changed(std::time::Duration::from_secs_f64(seconds.max(0.0)).as_secs());
    });
    labelled(mtm, title, &picker, false)
}

fn picker(mtm: MainThreadMarker, title: &str, mode: UIDatePickerMode) -> Retained<UIDatePicker> {
    let picker = UIDatePicker::new(mtm);
    picker.setDatePickerMode(mode);
    picker.setPreferredDatePickerStyle(UIDatePickerStyle::Compact);
    picker.setAccessibilityLabel(Some(&ns(title)), mtm);
    picker
}

fn picked(picker: &UIDatePicker, changed: impl Fn(f64) + 'static) {
    let weak = Weak::from(picker);
    let action = act(picker.mtm(), move || {
        if let Some(picker) = weak.load() {
            changed(picker.date().timeIntervalSince1970());
        }
    });
    picker.addAction_forControlEvents(&action, UIControlEvents::ValueChanged);
}
