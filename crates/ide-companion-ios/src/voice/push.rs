//! Dictation for one thread (E247): a small round microphone button; a tap starts recording, the next puts the
//! text into the input field.

use std::cell::{OnceCell, RefCell};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect};
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, NSObjectUIAccessibility, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIColor, UIControl, UIControlEvents, UIImage, UIImageSymbolConfiguration,
    UIImageSymbolWeight, UIImageView, UIImpactFeedbackGenerator, UIImpactFeedbackStyle, UIResponder, UIView,
    UIViewAnimationOptions, UIViewContentMode,
};
use splat_i18n::t;

use super::hub;
use crate::appearance::{guarded, ns};
use crate::speech::state::Phase;

/// The side of the button as drawn.
const SIDE: f64 = 36.0;
/// How far touches reach beyond the drawn button, so a finger gets the 44 pt it needs.
const REACH: f64 = 4.0;

/// Takes text and whether to send it.
type Deliver = Box<dyn Fn(&str, bool)>;

pub(crate) struct Ivars {
    session: RefCell<String>,
    /// Takes the dictated text into the input field and sends it when told.
    deliver: Deliver,
    /// Hears whether a dictation runs.
    changed: Box<dyn Fn(bool)>,
    halo: OnceCell<Retained<UIImageView>>,
}

define_class!(
    // SAFETY: UIButton has no subclassing requirements and `PushButton` does not implement Drop.
    #[unsafe(super(UIButton, UIControl, UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionVoicePushButton"]
    #[ivars = Ivars]
    pub(crate) struct PushButton;

    unsafe impl NSObjectProtocol for PushButton {}

    impl PushButton {
        #[unsafe(method(tapped:))]
        fn tapped(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.feel(0.8);
                hub(self.mtm()).tap(self, &self.session());
            });
        }

        #[unsafe(method(pointInside:withEvent:))]
        fn point_inside(&self, point: CGPoint, _event: Option<&AnyObject>) -> Bool {
            let bounds = self.bounds();
            Bool::new(
                point.x >= -REACH
                    && point.y >= -REACH
                    && point.x <= bounds.size.width + REACH
                    && point.y <= bounds.size.height + REACH,
            )
        }

        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            // SAFETY: UIButton's own layout runs first, as UIKit expects of an override.
            let () = unsafe { msg_send![super(self), layoutSubviews] };
            if let Some(halo) = self.ivars().halo.get() {
                halo.setFrame(self.bounds());
            }
        }
    }
);

/// A round microphone button for thread `session`: tap to speak, tap again to have `deliver` take the text, with
/// whether to send it; `changed` hears whether a dictation runs. It asks for 36 pt by 36 pt and takes touches 4 pt
/// around that.
pub(crate) fn dictation_button(
    mtm: MainThreadMarker,
    session: String,
    deliver: impl Fn(&str, bool) + 'static,
    changed: impl Fn(bool) + 'static,
) -> Retained<UIButton> {
    let this = PushButton::alloc(mtm).set_ivars(Ivars {
        session: RefCell::new(session),
        deliver: Box::new(deliver),
        changed: Box::new(changed),
        halo: OnceCell::new(),
    });
    // SAFETY: `initWithFrame:` is UIView's designated initializer and the ivars are set.
    let button: Retained<PushButton> = unsafe { msg_send![super(this), initWithFrame: CGRect::ZERO] };
    let halo = UIImageView::initWithImage(
        UIImageView::alloc(mtm),
        UIImage::systemImageNamed(&ns("circle.fill")).as_deref(),
    );
    halo.setContentMode(UIViewContentMode::ScaleToFill);
    halo.setUserInteractionEnabled(false);
    halo.setHidden(true);
    button.insertSubview_atIndex(&halo, 0);
    let _ = button.ivars().halo.set(halo);
    button.setTranslatesAutoresizingMaskIntoConstraints(false);
    button.widthAnchor().constraintEqualToConstant(SIDE).setActive(true);
    button.heightAnchor().constraintEqualToConstant(SIDE).setActive(true);
    // SAFETY: the button is its own target and lives as long as it can be touched.
    unsafe {
        button.addTarget_action_forControlEvents(Some(&button), sel!(tapped:), UIControlEvents::TouchUpInside);
    }
    hub(mtm).add_push(&button);
    Retained::into_super(button)
}

