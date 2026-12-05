//! The General tab (⌘,) and the controller of the settings window, which holds every tab: the app's own switches,
//! the text sizes, the editor's switches and the sync's.

use std::cell::RefCell;
use std::rc::Rc;

use ide_core::settings::{SearchEngine, Settings, keys};
use ide_ui_common::workbench::Panel;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSPopUpButton, NSStepper, NSTextField, NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use crate::form::{self, Row};
use crate::model::general::{font_size_text, locked_reason, with_panel};
use crate::{State, agent, agents, ci, editor, orders, servers, sync, terminal};
use ide_ui_common::util::{guarded, label, ns, set_action};

/// What the settings window's controller holds: the settings as last read, the labels of the text sizes and every
/// tab but the General and prediction ones.
pub(crate) struct Ivars {
    settings: RefCell<Settings>,
    font_label: RefCell<Option<Retained<NSTextField>>>,
    interface_font_label: RefCell<Option<Retained<NSTextField>>>,
    chat_font_label: RefCell<Option<Retained<NSTextField>>>,
    pub(crate) terminal: Retained<terminal::TerminalSettings>,
    pub(crate) ci: Retained<ci::CiSettings>,
    pub(crate) agents: Retained<agents::AgentsSettings>,
    pub(crate) orders: Retained<orders::OrdersSettings>,
    pub(crate) agent: Retained<agent::AgentSettings>,
    pub(crate) servers: Retained<servers::ServersSettings>,
    #[cfg(feature = "dictation")]
    pub(crate) dictation: Retained<crate::dictation::DictationSettings>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `SettingsController` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDESettingsController"]
    #[ivars = Ivars]
    pub(crate) struct SettingsController;

    unsafe impl NSObjectProtocol for SettingsController {}

    impl SettingsController {
        #[unsafe(method(ideToggleReopen:))]
        fn toggle_reopen(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .is_some_and(|b| b.state() == NSControlStateValueOn);
                self.store(|settings| settings.set(&keys::REOPEN_PROJECTS, &on));
            });
        }

        #[unsafe(method(ideTogglePreviewTabs:))]
        fn toggle_preview_tabs(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .is_some_and(|b| b.state() == NSControlStateValueOn);
                self.store(|settings| settings.set(&keys::PREVIEW_TABS, &on));
            });
        }

        #[unsafe(method(ideToggleMarkdownPreview:))]
        fn toggle_markdown_preview(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .is_some_and(|b| b.state() == NSControlStateValueOn);
                self.store(|settings| settings.set(&keys::MARKDOWN_PREVIEW, &on));
            });
        }

        #[unsafe(method(ideToggleShowIgnoredFiles:))]
        fn toggle_show_ignored_files(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .is_some_and(|b| b.state() == NSControlStateValueOn);
                self.store(|settings| settings.set(&keys::SHOW_IGNORED_FILES, &on));
                crate::host::host().show_ignored_files(on);
            });
        }

        #[unsafe(method(ideToggleWorkspaces:))]
        fn toggle_workspaces(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .is_some_and(|b| b.state() == NSControlStateValueOn);
                // The windows follow through `settings::on_change`, as for a change from another Mac (E202).
                self.store(|settings| {
                    let hidden = with_panel(settings.get(&keys::HIDDEN_PANELS), Panel::Workspaces.id(), on);
                    settings.set(&keys::HIDDEN_PANELS, &hidden)
                });
            });
        }

        #[unsafe(method(ideToggleFormatOnSave:))]
        fn toggle_format_on_save(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .is_some_and(|b| b.state() == NSControlStateValueOn);
                self.store(|settings| settings.set(&keys::FORMAT_ON_SAVE, &on));
            });
        }

        #[unsafe(method(ideToggleEslintFixOnSave:))]
        fn toggle_eslint_fix(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .is_some_and(|b| b.state() == NSControlStateValueOn);
                self.store(|settings| settings.set(&keys::ESLINT_FIX_ON_SAVE, &on));
            });
        }

        #[unsafe(method(ideToggleEmmet:))]
        fn toggle_emmet(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .is_some_and(|b| b.state() == NSControlStateValueOn);
                self.store(|settings| settings.set(&keys::EMMET, &on));
                ide_ui_lsp::servers_changed();
            });
        }

        #[unsafe(method(ideFontSizeChanged:))]
        fn font_size_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(stepper) = sender.and_then(|s| s.downcast_ref::<NSStepper>()) else { return };
                let size = stepper.doubleValue().round();
                self.store(|settings| settings.set(&keys::FONT_SIZE, &size));
                crate::host::host().set_terminal_font_size(size);
                if let Some(field) = self.ivars().font_label.borrow().as_ref() {
                    field.setStringValue(&ns(&font_size_text(size)));
                }
            });
        }

        #[unsafe(method(ideInterfaceFontSizeChanged:))]
        fn interface_font_size_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(stepper) = sender.and_then(|s| s.downcast_ref::<NSStepper>()) else { return };
                let size = stepper.doubleValue().round();
                self.store(|settings| settings.set(&keys::INTERFACE_FONT_SIZE, &size));
                if let Some(field) = self.ivars().interface_font_label.borrow().as_ref() {
                    field.setStringValue(&ns(&font_size_text(size)));
                }
            });
        }

        #[unsafe(method(ideChatFontSizeChanged:))]
        fn chat_font_size_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(stepper) = sender.and_then(|s| s.downcast_ref::<NSStepper>()) else { return };
                let size = stepper.doubleValue().round();
                self.store(|settings| settings.set(crate::host::host().chat_font_size(), &size));
                if let Some(field) = self.ivars().chat_font_label.borrow().as_ref() {
                    field.setStringValue(&ns(&font_size_text(size)));
                }
            });
        }

        #[unsafe(method(ideSearchEngineChanged:))]
        fn search_engine_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(popup) = sender.and_then(|s| s.downcast_ref::<NSPopUpButton>()) else { return };
                let chosen = usize::try_from(popup.indexOfSelectedItem()).ok();
                if let Some(engine) = chosen.and_then(|i| SearchEngine::ALL.get(i)) {
                    self.store(|settings| settings.set(&keys::SEARCH_ENGINE, engine));
                }
            });
        }
    }
);

