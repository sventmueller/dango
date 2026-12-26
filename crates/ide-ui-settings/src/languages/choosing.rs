//! The box under a language's tools: who checks and who formats it, everywhere or in one open project (E546), and for
//! PHP which server serves it and the license key of Intelephense (E556).

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use ide_core::explain::Explained;
use ide_core::settings::{SetError, Settings};
use ide_lsp::{Language, PhpServer};
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::back::Back;
use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::util::guarded;
use ide_ui_lsp::keys::PHP_SERVER;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSSecureTextField, NSStackView, NSView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::form::{self, Row};
use crate::host::host;
use crate::model::language_choices::{
    Menu, PHP_SERVERS, checker_menu, choose_checker, choose_formatter, forget_own_choices, formatter_menu,
    license_words, own_choices,
};
use crate::state::State;

pub(crate) struct Ivars {
    state: Weak<State>,
    language: RefCell<Option<Language>>,
    /// The project the choices are for; `None` for all.
    project: RefCell<Option<PathBuf>>,
    /// The projects the menu lists after "all".
    projects: RefCell<Vec<PathBuf>>,
    /// Whether a license key is kept, or why that is not known; `None` until the keychain answered.
    key: RefCell<Option<Result<bool, Explained>>>,
    asked: Cell<bool>,
    views: OnceCell<(Retained<NSStackView>, Retained<NSView>)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Choosing` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDELanguageChoosing"]
    #[ivars = Ivars]
    pub(crate) struct Choosing;

    unsafe impl NSObjectProtocol for Choosing {}

    impl Choosing {
        #[unsafe(method(ideChoosingScope:))]
        fn scope_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let place = form::chosen(sender).and_then(|place| place.checked_sub(1));
                let project = place.and_then(|place| self.ivars().projects.borrow().get(place).cloned());
                *self.ivars().project.borrow_mut() = project;
                self.refresh();
            });
        }

        #[unsafe(method(ideChoosingChecker:))]
        fn checker_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.choose(form::chosen(sender), choose_checker));
        }

        #[unsafe(method(ideChoosingFormatter:))]
        fn formatter_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.choose(form::chosen(sender), choose_formatter));
        }

        #[unsafe(method(ideChoosingReset:))]
        fn reset_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.took(forget_own_choices(&mut self.settings())));
        }

        #[unsafe(method(ideChoosingPhp:))]
        fn php_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(server) = form::chosen(sender).and_then(|place| PHP_SERVERS.get(place)) {
                    self.took(Settings::load_user().set(&PHP_SERVER, server).map_err(SetError::Write));
                }
            });
        }

        #[unsafe(method(ideChoosingKey:))]
        fn key_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask_key());
        }
    }
);

/// What the keychain said about the license key; an open settings window shows it.
fn key_told(state: &State, answer: Result<bool, Explained>) {
    if let Some(shown) = state.shown() {
        shown.license_key_told(answer);
    }
}

impl Choosing {
    pub(crate) fn new(state: &Rc<State>, mtm: MainThreadMarker) -> Retained<Choosing> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            state: Rc::downgrade(state),
            language: RefCell::default(),
            project: RefCell::default(),
            projects: RefCell::default(),
            key: RefCell::default(),
            asked: Cell::default(),
            views: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn view(&self) -> Retained<NSView> {
        let (_, frame) = self.ivars().views.get_or_init(|| {
            let rows = form::rows_stack(self.mtm());
            let frame = form::boxed(self.mtm(), &rows).into_super();
            (rows, frame)
        });
        frame.clone()
    }

    pub(crate) fn show(&self, language: Option<Language>) {
        *self.ivars().language.borrow_mut() = language;
        self.refresh();
    }

    pub(crate) fn key_told(&self, answer: Result<bool, Explained>) {
        *self.ivars().key.borrow_mut() = Some(answer);
        self.refresh();
    }

    /// The settings the choices are read from and written to.
    fn settings(&self) -> Settings {
        let settings = Settings::load_user();
        match &*self.ivars().project.borrow() {
            Some(project) => settings.in_project(project),
            None => settings,
        }
    }

    fn choose(&self, place: Option<usize>, keep: fn(&mut Settings, bool, &Language, usize) -> Result<(), SetError>) {
        let language = self.ivars().language.borrow().clone();
        if let (Some(place), Some(language)) = (place, language) {
            let project = self.ivars().project.borrow().is_some();
            self.took(keep(&mut self.settings(), project, &language, place));
        }
    }

    /// The choices were `kept`, or not: the open editors follow, and the box shows what holds now.
    fn took(&self, kept: Result<(), SetError>) {
        let kept = kept.map_err(|error| match error {
            SetError::Write(error) => error,
            other => std::io::Error::other(other.to_string()),
        });
        ide_ui_common::unsaved::kept("saving a language's checker or formatter", kept);
        ide_ui_lsp::choices_changed(&host().language_servers());
        self.refresh();
    }

    pub(crate) fn refresh(&self) {
        let Some((group, frame)) = self.ivars().views.get() else {
            return;
        };
        let open = host().open_projects();
        let closed = self
            .ivars()
            .project
            .borrow()
            .as_ref()
            .is_some_and(|project| !open.contains(project));
        if closed {
            *self.ivars().project.borrow_mut() = None;
        }
        *self.ivars().projects.borrow_mut() = open;
        build::clear(group);
        let language = self.ivars().language.borrow().clone();
        let rows = language.map(|language| self.rows(&language)).unwrap_or_default();
        form::fill(group, &rows);
        ide_ui_common::scale::follow(group);
        form::show(frame, !rows.is_empty());
    }

    fn rows(&self, language: &Language) -> Vec<Row> {
        let mtm = self.mtm();
        let settings = self.settings();
        let menu = |title: &str, menu: &Menu, action: Sel| {
            Row::new(
                mtm,
                title,
                &form::popup(mtm, (self, action), menu.items(), menu.chosen()),
            )
        };
        let mut rows = Vec::new();
        if let Some(checker) = checker_menu(&settings, language) {
            rows.push(menu(t("Prüfen mit"), &checker, sel!(ideChoosingChecker:)));
        }
        if let Some(formatter) = formatter_menu(&settings, language) {
            rows.push(menu(t("Formatieren mit"), &formatter, sel!(ideChoosingFormatter:)));
        }
        if !rows.is_empty() {
            rows.insert(0, self.scope_row(&settings));
        }
        if *language == Language::Php {
            rows.extend(self.php_rows(&settings));
        }
        rows
    }

    fn scope_row(&self, settings: &Settings) -> Row {
        let mtm = self.mtm();
        let projects = self.ivars().projects.borrow();
        let project = self.ivars().project.borrow();
        let titles = std::iter::once(t("Alle Projekte").to_owned()).chain(
            projects
                .iter()
                .map(|project| ide_ui_common::panel::display_path(project)),
        );
        let place = project
            .as_ref()
            .and_then(|project| projects.iter().position(|one| one == project))
            .map_or(0, |place| place + 1);
        let popup = form::popup(mtm, (self, sel!(ideChoosingScope:)), titles, place);
        if project.is_none() || !own_choices(settings) {
            return Row::new(mtm, t("Gilt für"), &popup).detail(
                mtm,
                t("„Automatisch“ richtet sich nach dem, was das Projekt selbst festlegt."),
            );
        }
        let reset = build::button(mtm, t("Auswahl verwerfen"), self, sel!(ideChoosingReset:));
        Row::group(mtm, t("Gilt für"), &form::line(mtm, &[&reset, &popup]), &popup).detail(
            mtm,
            t("Dieses Projekt hat eine eigene Auswahl für alle Sprachen. Verwirfst du sie, gilt wieder die für alle Projekte."),
        )
    }

    fn php_rows(&self, settings: &Settings) -> [Row; 2] {
        let mtm = self.mtm();
        let chosen = settings.get(&PHP_SERVER);
        let place = PHP_SERVERS.iter().position(|server| *server == chosen).unwrap_or(0);
        let titles = PHP_SERVERS.iter().map(PhpServer::label);
        let server = form::popup(mtm, (self, sel!(ideChoosingPhp:)), titles, place);
        let server = Row::new(mtm, t("Sprachserver für PHP"), &server).detail(
            mtm,
            t("Gilt für alle Projekte. Phpactor ist frei und braucht ein installiertes PHP."),
        );
        if !self.ivars().asked.replace(true)
            && let Some(back) = self.back()
        {
            ide_ui_lsp::intelephense_key_kept(move |answer| {
                back.with(|state| key_told(state, answer));
            });
        }
        let words = license_words(self.ivars().key.borrow().as_ref());
        let key = Row::new(
            mtm,
            t("Lizenzschlüssel für Intelephense"),
            &build::button(mtm, words.action(), self, sel!(ideChoosingKey:)),
        )
        .detail(mtm, words.detail());
        if words.failed()
            && let Some(detail) = key.detail_field()
        {
            detail.setTextColor(Some(&paint::red()));
        }
        [server, key]
    }

    /// The way back to the settings window's state for an answer of the keychain.
    fn back(&self) -> Option<Back<State>> {
        let state = self.ivars().state.upgrade()?;
        Some(Back::new(&state, self.mtm()))
    }

    fn ask_key(&self) {
        let window = self.ivars().views.get().and_then(|(_, frame)| frame.window());
        let Some(window) = window else { return };
        let mtm = self.mtm();
        let field = NSSecureTextField::initWithFrame(
            NSSecureTextField::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, 24.0)),
        );
        Alert::new(mtm, t("Lizenzschlüssel für Intelephense"))
            .informative(t(
                "Der Schlüssel kommt in den Schlüsselbund dieses Macs, nie in eine Einstellungsdatei. Leer lassen entfernt ihn.",
            ))
            .accessory(&field)
            .focus(&field)
            .button(t("Sichern"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain)
            .sheet(&window, {
                let (field, back) = (field.clone(), self.back());
                move |response| {
                    if first(response)
                        && let Some(back) = back
                    {
                        keep_key(back, field.stringValue().to_string().trim().to_owned());
                    }
                }
            });
    }
}

/// Keeps the license key `key`, or removes the one kept when it is empty, and shows how that went.
fn keep_key(back: Back<State>, key: String) {
    let there = !key.is_empty();
    ide_ui_lsp::set_intelephense_key(&host().language_servers(), key, move |kept| {
        let answer = kept
            .map(|()| there)
            .map_err(|error| Explained(tf("Der Schlüssel ließ sich nicht sichern: {}", &[&error.0])));
        back.with(|state| key_told(state, answer));
    });
}

#[cfg(feature = "selftest")]
mod selftest_probe;
