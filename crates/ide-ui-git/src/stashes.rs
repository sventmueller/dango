//! The stash in the Git panel: a row per entry with its files below it and their diffs in a tab; applying an
//! entry, applying and removing it, deleting it after a question; parking changes from the menu beside "Commit". Every
//! stash action first offers to save open documents with unsaved changes, since git sees only the files on disk.
//! An apply that meets conflicts shows as "Stash-Konflikt" until the user finishes or abandons it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ide_git::{Applied, CommitId, Stash, StashOptions};
use objc2::rc::{Retained, Weak};
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSLayoutConstraintOrientation, NSLineBreakMode, NSStackView, NSTableCellView,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSArray;
use splat_i18n::{t, tf};

use super::hover::HoverCell;
use super::model::RowKey;
use super::model::Task;
use super::panel::{GitPanel, with_panel};
use super::rows::{custom_actions, file_text, letter_label};
use super::text::Problem;
use super::{sheets, work};
use ide_ui_common::ui_size::{self, font_like, scaled, system};
use ide_ui_common::util::{activate, center_y, label, ns, symbol_at, symbol_button};

const ACTION_POINTS: f64 = 12.0;

/// The menu of a stash entry or of a file below one.
pub(crate) fn menu(keys: &[RowKey]) -> Vec<(&'static str, Option<Sel>)> {
    match keys {
        [RowKey::Stash(_)] => vec![
            (t("Anwenden"), Some(sel!(ideGitApplyStash:))),
            (t("Anwenden und entfernen"), Some(sel!(ideGitPopStash:))),
            ("", None),
            (t("Löschen …"), Some(sel!(ideGitDropStash:))),
        ],
        [RowKey::StashFile(..)] => vec![(t("Diff zeigen"), Some(sel!(ideGitDiff:)))],
        _ => vec![],
    }
}

/// The buttons a stash row shows on hover: symbol, title, action.
fn actions() -> [(&'static str, &'static str, Sel); 3] {
    [
        ("trash", t("Löschen …"), sel!(ideGitDropStash:)),
        ("arrow.down.doc", t("Anwenden"), sel!(ideGitApplyStash:)),
        ("arrow.down.to.line", t("Anwenden und entfernen"), sel!(ideGitPopStash:)),
    ]
}

/// The entry's own words, without the branch git puts before them, and the branch.
pub(crate) fn title_of(stash: &Stash) -> (String, Option<String>) {
    let message = stash.message.as_str();
    let rest = message.strip_prefix("WIP on ").or_else(|| message.strip_prefix("On "));
    match rest.and_then(|rest| rest.split_once(": ")) {
        Some((branch, words)) if !words.is_empty() => (words.to_string(), Some(branch.to_string())),
        _ => (message.to_string(), None),
    }
}

/// `stash@{n}`, as git names an entry.
fn name_of(stash: &Stash) -> String {
    format!("stash@{{{}}}", stash.index)
}

/// The row of the stash entry `hash`: its words, its age and, on hover, what it offers.
pub(crate) fn entry_cell(panel: &GitPanel, mtm: MainThreadMarker, hash: &CommitId) -> Option<Retained<NSView>> {
    let state = panel.read();
    let stash = state.model.stash(hash)?.clone();
    drop(state);
    let (words, _) = title_of(&stash);
    let age = super::text::ago(now() - stash.time);
    let cell = HoverCell::new(mtm);
    let icon = objc2_app_kit::NSImageView::new(mtm);
    icon.setImage(symbol_at("archivebox", "", scaled(ui_size::DEFAULT)).as_deref());
    icon.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    ide_ui_common::util::hide_from_voiceover(&icon);
    let title = label(mtm, &words);
    title.setFont(Some(&system(ide_ui_common::style::BODY)));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    title.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let when = label(mtm, &age);
    when.setFont(Some(&font_like(&ide_ui_common::style::small_system())));
    when.setTextColor(Some(&NSColor::secondaryLabelColor()));
    when.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    let text = NSStackView::new(mtm);
    text.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    text.setSpacing(scaled(ide_ui_common::style::space::SNUG));
    text.addArrangedSubview(&icon);
    text.addArrangedSubview(&title);
    for view in [&*text as &NSView, &when] {
        cell.addSubview(view);
        center_y(view, &cell);
    }
    activate([
        text.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        when.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor()),
    ]);
    let weak = Weak::from(panel);
    let build = move || Some(entry_buttons(&*weak.load()?, mtm).into_super());
    cell.set_actions(build, &text, &when, scaled(4.0), scaled(6.0));
    let described = tf("Stash {}: {}, {}", &[&name_of(&stash), &words, &age]);
    cell.setAccessibilityLabel(Some(&ns(&described)));
    let key = RowKey::Stash(stash.hash.clone());
    let custom = custom_actions(panel.id(), &key, &menu(std::slice::from_ref(&key)));
    cell.setAccessibilityCustomActions(Some(&NSArray::from_retained_slice(&custom)));
    let (weak, theirs) = (Weak::from(panel), stash.hash.clone());
    cell.set_tip(move || {
        let panel = weak.load()?;
        let state = panel.read();
        let files = state.stash_changes.get(&theirs).map(Vec::len);
        let stash = state.model.stash(&theirs)?;
        Some(details(stash, title_of(stash).1.as_deref(), files))
    });
    let id = panel.id();
    cell.on_rest(move || with_panel(id, |panel| panel.stashes().read_changes(panel, &stash.hash)));
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&title)) };
    Some(cell.into_super().into_super())
}

