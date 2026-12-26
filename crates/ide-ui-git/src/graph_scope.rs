//! Which branches the graph shows: the current one with its upstream, or all, which a cherry-pick needs, as its commits
//! are missing in the current one (E569). The choice is kept for each folder.

use std::path::{Path, PathBuf};

use ide_core::settings::{State as Kept, StateKey};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSControlSize, NSLayoutConstraintOrientation, NSPopUpButton};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::model::{RowKey, Scope, Section};
use super::panel::GitPanel;
use ide_ui_common::unsaved;
use ide_ui_common::util::{item, ns, set_label, set_target};
use ide_ui_common::{style, ui_size};

/// The folders whose graph shows every branch.
const ALL_BRANCHES: StateKey<Vec<PathBuf>> = StateKey::new("graphAllBranches", Vec::new);

/// The choices with their actions, in the order the menus list them.
pub(crate) fn entries() -> [(&'static str, Sel, Scope); 2] {
    [
        (t("Aktueller Branch"), sel!(ideGitCurrentBranch:), Scope::Current),
        (t("Alle Branches"), sel!(ideGitAllBranches:), Scope::All),
    ]
}

/// Whether `action` is the choice `scope`, which its menu item marks; `None` for the action of something else.
pub(crate) fn is_chosen(action: Sel, scope: Scope) -> Option<bool> {
    let entry = entries().into_iter().find(|(_, theirs, _)| *theirs == action);
    entry.map(|(_, _, theirs)| theirs == scope)
}

/// What the graph of the folder `root` shows, as the user chose it last.
pub(crate) fn kept(root: &Path) -> Scope {
    if Kept::load_user().get(&ALL_BRANCHES).iter().any(|folder| folder == root) {
        Scope::All
    } else {
        Scope::Current
    }
}

/// The folders whose graph shows every branch once `root` shows `scope`.
fn with(mut folders: Vec<PathBuf>, root: &Path, scope: Scope) -> Vec<PathBuf> {
    folders.retain(|folder| folder != root);
    if scope == Scope::All {
        folders.push(root.to_path_buf());
    }
    folders
}

/// The pop-up button of the graph's header row, showing `scope`.
pub(crate) fn popup(panel: &GitPanel, mtm: MainThreadMarker, scope: Scope) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(120.0, 22.0)),
        false,
    );
    popup.setBordered(false);
    ui_size::follow_control_size(&popup, NSControlSize::Small);
    ui_size::set_font(&popup, &style::small_system());
    popup.setContentCompressionResistancePriority_forOrientation(90.0, NSLayoutConstraintOrientation::Horizontal);
    set_label(&popup, Some(t("Branches im Graphen")));
    popup.setToolTip(Some(&ns(t("Welche Branches der Graph zeigt"))));
    if let Some(menu) = popup.menu() {
        for (title, action, _) in entries() {
            let entry = item(mtm, title, Some(action), "");
            set_target(&entry, panel);
            menu.addItem(&entry);
        }
    }
    let chosen = entries().iter().position(|(_, _, theirs)| *theirs == scope);
    popup.selectItemAtIndex(chosen.unwrap_or(0).cast_signed());
    popup
}

impl GitPanel {
    /// Has the graph show `scope` from its start, keeps the choice for the panel's folder and reads the commits.
    pub(crate) fn show_branches(&self, scope: Scope) {
        if self.read().scope == scope {
            return;
        }
        let mut kept = Kept::load_user();
        let folders = with(kept.get(&ALL_BRANCHES), self.root(), scope);
        let written = unsaved::kept("choosing the branches of the graph", kept.set(&ALL_BRANCHES, &folders));
        if written {
            self.state().choose_scope(scope);
            self.start_refresh();
        }
        if let Some(ui) = self.ui() {
            self.list()
                .tree()
                .reload_row(&ui.outline, &RowKey::Section(Section::Commits));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_folder_keeps_its_own_choice() {
        let (a, b) = (Path::new("/r/a"), Path::new("/r/b"));
        let both = with(with(vec![], a, Scope::All), b, Scope::All);
        assert_eq!(both, [a, b]);
        assert_eq!(with(both.clone(), b, Scope::All), [a, b], "chosen twice, kept once");
        assert_eq!(with(both, a, Scope::Current), [b]);
    }

    #[test]
    fn exactly_the_choice_in_force_is_marked() {
        for scope in [Scope::Current, Scope::All] {
            let marked = entries()
                .into_iter()
                .filter(|(_, action, _)| is_chosen(*action, scope) == Some(true));
            assert_eq!(marked.map(|(_, _, theirs)| theirs).collect::<Vec<_>>(), [scope]);
        }
        assert_eq!(is_chosen(sel!(ideGitFetch:), Scope::All), None);
    }
}
