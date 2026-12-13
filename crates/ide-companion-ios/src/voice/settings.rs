//! The app's settings: the user's OpenAI key, entered once, kept in the keychain and deleted on request, and the
//! entry to the servers the iPhone reaches directly.

/// Where OpenAI lets a signed-in user create an API key.
const KEYS_PAGE: &str = "https://platform.openai.com/api-keys";

use std::cell::{Cell, OnceCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSDictionary, NSObjectProtocol, NSString, NSURL};
use objc2_ui_kit::{
    UIApplication, UIBarButtonItem, UIBarButtonItemStyle, UIBarButtonSystemItem, UIButton, UIButtonConfiguration,
    UIColor, UIControlEvents, UIFont, UIFontTextStyleBody, UIFontTextStyleFootnote, UIFontTextStyleHeadline, UIImage,
    UILabel, UILayoutConstraintAxis, UINavigationController, UIResponder, UIScrollView, UIStackView, UITextBorderStyle,
    UITextField, UITextFieldViewMode, UITextInputTraits, UIView, UIViewController,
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
    servers: Cell<bool>,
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

        #[unsafe(method(openServers:))]
        fn open_servers(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::direct::screen::open(self));
        }

        #[unsafe(method(openAccounts:))]
        fn open_accounts(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.push_accounts());
        }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }
    }
);

/// The settings with the OpenAI key and the direct servers, to push onto a navigation controller.
pub(crate) fn settings_controller(mtm: MainThreadMarker) -> Retained<UIViewController> {
    controller(mtm, true)
}

/// The settings, or with `servers` false only the OpenAI key, which voice mode asks for.
fn controller(mtm: MainThreadMarker, servers: bool) -> Retained<UIViewController> {
    let this = KeyController::alloc(mtm).set_ivars(Ivars {
        servers: Cell::new(servers),
        ..Ivars::default()
    });
    // SAFETY: `init` is UIViewController's designated initializer for code without a nib, and the ivars are set.
    let controller: Retained<KeyController> = unsafe { msg_send![super(this), init] };
    controller.setTitle(Some(&ns(if servers {
        t("Einstellungen")
    } else {
        t("OpenAI-Schlüssel")
    })));
    Retained::into_super(controller)
}

