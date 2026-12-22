//! Small builders for the views the thread screen is made of, and the hop back to the main thread.

use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly, Message, msg_send};
use objc2_foundation::{NSArray, NSString};
use objc2_ui_kit::{
    NSLayoutConstraint, UIColor, UIFont, UIFontDescriptorSymbolicTraits, UIFontTextStyle, UIImage,
    UIImageSymbolConfiguration, UIImageSymbolScale, UIImageView, UILabel, UILayoutConstraintAxis, UIStackView,
    UIStackViewAlignment, UIView,
};

use crate::appearance::{guarded, ns};

/// The Dynamic Type styles the screens use.
#[derive(Clone, Copy)]
pub(crate) enum Text {
    LargeTitle,
    Title3,
    Body,
    Headline,
    Subheadline,
    Footnote,
    Caption,
}

impl Text {
    pub(crate) fn style(self) -> &'static UIFontTextStyle {
        // SAFETY: the text style constants are immutable strings UIKit exports.
        unsafe {
            match self {
                Text::LargeTitle => objc2_ui_kit::UIFontTextStyleLargeTitle,
                Text::Title3 => objc2_ui_kit::UIFontTextStyleTitle3,
                Text::Body => objc2_ui_kit::UIFontTextStyleBody,
                Text::Headline => objc2_ui_kit::UIFontTextStyleHeadline,
                Text::Subheadline => objc2_ui_kit::UIFontTextStyleSubheadline,
                Text::Footnote => objc2_ui_kit::UIFontTextStyleFootnote,
                Text::Caption => objc2_ui_kit::UIFontTextStyleCaption1,
            }
        }
    }

    pub(crate) fn font(self) -> Retained<UIFont> {
        UIFont::preferredFontForTextStyle(self.style())
    }

    pub(crate) fn with(self, traits: UIFontDescriptorSymbolicTraits) -> Retained<UIFont> {
        let font = self.font();
        // SAFETY: the descriptor belongs to a font UIKit just made.
        let descriptor = unsafe { font.fontDescriptor() };
        match descriptor.fontDescriptorWithSymbolicTraits(traits) {
            Some(changed) => UIFont::fontWithDescriptor_size(&changed, 0.0),
            None => font,
        }
    }

    /// The monospaced system font at this style's current size.
    pub(crate) fn mono(self) -> Retained<UIFont> {
        // SAFETY: reading the size of a font UIKit just made.
        let size = unsafe { self.font().pointSize() };
        // SAFETY: the weight constant is an immutable number UIKit exports.
        UIFont::monospacedSystemFontOfSize_weight(size, unsafe { objc2_ui_kit::UIFontWeightRegular })
    }
}

/// A label of `lines` lines at most, 0 for any number.
pub(crate) fn label(
    mtm: MainThreadMarker,
    text: &str,
    font: &UIFont,
    colour: &UIColor,
    lines: isize,
) -> Retained<UILabel> {
    let label = UILabel::new(mtm);
    label.setText(Some(&ns(text)));
    // SAFETY: font and colour are valid objects the label retains.
    unsafe {
        label.setFont(Some(font));
        label.setTextColor(Some(colour));
    }
    label.setNumberOfLines(lines);
    label
}

/// SF Symbol `name` in `tint`, sized for text of style `text`.
pub(crate) fn symbol(mtm: MainThreadMarker, name: &str, tint: &UIColor, text: Text) -> Retained<UIImageView> {
    let view = UIImageView::initWithImage(UIImageView::alloc(mtm), UIImage::systemImageNamed(&ns(name)).as_deref());
    view.setPreferredSymbolConfiguration(Some(&UIImageSymbolConfiguration::configurationWithTextStyle_scale(
        text.style(),
        UIImageSymbolScale::Medium,
    )));
    // SAFETY: the colour is a valid object the view retains.
    unsafe { view.setTintColor(Some(tint)) };
    hug(&view);
    view
}

/// Keeps `view` at its own size along both axes.
pub(crate) fn hug(view: &UIView) {
    for axis in [UILayoutConstraintAxis::Horizontal, UILayoutConstraintAxis::Vertical] {
        view.setContentHuggingPriority_forAxis(750.0, axis);
        view.setContentCompressionResistancePriority_forAxis(1000.0, axis);
    }
}

/// A stack of `views` along `axis`.
pub(crate) fn stack(
    mtm: MainThreadMarker,
    views: &[&UIView],
    axis: UILayoutConstraintAxis,
    spacing: f64,
    alignment: UIStackViewAlignment,
) -> Retained<UIStackView> {
    let stack = UIStackView::new(mtm);
    stack.setAxis(axis);
    stack.setSpacing(spacing);
    stack.setAlignment(alignment);
    for view in views {
        stack.addArrangedSubview(view);
    }
    stack
}

/// Rounds `view`'s corners with the continuous curve of the system's shapes.
pub(crate) fn round(view: &UIView, radius: f64) {
    let layer = view.layer();
    // SAFETY: `setCornerRadius:` takes a CGFloat and `setCornerCurve:` one of CALayer's curve names.
    unsafe {
        let _: () = msg_send![&*layer, setCornerRadius: radius];
        let _: () = msg_send![&*layer, setCornerCurve: &*NSString::from_str("continuous")];
    }
    view.setClipsToBounds(true);
}

pub(crate) fn activate(constraints: &[Retained<NSLayoutConstraint>]) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(constraints), mtm);
}

/// A callback for a worker thread that runs `f` with its value on the main thread with `object`, if `object` still
/// exists by then.
pub(crate) fn later<T: Message + MainThreadOnly + 'static, V: Send + 'static>(
    object: &T,
    f: impl FnOnce(&T, V) + Send + 'static,
) -> impl FnOnce(V) + Send + 'static {
    let weak = MainThreadBound::new(Weak::from(object), object.mtm());
    move |value| {
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            if let Some(object) = weak.get(mtm).load() {
                guarded((), || f(&object, value));
            }
        });
    }
}
