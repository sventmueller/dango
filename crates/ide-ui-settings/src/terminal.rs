//! The Terminal tab (E199): the font, the cursor, the history, ⌥ as Meta and Tapa's switches of the input field, the
//! blocks and the pasteboard, worded as in Tapa's settings window. A control only writes its setting; the open terminals
//! take it up when the settings change, through the app.

use std::cell::RefCell;

use ide_core::settings::{Key, Settings};
use ide_terminal_config::keys::{self, LINE_HEIGHTS, MetaKeys};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSPopUpButton, NSStepper, NSSwitch, NSTextField, NSView};
use objc2_foundation::{NSLocale, NSObjectProtocol};
use serde::Serialize;
use serde::de::DeserializeOwned;
use splat_i18n::t;

use super::form::{self, Row, Sections};
use crate::model::terminal as model;
use ide_ui_common::util::{guarded, label, ns, set_action, set_title_element};

pub(crate) struct TerminalIvars {
    /// Each switch with its setting, once the tab was built.
    shown: RefCell<Vec<(Retained<NSSwitch>, Key<bool>)>>,
    /// The other controls, once the tab was built.
    choices: RefCell<Option<Choices>>,
}

/// The tab's controls beyond its switches.
struct Choices {
    font: Retained<NSPopUpButton>,
    /// The families the font's menu offers, in its order.
    families: Vec<String>,
    height: Retained<NSStepper>,
    height_text: Retained<NSTextField>,
    cursor: Retained<NSPopUpButton>,
    history: Retained<NSPopUpButton>,
    /// The lengths the history's menu offers, in its order.
    lengths: Vec<usize>,
    meta: Retained<NSPopUpButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `TerminalSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETerminalSettings"]
    #[ivars = TerminalIvars]
    pub(crate) struct TerminalSettings;

    unsafe impl NSObjectProtocol for TerminalSettings {}

    impl TerminalSettings {
        #[unsafe(method(ideToggleTerminalInputField:))]
        fn toggle_input_field(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_INPUT_FIELD);
            });
        }

        #[unsafe(method(ideToggleTerminalInputVim:))]
        fn toggle_input_vim(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_INPUT_VIM);
            });
        }

        #[unsafe(method(ideToggleTerminalSuggestions:))]
        fn toggle_suggestions(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_SUGGESTIONS);
            });
        }

        #[unsafe(method(ideToggleTerminalMenuAsYouType:))]
        fn toggle_menu_as_you_type(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_MENU_AS_YOU_TYPE);
            });
        }

        #[unsafe(method(ideToggleTerminalHighlighting:))]
        fn toggle_highlighting(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_HIGHLIGHTING);
            });
        }

        #[unsafe(method(ideToggleTerminalUnderlineErrors:))]
        fn toggle_underline_errors(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_UNDERLINE_ERRORS);
            });
        }

        #[unsafe(method(ideToggleTerminalBlocks:))]
        fn toggle_blocks(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_BLOCKS);
            });
        }

        #[unsafe(method(ideToggleTerminalCopyOnSelect:))]
        fn toggle_copy_on_select(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_COPY_ON_SELECT);
            });
        }

        #[unsafe(method(ideToggleTerminalPasteProtection:))]
        fn toggle_paste_protection(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_PASTE_PROTECTION);
            });
        }

        #[unsafe(method(ideToggleTerminalLigatures:))]
        fn toggle_ligatures(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_LIGATURES);
            });
        }

        #[unsafe(method(ideToggleTerminalCursorBlink:))]
        fn toggle_cursor_blink(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                store(sender, &keys::TERMINAL_CURSOR_BLINK);
            });
        }

        #[unsafe(method(ideTerminalFontChanged:))]
        fn font_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let family = self.choice(sender, |choices, n| choices.families.get(n).cloned());
                self.keep(&keys::TERMINAL_FONT, family);
            });
        }

        #[unsafe(method(ideTerminalLineHeightChanged:))]
        fn line_height_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let height = sender.and_then(|sender| sender.downcast_ref::<NSStepper>()).map(|stepper| {
                    // The stepper adds tenths up, which leaves digits far behind the point.
                    (stepper.doubleValue() * 10.0).round() / 10.0
                });
                self.keep(&keys::TERMINAL_LINE_HEIGHT, height);
            });
        }

        #[unsafe(method(ideTerminalCursorChanged:))]
        fn cursor_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let style = self.choice(sender, |_, n| Some(model::cursors().get(n)?.0));
                self.keep(&keys::TERMINAL_CURSOR, style);
            });
        }

        #[unsafe(method(ideTerminalHistoryChanged:))]
        fn history_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let lines = self.choice(sender, |choices, n| choices.lengths.get(n).copied());
                self.keep(&keys::TERMINAL_SCROLLBACK, lines);
            });
        }

        #[unsafe(method(ideTerminalMetaChanged:))]
        fn meta_changed(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let side = self.choice(sender, |_, n| Some(MetaKeys(model::metas().get(n)?.0)));
                self.keep(&keys::OPTION_AS_META, side);
            });
        }
    }
);

pub(super) struct Switch {
    /// The heading of the section the switch opens; `None` where it goes on in the section above.
    pub(super) group: Option<&'static str>,
    pub(super) title: &'static str,
    pub(super) key: Key<bool>,
    pub(super) action: Sel,
}

fn switch(group: Option<&'static str>, title: &'static str, key: Key<bool>, action: Sel) -> Switch {
    Switch {
        group,
        title,
        key,
        action,
    }
}

/// The switches of the font and the cursor, which stand below their menus.
pub(super) fn switches_beside_menus() -> [Switch; 2] {
    [
        switch(
            None,
            t("Ligaturen"),
            keys::TERMINAL_LIGATURES,
            sel!(ideToggleTerminalLigatures:),
        ),
        switch(
            None,
            t("Blinken"),
            keys::TERMINAL_CURSOR_BLINK,
            sel!(ideToggleTerminalCursorBlink:),
        ),
    ]
}

/// The tab's switches in their order: the input field, the blocks and the pasteboard.
pub(super) fn switches() -> [Switch; 9] {
    [
        switch(
            Some(t("Neue Terminals:")),
            t("Mit Eingabefeld"),
            keys::TERMINAL_INPUT_FIELD,
            sel!(ideToggleTerminalInputField:),
        ),
        switch(
            None,
            t("Vim-Tasten im Eingabefeld"),
            keys::TERMINAL_INPUT_VIM,
            sel!(ideToggleTerminalInputVim:),
        ),
        switch(
            None,
            t("Vorschläge beim Tippen"),
            keys::TERMINAL_SUGGESTIONS,
            sel!(ideToggleTerminalSuggestions:),
        ),
        switch(
            None,
            t("Vorschlagsliste beim Tippen öffnen"),
            keys::TERMINAL_MENU_AS_YOU_TYPE,
            sel!(ideToggleTerminalMenuAsYouType:),
        ),
        switch(
            None,
            t("Befehle einfärben"),
            keys::TERMINAL_HIGHLIGHTING,
            sel!(ideToggleTerminalHighlighting:),
        ),
        switch(
            None,
            t("Unbekannte Befehle unterstreichen"),
            keys::TERMINAL_UNDERLINE_ERRORS,
            sel!(ideToggleTerminalUnderlineErrors:),
        ),
        switch(
            Some(t("Shell:")),
            t("Befehle als Blöcke markieren"),
            keys::TERMINAL_BLOCKS,
            sel!(ideToggleTerminalBlocks:),
        ),
        switch(
            Some(t("Zwischenablage:")),
            t("Auswahl sofort kopieren"),
            keys::TERMINAL_COPY_ON_SELECT,
            sel!(ideToggleTerminalCopyOnSelect:),
        ),
        switch(
            None,
            t("Mehrzeiliges Einsetzen vorher zeigen"),
            keys::TERMINAL_PASTE_PROTECTION,
            sel!(ideToggleTerminalPasteProtection:),
        ),
    ]
}

/// Stores the state of the switch `sender` as `key`; a switch whose state could not be stored goes back to it.
fn store(sender: Option<&AnyObject>, key: &Key<bool>) {
    let on = form::is_on(sender);
    if ide_ui_common::unsaved::kept("settings", Settings::load_user().set(key, &on)) {
        return;
    }
    if let Some(switch) = sender.and_then(|sender| sender.downcast_ref::<NSSwitch>()) {
        form::set_on(switch, Settings::load_user().get(key));
    }
}

fn place<T: PartialEq, U>(choices: &[(T, U)], wanted: &T) -> usize {
    choices.iter().position(|(choice, _)| choice == wanted).unwrap_or(0)
}

fn line_height(height: f64) -> String {
    model::line_height_text(height, &NSLocale::currentLocale().decimalSeparator().to_string())
}

/// The history's lengths `lengths` as its menu shows them.
fn lengths_shown(lengths: &[usize]) -> Vec<String> {
    let separator = NSLocale::currentLocale().groupingSeparator().to_string();
    lengths.iter().map(|lines| model::grouped(*lines, &separator)).collect()
}

impl TerminalSettings {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<TerminalSettings> {
        let this = Self::alloc(mtm).set_ivars(TerminalIvars {
            shown: RefCell::new(Vec::new()),
            choices: RefCell::new(None),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The tab, a section per group of controls, each showing its setting.
    pub(crate) fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let settings = Settings::load_user();
        let choices = self.choices(&settings);
        let mut shown = Vec::new();
        let mut row = |switch: Switch| {
            let control = form::switch(mtm, self, switch.action, settings.get(&switch.key));
            let row = Row::new(mtm, switch.title, &control);
            shown.push((control, switch.key));
            row
        };
        let [ligatures, blink] = switches_beside_menus();
        let height = form::line(mtm, &[&choices.height_text, &choices.height]);
        let height = Row::group(mtm, t("Zeilenhöhe:"), &height, &choices.height_text);
        if let Some(caption) = height.caption() {
            set_title_element(&choices.height, caption);
        }
        let mut sections = Sections::default();
        sections.add(mtm, Some(t("Schrift")), Row::new(mtm, t("Familie:"), &choices.font));
        sections.add(mtm, None, height);
        sections.add(mtm, None, row(ligatures));
        sections.add(mtm, Some(t("Cursor")), Row::new(mtm, t("Form:"), &choices.cursor));
        sections.add(mtm, None, row(blink));
        sections.add(
            mtm,
            Some(t("Tastatur:")),
            Row::new(mtm, t("⌥ als Meta:"), &choices.meta),
        );
        for (n, switch) in switches().into_iter().enumerate() {
            sections.add(mtm, switch.group, row(switch));
            if n == 0 {
                sections.add(mtm, None, Row::new(mtm, t("Verlauf in Zeilen:"), &choices.history));
            }
        }
        *self.ivars().shown.borrow_mut() = shown;
        *self.ivars().choices.borrow_mut() = Some(choices);
        form::page(mtm, &form::stack(mtm, &sections.views(mtm)))
    }

    fn choices(&self, settings: &Settings) -> Choices {
        let mtm = self.mtm();
        let family = settings.get(&keys::TERMINAL_FONT);
        let families = model::families(ide_ui_common::fonts::monospaced_families(mtm), &family);
        let at = families.iter().position(|offered| *offered == family).unwrap_or(0);
        let font = form::popup(mtm, (self, sel!(ideTerminalFontChanged:)), &families, at);
        let height = NSStepper::new(mtm);
        height.setMinValue(LINE_HEIGHTS.0);
        height.setMaxValue(LINE_HEIGHTS.1);
        height.setIncrement(0.1);
        let shown = keys::line_height_in_range(settings.get(&keys::TERMINAL_LINE_HEIGHT));
        height.setDoubleValue(shown);
        set_action(&height, self, sel!(ideTerminalLineHeightChanged:));
        let cursors = model::cursors();
        let metas = model::metas();
        let lines = settings.get(&keys::TERMINAL_SCROLLBACK);
        let lengths = model::histories(lines);
        Choices {
            font,
            families,
            height,
            height_text: label(mtm, &line_height(shown)),
            cursor: form::popup(
                mtm,
                (self, sel!(ideTerminalCursorChanged:)),
                cursors.map(|(_, title)| title),
                place(&cursors, &settings.get(&keys::TERMINAL_CURSOR)),
            ),
            history: form::popup(
                mtm,
                (self, sel!(ideTerminalHistoryChanged:)),
                lengths_shown(&lengths),
                lengths.iter().position(|offered| *offered == lines).unwrap_or(0),
            ),
            lengths,
            meta: form::popup(
                mtm,
                (self, sel!(ideTerminalMetaChanged:)),
                metas.map(|(_, title)| title),
                place(&metas, &settings.get(&keys::OPTION_AS_META).0),
            ),
        }
    }

    /// What `pick` makes of the item the menu `sender` has chosen.
    fn choice<T>(&self, sender: Option<&AnyObject>, pick: impl Fn(&Choices, usize) -> Option<T>) -> Option<T> {
        let chosen = form::chosen(sender)?;
        pick(self.ivars().choices.borrow().as_ref()?, chosen)
    }

    /// Stores `value` as `key` and shows what the settings hold then.
    fn keep<T: Serialize + DeserializeOwned>(&self, key: &Key<T>, value: Option<T>) {
        if let Some(value) = value {
            ide_ui_common::unsaved::kept("settings", Settings::load_user().set(key, &value));
        }
        self.reload();
    }

    /// Shows the settings as they are now, which the sync or a paste warning's "do not ask again" may have changed.
    pub(crate) fn reload(&self) {
        let settings = Settings::load_user();
        for (switch, key) in self.ivars().shown.borrow().iter() {
            form::set_on(switch, settings.get(key));
        }
        let mut choices = self.ivars().choices.borrow_mut();
        let Some(choices) = choices.as_mut() else { return };
        let family = settings.get(&keys::TERMINAL_FONT);
        if !choices.families.contains(&family) {
            choices.families = model::families(std::mem::take(&mut choices.families), &family);
            fill(&choices.font, &choices.families);
        }
        if let Some(at) = choices.families.iter().position(|offered| *offered == family) {
            form::choose(&choices.font, at);
        }
        let height = keys::line_height_in_range(settings.get(&keys::TERMINAL_LINE_HEIGHT));
        choices.height.setDoubleValue(height);
        choices.height_text.setStringValue(&ns(&line_height(height)));
        let cursor = settings.get(&keys::TERMINAL_CURSOR);
        form::choose(&choices.cursor, place(&model::cursors(), &cursor));
        let lines = settings.get(&keys::TERMINAL_SCROLLBACK);
        let lengths = model::histories(lines);
        if lengths != choices.lengths {
            fill(&choices.history, &lengths_shown(&lengths));
            choices.lengths = lengths;
        }
        if let Some(at) = choices.lengths.iter().position(|offered| *offered == lines) {
            form::choose(&choices.history, at);
        }
        let meta = settings.get(&keys::OPTION_AS_META).0;
        form::choose(&choices.meta, place(&model::metas(), &meta));
    }
}

fn fill(menu: &NSPopUpButton, titles: &[String]) {
    menu.removeAllItems();
    for title in titles {
        menu.addItemWithTitle(&ns(title));
    }
}
