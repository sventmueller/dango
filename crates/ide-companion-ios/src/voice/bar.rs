//! The app-wide voice button for a navigation bar: a waveform that starts and ends the conversation and says, next to
//! the symbol, where it stands.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::CGRect;
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIBarButtonItem, UIButton, UIButtonConfiguration, UIButtonConfigurationSize, UIColor,
    UIControl, UIControlEvents, UIImage, UIImageSymbolConfiguration, UIImageSymbolWeight, UIResponder, UIView,
};

use super::hub;
use crate::appearance::{guarded, ns};
use crate::speech::realtime::Room;
use crate::speech::state::Phase;

define_class!(
    // SAFETY: UIButton has no subclassing requirements and `BarButton` does not implement Drop.
    #[unsafe(super(UIButton, UIControl, UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionVoiceBarButton"]
    #[ivars = Room]
    pub(crate) struct BarButton;

    unsafe impl NSObjectProtocol for BarButton {}

    impl BarButton {
        #[unsafe(method(tapped:))]
        fn tapped(&self, _sender: Option<&AnyObject>) {
            guarded((), || hub(self.mtm()).toggle(self, *self.ivars()));
        }
    }
);

/// The bar button that starts and ends the app-wide conversation, or asks for the key when none is stored.
pub(crate) fn button(mtm: MainThreadMarker) -> Retained<UIBarButtonItem> {
    button_for(mtm, Room::App)
}

/// The same for a conversation with the central agent.
pub(crate) fn hub_button(mtm: MainThreadMarker) -> Retained<UIBarButtonItem> {
    button_for(mtm, Room::Hub)
}

fn button_for(mtm: MainThreadMarker, room: Room) -> Retained<UIBarButtonItem> {
    let button = BarButton::alloc(mtm).set_ivars(room);
    // SAFETY: `initWithFrame:` is UIView's designated initializer and the ivars are set.
    let button: Retained<BarButton> = unsafe { msg_send![super(button), initWithFrame: CGRect::ZERO] };
    // SAFETY: the button is its own target and lives as long as it can be tapped.
    unsafe { button.addTarget_action_forControlEvents(Some(&button), sel!(tapped:), UIControlEvents::TouchUpInside) };
    hub(mtm).add_bar(&button);
    UIBarButtonItem::initWithCustomView(UIBarButtonItem::alloc(mtm), &button)
}

impl BarButton {
    /// Shows `phase`: the symbol, a short word while a conversation runs, red only for a failure.
    pub(crate) fn show(&self, phase: Phase) {
        let mtm = self.mtm();
        let (symbol, colour) = match phase {
            Phase::Idle | Phase::Listening => ("waveform", UIColor::tintColor()),
            Phase::Connecting | Phase::Ended => ("waveform", UIColor::secondaryLabelColor()),
            Phase::Thinking => ("ellipsis", UIColor::tintColor()),
            Phase::Speaking => ("speaker.wave.2.fill", UIColor::tintColor()),
            Phase::Failed => ("exclamationmark.triangle.fill", UIColor::systemRedColor()),
        };
        let configuration = UIButtonConfiguration::plainButtonConfiguration(mtm);
        configuration.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
        configuration.setPreferredSymbolConfigurationForImage(Some(
            &UIImageSymbolConfiguration::configurationWithPointSize_weight(17.0, UIImageSymbolWeight::Medium),
        ));
        configuration.setTitle(phase.word().map(ns).as_deref());
        configuration.setImagePadding(6.0);
        configuration.setButtonSize(UIButtonConfigurationSize::Small);
        configuration.setBaseForegroundColor(Some(&colour));
        configuration.setShowsActivityIndicator(phase == Phase::Connecting);
        self.setConfiguration(Some(&configuration));
        self.setAccessibilityLabel(Some(&ns(phase.offer())), mtm);
        self.sizeToFit();
    }
}