fn scale(by: f64) -> CGAffineTransform {
    CGAffineTransform {
        a: by,
        b: 0.0,
        c: 0.0,
        d: by,
        tx: 0.0,
        ty: 0.0,
    }
}

impl PushButton {
    pub(crate) fn session(&self) -> String {
        self.ivars().session.borrow().clone()
    }

    pub(super) fn set_session(&self, session: &str) {
        *self.ivars().session.borrow_mut() = session.to_owned();
    }

    pub(crate) fn deliver(&self, text: &str, send: bool) {
        (self.ivars().deliver)(text, send);
    }

    fn feel(&self, intensity: f64) {
        UIImpactFeedbackGenerator::feedbackGeneratorWithStyle_forView(UIImpactFeedbackStyle::Medium, self)
            .impactOccurredWithIntensity(intensity);
    }

    /// Shows `phase`: a grey microphone at rest, filled in the tint and pulsing while listening, a spinner while the
    /// text is on its way, red only for a failure.
    pub(crate) fn show(&self, phase: Phase) {
        let mtm = self.mtm();
        let listening = phase == Phase::Listening;
        let configuration = match phase {
            Phase::Listening => UIButtonConfiguration::filledButtonConfiguration(mtm),
            Phase::Failed => UIButtonConfiguration::tintedButtonConfiguration(mtm),
            _ => {
                let gray = UIButtonConfiguration::grayButtonConfiguration(mtm);
                gray.setBaseForegroundColor(Some(&UIColor::labelColor()));
                gray
            }
        };
        let symbol = match phase {
            Phase::Failed => "exclamationmark.triangle.fill",
            Phase::Listening => "mic.fill",
            _ => "mic",
        };
        configuration.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
        configuration.setPreferredSymbolConfigurationForImage(Some(
            &UIImageSymbolConfiguration::configurationWithPointSize_weight(16.0, UIImageSymbolWeight::Medium),
        ));
        configuration.setContentInsets(NSDirectionalEdgeInsets {
            top: 0.0,
            leading: 0.0,
            bottom: 0.0,
            trailing: 0.0,
        });
        configuration.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
        configuration.setShowsActivityIndicator(matches!(phase, Phase::Connecting | Phase::Thinking));
        if phase == Phase::Failed {
            configuration.setBaseForegroundColor(Some(&UIColor::systemRedColor()));
            configuration.setBaseBackgroundColor(Some(&UIColor::systemRedColor()));
        }
        self.setConfiguration(Some(&configuration));
        self.pulse(listening);
        let label = match phase {
            Phase::Listening => t("Hört zu, zum Übernehmen tippen"),
            Phase::Connecting => t("Verbinde …"),
            Phase::Thinking => t("Schreibt mit"),
            Phase::Failed => t("Fehler, tippen für den Grund"),
            _ => t("Zum Diktieren tippen"),
        };
        self.setAccessibilityLabel(Some(&ns(label)), mtm);
        (self.ivars().changed)(matches!(phase, Phase::Connecting | Phase::Listening | Phase::Thinking));
    }

    /// A ring that swells and fades behind the button while it listens.
    fn pulse(&self, on: bool) {
        let Some(halo) = self.ivars().halo.get() else { return };
        // SAFETY: the tint is set on a view of this button, on the main thread.
        unsafe { halo.setTintColor(Some(&UIColor::tintColor())) };
        halo.setFrame(self.bounds());
        if !on {
            halo.setHidden(true);
            return;
        }
        halo.setHidden(false);
        halo.setAlpha(0.35);
        halo.setTransform(scale(1.0));
        let target = halo.clone();
        let grow = RcBlock::new(move || {
            target.setAlpha(0.0);
            target.setTransform(scale(1.35));
        });
        UIView::animateWithDuration_delay_options_animations_completion(
            1.1,
            0.0,
            UIViewAnimationOptions::Repeat
                | UIViewAnimationOptions::CurveEaseOut
                | UIViewAnimationOptions::AllowUserInteraction,
            &grow,
            None::<&block2::DynBlock<dyn Fn(Bool)>>,
            self.mtm(),
        );
    }
}
