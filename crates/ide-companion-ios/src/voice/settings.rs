//! The OpenAI key voice mode speaks with, as a grouped form in the look of the iPhone's own settings: entered once,
//! kept in the keychain and deleted on request.

/// Where OpenAI lets a signed-in user create an API key.
const KEYS_PAGE: &str = "https://platform.openai.com/api-keys";

/// The sections of the form; the last shows only while a key is stored.
const FIELD: NSInteger = 0;
const LINK: NSInteger = 1;
const DELETE: NSInteger = 2;

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSDictionary, NSIndexPath, NSInteger, NSObjectProtocol, NSString, NSURL};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIApplication, UIBarButtonItem, UIBarButtonItemStyle, UIBarButtonSystemItem, UIColor,
    UIListContentConfiguration, UINavigationController, UIResponder, UIScrollViewDelegate, UITableView,
    UITableViewCell, UITableViewCellSelectionStyle, UITableViewCellStyle, UITableViewController, UITableViewDataSource,
    UITableViewDelegate, UITableViewStyle, UITextField, UITextFieldViewMode, UITextInputTraits, UIView,
    UIViewController,
};
use splat_i18n::{t, tf};

use super::key;
use crate::appearance::{cell, guarded, ns};
use crate::cost;
use crate::view_kit::activate;

