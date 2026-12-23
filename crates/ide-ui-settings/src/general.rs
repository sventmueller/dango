//! The General tab (⌘,) and the controller of the settings window, which holds every tab: the app's own switches,
//! the text sizes, the editor's switches and the sync's.

use ide_core::explain::Explain;
use std::cell::RefCell;
use std::rc::Rc;

use ide_browser::{SEARCH_ENGINE, SearchEngine};
use ide_core::settings::{Settings, keys};
use ide_ui_common::workbench::Panel;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSColor, NSPopUpButton, NSStepper, NSSwitch, NSTextField, NSView};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use crate::form::{self, Row};
use crate::model::general::{font_size_text, with_panel};
use crate::state::State;
use crate::{agent, agents, ci, editor, orders, server, servers, sync, terminal};
use ide_ui_common::util::{guarded, label, ns, set_action};

/// What the settings window's controller holds: the settings as last read, the General tab's controls and every
/// tab but the General and prediction ones.
pub(crate) struct Ivars {
    settings: RefCell<Settings>,
    controls: RefCell<Controls>,
    /// The object the editor's switches in the General tab send their actions to.
    pub(crate) editor: editor::EditorSettingsShown,
    /// The object the sync's switch in the General tab sends its actions to.
    sync_target: RefCell<Option<Retained<NSObject>>>,
    pub(crate) server: Retained<server::ServerSettings>,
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
    switches: Vec<Switch>,
    sizes: Vec<Size>,
    engine: Option<Retained<NSPopUpButton>>,
}

/// A switch of the General tab, with its row's title and how it reads its setting.
struct Switch {
    switch: Retained<NSSwitch>,
    #[cfg_attr(
        not(feature = "selftest"),
        expect(dead_code, reason = "the self-test finds a switch by it")
    )]
    title: &'static str,
    read: Read<bool>,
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
                let on = form::is_on(sender);
                self.store(|settings| settings.set(&crate::keys::REOPEN_PROJECTS, &on));
            });
        }

        #[unsafe(method(ideTogglePreviewTabs:))]
        fn toggle_preview_tabs(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                self.store(|settings| settings.set(&crate::keys::PREVIEW_TABS, &on));
            });
        }

        #[unsafe(method(ideToggleMarkdownPreview:))]
        fn toggle_markdown_preview(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                self.store(|settings| settings.set(&crate::keys::MARKDOWN_PREVIEW, &on));
            });
        }

        #[unsafe(method(ideToggleShowIgnoredFiles:))]
        fn toggle_show_ignored_files(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                if self.store(|settings| settings.set(&crate::keys::SHOW_IGNORED_FILES, &on)) {
                    crate::host::host().show_ignored_files(on);
                }
            });
        }

        #[unsafe(method(ideToggleWorkspaces:))]
        fn toggle_workspaces(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                // The windows follow through `settings::on_change`, as for a change from another Mac (E202).
                self.store(|settings| {
                    let hidden = with_panel(settings.get(&crate::keys::HIDDEN_PANELS), Panel::Workspaces.id(), on);
                    settings.set(&crate::keys::HIDDEN_PANELS, &hidden)
                });
            });
        }

        #[unsafe(method(ideToggleFormatOnSave:))]
        fn toggle_format_on_save(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                self.store(|settings| settings.set(&ide_ui_lsp::keys::FORMAT_ON_SAVE, &on));
            });
        }

        #[unsafe(method(ideToggleEslintFixOnSave:))]
        fn toggle_eslint_fix(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                self.store(|settings| settings.set(&ide_ui_lsp::keys::ESLINT_FIX_ON_SAVE, &on));
            });
        }

        #[unsafe(method(ideToggleBracketColors:))]
        fn toggle_bracket_colors(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                self.store(|settings| settings.set(&ide_ui_editor::keys::BRACKET_COLORS, &on));
            });
        }

        #[unsafe(method(ideToggleEmmet:))]
        fn toggle_emmet(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                self.store(|settings| settings.set(&ide_ui_lsp::keys::EMMET, &on));
                ide_ui_lsp::servers_changed();
            });
        }

        #[unsafe(method(ideToggleVerboseLog:))]
        fn toggle_verbose_log(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                self.store(|settings| settings.set(&crate::keys::VERBOSE_LOG, &on));
            });
        }

        #[unsafe(method(ideToggleIphone:))]
        fn toggle_iphone(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                if let Some(key) = crate::host::host().iphone() {
                    self.store(|settings| settings.set(key, &on));
                }
            });
        }

        #[unsafe(method(ideFontSizeChanged:))]
        fn font_size_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(stepper) = sender.and_then(|s| s.downcast_ref::<NSStepper>()) else { return };
                let size = stepper.doubleValue().round();
                if self.store(|settings| settings.set(&keys::FONT_SIZE, &size)) {
                    crate::host::host().set_terminal_font_size(size);
                }
                self.reload();
            });
        }

        #[unsafe(method(ideInterfaceFontSizeChanged:))]
        fn interface_font_size_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(stepper) = sender.and_then(|s| s.downcast_ref::<NSStepper>()) else { return };
                let size = stepper.doubleValue().round();
                self.store(|settings| settings.set(&ide_ui_common::ui_size::INTERFACE_FONT_SIZE, &size));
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
                    self.store(|settings| settings.set(&SEARCH_ENGINE, engine));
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
            editor: editor::EditorSettingsShown::default(),
            sync_target: RefCell::new(None),
            server: server::ServerSettings::new(mtm),
            terminal: terminal::TerminalSettings::new(mtm),
            ci: ci::CiSettings::new(mtm),
            agents: agents::AgentsSettings::new(state, mtm),
            orders: orders::OrdersSettings::new(mtm),
            agent: agent::AgentSettings::new(mtm),
            servers: servers::ServersSettings::new(mtm),
            #[cfg(feature = "dictation")]
            dictation: crate::dictation::DictationSettings::new(mtm),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// Shows the General tab's settings as they are now, which another Mac, a menu or the sidebar may have changed.
    pub(crate) fn reload(&self) {
        let settings = Settings::load_user();
        let controls = self.ivars().controls.borrow();
        for switch in &controls.switches {
            form::set_on(&switch.switch, (switch.read)(&settings));
        }
        for size in &controls.sizes {
            let points = (size.read)(&settings);
            size.stepper.setDoubleValue(points);
            size.label.setStringValue(&ns(&font_size_text(points)));
        }
        if let Some(engine) = &controls.engine {
            engine.selectItemAtIndex(engine_index(settings.get(&SEARCH_ENGINE)));
        }
    }

    /// Changes the user's settings as they are on disk now: a write sends every key, and others write some too.
    /// Whether the change was kept; if not, the tab shows the settings as they are.
    fn store(&self, change: impl FnOnce(&mut Settings) -> std::io::Result<()>) -> bool {
        let written = {
            let mut settings = self.ivars().settings.borrow_mut();
            *settings = Settings::load_user();
            change(&mut settings)
        };
        let kept = ide_ui_common::unsaved::kept("settings", written);
        if !kept {
            self.reload();
        }
        kept
    }
}