impl SettingsController {
    pub(crate) fn new(state: &Rc<State>, mtm: MainThreadMarker) -> Retained<SettingsController> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            settings: RefCell::new(Settings::load_user()),
            font_label: RefCell::new(None),
            interface_font_label: RefCell::new(None),
            chat_font_label: RefCell::new(None),
            terminal: terminal::TerminalSettings::new(mtm),
            ci: ci::CiSettings::new(mtm),
            agents: agents::AgentsSettings::new(state, mtm),
            orders: orders::OrdersSettings::new(mtm),
            agent: agent::AgentSettings::new(mtm),
            servers: servers::ServersSettings::new(mtm),
            #[cfg(feature = "dictation")]
            dictation: crate::dictation::DictationSettings::new(state, mtm),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// Changes the user's settings as they are on disk now: a write sends every key, and others write some too.
    fn store(&self, change: impl FnOnce(&mut Settings) -> std::io::Result<()>) {
        let mut settings = self.ivars().settings.borrow_mut();
        *settings = Settings::load_user();
        if let Err(error) = change(&mut settings) {
            ide_ui_common::diag::report("settings", error);
        }
    }
}

/// The General tab: the app's own switches, the editor's and the sync's.
pub(crate) fn view(state: &State, mtm: MainThreadMarker, controller: &SettingsController) -> Retained<NSView> {
    let settings = controller.ivars().settings.borrow();
    let toggle = |title: &str, action: objc2::runtime::Sel, on: bool| checkbox(controller, title, action, on);
    let reopen = toggle(
        t("Beim Start die zuletzt offenen Ordner öffnen"),
        sel!(ideToggleReopen:),
        settings.get(&keys::REOPEN_PROJECTS),
    );
    let previews = toggle(
        t("Ein Klick auf eine Datei öffnet sie in einem Vorschau-Tab"),
        sel!(ideTogglePreviewTabs:),
        settings.get(&keys::PREVIEW_TABS),
    );
    let files = toggle(
        t("Ignorierte und versteckte Dateien anzeigen"),
        sel!(ideToggleShowIgnoredFiles:),
        settings.get(&keys::SHOW_IGNORED_FILES),
    );
    files.setToolTip(Some(&ns(t(
        "Zeigt im Dateibaum auch, was .gitignore ausschließt oder macOS verbirgt, abgeblendet.",
    ))));
    let workspaces = toggle(
        t("Arbeitsbereiche in der Seitenleiste"),
        sel!(ideToggleWorkspaces:),
        !settings
            .get(&keys::HIDDEN_PANELS)
            .iter()
            .any(|id| id == Panel::Workspaces.id()),
    );
    workspaces.setToolTip(Some(&ns(t(
        "Mehrere Ordner in einem Fenster, gewechselt über die Seitenleiste. Ausgeschaltet öffnet jeder Ordner ein eigenes Fenster.",
    ))));
    let format_on_save = toggle(
        t("Beim Sichern formatieren"),
        sel!(ideToggleFormatOnSave:),
        settings.get(&keys::FORMAT_ON_SAVE),
    );
    format_on_save.setToolTip(Some(&ns(t(
        "Lässt den Sprachserver eine Datei formatieren, bevor ⌘S sie sichert.",
    ))));
    let eslint = toggle(
        t("ESLint-Probleme beim Sichern beheben"),
        sel!(ideToggleEslintFixOnSave:),
        settings.get(&keys::ESLINT_FIX_ON_SAVE),
    );
    let emmet = toggle(
        t("Emmet-Kürzel in der Vervollständigung"),
        sel!(ideToggleEmmet:),
        settings.get(&keys::EMMET),
    );
    let markdown = toggle(
        t("Markdown-Vorschau automatisch daneben öffnen"),
        sel!(ideToggleMarkdownPreview:),
        settings.get(&keys::MARKDOWN_PREVIEW),
    );
    let engine = search_engine_popup(mtm, controller, settings.get(&keys::SEARCH_ENGINE));
    let mut rows = vec![
        Row::new(mtm, t("Start:"), &reopen),
        Row::new(mtm, t("Tabs:"), &previews),
        Row::new(mtm, t("Dateien:"), &files),
        Row::new(mtm, t("Fenster:"), &workspaces),
        font_size_row(mtm, controller, settings.get(&keys::FONT_SIZE)),
        interface_font_size_row(mtm, controller, settings.get(&keys::INTERFACE_FONT_SIZE)),
        chat_font_size_row(mtm, controller, settings.get(crate::host::host().chat_font_size())),
        Row::new(mtm, t("Code:"), &format_on_save),
        Row::under(&eslint),
        Row::under(&emmet),
        Row::new(mtm, t("Markdown:"), &markdown),
        Row::new(mtm, t("Suchmaschine:"), &engine),
    ];
    rows.extend(editor::rows(state, mtm));
    rows.extend(sync::rows(mtm, &state.sync_target));
    for (path, locked) in settings.problems() {
        let reason = locked_reason(locked);
        let warning = form::value(mtm, &tf("{}: {}", &[&path.display().to_string(), reason]));
        warning.setTextColor(Some(&NSColor::systemRedColor()));
        rows.push(Row::under(&warning));
    }
    form::page(mtm, &form::grid(mtm, &rows))
}

