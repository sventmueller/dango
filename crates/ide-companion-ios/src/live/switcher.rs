//! The row over the keys that switches between the terminals of the workspace and opens another one.

use std::cell::RefCell;
use std::rc::Rc;

use ide_companion::Status;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, NSObjectUIAccessibility as _, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIButtonConfigurationSize, UIColor, UIControlEvents, UIImage,
    UILayoutConstraintAxis, UIScrollView, UIStackView, UIStackViewAlignment, UIView,
};
use splat_i18n::t;

use super::chips::Chip;
use crate::appearance::{ns, rgb, status_text};
use crate::order::status_symbol;
use crate::screen::action;
use crate::view_kit::{activate, stack};

/// The least side of what a finger hits, as Apple asks.
const SIDE: f64 = 44.0;

/// What the row asks for.
#[derive(Clone)]
pub(super) enum Chosen {
    /// The terminal of this id and title.
    Terminal(String, String),
    New,
}

type Choose = Rc<dyn Fn(Chosen)>;

pub(super) struct Switcher {
    pub(super) root: Retained<UIView>,
    scroll: Retained<UIScrollView>,
    row: Retained<UIStackView>,
    new: Retained<UIButton>,
    shown: RefCell<Vec<Chip>>,
    choose: Choose,
}

impl Switcher {
    pub(super) fn new(mtm: MainThreadMarker, choose: impl Fn(Chosen) + 'static) -> Switcher {
        let choose: Choose = Rc::new(choose);
        let across = UILayoutConstraintAxis::Horizontal;
        let row = stack(mtm, &[], across, 0.0, UIStackViewAlignment::Fill);
        row.setTranslatesAutoresizingMaskIntoConstraints(false);
        let scroll = UIScrollView::new(mtm);
        scroll.setShowsHorizontalScrollIndicator(false);
        scroll.addSubview(&row);
        let look = UIButtonConfiguration::plainButtonConfiguration(mtm);
        look.setImage(UIImage::systemImageNamed(&ns("plus")).as_deref());
        look.setBaseForegroundColor(Some(&UIColor::labelColor()));
        look.setButtonSize(UIButtonConfigurationSize::Small);
        let ask = Rc::clone(&choose);
        let new = UIButton::buttonWithConfiguration_primaryAction(
            &look,
            Some(&action(mtm, "", None, move || ask(Chosen::New))),
        );
        new.setAccessibilityLabel(Some(&ns(t("Neues Terminal"))), mtm);
        let parts: [&UIView; 2] = [&scroll, &new];
        let middle = stack(mtm, &parts, across, 6.0, UIStackViewAlignment::Center);
        middle.setTranslatesAutoresizingMaskIntoConstraints(false);
        let root = UIView::new(mtm);
        root.addSubview(&middle);
        let (content, frame) = (scroll.contentLayoutGuide(), scroll.frameLayoutGuide());
        let natural = (scroll.widthAnchor()).constraintEqualToAnchor(&row.widthAnchor());
        natural.setPriority(700.0);
        activate(&[
            natural,
            row.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
            row.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
            row.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
            row.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
            row.heightAnchor().constraintEqualToAnchor(&frame.heightAnchor()),
            scroll.heightAnchor().constraintEqualToConstant(SIDE),
            new.heightAnchor().constraintEqualToConstant(SIDE),
            new.widthAnchor().constraintEqualToConstant(SIDE),
            middle
                .topAnchor()
                .constraintEqualToAnchor_constant(&root.topAnchor(), 4.0),
            middle.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor()),
            middle.centerXAnchor().constraintEqualToAnchor(&root.centerXAnchor()),
            (middle.leadingAnchor()).constraintGreaterThanOrEqualToAnchor_constant(&root.leadingAnchor(), 8.0),
        ]);
        scroll.setHidden(true);
        Switcher {
            root,
            scroll,
            row,
            new,
            shown: RefCell::new(Vec::new()),
            choose,
        }
    }

    /// Offers `chips`, and another terminal where one may start.
    pub(super) fn show(&self, chips: Vec<Chip>, starts: bool) {
        self.new.setEnabled(starts);
        if *self.shown.borrow() == chips {
            return;
        }
        for old in self.row.arrangedSubviews() {
            old.removeFromSuperview();
        }
        self.scroll.setHidden(chips.is_empty());
        let mut current = None;
        for chip in &chips {
            let button = self.button(chip);
            self.row.addArrangedSubview(&button);
            if chip.current {
                current = Some(button);
            }
        }
        self.shown.replace(chips);
        if let Some(current) = current {
            self.root.layoutIfNeeded();
            self.scroll.scrollRectToVisible_animated(current.frame(), false);
        }
    }

    fn button(&self, chip: &Chip) -> Retained<UIButton> {
        let mtm = self.root.mtm();
        let look = UIButtonConfiguration::filledButtonConfiguration(mtm);
        look.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
        look.setButtonSize(UIButtonConfigurationSize::Mini);
        let (ground, text) = if chip.current {
            (UIColor::tertiarySystemFillColor(), UIColor::labelColor())
        } else {
            (UIColor::clearColor(), UIColor::labelColor())
        };
        look.setBaseBackgroundColor(Some(&ground));
        look.setBaseForegroundColor(Some(&text));
        look.setTitle(Some(&ns(&chip.name)));
        let symbol = match &chip.agent {
            _ if chip.waits => status_symbol(Status::Waiting),
            Some(_) => "sparkle",
            None => "apple.terminal",
        };
        let colour = if chip.waits {
            Some(UIColor::systemOrangeColor())
        } else {
            (chip.agent.as_deref()).and_then(ide_companion::agent_colour).map(rgb)
        };
        let image = UIImage::systemImageNamed(&ns(symbol));
        let image = match (image, colour) {
            (Some(image), Some(colour)) => Some(
                image.imageWithTintColor_renderingMode(&colour, objc2_ui_kit::UIImageRenderingMode::AlwaysOriginal),
            ),
            (image, _) => image,
        };
        look.setImage(image.as_deref());
        look.setImagePadding(4.0);
        look.setContentInsets(NSDirectionalEdgeInsets {
            top: 0.0,
            leading: 10.0,
            bottom: 0.0,
            trailing: 10.0,
        });
        let button = UIButton::buttonWithConfiguration_primaryAction(&look, None);
        button.setSelected(chip.current);
        if chip.waits {
            button.setAccessibilityValue(Some(&ns(status_text(Status::Waiting))), mtm);
        }
        activate(&[button.widthAnchor().constraintGreaterThanOrEqualToConstant(SIDE)]);
        if !chip.current {
            let choose = Rc::clone(&self.choose);
            let to = Chosen::Terminal(chip.id.clone(), chip.title.clone());
            button.addAction_forControlEvents(
                &action(mtm, "", None, move || choose(to.clone())),
                UIControlEvents::TouchUpInside,
            );
        }
        button
    }
}