/// The General tab: the windows' switches, the text sizes, the editor's switches, the browser's search engine and the
/// sync.
pub(crate) fn view(mtm: MainThreadMarker, controller: &SettingsController) -> Retained<NSView> {
    let settings = controller.ivars().settings.borrow();
    let mut switches = Vec::new();
    let mut toggle = |title: &'static str, action: objc2::runtime::Sel, read: Read<bool>| {
        let switch = form::switch(mtm, controller, action, read(&settings));
        switches.push(Switch {
            switch: switch.clone(),
            title,
            read,
        });
        Row::new(mtm, title, &switch)
    };
    let windows = [
        toggle(
            t("Beim Start die zuletzt offenen Ordner öffnen"),
            sel!(ideToggleReopen:),
            |settings| settings.get(&crate::keys::REOPEN_PROJECTS),
        ),
        toggle(
            t("Arbeitsbereiche in der Seitenleiste"),
            sel!(ideToggleWorkspaces:),
            |settings| {
                !settings
                    .get(&crate::keys::HIDDEN_PANELS)
                    .iter()
                    .any(|id| id == Panel::Workspaces.id())
            },
        )
        .detail(
            mtm,
            t("Mehrere Ordner in einem Fenster, gewechselt über die Seitenleiste. Ausgeschaltet öffnet jeder Ordner ein eigenes Fenster."),
        ),
        toggle(
            t("Ein Klick auf eine Datei öffnet sie in einem Vorschau-Tab"),
            sel!(ideTogglePreviewTabs:),
            |settings| settings.get(&crate::keys::PREVIEW_TABS),
        ),
        toggle(
            t("Ignorierte und versteckte Dateien anzeigen"),
            sel!(ideToggleShowIgnoredFiles:),
            |settings| settings.get(&crate::keys::SHOW_IGNORED_FILES),
        )
        .detail(
            mtm,
            t("Zeigt im Dateibaum auch, was .gitignore ausschließt oder macOS verbirgt, abgeblendet."),
        ),
    ];
    let troubleshooting = [toggle(
        t("Ausführliches Protokoll"),
        sel!(ideToggleVerboseLog:),
        |settings| settings.get(&crate::keys::VERBOSE_LOG),
    )
    .detail(
        mtm,
        t("Schreibt Start und Ende von Sprachservern, Agenten und anderen Prozessen in app.log im Protokollordner. Es bleibt auf diesem Mac."),
    )];
    let mut editor = editor_switches(mtm, &mut toggle);
    editor.extend(editor::rows(&controller.ivars().editor, mtm));
    let iphone = iphone_row(controller, &settings, &mut switches);
    let engine = search_engine_popup(mtm, controller, settings.get(&SEARCH_ENGINE));
    let sizes = size_rows(controller, &settings);
    {
        let mut controls = controller.ivars().controls.borrow_mut();
        controls.switches = switches;
        controls.engine = Some(engine.clone());
    }
    let mut views = problems(mtm, &settings);
    views.extend([
        form::heading(mtm, t("Fenster")),
        form::grid(mtm, &windows),
        form::heading(mtm, t("Schriftgrößen")),
        form::grid(mtm, &sizes),
        form::heading(mtm, t("Editor")),
        form::grid(mtm, &editor),
        form::heading(mtm, t("Browser")),
        form::grid(mtm, &[Row::new(mtm, t("Suchmaschine:"), &engine)]),
        form::heading(mtm, t("Abgleich:")),
        form::grid(mtm, &sync::rows(mtm, &controller.ivars().sync_target)),
        form::heading(mtm, t("Fehlersuche")),
        form::grid(mtm, &troubleshooting),
    ]);
    if let Some(row) = iphone {
        views.extend([form::heading(mtm, t("iPhone")), form::grid(mtm, &[row])]);
    }
    form::page(mtm, &form::stack(mtm, &views))
}