/// The buttons a stash row shows on hover.
fn entry_buttons(panel: &GitPanel, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let buttons = NSStackView::new(mtm);
    buttons.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    buttons.setSpacing(scaled(ide_ui_common::style::space::XXS));
    for (name, description, action) in actions() {
        let points = scaled(ACTION_POINTS);
        let button: Retained<NSButton> = symbol_button(mtm, name, description, points, Some(panel), action);
        button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        buttons.addArrangedSubview(&button);
    }
    buttons
}

/// The row of a file the stash entry `hash` changed.
pub(crate) fn file_cell(
    panel: &GitPanel,
    mtm: MainThreadMarker,
    hash: &CommitId,
    path: &Path,
) -> Option<Retained<NSView>> {
    let change = panel
        .read()
        .stash_changes
        .get(hash)?
        .iter()
        .find(|f| f.path == path)?
        .change;
    let mark = super::rows::change_mark(change);
    let cell = NSTableCellView::new(mtm);
    let (text, name) = file_text(mtm, path, mark == super::model::Mark::Deleted);
    let letter = letter_label(mtm, mark);
    for view in [&*text as &NSView, &letter] {
        cell.addSubview(view);
        center_y(view, &cell);
    }
    activate([
        text.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        letter.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor()),
        text.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&letter.leadingAnchor(), -scaled(4.0)),
    ]);
    let described = tf("{}, {}", &[&path.display().to_string(), mark.word()]);
    cell.setToolTip(Some(&ns(&described)));
    cell.setAccessibilityLabel(Some(&ns(&described)));
    let key = RowKey::StashFile(hash.clone(), path.to_path_buf());
    let custom = custom_actions(panel.id(), &key, &menu(std::slice::from_ref(&key)));
    cell.setAccessibilityCustomActions(Some(&NSArray::from_retained_slice(&custom)));
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&name)) };
    Some(cell.into_super())
}

/// The panel's stash: what its entries changed, read once one opens or the pointer rests on it; parking changes, and
/// applying, removing and deleting entries, each after saving the open documents; finishing or abandoning an apply
/// that met conflicts.
#[derive(Default)]
pub(crate) struct Stashes {
    /// The stash entries whose changes are being read.
    reading: RefCell<HashSet<CommitId>>,
}

impl Stashes {
    /// Reads what the stash entry `hash` changed, once; an open row then lists the files.
    pub(crate) fn read_changes(&self, panel: &GitPanel, hash: &CommitId) {
        if panel.read().stash_changes.contains_key(hash) || !self.reading.borrow_mut().insert(hash.clone()) {
            return;
        }
        let Some(repo) = panel.repo() else {
            self.reading.borrow_mut().remove(hash);
            return;
        };
        let (id, theirs, mine) = (panel.id(), hash.clone(), hash.clone());
        let queued = work::local(
            move || repo.stash_changes(&theirs),
            move |result| with_panel(id, |panel| panel.stashes().changes_read(panel, &mine, result)),
        );
        if !queued {
            self.reading.borrow_mut().remove(hash);
        }
    }

    fn changes_read(
        &self,
        panel: &GitPanel,
        hash: &CommitId,
        result: Option<ide_git::Result<Vec<ide_git::ChangedFile>>>,
    ) {
        self.reading.borrow_mut().remove(hash);
        let files = match result {
            Some(Ok(files)) => files,
            Some(Err(error)) => return panel.report(&error),
            None => return,
        };
        if !panel.state().note_stash_changes(hash, files) {
            return;
        }
        let item = panel.item_for(&RowKey::Stash(hash.clone()));
        let Some(ui) = panel.ui() else { return };
        let outline = &ui.outline;
        // SAFETY: The item is one the data source hands to this view, kept alive by the panel.
        let row = unsafe { outline.rowForItem(Some(&item)) };
        if row < 0 {
            return;
        }
        // SAFETY: The item comes from the panel's item cache, which the outline view already knows and the panel keeps alive.
        unsafe { outline.reloadItem_reloadChildren(Some(&item), true) };
        if panel.read().open_stashes.contains(hash) {
            // SAFETY: The same cached item, which the reload just above kept in the view.
            unsafe { outline.expandItem(Some(&item)) };
        }
    }