/// The font size of editors and terminals and the stepper that changes it.
fn font_size_row(mtm: MainThreadMarker, controller: &SettingsController, size: f64) -> Row {
    let (row, size_label) = size_row(
        mtm,
        controller,
        t("Schriftgröße in Editor und Terminal:"),
        (size, 9.0, 32.0),
        sel!(ideFontSizeChanged:),
    );
    *controller.ivars().font_label.borrow_mut() = Some(size_label);
    row
}

/// The text size of the sidebar and the tab bars and the stepper that changes it.
fn interface_font_size_row(mtm: MainThreadMarker, controller: &SettingsController, size: f64) -> Row {
    let (row, size_label) = size_row(
        mtm,
        controller,
        t("Schriftgröße in Seitenleiste und Tabs:"),
        (size, ide_ui_common::ui_size::MIN, ide_ui_common::ui_size::MAX),
        sel!(ideInterfaceFontSizeChanged:),
    );
    *controller.ivars().interface_font_label.borrow_mut() = Some(size_label);
    row
}

/// The text size of the AI tabs and the stepper that changes it.
fn chat_font_size_row(mtm: MainThreadMarker, controller: &SettingsController, size: f64) -> Row {
    let (row, size_label) = size_row(
        mtm,
        controller,
        t("Schriftgröße im AI-Tab:"),
        (size, ide_ui_agent::CHAT_FONT_MIN, ide_ui_agent::CHAT_FONT_MAX),
        sel!(ideChatFontSizeChanged:),
    );
    *controller.ivars().chat_font_label.borrow_mut() = Some(size_label);
    row
}

/// A row titled `caption` with a size in points and a stepper that sends `action`; `size` is the value, then the
/// smallest and the largest the stepper offers.
fn size_row(
    mtm: MainThreadMarker,
    controller: &SettingsController,
    caption: &str,
    (size, min, max): (f64, f64, f64),
    action: objc2::runtime::Sel,
) -> (Row, Retained<NSTextField>) {
    let size_label = label(mtm, &font_size_text(size));
    let stepper = NSStepper::new(mtm);
    stepper.setMinValue(min);
    stepper.setMaxValue(max);
    stepper.setIncrement(1.0);
    stepper.setDoubleValue(size);
    set_action(&stepper, controller, action);
    let line = form::line(mtm, &[&size_label, &stepper]);
    let row = Row::group(mtm, caption, &line, &size_label);
    if let Some(caption) = row.caption() {
        ide_ui_common::util::set_title_element(&stepper, caption);
    }
    (row, size_label)
}

/// A checkbox titled `title` that sends `action` to `controller`, ticked when `on`.
fn checkbox(controller: &SettingsController, title: &str, action: objc2::runtime::Sel, on: bool) -> Retained<NSButton> {
    // SAFETY: The checkbox sends its action to the controller, which answers it, set right below.
    let checkbox = unsafe { NSButton::checkboxWithTitle_target_action(&ns(title), None, None, controller.mtm()) };
    set_action(&checkbox, controller, action);
    checkbox.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    checkbox
}

/// Where the browser's address field searches, which the user picks by name.
fn search_engine_popup(
    mtm: MainThreadMarker,
    controller: &SettingsController,
    current: SearchEngine,
) -> Retained<NSView> {
    let popup = NSPopUpButton::new(mtm);
    for engine in SearchEngine::ALL {
        popup.addItemWithTitle(&ns(engine.name()));
    }
    let index = SearchEngine::ALL.iter().position(|e| *e == current).unwrap_or(0);
    popup.selectItemAtIndex(isize::try_from(index).unwrap_or(0));
    set_action(&popup, controller, sel!(ideSearchEngineChanged:));
    popup.into_super().into_super().into_super()
}