/// The switch that lets the iPhone app reach this Mac, in a build that may use iCloud; it joins `switches`.
fn iphone_row(controller: &SettingsController, settings: &Settings, switches: &mut Vec<Switch>) -> Option<Row> {
    let key = crate::host::host().iphone()?;
    let mtm = controller.mtm();
    let title = t("Mit der iPhone-App verbinden");
    let switch = form::switch(mtm, controller, sel!(ideToggleIphone:), settings.get(key));
    switches.push(Switch {
        switch: switch.clone(),
        title,
        read: |settings| crate::host::host().iphone().is_some_and(|key| settings.get(key)),
    });
    Some(Row::new(mtm, title, &switch).detail(
        mtm,
        t("Zeigt der iPhone-App über deinen iCloud-Account die Arbeitsbereiche dieses Macs und nimmt ihre Befehle an. Ausgeschaltet schreibt dieser Mac nichts mehr in iCloud."),
    ))
}

/// The red lines that name each settings file the app cannot write, and why.
fn problems(mtm: MainThreadMarker, settings: &Settings) -> Vec<Retained<NSView>> {
    settings
        .problems()
        .into_iter()
        .map(|(path, locked)| {
            let reason = locked.explain();
            let warning = form::note_field(mtm, &tf("{}: {}", &[&path.display().to_string(), &reason]), form::WIDTH);
            warning.setTextColor(Some(&NSColor::systemRedColor()));
            warning.into_super().into_super()
        })
        .collect()
}

/// The rows of the text sizes: editors and terminals, the interface, AI tabs.
fn size_rows(controller: &SettingsController, settings: &Settings) -> [Row; 3] {
    [
        (
            t("Editor und Terminal"),
            (|settings: &Settings| settings.get(&keys::FONT_SIZE)) as Read<f64>,
            (9.0, 32.0),
            sel!(ideFontSizeChanged:),
        ),
        (
            t("Oberfläche"),
            |settings| settings.get(&ide_ui_common::ui_size::INTERFACE_FONT_SIZE),
            (ide_ui_common::ui_size::MIN, ide_ui_common::ui_size::MAX),
            sel!(ideInterfaceFontSizeChanged:),
        ),
        (
            t("AI-Tab"),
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

/// The editor's own switches, made by `toggle`.
fn editor_switches(
    mtm: MainThreadMarker,
    toggle: &mut impl FnMut(&'static str, objc2::runtime::Sel, Read<bool>) -> Row,
) -> Vec<Row> {
    vec![
        toggle(
            t("Beim Sichern formatieren"),
            sel!(ideToggleFormatOnSave:),
            |settings| settings.get(&ide_ui_lsp::keys::FORMAT_ON_SAVE),
        )
        .detail(
            mtm,
            t("Lässt den Sprachserver eine Datei formatieren, bevor ⌘S sie sichert."),
        ),
        toggle(
            t("ESLint-Probleme beim Sichern beheben"),
            sel!(ideToggleEslintFixOnSave:),
            |settings| settings.get(&ide_ui_lsp::keys::ESLINT_FIX_ON_SAVE),
        ),
        toggle(
            t("Emmet-Kürzel in der Vervollständigung"),
            sel!(ideToggleEmmet:),
            |settings| settings.get(&ide_ui_lsp::keys::EMMET),
        ),
        toggle(t("Klammerpaare einfärben"), sel!(ideToggleBracketColors:), |settings| {
            settings.get(&ide_ui_editor::keys::BRACKET_COLORS)
        })
        .detail(
            mtm,
            t("Färbt Klammern je Verschachtelungstiefe und eine Klammer ohne Partner rot."),
        ),
        toggle(
            t("Markdown-Vorschau automatisch daneben öffnen"),
            sel!(ideToggleMarkdownPreview:),
            |settings| settings.get(&crate::keys::MARKDOWN_PREVIEW),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pull_down_picks_the_engine_its_index_names() {
        for engine in SearchEngine::ALL {
            let index = usize::try_from(engine_index(engine)).unwrap();
            assert_eq!(SearchEngine::ALL[index], engine);
        }
        assert_eq!(engine_index(SearchEngine::default()), 0);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