/// Presents the form in its own navigation controller over what `from`'s window shows.
pub(crate) fn present(from: &UIView) {
    let mtm = from.mtm();
    let controller = controller(mtm, false);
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

fn headline(mtm: MainThreadMarker, text: &str) -> Retained<UILabel> {
    let label = UILabel::new(mtm);
    label.setText(Some(&ns(text)));
    label.setNumberOfLines(0);
    // SAFETY: the text style is an immutable constant of UIKit; the font is set on the main thread.
    unsafe { label.setFont(Some(&UIFont::preferredFontForTextStyle(UIFontTextStyleHeadline))) };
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

/// Puts `stack` into a scroll view filling `view`, so large text still reaches every control.
fn place(view: &UIView, stack: &UIStackView) {
    let scroll = UIScrollView::new(view.mtm());
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setAlwaysBounceVertical(true);
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.addSubview(stack);
    view.addSubview(&scroll);
    let guide = view.safeAreaLayoutGuide();
    let content = scroll.contentLayoutGuide();
    let frame = scroll.frameLayoutGuide();
    for constraint in [
        scroll.topAnchor().constraintEqualToAnchor(&guide.topAnchor()),
        scroll.bottomAnchor().constraintEqualToAnchor(&view.bottomAnchor()),
        scroll.leadingAnchor().constraintEqualToAnchor(&guide.leadingAnchor()),
        scroll.trailingAnchor().constraintEqualToAnchor(&guide.trailingAnchor()),
        stack
            .topAnchor()
            .constraintEqualToAnchor_constant(&content.topAnchor(), 24.0),
        stack
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&content.bottomAnchor(), -24.0),
        stack
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&frame.leadingAnchor(), 20.0),
        stack
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&frame.trailingAnchor(), -20.0),
    ] {
        constraint.setActive(true);
    }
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
        let servers = self.ivars().servers.get();
        let heading = headline(mtm, t("OpenAI-Schlüssel"));
        heading.setHidden(!servers);
        let views: [&UIView; 9] = [
            &heading, &purpose, &steps, &link, &field, &note, &about, &spent, &delete,
        ];
        let stack = UIStackView::initWithArrangedSubviews(
            UIStackView::alloc(mtm),
            &objc2_foundation::NSArray::from_slice(&views),
        );
        stack.setAxis(UILayoutConstraintAxis::Vertical);
        stack.setSpacing(12.0);
        stack.setCustomSpacing_afterView(24.0, &link);
        stack.setCustomSpacing_afterView(8.0, &purpose);
        stack.setCustomSpacing_afterView(8.0, &heading);
        if servers {
            stack.setCustomSpacing_afterView(32.0, &delete);
            let accounts = self.accounts_section();
            stack.addArrangedSubview(&accounts);
            stack.setCustomSpacing_afterView(32.0, &accounts);
            stack.addArrangedSubview(&self.servers_section());
        }
        place(&view, &stack);
        field
            .heightAnchor()
            .constraintGreaterThanOrEqualToConstant(44.0)
            .setActive(true);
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

    /// The heading, what the agent accounts are for, and the button to the screen that switches them.
    fn accounts_section(&self) -> Retained<UIStackView> {
        let mtm = self.mtm();
        let heading = headline(mtm, t("Agentenkonten"));
        let about = footnote(
            mtm,
            t(
                "Wähle, mit welchem Claude- oder Codex-Konto neue Sitzungen auf deinen Macs laufen, und sieh, wie viel jedes Abo verbraucht hat.",
            ),
        );
        let configuration = UIButtonConfiguration::tintedButtonConfiguration(mtm);
        configuration.setImage(UIImage::systemImageNamed(&ns("person.crop.circle")).as_deref());
        configuration.setImagePadding(6.0);
        let open = UIButton::buttonWithConfiguration_primaryAction(&configuration, None);
        open.setTitle_forState(Some(&ns(t("Konten wechseln …"))), objc2_ui_kit::UIControlState::Normal);
        // SAFETY: the controller is the target and outlives its view.
        unsafe {
            open.addTarget_action_forControlEvents(Some(self), sel!(openAccounts:), UIControlEvents::TouchUpInside);
        }
        let views: [&UIView; 3] = [&heading, &about, &open];
        let stack = UIStackView::initWithArrangedSubviews(
            UIStackView::alloc(mtm),
            &objc2_foundation::NSArray::from_slice(&views),
        );
        stack.setAxis(UILayoutConstraintAxis::Vertical);
        stack.setSpacing(8.0);
        stack.setCustomSpacing_afterView(12.0, &about);
        stack
    }

    /// Pushes the accounts screen with what the workspace list read last.
    fn push_accounts(&self) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let root = navigation.viewControllers().firstObject();
        let list = root
            .as_deref()
            .and_then(|root| root.downcast_ref::<crate::workspaces::WorkspacesController>());
        let offered = list.map(|list| list.offered_accounts()).unwrap_or_default();
        let demo = list.is_some_and(|list| list.demo());
        navigation.pushViewController_animated(&crate::accounts::controller(self.mtm(), &offered, demo), true);
    }

    /// The heading, what direct servers are for, and the button to the sheet that pairs and forgets them.
    fn servers_section(&self) -> Retained<UIStackView> {
        let mtm = self.mtm();
        let heading = headline(mtm, t("Server direkt"));
        let about = footnote(
            mtm,
            t("Über Tailscale oder einen Tunnel erreicht das iPhone einen Server ohne den Umweg über iCloud."),
        );
        let configuration = UIButtonConfiguration::tintedButtonConfiguration(mtm);
        configuration.setImage(UIImage::systemImageNamed(&ns("network")).as_deref());
        configuration.setImagePadding(6.0);
        let open = UIButton::buttonWithConfiguration_primaryAction(&configuration, None);
        open.setTitle_forState(Some(&ns(t("Server verwalten …"))), objc2_ui_kit::UIControlState::Normal);
        // SAFETY: the controller is the target and outlives its view.
        unsafe {
            open.addTarget_action_forControlEvents(Some(self), sel!(openServers:), UIControlEvents::TouchUpInside);
        }
        let views: [&UIView; 3] = [&heading, &about, &open];
        let stack = UIStackView::initWithArrangedSubviews(
            UIStackView::alloc(mtm),
            &objc2_foundation::NSArray::from_slice(&views),
        );
        stack.setAxis(UILayoutConstraintAxis::Vertical);
        stack.setSpacing(8.0);
        stack.setCustomSpacing_afterView(12.0, &about);
        stack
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
