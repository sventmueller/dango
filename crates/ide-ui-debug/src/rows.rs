//! The rows of the panel and the inspector, what selecting, opening and Return do with them, and their context menus.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuItem, NSOutlineView, NSView,
};
use objc2_foundation::NSNotification;
use splat_i18n::t;

use super::lists::{List, RowKey, row_key};
use super::model::rows::Key;
use super::model::variables::{Path, Row};
use super::panel::DebugPanel;
use super::ui;
use ide_ui_common::panel::KeyedTree;
use ide_ui_common::util::{ns, set_target};
use shown::{Shown, Switched, Tint, inspector_row, panel_row};
pub(crate) use shown::{look_words, phase_words, place};

mod shown;

fn color(tint: Tint) -> Retained<NSColor> {
    match tint {
        Tint::Accent => NSColor::controlAccentColor(),
        Tint::Green => NSColor::systemGreenColor(),
        Tint::Orange => NSColor::systemOrangeColor(),
        Tint::Secondary => NSColor::secondaryLabelColor(),
        Tint::Tertiary => NSColor::tertiaryLabelColor(),
    }
}

impl DebugPanel {
    pub(super) fn row_view(&self, view: &NSOutlineView, item: &AnyObject) -> Option<Retained<NSView>> {
        if !self.is_built() {
            return None;
        }
        let key = row_key(item)?;
        let list = self.list_of(view);
        let shown = match key {
            RowKey::Inspector(row) if list == List::Inspector => inspector_row(&self.read().variables, row)?,
            RowKey::Panel(key) if list == List::Panel => panel_row(&self.read(), key)?,
            _ => return None,
        };
        self.ivars().lists.cell(key, &shown, || self.build(&shown))
    }

    fn build(&self, shown: &Shown) -> Retained<NSView> {
        let mtm = self.mtm();
        match shown {
            Shown::Section(title) => ide_ui_common::panel::section_cell(mtm, title).into_super(),
            Shown::Note(text) => ui::note(mtm, text),
            Shown::TwoLines((symbol, tint), title, detail) => {
                ui::two_lines(mtm, (symbol, &color(*tint)), title, detail)
            }
            Shown::Line(symbol, title, detail) => {
                let symbol = symbol.map(|(name, tint)| (name, color(tint)));
                ui::row(
                    mtm,
                    symbol.as_ref().map(|(name, color)| (*name, &**color)),
                    title,
                    detail,
                )
            }
            Shown::Switch {
                title,
                on,
                index,
                action,
                unset,
            } => {
                let action = match action {
                    Switched::Filter => sel!(ideDebugFilter:),
                    Switched::Breakpoint => sel!(ideDebugBreakpointSwitch:),
                };
                let view = switch(self, title, *on, *index, action);
                if let Some(tip) = unset {
                    view.setToolTip(Some(&ns(tip)));
                    if let Some(button) = view.downcast_ref::<NSButton>() {
                        button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
                    }
                }
                view
            }
        }
    }

    /// The user chose a row of the panel: a thread or frame shows its place and its variables.
    pub(super) fn selection_changed_in(&self, notification: &NSNotification) {
        let Some(view) = notification.object().and_then(|o| o.downcast::<NSOutlineView>().ok()) else {
            return;
        };
        if !self.is_built() {
            return;
        }
        if !std::ptr::eq(&*view, &*self.ui().outline) || self.ivars().lists.tree().is_arranging() {
            return;
        }
        let effects = match KeyedTree::key_at(&view, view.selectedRow()) {
            Some(RowKey::Panel(Key::Frame(id, thread, index))) => self.model().select(id, thread, index),
            Some(RowKey::Panel(Key::Thread(id, thread))) => self.model().select(id, thread, 0),
            _ => return,
        };
        self.apply(effects);
    }

    /// The user opened or closed a row: sections remember it, the inspector's rows ask for their children.
    pub(super) fn note_expansion(&self, notification: &NSNotification, open: bool) {
        if self.ivars().lists.tree().is_arranging() || !self.is_built() {
            return;
        }
        let toggled = self.ivars().lists.tree().toggled(notification, open);
        let effects = match toggled.map(|toggled| toggled.key) {
            Some(RowKey::Panel(Key::Section(section))) => self.model().fold(section.name(), !open),
            Some(RowKey::Inspector(Row::Node(path))) if open => self.model().open(&path),
            _ => return,
        };
        self.apply(effects);
    }

