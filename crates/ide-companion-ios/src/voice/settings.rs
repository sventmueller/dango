//! The OpenAI key voice mode speaks with, as a grouped form in the look of the iPhone's own settings: entered once,
//! kept in the keychain and deleted on request.

/// Where OpenAI lets a signed-in user create an API key.
const KEYS_PAGE: &str = "https://platform.openai.com/api-keys";

use std::cell::RefCell;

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
use splat_i18n::t;

use super::key;
use crate::appearance::{cell, guarded, ns};
use crate::cost;
use crate::speech::key_form::{KeyForm, Section};
use crate::view_kit::activate;

pub(crate) struct Ivars {
    field: Retained<UITextField>,
    form: RefCell<KeyForm>,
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
            self.ivars().form.borrow().sections().len().cast_signed()
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, _section: NSInteger) -> NSInteger {
            1
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                let footer = self.ivars().form.borrow().footer(self.section(section)?, cost::last());
                footer.map(|text| ns(&text))
            })
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || self.cell(table, self.section(path.section()), mtm))
        }
    }

    unsafe impl UITableViewDelegate for KeyController {
        #[unsafe(method(tableView:shouldHighlightRowAtIndexPath:))]
        fn highlights(&self, _table: &UITableView, path: &NSIndexPath) -> bool {
            guarded(false, || self.section(path.section()) != Some(Section::Field))
        }

        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                match self.section(path.section()) {
                    Some(Section::Create) => open_keys_page(self.mtm()),
                    Some(Section::Delete) => self.forget(),
                    Some(Section::Field) | None => {}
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
        form: RefCell::new(KeyForm::new(key::read())),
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
    fn section(&self, at: NSInteger) -> Option<Section> {
        let form = self.ivars().form.borrow();
        form.sections().get(usize::try_from(at).ok()?).copied()
    }

    fn cell(&self, table: &UITableView, section: Option<Section>, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let content = UIListContentConfiguration::cellConfiguration(mtm);
        let (text, colour) = match section {
            Some(Section::Field) => return self.field_cell(mtm),
            Some(Section::Create) => (t("Schlüssel bei OpenAI erstellen"), UIColor::systemBlueColor()),
            Some(Section::Delete) => (t("Schlüssel löschen"), UIColor::systemRedColor()),
            None => return UITableViewCell::new(mtm),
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

    fn store(&self) {
        let field = &self.ivars().field;
        let text = field.text().map(|s| s.to_string()).unwrap_or_default();
        let Some(secret) = KeyForm::typed(&text) else { return };
        match key::save(secret) {
            Ok(()) => {
                field.setText(None);
                self.ivars().form.replace(KeyForm::new(key::read()));
                (self.ivars().changed)();
                self.close();
            }
            Err(why) => {
                self.ivars().form.borrow_mut().not_saved(why, key::read());
                self.redraw();
            }
        }
    }

    fn forget(&self) {
        let done = key::delete();
        let gone = done.is_ok();
        self.ivars().form.borrow_mut().deleted(done);
        if gone {
            (self.ivars().changed)();
        }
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