    /// Shows what the stash entry `hash` changed in `file` in a diff tab.
    pub(crate) fn show_diff(&self, panel: &GitPanel, hash: &CommitId, file: &Path, preview: bool) {
        let (Some(controller), Some(repo), Some(shared)) = (panel.controller(), panel.repo(), panel.shared()) else {
            return;
        };
        let name = panel.read().model.stash(hash).map(name_of).unwrap_or_default();
        super::diff::show_stash(&shared, &controller, repo.root(), hash, &name, file, preview);
    }

    /// Whether `keys` name a stash entry the menus can act on.
    pub(crate) fn has_entry(&self, panel: &GitPanel, keys: &[RowKey]) -> bool {
        entry_of(panel, keys).is_some()
    }

    /// "Stash …": asks for the message and whether untracked files go too, then parks the changes.
    pub(crate) fn ask(&self, panel: &GitPanel) {
        before_stash(panel, |panel| {
            let Some(window) = panel.controller().and_then(|c| c.window()) else {
                return;
            };
            let id = panel.id();
            sheets::stash_options(&window, move |message, untracked| {
                with_panel(id, |panel| {
                    stash_now(
                        panel,
                        StashOptions {
                            message,
                            untracked,
                            staged_only: false,
                        },
                    );
                });
            });
        });
    }

    /// "Nur Vorgemerktes stashen": parks what is staged and leaves the rest.
    pub(crate) fn stash_staged(&self, panel: &GitPanel) {
        if panel.read().model.staged.is_empty() {
            panel.set_problem(Some(Problem::plain(t("Nichts vorgemerkt."))));
            return;
        }
        before_stash(panel, |panel| {
            stash_now(
                panel,
                StashOptions {
                    staged_only: true,
                    ..StashOptions::default()
                },
            );
        });
    }

    /// Applies the stash entry among `keys`, keeping or removing it as `how` says.
    pub(crate) fn apply(&self, panel: &GitPanel, keys: &[RowKey], how: ide_git::Unstash) {
        let Some(stash) = entry_of(panel, keys) else { return };
        before_stash(panel, move |panel| {
            let Some(repo) = panel.repo() else { return };
            if !panel.begin(Task::Stash, None) {
                return;
            }
            let id = panel.id();
            work::long(
                move || repo.apply_stash(&stash, how),
                move |result| with_panel(id, |panel| applied(panel, result)),
            );
        });
    }

    /// Asks, then deletes the stash entry among `keys` for good.
    pub(crate) fn delete(&self, panel: &GitPanel, keys: &[RowKey]) {
        let (Some(stash), Some(window)) = (entry_of(panel, keys), panel.controller().and_then(|c| c.window())) else {
            return;
        };
        let (words, _) = title_of(&stash);
        let id = panel.id();
        sheets::confirm_delete(
            &window,
            &tf("Stash „{}“ löschen?", &[&words]),
            t("Seine Änderungen gehen verloren. Das lässt sich nicht widerrufen."),
            t("Löschen"),
            move || {
                with_panel(id, |panel| {
                    before_stash(panel, move |panel| {
                        run_stash(panel, move |repo| repo.destructive().drop_stash(&stash));
                    });
                });
            },
        );
    }

    /// "Fertig": the conflicts of the stash apply count as resolved.
    pub(crate) fn finish_conflict(&self, panel: &GitPanel) {
        before_stash(panel, |panel| run_stash(panel, ide_git::Repository::finish_stash_apply));
    }

    /// Asks, then puts back the state from before the stash apply that met conflicts.
    pub(crate) fn abort_conflict(&self, panel: &GitPanel) {
        let Some(window) = panel.controller().and_then(|c| c.window()) else {
            return;
        };
        let id = panel.id();
        sheets::confirm_delete(
            &window,
            t("Anwenden des Stashs abbrechen?"),
            t(
                "Git stellt den Stand von vor dem Anwenden wieder her; deine bisherigen Konfliktlösungen gehen verloren. Der Stash bleibt erhalten.",
            ),
            t("Anwenden abbrechen"),
            move || {
                with_panel(id, |panel| {
                    before_stash(panel, |panel| {
                        run_stash(panel, |repo| repo.destructive().abort_stash_apply())
                    });
                });
            },
        );
    }
}

/// The stash entries among `keys`, or the one a file among them belongs to.
fn entry_of(panel: &GitPanel, keys: &[RowKey]) -> Option<Stash> {
    let state = panel.read();
    keys.iter().find_map(|key| match key {
        RowKey::Stash(hash) | RowKey::StashFile(hash, _) => state.model.stash(hash).cloned(),
        _ => None,
    })
}

