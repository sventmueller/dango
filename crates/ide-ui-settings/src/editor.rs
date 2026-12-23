//! The editor's switches in the General tab: inlay hints with the languages that leave them out (E83), code lenses
//! (E372) and blame at the end of the cursor's line (E86). The View menu flips the settings of hints and blame.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenuItem, NSPopUpButton, NSSwitch};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use super::form::{self, Row};
use ide_ui_common::util::{guarded, ns};

pub(crate) struct EditorIvars {
    views: RefCell<Option<Views>>,
}

struct Views {
    hints: Retained<NSSwitch>,
    languages: Retained<NSPopUpButton>,
    lenses: Retained<NSSwitch>,
    blame: Retained<NSSwitch>,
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
        #[unsafe(method(ideToggleInlayHints:))]
        fn toggle_hints(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                ide_ui_lsp::inlay::toggle();
                self.reload();
            });
        }

        #[unsafe(method(ideToggleInlayLanguage:))]
        fn toggle_language(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let tag = sender.and_then(|s| s.downcast_ref::<NSMenuItem>()).map_or(-1, |item| item.tag());
                let language = usize::try_from(tag).ok().and_then(|i| ide_lsp::BUILT_IN.get(i));
                if let Some(language) = language {
                    ide_ui_lsp::inlay::toggle_language(language.name());
                }
                self.reload();
            });
        }

        #[unsafe(method(ideToggleCodeLens:))]
        fn toggle_lenses(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                ide_ui_lsp::lens::set_enabled(form::is_on(sender));
                self.reload();
            });
        }

        #[unsafe(method(ideToggleBlameAtLineEnd:))]
        fn toggle_blame(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                ide_ui_editor::set_blame_at_line_end(on);
                self.reload();
            });
        }
    }
);

/// The editor part of the settings on view, which its controls send their actions to.
#[derive(Default)]
pub(crate) struct EditorSettingsShown {
    tab: RefCell<Option<Retained<EditorSettings>>>,
}

fn state(on: bool) -> isize {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}

impl EditorSettings {
    fn new(mtm: MainThreadMarker) -> Retained<EditorSettings> {
        let this = Self::alloc(mtm).set_ivars(EditorIvars {
            views: RefCell::new(None),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// Shows the settings as they are now, which the View menu may have changed.
    fn reload(&self) {
        let views = self.ivars().views.borrow();
        let Some(views) = views.as_ref() else { return };
        let on = ide_ui_lsp::inlay::enabled();
        form::set_on(&views.hints, on);
        views.languages.setEnabled(on);
        let items = views.languages.itemArray();
        for (index, language) in ide_lsp::BUILT_IN.iter().enumerate() {
            if let Some(item) = items.iter().nth(index + 1) {
                item.setState(state(ide_ui_lsp::inlay::enabled_for(language.name())));
            }
        }
        form::set_on(&views.lenses, ide_ui_lsp::lens::enabled());
        form::set_on(&views.blame, ide_ui_editor::blame_at_line_end());
    }
}

/// The rows of the General tab for the editor's switches; `shown` holds the object they send their actions to.
pub(crate) fn rows(shown: &EditorSettingsShown, mtm: MainThreadMarker) -> Vec<Row> {
    let target = EditorSettings::new(mtm);
    let hints = form::switch(mtm, &target, sel!(ideToggleInlayHints:), false);
    let languages = NSPopUpButton::new(mtm);
    languages.setPullsDown(true);
    languages.addItemWithTitle(&ns(t("Sprachen")));
    for (index, language) in ide_lsp::BUILT_IN.iter().enumerate() {
        languages.addItemWithTitle(&ns(language.name()));
        if let Some(item) = languages.lastItem() {
            item.setTag(isize::try_from(index).unwrap_or(0));
            // SAFETY: The target set right below answers the action, which `set_target` checks.
            unsafe { item.setAction(Some(sel!(ideToggleInlayLanguage:))) };
            ide_ui_common::util::set_target(&item, &target);
        }
    }
    let hint_row = form::line(mtm, &[&languages, &hints]);
    let lenses = form::switch(mtm, &target, sel!(ideToggleCodeLens:), false);
    let blame = form::switch(mtm, &target, sel!(ideToggleBlameAtLineEnd:), false);
    let rows = vec![
        Row::group(mtm, t("Inlay-Hinweise:"), &hint_row, &hints),
        Row::new(mtm, t("Code Lens:"), &lenses).detail(
            mtm,
            t("Zeigt über Definitionen, was der Sprachserver dazu anbietet, etwa Verweise oder Tests."),
        ),
        Row::new(mtm, t("Blame:"), &blame).detail(
            mtm,
            t("Zeigt nach kurzer Ruhe, wer die Zeile zuletzt geändert hat, nur in vertrauten Ordnern."),
        ),
    ];
    *target.ivars().views.borrow_mut() = Some(Views {
        hints,
        languages,
        lenses: lenses.clone(),
        blame: blame.clone(),
    });
    target.reload();
    *shown.tab.borrow_mut() = Some(target);
    rows
}

/// Shows the editor's switches as the settings are now, when the window comes to the front.
pub(crate) fn reload(shown: &EditorSettingsShown) {
    if let Some(tab) = shown.tab.borrow().as_ref() {
        tab.reload();
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
