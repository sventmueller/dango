//! The languages of installed extensions below the built-in ones (E549), each with a button that removes its extension.

use std::cell::{OnceCell, RefCell};

use ide_core::settings::SetError;
use ide_ui_common::paint;
use ide_ui_common::util::{Observation, guarded, label, ns, set_action};
use ide_ui_lsp::{LanguageUse, PackagedLanguage};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSButton, NSControl, NSControlSize, NSPopUpButton, NSStackView, NSTextField, NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use crate::form::{self, Row};
use crate::model::extension_languages::{detail, has_failed, precedence_menu, server_menu};
use crate::model::language_choices::Menu;

pub(crate) struct Ivars {
    languages: RefCell<Vec<PackagedLanguage>>,
    views: OnceCell<Views>,
    watch: OnceCell<Observation>,
}

struct Views {
    title: Retained<NSTextField>,
    rows: Retained<NSStackView>,
    frame: Retained<NSBox>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Packaged` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPackagedLanguagesSection"]
    #[ivars = Ivars]
    pub(crate) struct Packaged;

    unsafe impl NSObjectProtocol for Packaged {}

    impl Packaged {
        #[unsafe(method(ideLanguagesPutFirst:))]
        fn first_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let (Some(language), Some(place)) = (self.language_of(sender), form::chosen(sender)) else { return };
                self.took(ide_ui_lsp::use_language(&language.name, LanguageUse::First(place == 1)));
            });
        }

        #[unsafe(method(ideLanguagesChooseServer:))]
        fn server_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let (Some(language), Some(place)) = (self.language_of(sender), form::chosen(sender)) else { return };
                let server = place.checked_sub(1).and_then(|place| language.servers.get(place));
                let server = server.map(String::as_str);
                self.took(ide_ui_lsp::use_language(&language.name, LanguageUse::Server(server)));
            });
        }

        #[unsafe(method(ideLanguagesRemoveExtension:))]
        fn remove_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let button = sender.and_then(|sender| sender.downcast_ref::<NSButton>());
                let window = button.and_then(|button| button.window());
                if let (Some(language), Some(window)) = (self.language_of(sender), window) {
                    let state = crate::host::host().state();
                    ide_ui_extensions::ask_to_remove(state.extensions(), &language.extension, &window);
                }
            });
        }
    }
);

impl Packaged {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Packaged> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            languages: RefCell::default(),
            views: OnceCell::new(),
            watch: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The language whose row holds the control `sender`.
    fn language_of(&self, sender: Option<&AnyObject>) -> Option<PackagedLanguage> {
        let at = usize::try_from(sender?.downcast_ref::<NSControl>()?.tag()).ok()?;
        self.ivars().languages.borrow().get(at).cloned()
    }

    fn took(&self, kept: Result<(), SetError>) {
        let kept = kept.map_err(|error| match error {
            SetError::Write(error) => error,
            other => std::io::Error::other(other.to_string()),
        });
        ide_ui_common::unsaved::kept("saving how an extension's language is used", kept);
        self.refresh();
    }

    /// The section's heading and its group, hidden while no extension brings a language.
    pub(crate) fn sections(&self) -> [Retained<NSView>; 2] {
        let mtm = self.mtm();
        let title = label(mtm, t("Sprachen aus Erweiterungen"));
        let rows = form::rows_stack(mtm);
        let frame = form::boxed(mtm, &rows);
        let sections = [form::heading_of(&title), frame.clone().into_super()];
        let _ = self.ivars().views.set(Views { title, rows, frame });
        let section = Weak::from(self);
        let _ = self.ivars().watch.set(ide_ui_extensions::on_change(mtm, move || {
            if let Some(section) = section.load() {
                section.refresh();
            }
        }));
        sections
    }

    /// Shows the languages as they stand now.
    pub(crate) fn refresh(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let languages = ide_ui_lsp::packaged_languages();
        form::show(&views.title, !languages.is_empty());
        form::show(&views.frame, !languages.is_empty());
        if *self.ivars().languages.borrow() == languages {
            return;
        }
        for view in views.rows.arrangedSubviews().iter() {
            view.removeFromSuperview();
        }
        let rows: Vec<Row> = languages
            .iter()
            .enumerate()
            .map(|(at, language)| self.row(at, language))
            .collect();
        form::fill(&views.rows, &rows);
        ide_ui_common::scale::follow(&views.rows);
        *self.ivars().languages.borrow_mut() = languages;
    }

    fn row(&self, at: usize, language: &PackagedLanguage) -> Row {
        let mtm = self.mtm();
        // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
        let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Entfernen …")), None, None, mtm) };
        button.setControlSize(NSControlSize::Small);
        button.setTag(isize::try_from(at).unwrap_or(-1));
        set_action(&button, self, sel!(ideLanguagesRemoveExtension:));
        let mut menus: Vec<Retained<NSPopUpButton>> = Vec::new();
        let mut add = |menu: Menu, label: &str, action: Sel| {
            let popup = form::popup(mtm, (self, action), menu.items(), menu.chosen());
            popup.setControlSize(NSControlSize::Small);
            popup.setTag(button.tag());
            popup.setAccessibilityLabel(Some(&ns(label)));
            menus.push(popup);
        };
        if let Some(menu) = precedence_menu(language) {
            add(menu, t("Dateien öffnen mit"), sel!(ideLanguagesPutFirst:));
        }
        if let Some(menu) = server_menu(language) {
            add(menu, t("Sprachserver"), sel!(ideLanguagesChooseServer:));
        }
        let mut views: Vec<&NSView> = menus.iter().map(|popup| &***popup as &NSView).collect();
        views.push(&button);
        let row = Row::new(mtm, &language.name, &form::line(mtm, &views)).detail(mtm, &detail(language));
        if has_failed(language)
            && let Some(detail) = row.detail_field()
        {
            detail.setTextColor(Some(&paint::red()));
        }
        row
    }
}
