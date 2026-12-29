//! Speaking with the central agent from its page (docs/phase-43.md, E633): the button that begins it, and the strip
//! that says as long as the microphone is on and ends it with one tap.

use std::cell::OnceCell;

use ide_central::speech;
use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2_ui_kit::{
    NSLayoutConstraint, NSObjectUIAccessibility, UIBarButtonItem, UIButton, UIButtonConfiguration, UIColor,
    UIContentSizeCategoryAdjusting, UILabel, UILayoutConstraintAxis, UIStackViewAlignment, UIView,
};
use splat_i18n::t;

use crate::appearance::ns;
use crate::speech::hub::offers;
use crate::speech::state::Phase;
use crate::view_kit::{Text, activate, hug, label, stack, symbol};
use crate::{hub_link, screen, voice};

const TOUCH: f64 = 44.0;
const MARGIN: f64 = 16.0;

pub(super) struct Speaking {
    pub(super) strip: Retained<UIView>,
    says: Retained<UILabel>,
    /// Holds the strip closed while nobody speaks with the agent.
    closed: Retained<NSLayoutConstraint>,
    button: OnceCell<Retained<UIBarButtonItem>>,
}

impl Speaking {
    pub(super) fn new(mtm: MainThreadMarker) -> Speaking {
        let sign = symbol(mtm, "mic.fill", &UIColor::tintColor(), Text::Body);
        let says = label(mtm, "", &Text::Body.font(), &UIColor::labelColor(), 0);
        says.setAdjustsFontForContentSizeCategory(true);
        let config = UIButtonConfiguration::tintedButtonConfiguration(mtm);
        let ends = screen::action(mtm, t("Beenden"), None, move || voice::leave_hub(mtm));
        let end = UIButton::buttonWithConfiguration_primaryAction(&config, Some(&ends));
        end.setAccessibilityLabel(Some(&ns(Phase::Listening.offer())), mtm);
        hug(&end);
        let line = stack(
            mtm,
            &[&sign, &says, &end],
            UILayoutConstraintAxis::Horizontal,
            8.0,
            UIStackViewAlignment::Center,
        );
        let strip = UIView::new(mtm);
        strip.setBackgroundColor(Some(&UIColor::systemGroupedBackgroundColor()));
        strip.setClipsToBounds(true);
        strip.setHidden(true);
        line.setTranslatesAutoresizingMaskIntoConstraints(false);
        strip.addSubview(&line);
        let guide = strip.safeAreaLayoutGuide();
        let bottom = line.bottomAnchor().constraintEqualToAnchor(&strip.bottomAnchor());
        // Gives way to the closed strip.
        bottom.setPriority(999.0);
        let closed = strip.heightAnchor().constraintEqualToConstant(0.0);
        activate(&[
            line.topAnchor()
                .constraintEqualToAnchor_constant(&strip.topAnchor(), 8.0),
            bottom,
            line.leadingAnchor()
                .constraintEqualToAnchor_constant(&guide.leadingAnchor(), MARGIN),
            line.trailingAnchor()
                .constraintEqualToAnchor_constant(&guide.trailingAnchor(), -MARGIN),
            end.heightAnchor().constraintGreaterThanOrEqualToConstant(TOUCH),
            closed.clone(),
        ]);
        Speaking {
            strip,
            says,
            closed,
            button: OnceCell::new(),
        }
    }

    /// Shows from now on where the conversation stands.
    pub(super) fn follow(&self, mtm: MainThreadMarker) {
        let strip = Weak::from(&*self.strip);
        let says = Weak::from(&*self.says);
        let closed = Weak::from(&*self.closed);
        voice::watch(mtm, move || {
            let (Some(strip), Some(says), Some(closed)) = (strip.load(), says.load(), closed.load()) else {
                return false;
            };
            let phase = voice::hub_phase(mtm);
            if let Some(phase) = phase {
                let words = [Some(t("Mikrofon an")), phase.word()];
                let words: Vec<&str> = words.into_iter().flatten().collect();
                says.setText(Some(&ns(&words.join(" · "))));
            }
            strip.setHidden(phase.is_none());
            closed.setActive(phase.is_none());
            true
        });
    }

    /// The button that begins the conversation, where the server takes speech.
    pub(super) fn button(&self, mtm: MainThreadMarker) -> Option<Retained<UIBarButtonItem>> {
        let is_offered = hub_link::with_hub(mtm, |hub| offers(hub, speech::IS_ON)) == Some(true);
        is_offered.then(|| self.button.get_or_init(|| voice::hub_button(mtm)).clone())
    }
}