    /// Return or a double click on row `row` of the panel's list.
    pub(super) fn activate_row(&self, row: isize) {
        let outline = self.ui().outline.clone();
        self.activate_in(&outline, row);
    }

    /// Return on row `row` of `view`: a frame shows its place, a breakpoint its line, other rows open or close.
    pub(crate) fn activate_in(&self, view: &NSOutlineView, row: isize) {
        let effects = match KeyedTree::key_at(view, row) {
            Some(RowKey::Panel(Key::Frame(id, thread, index))) => self.model().select(id, thread, index),
            Some(RowKey::Panel(Key::Breakpoint(path, line))) => vec![super::model::Effect::Reveal { path, line }],
            _ => return KeyedTree::<RowKey>::toggle(view, row),
        };
        self.apply(effects);
    }

    /// Delete on row `row` of `view`: removes a breakpoint or a watch expression; whether it did.
    pub(crate) fn delete_in(&self, view: &NSOutlineView, row: isize) -> bool {
        match KeyedTree::key_at(view, row) {
            Some(RowKey::Panel(Key::Breakpoint(path, line))) => self.toggle_breakpoint(&path, line),
            Some(RowKey::Inspector(Row::Node(Path::Watch(index, names)))) if names.is_empty() => {
                let effects = self.model().remove_watch(index);
                self.apply(effects);
            }
            _ => return false,
        }
        true
    }

    /// Fills the context menu of the row under the click: a breakpoint's condition, hit count, log message and
    /// removal, a watch expression's removal.
    pub(super) fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        let mtm = self.mtm();
        let ui = self.ui();
        for view in [&ui.outline, &ui.inspector.outline] {
            let Some(key) = KeyedTree::key_at(view, view.clickedRow()) else {
                continue;
            };
            if !menu_belongs_to(menu, view) {
                continue;
            }
            if let RowKey::Panel(Key::Breakpoint(path, line)) = &key {
                for entry in super::gutter::breakpoint_items(self, path, *line) {
                    menu.addItem(&entry);
                }
            }
            if let RowKey::Inspector(Row::Node(path)) = &key
                && self.read().edit_target(path).is_some()
            {
                let entry = ide_ui_common::util::item(mtm, t("Wert ändern …"), Some(sel!(ideDebugEditValue:)), "");
                set_target(&entry, self);
                menu.addItem(&entry);
            }
            if let RowKey::Inspector(Row::Node(Path::Watch(index, names))) = &key
                && names.is_empty()
            {
                let entry =
                    ide_ui_common::util::item(mtm, t("Ausdruck entfernen"), Some(sel!(ideDebugRemoveWatch:)), "");
                entry.setTag(isize::try_from(*index).unwrap_or(-1));
                set_target(&entry, self);
                menu.addItem(&entry);
            }
        }
    }
}

fn menu_belongs_to(menu: &NSMenu, view: &NSOutlineView) -> bool {
    view.menu().is_some_and(|own| std::ptr::eq(&*own, menu))
}

/// A checkbox titled `title` for an exception filter or a breakpoint, tagged with its place.
fn switch(panel: &DebugPanel, title: &str, on: bool, index: usize, action: objc2::runtime::Sel) -> Retained<NSView> {
    let mtm = panel.mtm();
    // SAFETY: A nil target sends the action along the responder chain; `set_action` aims it at the panel.
    let button = unsafe { NSButton::checkboxWithTitle_target_action(&ns(title), None, Some(action), mtm) };
    ide_ui_common::util::set_action(&button, panel, action);
    button.setTag(isize::try_from(index).unwrap_or(-1));
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    ide_ui_common::ui_size::follow_control_size(&button, objc2_app_kit::NSControlSize::Regular);
    ide_ui_common::ui_size::set_font(&button, &ide_ui_common::style::small_system());
    button.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
    button.into_super().into_super()
}

/// The place among its kind of the row a menu item or control acts on, from its tag.
pub(crate) fn tag_of(sender: Option<&AnyObject>) -> Option<usize> {
    let sender = sender?;
    let tag = if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
        item.tag()
    } else {
        sender.downcast_ref::<objc2_app_kit::NSControl>()?.tag()
    };
    usize::try_from(tag).ok()
}
