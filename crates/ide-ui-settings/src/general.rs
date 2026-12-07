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

/// What the settings window's controller holds: the settings as last read, the General tab's controls and every
/// tab but the General and prediction ones.
pub(crate) struct Ivars {
    settings: RefCell<Settings>,
    controls: RefCell<Controls>,
    pub(crate) terminal: Retained<terminal::TerminalSettings>,
    pub(crate) ci: Retained<ci::CiSettings>,
    pub(crate) agents: Retained<agents::AgentsSettings>,
    pub(crate) orders: Retained<orders::OrdersSettings>,
    pub(crate) agent: Retained<agent::AgentSettings>,
    pub(crate) servers: Retained<servers::ServersSettings>,
    #[cfg(feature = "dictation")]
    pub(crate) dictation: Retained<crate::dictation::DictationSettings>,
}

/// How a control of the General tab reads its setting.
type Read<T> = fn(&Settings) -> T;

/// The General tab's controls, each with how it reads its setting, so that they show what changed elsewhere.
#[derive(Default)]
struct Controls {
    switches: Vec<(Retained<NSButton>, Read<bool>)>,
    sizes: Vec<Size>,
    engine: Option<Retained<NSPopUpButton>>,
}

/// A text size's stepper and the label that shows its points.
struct Size {
    stepper: Retained<NSStepper>,
    label: Retained<NSTextField>,
    read: Read<f64>,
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
                self.reload();
            });
        }

        #[unsafe(method(ideInterfaceFontSizeChanged:))]
        fn interface_font_size_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(stepper) = sender.and_then(|s| s.downcast_ref::<NSStepper>()) else { return };
                let size = stepper.doubleValue().round();
                self.store(|settings| settings.set(&keys::INTERFACE_FONT_SIZE, &size));
                self.reload();
            });
        }

        #[unsafe(method(ideChatFontSizeChanged:))]
        fn chat_font_size_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(stepper) = sender.and_then(|s| s.downcast_ref::<NSStepper>()) else { return };
                let size = stepper.doubleValue().round();
                self.store(|settings| settings.set(crate::host::host().chat_font_size(), &size));
                self.reload();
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
            controls: RefCell::default(),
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

    /// Shows the General tab's settings as they are now, which another Mac, a menu or the sidebar may have changed.
    pub(crate) fn reload(&self) {
        let settings = Settings::load_user();
        let controls = self.ivars().controls.borrow();
        for (switch, read) in &controls.switches {
            switch.setState(if read(&settings) {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        }
        for size in &controls.sizes {
            let points = (size.read)(&settings);
            size.stepper.setDoubleValue(points);
            size.label.setStringValue(&ns(&font_size_text(points)));
        }
        if let Some(engine) = &controls.engine {
            engine.selectItemAtIndex(engine_index(settings.get(&keys::SEARCH_ENGINE)));
        }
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
    let mut switches: Vec<(Retained<NSButton>, Read<bool>)> = Vec::new();
    let mut toggle = |title: &str, action: objc2::runtime::Sel, read: Read<bool>| {
        let switch = checkbox(controller, title, action, read(&settings));
        switches.push((switch.clone(), read));
        switch
    };
    let reopen = toggle(
        t("Beim Start die zuletzt offenen Ordner öffnen"),
        sel!(ideToggleReopen:),
        |settings| settings.get(&keys::REOPEN_PROJECTS),
    );
    let previews = toggle(
        t("Ein Klick auf eine Datei öffnet sie in einem Vorschau-Tab"),
        sel!(ideTogglePreviewTabs:),
        |settings| settings.get(&keys::PREVIEW_TABS),
    );
    let files = toggle(
        t("Ignorierte und versteckte Dateien anzeigen"),
        sel!(ideToggleShowIgnoredFiles:),
        |settings| settings.get(&keys::SHOW_IGNORED_FILES),
    );
    files.setToolTip(Some(&ns(t(
        "Zeigt im Dateibaum auch, was .gitignore ausschließt oder macOS verbirgt, abgeblendet.",
    ))));
    let workspaces = toggle(
        t("Arbeitsbereiche in der Seitenleiste"),
        sel!(ideToggleWorkspaces:),
        |settings| {
            !settings
                .get(&keys::HIDDEN_PANELS)
                .iter()
                .any(|id| id == Panel::Workspaces.id())
        },
    );
    workspaces.setToolTip(Some(&ns(t(
        "Mehrere Ordner in einem Fenster, gewechselt über die Seitenleiste. Ausgeschaltet öffnet jeder Ordner ein eigenes Fenster.",
    ))));
    let format_on_save = toggle(
        t("Beim Sichern formatieren"),
        sel!(ideToggleFormatOnSave:),
        |settings| settings.get(&keys::FORMAT_ON_SAVE),
    );
    format_on_save.setToolTip(Some(&ns(t(
        "Lässt den Sprachserver eine Datei formatieren, bevor ⌘S sie sichert.",
    ))));
    let eslint = toggle(
        t("ESLint-Probleme beim Sichern beheben"),
        sel!(ideToggleEslintFixOnSave:),
        |settings| settings.get(&keys::ESLINT_FIX_ON_SAVE),
    );
    let emmet = toggle(
        t("Emmet-Kürzel in der Vervollständigung"),
        sel!(ideToggleEmmet:),
        |settings| settings.get(&keys::EMMET),
    );
    let markdown = toggle(
        t("Markdown-Vorschau automatisch daneben öffnen"),
        sel!(ideToggleMarkdownPreview:),
        |settings| settings.get(&keys::MARKDOWN_PREVIEW),
    );
    let engine = search_engine_popup(mtm, controller, settings.get(&keys::SEARCH_ENGINE));
    let sizes = size_rows(controller, &settings);
    {
        let mut controls = controller.ivars().controls.borrow_mut();
        controls.switches = switches;
        controls.engine = Some(engine.clone());
    }
    let mut rows = vec![
        Row::new(mtm, t("Start:"), &reopen),
        Row::new(mtm, t("Tabs:"), &previews),
        Row::new(mtm, t("Dateien:"), &files),
        Row::new(mtm, t("Fenster:"), &workspaces),
    ];
    rows.extend(sizes);
    rows.extend([
        Row::new(mtm, t("Code:"), &format_on_save),
        Row::under(&eslint),
        Row::under(&emmet),
        Row::new(mtm, t("Markdown:"), &markdown),
        Row::new(mtm, t("Suchmaschine:"), &engine),
    ]);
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

/// The rows of the text sizes: editors and terminals, sidebar and tab bars, AI tabs.
fn size_rows(controller: &SettingsController, settings: &Settings) -> [Row; 3] {
    [
        (
            t("Schriftgröße in Editor und Terminal:"),
            (|settings: &Settings| settings.get(&keys::FONT_SIZE)) as Read<f64>,
            (9.0, 32.0),
            sel!(ideFontSizeChanged:),
        ),
        (
            t("Schriftgröße in Seitenleiste und Tabs:"),
            |settings| settings.get(&keys::INTERFACE_FONT_SIZE),
            (ide_ui_common::ui_size::MIN, ide_ui_common::ui_size::MAX),
            sel!(ideInterfaceFontSizeChanged:),
        ),
        (
            t("Schriftgröße im AI-Tab:"),
            |settings| settings.get(crate::host::host().chat_font_size()),
            (ide_ui_agent::CHAT_FONT_MIN, ide_ui_agent::CHAT_FONT_MAX),
            sel!(ideChatFontSizeChanged:),
        ),
    ]
    .map(|(caption, read, range, action)| size_row(controller, caption, (read, settings), range, action))
}

/// A row titled `caption` with a text size in points and a stepper that sends `action`; `read` gives the size from
/// the settings, `range` the smallest and the largest the stepper offers.
fn size_row(
    controller: &SettingsController,
    caption: &str,
    (read, settings): (Read<f64>, &Settings),
    (min, max): (f64, f64),
    action: objc2::runtime::Sel,
) -> Row {
    let mtm = controller.mtm();
    let size = read(settings);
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
    controller.ivars().controls.borrow_mut().sizes.push(Size {
        stepper,
        label: size_label,
        read,
    });
    row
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
) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::new(mtm);
    for engine in SearchEngine::ALL {
        popup.addItemWithTitle(&ns(engine.name()));
    }
    popup.selectItemAtIndex(engine_index(current));
    set_action(&popup, controller, sel!(ideSearchEngineChanged:));
    popup
}

/// Where `engine` stands in the pull-down of search engines.
fn engine_index(engine: SearchEngine) -> isize {
    let index = SearchEngine::ALL.iter().position(|e| *e == engine).unwrap_or(0);
    isize::try_from(index).unwrap_or(0)
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
