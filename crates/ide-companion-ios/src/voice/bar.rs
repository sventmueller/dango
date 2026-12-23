//! The app-wide voice button for a navigation bar: a waveform that starts and ends the conversation and says, next to
//! the symbol, where it stands.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::CGRect;
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIBarButtonItem, UIButton, UIButtonConfiguration, UIButtonConfigurationSize, UIColor,
    UIControl, UIControlEvents, UIImage, UIImageSymbolConfiguration, UIImageSymbolWeight, UIResponder, UIView,
};
use splat_i18n::t;

use super::hub;
use crate::appearance::{guarded, ns};
use crate::speech::state::Phase;

define_class!(
    // SAFETY: UIButton has no subclassing requirements and `BarButton` does not implement Drop.
    #[unsafe(super(UIButton, UIControl, UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionVoiceBarButton"]
    pub(crate) struct BarButton;

    unsafe impl NSObjectProtocol for BarButton {}

    impl BarButton {
        #[unsafe(method(tapped:))]
        fn tapped(&self, _sender: Option<&AnyObject>) {
            guarded((), || hub(self.mtm()).toggle(self));
        }
    }
);

/// The bar button that starts and ends the app-wide conversation, or asks for the key when none is stored.
pub(crate) fn button(mtm: MainThreadMarker) -> Retained<UIBarButtonItem> {
    // SAFETY: `initWithFrame:` is UIView's designated initializer; the class has no ivars to set.
    // SAFETY: `initWithFrame:` is UIView's designated initializer; the class has no ivars to set.
    let button: Retained<BarButton> = unsafe { msg_send![BarButton::alloc(mtm), initWithFrame: CGRect::ZERO] };
    // SAFETY: the button is its own target and lives as long as it can be tapped.
    unsafe { button.addTarget_action_forControlEvents(Some(&button), sel!(tapped:), UIControlEvents::TouchUpInside) };
    hub(mtm).add_bar(&button);
    UIBarButtonItem::initWithCustomView(UIBarButtonItem::alloc(mtm), &button)
}

impl BarButton {
    /// Shows `phase`: the symbol, a short word while a conversation runs, red only for a failure.
    pub(crate) fn show(&self, phase: Phase) {
        let mtm = self.mtm();
        let (symbol, title, colour) = match phase {
            Phase::Idle => ("waveform", None, UIColor::tintColor()),
            Phase::Connecting => ("waveform", Some(t("Verbinde …")), UIColor::secondaryLabelColor()),
            Phase::Listening => ("waveform", Some(t("Hört zu")), UIColor::tintColor()),
            Phase::Thinking => ("ellipsis", Some(t("Denkt nach")), UIColor::tintColor()),
            Phase::Speaking => ("speaker.wave.2.fill", Some(t("Spricht")), UIColor::tintColor()),
            Phase::Ended => ("waveform", Some(t("Beendet")), UIColor::secondaryLabelColor()),
            Phase::Failed => (
                "exclamationmark.triangle.fill",
                Some(t("Fehler")),
                UIColor::systemRedColor(),
            ),
        };
        let configuration = UIButtonConfiguration::plainButtonConfiguration(mtm);
        configuration.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
        configuration.setPreferredSymbolConfigurationForImage(Some(
            &UIImageSymbolConfiguration::configurationWithPointSize_weight(17.0, UIImageSymbolWeight::Medium),
        ));
        configuration.setTitle(title.map(ns).as_deref());
        configuration.setImagePadding(6.0);
        configuration.setButtonSize(UIButtonConfigurationSize::Small);
        configuration.setBaseForegroundColor(Some(&colour));
        configuration.setShowsActivityIndicator(phase == Phase::Connecting);
        self.setConfiguration(Some(&configuration));
        let label = match phase {
            Phase::Idle | Phase::Ended => t("Gespräch beginnen"),
            Phase::Failed => t("Warum das Gespräch fehlschlug"),
            _ => t("Gespräch beenden"),
        };
        self.setAccessibilityLabel(Some(&ns(label)), mtm);
        self.sizeToFit();
    }
}
