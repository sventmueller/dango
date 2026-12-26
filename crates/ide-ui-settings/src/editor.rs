//! The Editor tab: how the editor shows the code, its keys, what saving does and the hints around the code. The menus
//! flip some of the same settings.

use std::cell::RefCell;

use ide_core::settings::{Key, Settings};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSPopUpButton, NSSwitch, NSView};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use ide_ui_common::util::guarded;
use ide_ui_editor::keys as editor;
use ide_ui_editor::keys::AutoSave;
use ide_ui_lsp::keys as lsp;

use crate::form::{self, Row};

pub(crate) struct EditorIvars {
    /// The switches in the order of [`switches`], whose places their tags count, once the tab was built.
    shown: RefCell<Vec<Retained<NSSwitch>>>,
    /// When editors save on their own, once the tab was built.
    auto_save: RefCell<Option<Retained<NSPopUpButton>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `EditorSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorSettings"]
    #[ivars = EditorIvars]
    pub(crate) struct EditorSettings;

    unsafe impl NSObjectProtocol for EditorSettings {}

    impl EditorSettings {
        #[unsafe(method(ideToggleEditorSetting:))]
        fn toggle(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let tag = sender.and_then(|s| s.downcast_ref::<NSSwitch>()).map_or(-1, |switch| switch.tag());
                if let Some(switch) = usize::try_from(tag).ok().and_then(|n| switches().into_iter().nth(n)) {
                    (switch.write)(form::is_on(sender));
                }
                self.reload();
            });
        }

        #[unsafe(method(ideChooseAutoSave:))]
        fn choose_auto_save(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((choice, _)) = form::chosen(sender).and_then(|n| auto_save_choices().into_iter().nth(n)) {
                    let written = Settings::load_user().set(&editor::AUTO_SAVE, &choice);
                    ide_ui_common::unsaved::kept("settings", written);
                }
                self.reload();
            });
        }
    }
);

/// The choices of when editors save on their own (E562), in the order of the menu.
fn auto_save_choices() -> [(AutoSave, &'static str); 3] {
    [
        (AutoSave::Off, t("Aus")),
        (AutoSave::AfterPause, t("Nach kurzer Pause")),
        (AutoSave::OnLeaving, t("Beim Verlassen")),
    ]
}

/// The place in the menu of the choice stored in `settings`.
fn auto_save_index(settings: &Settings) -> usize {
    let stored = settings.get(&editor::AUTO_SAVE);
    auto_save_choices()
        .iter()
        .position(|(choice, _)| *choice == stored)
        .unwrap_or(0)
}

/// A switch of the tab. Its functions take no state, since the settings file holds it all.
struct Switch {
    /// The heading of the section the switch opens; `None` where it goes on in the section above.
    group: Option<&'static str>,
    title: &'static str,
    detail: Option<&'static str>,
    read: fn(&Settings) -> bool,
    write: fn(bool),
}

/// Stores `on`; the editors follow through `settings::on_change`, as they do a change from another Mac.
fn keep(key: &Key<bool>, on: bool) {
    ide_ui_common::unsaved::kept("settings", Settings::load_user().set(key, &on));
}

fn switches() -> Vec<Switch> {
    groups().into_iter().flatten().collect()
}

fn groups() -> [Vec<Switch>; 4] {
    [appearance(), typing(), saving(), hints()]
}

fn appearance() -> Vec<Switch> {
    vec![
        Switch {
            group: Some(t("Erscheinungsbild:")),
            title: t("Lange Zeilen umbrechen"),
            detail: Some(t("Markdown bricht immer um.")),
            read: |settings| settings.get(&editor::WRAP_LINES),
            write: |on| keep(&editor::WRAP_LINES, on),
        },
        Switch {
            group: None,
            title: t("Leerzeichen und Tabulatoren zeigen"),
            detail: None,
            read: |settings| settings.get(&editor::SHOW_WHITESPACE),
            write: |on| keep(&editor::SHOW_WHITESPACE, on),
        },
        Switch {
            group: None,
            title: t("Klammerpaare einfärben"),
            detail: Some(t(
                "Färbt Klammern je Verschachtelungstiefe und eine Klammer ohne Partner rot.",
            )),
            read: |settings| settings.get(&editor::BRACKET_COLORS),
            write: |on| keep(&editor::BRACKET_COLORS, on),
        },
        Switch {
            group: None,
            title: t("Sticky Scroll"),
            detail: Some(t("Hält die Kopfzeilen der umgebenden Blöcke oben im Editor.")),
            read: |settings| settings.get(&editor::STICKY_SCROLL_LINES) > 0,
            write: |on| {
                let lines = if on {
                    editor::STICKY_SCROLL_LINES.default_value()
                } else {
                    0
                };
                let written = Settings::load_user().set(&editor::STICKY_SCROLL_LINES, &lines);
                ide_ui_common::unsaved::kept("settings", written);
            },
        },
        Switch {
            group: None,
            title: t("Minimap"),
            detail: None,
            read: |settings| settings.get(&editor::MINIMAP),
            write: |on| keep(&editor::MINIMAP, on),
        },
        Switch {
            group: None,
            title: t("Markdown-Vorschau automatisch daneben öffnen"),
            detail: None,
            read: |settings| settings.get(&crate::keys::MARKDOWN_PREVIEW),
            write: |on| keep(&crate::keys::MARKDOWN_PREVIEW, on),
        },
    ]
}

fn typing() -> Vec<Switch> {
    vec![
        Switch {
            group: Some(t("Tastatur:")),
            title: t("Vim-Tasten"),
            detail: None,
            read: |settings| settings.get(&editor::VIM_MODE),
            write: |on| keep(&editor::VIM_MODE, on),
        },
        Switch {
            group: None,
            title: t("Vim-Register ist die Zwischenablage"),
            detail: None,
            read: |settings| settings.get(&editor::VIM_CLIPBOARD),
            write: |on| keep(&editor::VIM_CLIPBOARD, on),
        },
        Switch {
            group: None,
            title: t("Emmet-Kürzel in der Vervollständigung"),
            detail: None,
            read: |settings| settings.get(&lsp::EMMET),
            write: |on| {
                keep(&lsp::EMMET, on);
                ide_ui_lsp::servers_changed();
            },
        },
    ]
}

fn saving() -> Vec<Switch> {
    vec![
        Switch {
            group: Some(t("Sichern")),
            title: t("Beim Sichern formatieren"),
            detail: Some(t(
                "Lässt den Sprachserver eine Datei formatieren, bevor ⌘S sie sichert.",
            )),
            read: |settings| settings.get(&lsp::FORMAT_ON_SAVE),
            write: |on| keep(&lsp::FORMAT_ON_SAVE, on),
        },
        Switch {
            group: None,
            title: t("ESLint-Probleme beim Sichern beheben"),
            detail: None,
            read: |settings| settings.get(&lsp::ESLINT_FIX_ON_SAVE),
            write: |on| keep(&lsp::ESLINT_FIX_ON_SAVE, on),
        },
    ]
}

fn hints() -> Vec<Switch> {
    vec![
        Switch {
            group: Some(t("Hinweise")),
            title: t("Inlay-Hinweise:"),
            detail: None,
            read: |settings| settings.get(&lsp::INLAY_HINTS),
            write: |on| {
                if ide_ui_lsp::inlay::enabled() != on {
                    ide_ui_lsp::inlay::toggle();
                }
            },
        },
        Switch {
            group: None,
            title: t("Diagnosen am Zeilenende"),
            detail: None,
            read: |settings| settings.get(&editor::DIAGNOSTICS_AT_LINE_END),
            write: |on| keep(&editor::DIAGNOSTICS_AT_LINE_END, on),
        },
        Switch {
            group: None,
            title: t("Code Lens:"),
            detail: Some(t(
                "Zeigt über Definitionen, was der Sprachserver dazu anbietet, etwa Verweise oder Tests.",
            )),
            read: |settings| settings.get(&lsp::CODE_LENS),
            write: ide_ui_lsp::lens::set_enabled,
        },
        Switch {
            group: None,
            title: t("Blame:"),
            detail: Some(t(
                "Zeigt nach kurzer Ruhe, wer die Zeile zuletzt geändert hat, nur in vertrauten Ordnern.",
            )),
            read: |settings| settings.get(&editor::BLAME_AT_LINE_END),
            write: |on| {
                ide_ui_editor::set_blame_at_line_end(on);
            },
        },
    ]
}

impl EditorSettings {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<EditorSettings> {
        let this = Self::alloc(mtm).set_ivars(EditorIvars {
            shown: RefCell::new(Vec::new()),
            auto_save: RefCell::new(None),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The tab, a section per group of switches, each showing its setting.
    pub(crate) fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let settings = Settings::load_user();
        let mut sections = form::Sections::default();
        let mut shown = Vec::new();
        for (group, last) in groups()
            .into_iter()
            .zip([None, None, Some(self.auto_save_row(&settings)), None])
        {
            for switch in group {
                let control = form::switch(mtm, self, sel!(ideToggleEditorSetting:), (switch.read)(&settings));
                control.setTag(isize::try_from(shown.len()).unwrap_or(-1));
                let row = Row::new(mtm, switch.title, &control);
                let row = match switch.detail {
                    Some(detail) => row.detail(mtm, detail),
                    None => row,
                };
                sections.add(mtm, switch.group, row);
                shown.push(control);
            }
            if let Some(row) = last {
                sections.add(mtm, None, row);
            }
        }
        *self.ivars().shown.borrow_mut() = shown;
        form::page(mtm, &form::stack(mtm, &sections.views(mtm)))
    }

    /// The menu of when editors save on their own (E562).
    fn auto_save_row(&self, settings: &Settings) -> Row {
        let mtm = self.mtm();
        let menu = form::popup(
            mtm,
            (self, sel!(ideChooseAutoSave:)),
            auto_save_choices().map(|(_, title)| title),
            auto_save_index(settings),
        );
        let row = Row::new(mtm, t("Automatisch sichern"), &menu).detail(
            mtm,
            t("Nach kurzer Pause wird weder formatiert noch geprüft, beim Verlassen des Editors wie mit ⌘S."),
        );
        self.ivars().auto_save.replace(Some(menu));
        row
    }

    /// Shows the settings as they are now, which a menu or another Mac may have changed.
    pub(crate) fn reload(&self) {
        let settings = Settings::load_user();
        for (control, switch) in self.ivars().shown.borrow().iter().zip(switches()) {
            form::set_on(control, (switch.read)(&settings));
        }
        if let Some(menu) = &*self.ivars().auto_save.borrow() {
            form::choose(menu, auto_save_index(&settings));
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
