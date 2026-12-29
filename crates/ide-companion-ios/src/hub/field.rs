//! The field under the conversation: a line that grows with its text, and the button that sends it, or stops the agent
//! while nothing is typed.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_core_foundation::{CGFloat, CGSize};
use objc2_ui_kit::{
    NSLayoutConstraint, NSObjectUIAccessibility, UIAction, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIColor, UIContentSizeCategoryAdjusting, UIEdgeInsets, UIImage, UILabel,
    UITextView, UITextViewDelegate, UIView,
};
use splat_i18n::t;

use crate::appearance::ns;
use crate::view_kit::{Text, activate, label, round};

/// How many lines it grows to before it scrolls.
const LINES: CGFloat = 5.0;
const INSET: CGFloat = 11.0;
/// The least side of what takes a finger.
const TOUCH: CGFloat = 44.0;
const MARGIN: CGFloat = 16.0;

pub(super) struct Field {
    pub(super) root: Retained<UIView>,
    text: Retained<UITextView>,
    hint: Retained<UILabel>,
    button: Retained<UIButton>,
    tall: Retained<NSLayoutConstraint>,
    stops: Cell<Option<bool>>,
}

impl Field {
    pub(super) fn new(
        mtm: MainThreadMarker,
        delegate: &ProtocolObject<dyn UITextViewDelegate>,
        action: &UIAction,
    ) -> Field {
        let text = UITextView::new(mtm);
        text.setFont(Some(&Text::Body.font()));
        text.setAdjustsFontForContentSizeCategory(true);
        text.setBackgroundColor(Some(&UIColor::secondarySystemGroupedBackgroundColor()));
        text.setScrollEnabled(false);
        text.setTextContainerInset(UIEdgeInsets {
            top: INSET,
            left: 12.0,
            bottom: INSET,
            right: 12.0,
        });
        text.setAccessibilityLabel(Some(&ns(t("Nachricht an die Zentrale"))), mtm);
        // SAFETY: the controller owns the field, so it outlives the view's weak reference to its delegate.
        unsafe { text.setDelegate(Some(delegate)) };
        round(&text, TOUCH / 2.0);
        let colour = UIColor::placeholderTextColor();
        let hint = label(mtm, t("Nachricht an die Zentrale"), &Text::Body.font(), &colour, 1);
        hint.setAdjustsFontForContentSizeCategory(true);
        hint.setIsAccessibilityElement(false, mtm);
        let config = UIButtonConfiguration::filledButtonConfiguration(mtm);
        config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
        let button = UIButton::buttonWithConfiguration_primaryAction(&config, Some(action));
        let root = UIView::new(mtm);
        root.setBackgroundColor(Some(&UIColor::systemGroupedBackgroundColor()));
        let parts: [&UIView; 2] = [&text, &button];
        for view in parts {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            root.addSubview(view);
        }
        hint.setTranslatesAutoresizingMaskIntoConstraints(false);
        text.addSubview(&hint);
        let tall = text.heightAnchor().constraintEqualToConstant(TOUCH);
        let guide = root.safeAreaLayoutGuide();
        let frame = text.frameLayoutGuide();
        activate(&[
            text.topAnchor()
                .constraintEqualToAnchor_constant(&root.topAnchor(), 8.0),
            text.bottomAnchor()
                .constraintEqualToAnchor_constant(&root.bottomAnchor(), -8.0),
            text.leadingAnchor()
                .constraintEqualToAnchor_constant(&guide.leadingAnchor(), MARGIN),
            button
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&text.trailingAnchor(), 8.0),
            button
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&guide.trailingAnchor(), -MARGIN),
            button.bottomAnchor().constraintEqualToAnchor(&text.bottomAnchor()),
            button.widthAnchor().constraintEqualToConstant(TOUCH),
            button.heightAnchor().constraintEqualToConstant(TOUCH),
            hint.leadingAnchor()
                .constraintEqualToAnchor_constant(&frame.leadingAnchor(), 17.0),
            hint.trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&frame.trailingAnchor(), -17.0),
            hint.topAnchor()
                .constraintEqualToAnchor_constant(&frame.topAnchor(), INSET),
            tall.clone(),
        ]);
        let field = Field {
            root,
            text,
            hint,
            button,
            tall,
            stops: Cell::new(None),
        };
        field.update(false);
        field
    }

    /// What is typed, without the blanks around it.
    pub(super) fn typed(&self) -> String {
        self.text.text().to_string().trim().to_owned()
    }

    pub(super) fn set(&self, text: &str) {
        self.text.setText(Some(&ns(text)));
    }

    /// Whether a tap on the button stops the agent.
    pub(super) fn stops(&self) -> bool {
        self.stops.get() == Some(true)
    }

    /// Shows what the button does while the agent `works` or not, and makes room for the text.
    pub(super) fn update(&self, works: bool) {
        self.hint.setHidden(!self.text.text().is_empty());
        let empty = self.typed().is_empty();
        let stops = works && empty;
        if self.stops.replace(Some(stops)) != Some(stops)
            && let Some(config) = self.button.configuration()
        {
            let (symbol, name) = if stops {
                ("stop.fill", t("Stoppen"))
            } else {
                ("arrow.up", t("Senden"))
            };
            config.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
            self.button.setConfiguration(Some(&config));
            self.button.setAccessibilityLabel(Some(&ns(name)), self.button.mtm());
        }
        self.button.setEnabled(stops || !empty);
        self.fit();
    }

    pub(super) fn fit(&self) {
        let width = self.text.bounds().size.width;
        if width <= 0.0 {
            return;
        }
        // SAFETY: reading the line height of a font UIKit just made.
        let most = unsafe { Text::Body.font().lineHeight() } * LINES + 2.0 * INSET;
        let height = CGFloat::MAX;
        let needs = self.text.sizeThatFits(CGSize { width, height }).height;
        self.tall.setConstant(needs.min(most).max(TOUCH));
        self.text.setScrollEnabled(needs > most);
    }
}
