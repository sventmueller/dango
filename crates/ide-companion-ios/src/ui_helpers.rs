//! Small helpers the screens of phase 20 share: an action that calls back into a controller it holds weakly, and an
//! alert with one button.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadOnly, Message};
use objc2_ui_kit::{
    UIAction, UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIViewController,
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
