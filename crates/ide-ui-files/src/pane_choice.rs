//! Opening a file from the tree in a pane (E145): with Option beside the document in front, with Option and Shift in
//! the pane the user picks from a menu, beside it, below it, or in a window tab of its own.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSOutlineView};
use splat_i18n::{t, tf};

use crate::host::{Side, open_host, state_host};
use crate::view::{FileTreeSource, path_of};
use ide_project::files_panel::Kind;
use ide_ui_common::util::{item, separator, set_target};

impl FileTreeSource {
    /// Whether the click that is being handled on `row` opened its file in a pane, where the app has panes.
    pub(crate) fn opens_in_pane(&self, view: &NSOutlineView, row: isize) -> bool {
        match pane_click(self.mtm()).filter(|_| state_host().style().panes) {
            Some(choose) => self.row_alt_clicked(view, row, choose),
            None => false,
        }
    }

    /// A click with Option on the file in `row` opens it beside the document in front, or with `choose` offers where;
    /// whether the row is a file, which a folder's Option click leaves to opening its folders inside.
    pub(crate) fn row_alt_clicked(&self, view: &NSOutlineView, row: isize, choose: bool) -> bool {
        let Some(path) = (row >= 0)
            .then(|| view.itemAtRow(row))
            .flatten()
            .and_then(|item| path_of(&item))
        else {
            return false;
        };
        if self.kind_of(&path) == Some(Kind::Folder) {
            return false;
        }
        let workspace = self.ivars().workspace;
        if !choose {
            open_host().open_beside(workspace, &path, Side::Right);
            return true;
        }
        if let Ok(row) = usize::try_from(row) {
            // Shift extends the selection before the click arrives; the pane menu is for this one file.
            view.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
        }
        self.ivars()
            .model
            .borrow_mut()
            .open_menu(Some(&path), Some(Kind::File), &[]);
        let menu = self.pane_menu(&open_host().pane_choices(workspace));
        let rect = view.rectOfRow(row);
        let point = objc2_foundation::NSPoint::new(rect.origin.x + 24.0, rect.origin.y + rect.size.height);
        menu.popUpMenuPositioningItem_atLocation_inView(None, point, Some(view));
        true
    }

    /// The menu of where a file opens: each pane of a split tab in front by its number and the document it shows,
    /// beside and below the document in front, and a window tab of its own while the tab is not split.
    pub(crate) fn pane_menu(&self, panes: &[(usize, Option<String>)]) -> Retained<NSMenu> {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        for line in pane_lines(panes) {
            let Some((title, action, tag)) = line else {
                menu.addItem(&separator(mtm));
                continue;
            };
            let entry = item(mtm, &title, Some(action), "");
            entry.setTag(tag);
            set_target(&entry, self);
            menu.addItem(&entry);
        }
        menu
    }

    /// Opens the file the menu opened on in the pane numbered `number`, or with 0 in a window tab of its own.
    pub(crate) fn open_in_chosen_pane(&self, number: isize) {
        let Some(path) = self.ivars().model.borrow().clicked().map(std::path::Path::to_path_buf) else {
            return;
        };
        open_host().open_in_pane(self.ivars().workspace, &path, chosen_pane(number));
    }
}

/// Whether the click that is being handled opens a file in a pane: beside the one in front with Option, or in a pane
/// the user chooses with Option and Shift (E145).
fn pane_click(mtm: MainThreadMarker) -> Option<bool> {
    let event = NSApplication::sharedApplication(mtm).currentEvent()?;
    pane_choice(event.modifierFlags())
}

/// Whether a click with `flags` held opens a file in a pane, and whether the user chooses which.
fn pane_choice(flags: NSEventModifierFlags) -> Option<bool> {
    use NSEventModifierFlags as Flags;
    let flags = flags & (Flags::Option | Flags::Shift | Flags::Command | Flags::Control);
    if flags == Flags::Option {
        Some(false)
    } else if flags == Flags::Option | Flags::Shift {
        Some(true)
    } else {
        None
    }
}