/// Offers to save the open documents below the repository with unsaved changes, then runs `then`; nothing runs when
/// the user cancels or a document could not be saved.
fn before_stash(panel: &GitPanel, then: impl FnOnce(&GitPanel) + 'static) {
    let Some(root) = panel.repo().map(|r| r.root().to_path_buf()) else {
        return;
    };
    let unsaved = crate::host::host().unsaved_below(&root);
    if unsaved.is_empty() {
        return then(panel);
    }
    let Some(window) = panel.controller().and_then(|c| c.window()) else {
        return;
    };
    let id = panel.id();
    let names: Vec<String> = unsaved.iter().map(|p| shown(&root, p)).collect();
    sheets::save_first(&window, &names, move || {
        crate::host::host().save_below(
            &root,
            Box::new(move |saved| {
                with_panel(id, |panel| {
                    if saved {
                        then(panel);
                    } else {
                        panel.set_problem(Some(Problem::plain(t(
                            "Nicht alle Dokumente ließen sich sichern; der Stash wartet.",
                        ))));
                    }
                });
            }),
        );
    });
}

fn stash_now(panel: &GitPanel, options: StashOptions) {
    let Some(repo) = panel.repo() else { return };
    if !panel.begin(Task::Stash, None) {
        return;
    }
    let id = panel.id();
    work::long(
        move || repo.stash(&options),
        move |result| {
            with_panel(id, |panel| {
                panel.end();
                editors_follow(panel);
                match result {
                    Some(Ok(true)) => {}
                    Some(Ok(false)) => panel.set_problem(Some(Problem::plain(t("Keine Änderungen zum Stashen.")))),
                    Some(Err(error)) => panel.report(&error),
                    None => panel.set_problem(Some(Problem::plain(t("Git ist unerwartet abgebrochen.")))),
                }
                panel.start_refresh();
            });
        },
    );
}

fn applied(panel: &GitPanel, result: Option<ide_git::Result<Applied>>) {
    panel.end();
    editors_follow(panel);
    match result {
        Some(Ok(Applied::Clean)) => panel.set_problem(None),
        Some(Ok(Applied::Conflicts(_))) => {}
        Some(Err(error)) => panel.report(&error),
        None => panel.set_problem(Some(Problem::plain(t("Git ist unerwartet abgebrochen.")))),
    }
    panel.start_refresh();
}

/// Lets the open editors below the repository take what a stash action changed on disk.
fn editors_follow(panel: &GitPanel) {
    if let Some(repo) = panel.repo() {
        crate::host::host().check_disk_below(repo.root());
    }
}

fn run_stash(panel: &GitPanel, operation: impl FnOnce(&ide_git::Repository) -> ide_git::Result<()> + Send + 'static) {
    let Some(repo) = panel.repo() else { return };
    if !panel.begin(Task::Stash, None) {
        return;
    }
    let id = panel.id();
    work::long(
        move || operation(&repo),
        move |result| {
            with_panel(id, |panel| {
                panel.end();
                editors_follow(panel);
                panel.local_done(result);
            });
        },
    );
}

/// What hovering over an entry tells: its words, branch, place, date and, once read, how many files it changed.
fn details(stash: &Stash, branch: Option<&str>, files: Option<usize>) -> String {
    let (words, _) = title_of(stash);
    let mut text = words;
    text.push_str("\n\n");
    if let Some(branch) = branch {
        text.push_str(&tf("Auf {}", &[branch]));
        text.push_str(" · ");
    }
    text.push_str(&name_of(stash));
    text.push_str(" · ");
    text.push_str(&super::text::ago(now() - stash.time));
    if let Some(files) = files {
        text.push('\n');
        text.push_str(&match files {
            1 => t("1 Datei geändert").to_string(),
            n => tf("{} Dateien geändert", &[&n.to_string()]),
        });
    }
    text
}

/// `path` relative to `root`, as the user knows it.
fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map_or_else(|_| path.to_path_buf(), PathBuf::from)
        .display()
        .to_string()
}

/// Seconds since 1970.
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stash(message: &str) -> Stash {
        Stash {
            index: 2,
            hash: CommitId::parse(&"a".repeat(40)).unwrap(),
            message: message.into(),
            time: 0,
        }
    }

    #[test]
    fn an_entry_shows_its_own_words_and_keeps_its_branch_apart() {
        assert_eq!(
            title_of(&stash("On main: half a feature")),
            ("half a feature".to_string(), Some("main".to_string()))
        );
        assert_eq!(
            title_of(&stash("WIP on feature/x: abc1234 Subject: with colon")),
            ("abc1234 Subject: with colon".to_string(), Some("feature/x".to_string()))
        );
        assert_eq!(title_of(&stash("odd")), ("odd".to_string(), None));
        assert_eq!(name_of(&stash("x")), "stash@{2}");
    }
}