pub(crate) struct Ivars {
    field: Retained<UITextField>,
    stored: Cell<bool>,
    /// Why the keychain refused the last change, shown below the field.
    refused: RefCell<Option<String>>,
    /// Runs after a key was saved or deleted, so the screen below shows it.
    changed: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `KeyController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionVoiceKey"]
    #[ivars = Ivars]
    pub(crate) struct KeyController;

    unsafe impl NSObjectProtocol for KeyController {}

    impl KeyController {
        #[unsafe(method(save:))]
        fn save(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.store());
        }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }
    }

    unsafe impl UIScrollViewDelegate for KeyController {}

    unsafe impl UITableViewDataSource for KeyController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            if self.ivars().stored.get() { DELETE + 1 } else { DELETE }
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, _section: NSInteger) -> NSInteger {
            1
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.footer_text(section).map(|text| ns(&text)))
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || self.cell(table, path.section(), mtm))
        }
    }

    unsafe impl UITableViewDelegate for KeyController {
        #[unsafe(method(tableView:shouldHighlightRowAtIndexPath:))]
        fn highlights(&self, _table: &UITableView, path: &NSIndexPath) -> bool {
            path.section() != FIELD
        }

        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                match path.section() {
                    LINK => open_keys_page(self.mtm()),
                    DELETE => self.forget(),
                    _ => {}
                }
            });
        }
    }
);

/// Whether a key is stored, without reading it.
pub(crate) fn key_stored() -> bool {
    key::load().is_some()
}

/// The form to push from the settings; `changed` runs once a key was saved or deleted.
pub(crate) fn key_form(mtm: MainThreadMarker, changed: impl Fn() + 'static) -> Retained<UIViewController> {
    Retained::into_super(Retained::into_super(controller(mtm, Box::new(changed))))
}

fn controller(mtm: MainThreadMarker, changed: Box<dyn Fn()>) -> Retained<KeyController> {
    let field = UITextField::new(mtm);
    field.setPlaceholder(Some(&NSString::from_str("sk-…")));
    field.setSecureTextEntry(true);
    field.setClearButtonMode(UITextFieldViewMode::WhileEditing);
    let this = KeyController::alloc(mtm).set_ivars(Ivars {
        field,
        stored: Cell::new(key_stored()),
        refused: RefCell::new(None),
        changed,
    });
    // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
    let this: Retained<KeyController> =
        unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
    this.setTitle(Some(&ns(t("OpenAI-Schlüssel"))));
    // SAFETY: the controller is the target and outlives its navigation bar.
    let save = unsafe {
        UIBarButtonItem::initWithBarButtonSystemItem_target_action(
            UIBarButtonItem::alloc(mtm),
            UIBarButtonSystemItem::Save,
            Some(&this),
            Some(sel!(save:)),
        )
    };
    save.setStyle(UIBarButtonItemStyle::Prominent);
    this.navigationItem().setRightBarButtonItem(Some(&save));
    this
}

/// Presents the form in its own navigation controller over what `from`'s window shows, as voice mode asks for a key.
pub(crate) fn present(from: &UIView) {
    let mtm = from.mtm();
    let controller = controller(mtm, Box::new(|| {}));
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

impl KeyController {
    fn cell(&self, table: &UITableView, section: NSInteger, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        if section == FIELD {
            return self.field_cell(mtm);
        }
        let content = UIListContentConfiguration::cellConfiguration(mtm);
        let (text, colour) = if section == LINK {
            (t("Schlüssel bei OpenAI erstellen"), UIColor::systemBlueColor())
        } else {
            (t("Schlüssel löschen"), UIColor::systemRedColor())
        };
        content.setText(Some(&ns(text)));
        content.textProperties().setColor(&colour);
        cell(table, &content, false, mtm)
    }

    /// The row holding the field, made once, since the field keeps what was typed.
    fn field_cell(&self, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let cell = UITableViewCell::initWithStyle_reuseIdentifier(
            UITableViewCell::alloc(mtm),
            UITableViewCellStyle::Default,
            None,
        );
        cell.setSelectionStyle(UITableViewCellSelectionStyle::None);
        let field = &self.ivars().field;
        field.removeFromSuperview();
        field.setTranslatesAutoresizingMaskIntoConstraints(false);
        let content = cell.contentView();
        content.addSubview(field);
        let margins = content.layoutMarginsGuide();
        activate(&[
            field.leadingAnchor().constraintEqualToAnchor(&margins.leadingAnchor()),
            field
                .trailingAnchor()
                .constraintEqualToAnchor(&margins.trailingAnchor()),
            field.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
            field.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
            field.heightAnchor().constraintGreaterThanOrEqualToConstant(44.0),
        ]);
        cell
    }

    fn footer_text(&self, section: NSInteger) -> Option<String> {
        match section {
            FIELD => {
                let state = match &*self.ivars().refused.borrow() {
                    Some(why) => format!("{} {why}", t("Der Schlüsselbund lehnte ab:")),
                    None if self.ivars().stored.get() => {
                        t("Ein Schlüssel ist gespeichert. Ein neuer ersetzt ihn.").to_owned()
                    }
                    None => t("Noch kein Schlüssel gespeichert.").to_owned(),
                };
                let steps = t(
                    "Melde dich bei OpenAI an, erstelle unter „API keys“ einen neuen Schlüssel, kopiere ihn und füge ihn \
                     hier ein. Er beginnt mit „sk-“.",
                );
                Some(format!("{state}\n\n{steps}"))
            }
            LINK => {
                let purpose = t(
                    "Mit einem OpenAI-Schlüssel steuerst du die App per Sprache: das Mikrofon in der Liste spricht mit \
                     allen Arbeitsbereichen, das Mikrofon im Eingabefeld diktiert deine Nachricht.",
                );
                let about = t(
                    "Gespräche laufen mit deinem eigenen Schlüssel direkt vom iPhone zu OpenAI. Jede \
                     Gesprächsminute kostet etwa 2 bis 5 Cent; nach 2 Minuten Stille endet ein Gespräch von selbst. \
                     Der Schlüssel bleibt im Schlüsselbund dieses iPhones.",
                );
                let mut text = format!("{purpose}\n\n{about}");
                if let Some(cents) = cost::last() {
                    text = format!(
                        "{text} {}",
                        tf("Das letzte Gespräch kostete etwa {} US-Cent.", &[&cents])
                    );
                }
                Some(text)
            }
            _ => None,
        }
    }

    fn store(&self) {
        let field = &self.ivars().field;
        let text = field.text().map(|s| s.to_string()).unwrap_or_default();
        let secret = text.trim();
        if secret.is_empty() {
            return;
        }
        match key::save(secret) {
            Ok(()) => {
                field.setText(None);
                self.ivars().stored.set(true);
                (self.ivars().changed)();
                self.close();
            }
            Err(why) => self.refuse(why),
        }
    }

    fn forget(&self) {
        match key::delete() {
            Ok(()) => {
                self.ivars().stored.set(false);
                *self.ivars().refused.borrow_mut() = None;
                (self.ivars().changed)();
                self.redraw();
            }
            Err(why) => self.refuse(why),
        }
    }

    fn refuse(&self, why: String) {
        *self.ivars().refused.borrow_mut() = Some(why);
        self.redraw();
    }

    fn redraw(&self) {
        if let Some(table) = self.tableView() {
            table.reloadData();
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
