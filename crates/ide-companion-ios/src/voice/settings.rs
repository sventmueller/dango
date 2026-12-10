//! The form for the user's OpenAI key: entered once, kept in the keychain, deleted on request.

/// Where OpenAI lets a signed-in user create an API key.
const KEYS_PAGE: &str = "https://platform.openai.com/api-keys";

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSDictionary, NSObjectProtocol, NSString, NSURL};
use objc2_ui_kit::{
    UIApplication, UIBarButtonItem, UIBarButtonItemStyle, UIBarButtonSystemItem, UIButton, UIButtonConfiguration,
    UIColor, UIControlEvents, UIFont, UIFontTextStyleBody, UIFontTextStyleFootnote, UILabel, UILayoutConstraintAxis,
    UINavigationController, UIResponder, UIStackView, UITextBorderStyle, UITextField, UITextFieldViewMode,
    UITextInputTraits, UIView, UIViewController,
};
use splat_i18n::{t, tf};

use super::key;
use crate::cost;
use crate::look::{guarded, ns};

#[derive(Default)]
pub(crate) struct Ivars {
    field: OnceCell<Retained<UITextField>>,
    delete: OnceCell<Retained<UIButton>>,
    note: OnceCell<Retained<UILabel>>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `KeyController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionVoiceKey"]
    #[ivars = Ivars]
    pub(crate) struct KeyController;

    unsafe impl NSObjectProtocol for KeyController {}

    impl KeyController {
        #[unsafe(method(viewDidLoad))]
        fn view_did_load(&self) {
            // SAFETY: UIViewController's own work runs first, as UIKit expects of an override.
            let () = unsafe { msg_send![super(self), viewDidLoad] };
            guarded((), || self.build());
        }

        #[unsafe(method(save:))]
        fn save(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.store());
        }

        #[unsafe(method(remove:))]
        fn remove(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.forget());
        }

        #[unsafe(method(openKeys:))]
        fn open_keys(&self, _sender: Option<&AnyObject>) {
            guarded((), || open_keys_page(self.mtm()));
        }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }
    }
);

/// The form for the OpenAI key, to push onto a navigation controller or to present in one.
pub(crate) fn settings_controller(mtm: MainThreadMarker) -> Retained<UIViewController> {
    let this = KeyController::alloc(mtm).set_ivars(Ivars::default());
    // SAFETY: `init` is UIViewController's designated initializer for code without a nib, and the ivars are set.
    let controller: Retained<KeyController> = unsafe { msg_send![super(this), init] };
    controller.setTitle(Some(&ns(t("OpenAI-Schlüssel"))));
    Retained::into_super(controller)
}

/// Presents the form in its own navigation controller over what `from`'s window shows.
pub(crate) fn present(from: &UIView) {
    let mtm = from.mtm();
    let controller = settings_controller(mtm);
    // SAFETY: the target is the controller the bar belongs to, which outlives its bar.
    let cancel = unsafe {
        UIBarButtonItem::initWithBarButtonSystemItem_target_action(
            UIBarButtonItem::alloc(mtm),
            UIBarButtonSystemItem::Cancel,
            Some(&controller),
            Some(sel!(cancel:)),
        )
    };
    controller.navigationItem().setLeftBarButtonItem(Some(&cancel));
    let navigation =
        UINavigationController::initWithRootViewController(UINavigationController::alloc(mtm), &controller);
    super::present(from, &navigation);
}

fn open_keys_page(mtm: MainThreadMarker) {
    let Some(url) = NSURL::URLWithString(&ns(KEYS_PAGE)) else {
        return;
    };
    // SAFETY: an empty options dictionary is valid for openURL, and no completion handler is passed.
    unsafe {
        UIApplication::sharedApplication(mtm).openURL_options_completionHandler(&url, &NSDictionary::new(), None);
    }
}

fn body(mtm: MainThreadMarker, text: &str) -> Retained<UILabel> {
    let label = UILabel::new(mtm);
    label.setText(Some(&ns(text)));
    label.setNumberOfLines(0);
    // SAFETY: the text style is an immutable constant of UIKit; the font is set on the main thread.
    unsafe { label.setFont(Some(&UIFont::preferredFontForTextStyle(UIFontTextStyleBody))) };
    label
}

fn footnote(mtm: MainThreadMarker, text: &str) -> Retained<UILabel> {
    let label = UILabel::new(mtm);
    label.setText(Some(&ns(text)));
    label.setNumberOfLines(0);
    // SAFETY: the text style is an immutable constant of UIKit; font and colour are set on the main thread.
    unsafe {
        label.setFont(Some(&UIFont::preferredFontForTextStyle(UIFontTextStyleFootnote)));
        label.setTextColor(Some(&UIColor::secondaryLabelColor()));
    }
    label
}

impl KeyController {
    fn build(&self) {
        let mtm = self.mtm();
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemGroupedBackgroundColor()));
        let field = UITextField::new(mtm);
        field.setBorderStyle(UITextBorderStyle::RoundedRect);
        field.setPlaceholder(Some(&NSString::from_str("sk-…")));
        field.setSecureTextEntry(true);
        field.setClearButtonMode(UITextFieldViewMode::WhileEditing);
        field.setBackgroundColor(Some(&UIColor::secondarySystemGroupedBackgroundColor()));
        let purpose = body(
            mtm,
            t(
                "Mit einem OpenAI-Schlüssel steuerst du die App per Sprache: das Mikrofon in der Liste spricht mit \
                 allen Arbeitsbereichen, das Mikrofon im Eingabefeld diktiert deine Nachricht.",
            ),
        );
        let steps = footnote(
            mtm,
            t(
                "Melde dich bei OpenAI an, erstelle unter „API keys“ einen neuen Schlüssel, kopiere ihn und füge ihn \
                 hier ein. Er beginnt mit „sk-“.",
            ),
        );
        let link = UIButton::buttonWithConfiguration_primaryAction(
            &UIButtonConfiguration::tintedButtonConfiguration(mtm),
            None,
        );
        link.setTitle_forState(
            Some(&ns(t("Schlüssel bei OpenAI erstellen"))),
            objc2_ui_kit::UIControlState::Normal,
        );
        // SAFETY: the controller is the target and outlives its view.
        unsafe { link.addTarget_action_forControlEvents(Some(self), sel!(openKeys:), UIControlEvents::TouchUpInside) };
        let about = footnote(
            mtm,
            t(
                "Gespräche laufen mit deinem eigenen Schlüssel direkt vom iPhone zu OpenAI. Jede \
                 Gesprächsminute kostet etwa 2 bis 5 Cent; nach 2 Minuten Stille endet ein Gespräch von selbst. \
                 Der Schlüssel bleibt im Schlüsselbund dieses iPhones.",
            ),
        );
        let last = cost::last();
        let spent = footnote(
            mtm,
            &last.as_ref().map_or_else(String::new, |cents| {
                tf("Das letzte Gespräch kostete etwa {} US-Cent.", &[cents])
            }),
        );
        spent.setHidden(last.is_none());
        let note = footnote(mtm, "");
        let delete = UIButton::buttonWithConfiguration_primaryAction(
            &UIButtonConfiguration::plainButtonConfiguration(mtm),
            None,
        );
        delete.setTitle_forState(Some(&ns(t("Schlüssel löschen"))), objc2_ui_kit::UIControlState::Normal);
        // SAFETY: the tint is set on the main thread on a view of this controller.
        unsafe { delete.setTintColor(Some(&UIColor::systemRedColor())) };
        // SAFETY: the controller is the target and outlives its view.
        unsafe { delete.addTarget_action_forControlEvents(Some(self), sel!(remove:), UIControlEvents::TouchUpInside) };
        let views: [&UIView; 8] = [&purpose, &steps, &link, &field, &note, &about, &spent, &delete];
        let stack = UIStackView::initWithArrangedSubviews(
            UIStackView::alloc(mtm),
            &objc2_foundation::NSArray::from_slice(&views),
        );
        stack.setAxis(UILayoutConstraintAxis::Vertical);
        stack.setSpacing(12.0);
        stack.setCustomSpacing_afterView(24.0, &link);
        stack.setCustomSpacing_afterView(8.0, &purpose);
        stack.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.addSubview(&stack);
        let guide = view.safeAreaLayoutGuide();
        for constraint in [
            stack
                .topAnchor()
                .constraintEqualToAnchor_constant(&guide.topAnchor(), 24.0),
            stack
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&guide.leadingAnchor(), 20.0),
            stack
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&guide.trailingAnchor(), -20.0),
            field.heightAnchor().constraintGreaterThanOrEqualToConstant(44.0),
        ] {
            constraint.setActive(true);
        }
        // SAFETY: the controller is the target and outlives its navigation bar.
        let save = unsafe {
            UIBarButtonItem::initWithBarButtonSystemItem_target_action(
                UIBarButtonItem::alloc(mtm),
                UIBarButtonSystemItem::Save,
                Some(self),
                Some(sel!(save:)),
            )
        };
        save.setStyle(UIBarButtonItemStyle::Prominent);
        self.navigationItem().setRightBarButtonItem(Some(&save));
        let _ = self.ivars().field.set(field);
        let _ = self.ivars().delete.set(delete);
        let _ = self.ivars().note.set(note);
        self.refresh();
    }

    /// Shows whether a key is stored, never the key itself.
    fn refresh(&self) {
        let stored = key::load().is_some();
        if let Some(delete) = self.ivars().delete.get() {
            delete.setHidden(!stored);
        }
        if let Some(note) = self.ivars().note.get() {
            note.setText(Some(&ns(if stored {
                t("Ein Schlüssel ist gespeichert. Ein neuer ersetzt ihn.")
            } else {
                t("Noch kein Schlüssel gespeichert.")
            })));
        }
    }

    fn store(&self) {
        let Some(field) = self.ivars().field.get() else { return };
        let text = field.text().map(|s| s.to_string()).unwrap_or_default();
        let secret = text.trim();
        if secret.is_empty() {
            return;
        }
        match key::save(secret) {
            Ok(()) => {
                field.setText(None);
                self.close();
            }
            Err(why) => self.say(&why),
        }
    }

    fn forget(&self) {
        match key::delete() {
            Ok(()) => self.refresh(),
            Err(why) => self.say(&why),
        }
    }

    fn say(&self, why: &str) {
        if let Some(note) = self.ivars().note.get() {
            note.setText(Some(&ns(&format!("{} {why}", t("Der Schlüsselbund lehnte ab:")))));
        }
    }

    /// Leaves the form the way it came: popped from a stack or dismissed as a sheet.
    fn close(&self) {
        let Some(navigation) = self.navigationController() else {
            self.dismissViewControllerAnimated_completion(true, None);
            return;
        };
        if navigation.viewControllers().len() > 1 {
            let _ = navigation.popViewControllerAnimated(true);
        } else {
            navigation.dismissViewControllerAnimated_completion(true, None);
        }
    }
}
