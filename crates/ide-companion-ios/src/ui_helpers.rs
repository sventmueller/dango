//! Small helpers the screens of phase 20 share: an action that calls back into a controller it holds weakly, an
//! alert with one button and one that asks for a line.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_ui_kit::{
    UIAction, UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIApplication,
    UITextAutocapitalizationType, UITextAutocorrectionType, UITextField, UIViewController, UIWindowScene,
};
use splat_i18n::t;

use crate::appearance::{guarded, ns};

/// An action that runs `f` with `object` as long as `object` exists.
pub(crate) fn action<T: Message + MainThreadOnly + 'static>(
    object: &T,
    f: impl Fn(&T) + 'static,
) -> Retained<UIAction> {
    let weak = Weak::from(object);
    let block = RcBlock::new(move |_: NonNull<UIAction>| {
        if let Some(object) = weak.load() {
            guarded((), || f(&object));
        }
    });
    // SAFETY: the action copies the block, which holds the object weakly.
    unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), object.mtm()) }
}

/// The controller the app shows on top; `None` while it has no window.
pub(crate) fn front(mtm: MainThreadMarker) -> Option<Retained<UIViewController>> {
    let scenes = UIApplication::sharedApplication(mtm).connectedScenes();
    let mut top = (scenes.iter())
        .filter_map(|scene| scene.downcast::<UIWindowScene>().ok())
        .flat_map(|scene| scene.windows().to_vec())
        .find_map(|window| window.rootViewController())?;
    while let Some(next) = top.presentedViewController() {
        top = next;
    }
    Some(top)
}

/// Shows an alert titled `title` saying `message` with an OK button over `from`.
pub(crate) fn alert(from: &UIViewController, title: &str, message: &str) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(title)),
        Some(&ns(message)),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("OK"))),
        UIAlertActionStyle::Default,
        None,
        mtm,
    ));
    from.presentViewController_animated_completion(&alert, true, None);
}

/// Asks for one line in an alert titled `title` under `message`, its field showing `placeholder` and taking text as
/// typed, without capitals or corrections; `button` hands the line to `done`.
pub(crate) fn ask_line(
    from: &UIViewController,
    title: &str,
    message: &str,
    placeholder: &str,
    button: &str,
    done: impl Fn(String) + 'static,
) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(title)),
        Some(&ns(message)),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    let placeholder = placeholder.to_owned();
    let setup = RcBlock::new(move |field: NonNull<UITextField>| {
        guarded((), || {
            // SAFETY: UIKit passes the alert's new text field, valid for the call.
            let field = unsafe { field.as_ref() };
            field.setPlaceholder(Some(&ns(&placeholder)));
            set_traits(
                field,
                &[
                    (sel!(setAutocapitalizationType:), UITextAutocapitalizationType::None.0),
                    (sel!(setAutocorrectionType:), UITextAutocorrectionType::No.0),
                ],
            );
        });
    });
    alert.addTextFieldWithConfigurationHandler(Some(&setup));
    let weak = Weak::from(&*alert);
    let block = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        let line = weak
            .load()
            .and_then(|a| a.textFields())
            .and_then(|fields| fields.firstObject())
            .and_then(|field| field.text())
            .map(|text| text.to_string())
            .unwrap_or_default();
        guarded((), || done(line));
    });
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Abbrechen"))),
        UIAlertActionStyle::Cancel,
        None,
        mtm,
    ));
    let confirm =
        UIAlertAction::actionWithTitle_style_handler(Some(&ns(button)), UIAlertActionStyle::Default, Some(&block), mtm);
    alert.addAction(&confirm);
    alert.setPreferredAction(Some(&confirm));
    from.presentViewController_animated_completion(&alert, true, None);
}

/// Sets text input traits such as `setAutocorrectionType:` on `view`, each taking one NSInteger enum. UIKit's text
/// fields and views forward them to another object, so objc2's checked message sends (and key-value coding) do not
/// find them; the runtime's own send does.
pub(crate) fn set_traits<T: objc2::Message>(view: &T, traits: &[(Sel, isize)]) {
    let send: unsafe extern "C-unwind" fn(&T, Sel, isize) =
        // SAFETY: `objc_msgSend` takes the receiver, the selector and the arguments of the method it calls.
        unsafe { std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C-unwind" fn()) };
    for (selector, value) in traits {
        // SAFETY: the callers pass setters of UITextInputTraits, which take one NSInteger and return nothing, to a
        // text field or view, which answers them.
        unsafe { send(view, *selector, *value) };
    }
}