/// The lines of the pane menu for `panes`: title, action and tag of each item, `None` for a separator.
fn pane_lines(panes: &[(usize, Option<String>)]) -> Vec<Option<(String, Sel, isize)>> {
    let mut lines = Vec::new();
    if panes.len() > 1 {
        for (number, front) in panes {
            let name = front.clone().unwrap_or_else(|| t("Leerer Bereich").to_string());
            let title = tf("Im Bereich {}: {}", &[&number.to_string(), &name]);
            let tag = isize::try_from(*number).unwrap_or(0);
            lines.push(Some((title, sel!(ideOpenInPaneChosen:), tag)));
        }
        lines.push(None);
    }
    lines.push(Some((t("Daneben öffnen").to_string(), sel!(ideOpenBesideClicked:), 0)));
    lines.push(Some((t("Darunter öffnen").to_string(), sel!(ideOpenBelowClicked:), 0)));
    if panes.len() < 2 {
        lines.push(Some((
            t("In neuem Tab öffnen").to_string(),
            sel!(ideOpenInPaneChosen:),
            0,
        )));
    }
    lines
}

/// The pane a menu item's tag `number` names, `None` for a window tab of its own.
fn chosen_pane(number: isize) -> Option<usize> {
    usize::try_from(number).ok().filter(|number| *number > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beside_and_below() -> [Option<(String, Sel, isize)>; 2] {
        [
            Some(("Daneben öffnen".to_string(), sel!(ideOpenBesideClicked:), 0)),
            Some(("Darunter öffnen".to_string(), sel!(ideOpenBelowClicked:), 0)),
        ]
    }

    #[test]
    fn a_tab_that_is_not_split_offers_beside_below_and_a_window_tab_of_its_own() {
        for panes in [Vec::new(), vec![(1, Some("main.rs".to_string()))]] {
            let mut expected = beside_and_below().to_vec();
            expected.push(Some(("In neuem Tab öffnen".to_string(), sel!(ideOpenInPaneChosen:), 0)));
            assert_eq!(pane_lines(&panes), expected);
        }
    }

    #[test]
    fn a_split_tab_offers_each_pane_by_number_and_its_document_but_no_window_tab() {
        let panes = [(1, Some("main.rs".to_string())), (2, None)];
        let mut expected = vec![
            Some(("Im Bereich 1: main.rs".to_string(), sel!(ideOpenInPaneChosen:), 1)),
            Some((
                "Im Bereich 2: Leerer Bereich".to_string(),
                sel!(ideOpenInPaneChosen:),
                2,
            )),
            None,
        ];
        expected.extend(beside_and_below());
        assert_eq!(pane_lines(&panes), expected);
    }

    #[test]
    fn a_pane_number_too_large_for_a_tag_opens_a_window_tab_instead() {
        let panes = [(usize::MAX, None), (3, Some("a".to_string()))];
        let tags: Vec<isize> = pane_lines(&panes)
            .into_iter()
            .flatten()
            .map(|(_, _, tag)| tag)
            .collect();
        assert_eq!(tags, [0, 3, 0, 0]);
        assert_eq!(chosen_pane(tags[0]), None);
    }

    #[test]
    fn a_tag_names_a_pane_from_one_and_nothing_else() {
        assert_eq!(chosen_pane(1), Some(1));
        assert_eq!(chosen_pane(4), Some(4));
        assert_eq!(chosen_pane(0), None);
        assert_eq!(chosen_pane(-1), None);
        assert_eq!(chosen_pane(isize::MIN), None);
    }

    #[test]
    fn option_opens_beside_and_option_with_shift_lets_the_user_choose_the_pane() {
        assert_eq!(pane_choice(NSEventModifierFlags::Option), Some(false));
        assert_eq!(
            pane_choice(NSEventModifierFlags::Option | NSEventModifierFlags::Shift),
            Some(true)
        );
    }

    #[test]
    fn option_with_command_or_control_or_no_option_opens_no_pane() {
        for flags in [
            NSEventModifierFlags::empty(),
            NSEventModifierFlags::Shift,
            NSEventModifierFlags::Option | NSEventModifierFlags::Command,
            NSEventModifierFlags::Option | NSEventModifierFlags::Control,
            NSEventModifierFlags::Option | NSEventModifierFlags::Shift | NSEventModifierFlags::Command,
        ] {
            assert_eq!(pane_choice(flags), None, "{flags:?}");
        }
    }

    #[test]
    fn caps_lock_and_function_keys_do_not_change_what_a_pane_click_does() {
        assert_eq!(
            pane_choice(NSEventModifierFlags::Option | NSEventModifierFlags::CapsLock),
            Some(false)
        );
        assert_eq!(
            pane_choice(
                NSEventModifierFlags::Option
                    | NSEventModifierFlags::Shift
                    | NSEventModifierFlags::Function
                    | NSEventModifierFlags::NumericPad
            ),
            Some(true)
        );
    }
}
