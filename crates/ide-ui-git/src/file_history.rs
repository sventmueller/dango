//! "Verlauf der Datei" (E567): opens the tab with the commits that changed a file, across renames, reads them page by
//! page on the git lane, shows the diff of the chosen one, and runs what a commit's menu offers. It runs git only where
//! the user trusts the workspace (E22), in a remote one on its server (E212).

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};

use block2::RcBlock;
use ide_git::{Commit, CommitId, FileCommit, FileHistory, Policy};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{Bool, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{NSAccessibility, NSAccessibilityCustomAction, NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSArray, NSDateFormatter, NSIndexSet};
use splat_i18n::{t, tf};

use super::access;
use super::commit_actions;
use super::diff_tab::DiffTab;
use super::diff_tab::model::file_name;
use super::history_tab::model::{Basis, Choice, Found, State, key};
use super::history_tab::view::{self, Ui};
use super::history_tab::{HistoryIvars, HistoryTab, Panel, rows};
use super::model::{Phase, RowKey};
use super::panel::{GitPanel, PanelHandle};
use super::row_actions::has_history;
use super::text::{Problem, ago, problem};
use super::work::{At, Source};
use ide_ui_common::reading::{Ended, Ticket};
use ide_ui_common::registry::Handle;
use ide_ui_common::source::TableSource;
use ide_ui_common::util::{context_menu, guarded, item, ns, separator, set_target};
use ide_ui_common::workspace_host::Tabs;

/// The file whose history a tab shows, and where it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    /// Where git looks for the repository: its root, or the file itself where nothing knows it.
    from: PathBuf,
    file: PathBuf,
    /// The folders of which one has to hold the file once links are resolved; none where git named the file.
    trusted: Vec<PathBuf>,
    /// The commit the history begins at, one the current branch lacks.
    start: Option<CommitId>,
    /// The commit chosen at first instead of the newest.
    chosen: Option<CommitId>,
}

impl Asked {
    /// The history of `file`, an absolute path in one of the folders `trusted`, in the current branch of the repository
    /// it lies in.
    fn of(file: &Path, trusted: Vec<PathBuf>) -> Asked {
        Asked {
            from: file.to_path_buf(),
            file: file.to_path_buf(),
            trusted,
            start: None,
            chosen: None,
        }
    }

    /// The history of `file` in the current branch of the repository at `root`.
    fn within(root: &Path, file: &Path) -> Asked {
        Asked {
            from: root.to_path_buf(),
            ..Asked::of(&root.join(file), Vec::new())
        }
    }
}

/// What the row of `key` in the Git panel asks for, if it is of a file with a history.
fn asked(panel: &GitPanel, key: &RowKey) -> Option<Asked> {
    let repo = panel.repo()?;
    let state = panel.read();
    match key {
        RowKey::File(_, path) => Some(Asked::within(repo.root(), path)),
        RowKey::CommitFile(hash, path) => Some(Asked {
            start: (!state.model.in_head(hash)).then(|| hash.clone()),
            chosen: Some(hash.clone()),
            ..Asked::within(repo.root(), path)
        }),
        RowKey::StashFile(_, path) => Some(Asked::within(repo.root(), path)),
        RowKey::WorktreeFile(tree, path) => Some(Asked::within(tree, path)),
        _ => None,
    }
}

/// Whether `panel` can show the history of files of its workspace: where the user trusts it and git reads a repository
/// there.
pub(crate) fn offered(panel: &GitPanel) -> bool {
    let known = matches!(panel.read().phase, Phase::Ready | Phase::Loading);
    known && panel.policy() == Policy::Trusted
}

/// The history of `file`, an absolute path, if `panel` can show it: git runs under the workspace's trust, which says
/// nothing of a file opened from elsewhere. Where the links on the way to it lead shows only once it is read.
pub(crate) fn of_file(panel: &GitPanel, file: &Path) -> Option<Asked> {
    let project = panel.controller().and_then(|workspace| workspace.project_root());
    let state = panel.read();
    let trees = state.model.worktrees.iter().map(|row| row.tree.path.as_path());
    let trusted: Vec<PathBuf> = [
        Some(panel.root()),
        project.as_deref(),
        state.repo.as_ref().map(|repo| repo.root()),
    ]
    .into_iter()
    .flatten()
    .chain(trees)
    .map(Path::to_path_buf)
    .collect();
    let inside = trusted.iter().any(|folder| file.starts_with(folder));
    (offered(panel) && inside).then(|| Asked::of(file, trusted))
}

/// The history the menu bar's command shows: of the selected row while the panel's list has the keyboard, else of the
/// document in front, or of the row where there is none.
pub(crate) fn in_front(panel: &GitPanel) -> Option<Asked> {
    let row = || {
        let keys = panel.selected_keys();
        let [key] = keys.as_slice() else { return None };
        (offered(panel) && has_history(&panel.read().model, key)).then(|| asked(panel, key))?
    };
    let document = || of_file(panel, &super::host::host().front_file(panel.controller()?.id())?);
    if panel.ui().is_some_and(|ui| has_keyboard(&ui.outline)) {
        row().or_else(document)
    } else {
        document().or_else(row)
    }
}

fn has_keyboard(view: &NSView) -> bool {
    let first = view.window().and_then(|window| window.firstResponder());
    first.is_some_and(|first| std::ptr::eq(Retained::as_ptr(&first).cast::<NSView>(), view))
}

pub(crate) fn show_of(panel: &GitPanel, key: &RowKey) {
    if let Some(asked) = asked(panel, key) {
        show(panel, asked);
    }
}

/// Shows the history `asked` for in its tab, opening one if there is none; an open one tries again what failed.
pub(crate) fn show(panel: &GitPanel, asked: Asked) {
    let (Some(workspace), Some(app)) = (panel.controller(), panel.app()) else {
        return;
    };
    if !offered(panel) {
        return;
    }
    let key = key(&asked.file, asked.start.as_ref());
    if workspace.tab_with_key(&key).is_some() {
        workspace.select_tab(&key);
        let shows = |tab: &HistoryTab| {
            let ivars = tab.ivars();
            ivars.controller == workspace && ivars.file == asked.file && ivars.start == asked.start
        };
        if let Some(tab) = app.shared.history_tabs.live().into_iter().find(|tab| shows(tab)) {
            let choose = |hash| tab.ivars().state.borrow_mut().versions.choose(hash);
            if asked.chosen.is_some_and(choose) {
                tab.show_chosen();
            } else {
                tab.reload();
            }
        }
        return;
    }
    let title = tf("{} (Verlauf)", &[&file_name(&asked.file)]);
    let tab = HistoryTab::new(panel, &app, asked);
    tab.reload();
    let _ = workspace.add_tab(crate::host::style().diff_tab, Some(key), &title, tab.into_super());
}

/// Has the tabs of the workspace whose base path is `window_root` read their histories again, which list the same
/// commits until HEAD moves.
pub(crate) fn refresh_for(app: &crate::State, window_root: &Path) {
    for tab in app.shared.history_tabs.live() {
        if tab.ivars().window_root == window_root {
            tab.reload();
        }
    }
}

impl Panel for PanelHandle {
    fn diff(&self, root: &Path, path: &Path) -> Option<Retained<DiffTab>> {
        let panel = self.get()?;
        let app = panel.app()?;
        Some(super::diff::of_versions(
            &app,
            &panel.ivars().controller,
            panel.root(),
            root,
            path,
        ))
    }

    fn can(&self, root: &Path, action: Sel, version: &FileCommit) -> bool {
        self.get().is_some_and(|panel| {
            panel.repo().is_some_and(|repo| repo.root() == root)
                && commit_actions::can(&panel.read(), action, &version.commit, version.in_head)
        })
    }

    fn run(&self, action: Sel, commit: &Commit) {
        self.with(|panel| commit_actions::run(panel, action, commit));
    }
}

impl HistoryTab {
    fn new(panel: &GitPanel, app: &crate::State, asked: Asked) -> Retained<HistoryTab> {
        let mtm = panel.mtm();
        let mut state = State::default();
        if let Some(hash) = asked.chosen {
            state.versions.choose(hash);
        }
        let tabs = &app.shared.history_tabs;
        let ivars = HistoryIvars {
            handle: Handle::new(tabs, tabs.next_id(), mtm),
            controller: panel.ivars().controller,
            panel: Box::new(panel.handle()),
            window_root: panel.root().to_path_buf(),
            repository: panel.repository(),
            from: asked.from,
            file: asked.file,
            trusted: asked.trusted,
            start: asked.start,
            state: RefCell::new(state),
            ui: OnceCell::new(),
            diff: OnceCell::new(),
            dates: OnceCell::new(),
        };
        let frame = ide_ui_common::style::START_FRAME;
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let tab: Retained<HistoryTab> =
            unsafe { msg_send![super(HistoryTab::alloc(mtm).set_ivars(ivars)), initWithFrame: frame] };
        let ui = Ui::new(mtm, &tab, &file_name(&tab.ivars().file));
        TableSource::attach(&ui.table, &*tab, rows());
        context_menu(mtm, &ui.table, &*tab);
        let _ = tab.ivars().ui.set(ui);
        tabs.insert(tab.ivars().handle.id(), Weak::from(&*tab));
        tab
    }

    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    pub(crate) fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("the tab builds its views in `new`")
    }

    /// How git may treat the repository, as the workspace's trust says now, and where it runs.
    fn at(&self) -> At {
        let ivars = self.ivars();
        access::at(access::policy_of(&ivars.controller, &ivars.from), &ivars.from)
    }

    /// Reads the history again, or once more after the read that runs.
    pub(crate) fn reload(&self) {
        let ivars = self.ivars();
        let at = self.at();
        if at.policy != Policy::Trusted {
            return self.ui().show_notice(Some(t("Arbeitsbereich nicht vertraut")));
        }
        let begun = ivars.state.borrow_mut().begin_read(at.source(&ivars.from));
        let Some((ticket, known)) = begun else { return };
        let (from, file, start) = (ivars.from.clone(), ivars.file.clone(), ivars.start.clone());
        let trusted = ivars.trusted.clone();
        let handle = ivars.handle.clone();
        let (limit, sought) = {
            let versions = &ivars.state.borrow().versions;
            (versions.limit(), versions.sought().cloned())
        };
        let queued = access::local(
            &ivars.repository,
            move || read(&at, (&from, &trusted), &file, start.as_ref(), (limit, sought), known),
            move |result| handle.with(|tab| tab.loaded(&ticket, result)),
        );
        if !queued {
            ivars.state.borrow_mut().read_not_queued();
            self.say_failure(t("Git ist gerade ausgelastet. Versuch es gleich noch einmal."));
        }
    }

    fn loaded(&self, ticket: &Ticket<Source>, result: Option<Result<Found, Problem>>) {
        let now = self.at().source(&self.ivars().from);
        let ended = self.ivars().state.borrow_mut().end_read(ticket, now);
        let again = match ended {
            Ended::Current { again } => again,
            Ended::Stale if self.ivars().state.borrow().is_reading() => return,
            Ended::Stale => return self.reload(),
        };
        let (found, failure) = match result {
            Some(Ok(found)) => (Some(found), None),
            Some(Err(problem)) => (None, Some(problem.message)),
            None => (None, Some(t("Git ist unerwartet abgebrochen.").to_string())),
        };
        let changed = self.ivars().state.borrow_mut().take(found);
        if changed {
            self.ui().table.reloadData();
        }
        self.show_chosen();
        if let Some(failure) = failure {
            self.say_failure(&failure);
        }
        if again {
            self.reload();
        }
    }

    /// Says why git gave no history, above the diff while there is one, else in place of the list.
    fn say_failure(&self, message: &str) {
        match self.ivars().diff.get() {
            Some(diff) if self.ivars().state.borrow().versions.rows() > 0 => diff.ui().show_message(Some(message)),
            _ => self.ui().show_notice(Some(message)),
        }
    }

    /// Selects the chosen commit in the list and shows its diff, or says that there is no commit.
    fn show_chosen(&self) {
        let (chosen, row) = {
            let state = self.ivars().state.borrow();
            if state.root().is_none() {
                return;
            }
            (state.versions.chosen().cloned(), state.versions.chosen_row())
        };
        let ui = self.ui();
        let (Some(chosen), Some(row)) = (chosen, row) else {
            let name = file_name(&self.ivars().file);
            return ui.show_notice(Some(&tf("Kein Commit hat „{}“ geändert.", &[&name])));
        };
        ui.show_notice(None);
        let awaits_page = self.ivars().state.borrow().versions.awaits_page();
        if !awaits_page && ui.table.selectedRow() != row.cast_signed() {
            ui.table
                .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
            ui.table.scrollRowToVisible(row.cast_signed());
        }
        if let Some(diff) = self.diff() {
            diff.show_version(&chosen);
        }
    }

    /// The diff beside the list, built once the file's repository is known.
    fn diff(&self) -> Option<&DiffTab> {
        let ivars = self.ivars();
        if ivars.diff.get().is_none() {
            let state = ivars.state.borrow();
            let built = ivars.panel.diff(state.root()?, state.path())?;
            self.ui().hold_diff(&built);
            let _ = ivars.diff.set(built);
        }
        ivars.diff.get().map(|diff| &**diff)
    }

    /// The user chose another row: its commit's diff shows, or the next page is read.
    pub(crate) fn selection_changed(&self) {
        let Ok(row) = usize::try_from(self.ui().table.selectedRow()) else {
            return;
        };
        let choice = self.ivars().state.borrow_mut().versions.pick(row);
        match choice {
            Choice::Commit => self.show_chosen(),
            Choice::More => self.reload(),
            Choice::Nothing => {}
        }
    }

    pub(crate) fn cell(&self, row: usize) -> Retained<NSView> {
        let mtm = self.mtm();
        let state = self.ivars().state.borrow();
        let Some(version) = state.versions.commit(row) else {
            return view::more_cell(mtm).into_super();
        };
        let age = ago(super::history::now() - version.commit.author_time);
        let cell = view::commit_cell(mtm, version, &age);
        cell.setToolTip(Some(&ns(&super::history::told(&version.commit, self.dates()))));
        let handle = &self.ivars().handle;
        let actions: Vec<Retained<NSAccessibilityCustomAction>> =
            commit_actions::fitting(&version.commit, version.in_head)
                .into_iter()
                .filter_map(|(title, action)| Some(custom_action(handle, title, action?, version.commit.hash.clone())))
                .collect();
        cell.setAccessibilityCustomActions(Some(&NSArray::from_retained_slice(&actions)));
        cell.into_super()
    }

    fn dates(&self) -> &NSDateFormatter {
        self.ivars().dates.get_or_init(super::parts::dates)
    }

    /// The context menu of the clicked commit.
    pub(crate) fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        menu.setAutoenablesItems(false);
        let Ok(row) = usize::try_from(self.ui().table.clickedRow()) else {
            return;
        };
        let Some(version) = self.ivars().state.borrow().versions.commit(row).cloned() else {
            return;
        };
        let mtm = self.mtm();
        for (index, (title, action)) in commit_actions::entries().into_iter().enumerate() {
            let Some(action) = action else {
                menu.addItem(&separator(mtm));
                continue;
            };
            let entry = item(mtm, title, Some(sel!(ideGitHistoryCommit:)), "");
            entry.setTag(index.cast_signed());
            // SAFETY: The object is a string, as `run_item` reads it back.
            unsafe { entry.setRepresentedObject(Some(&ns(version.commit.hash.as_str()))) };
            set_target(&entry, self);
            entry.setEnabled(self.can(action, &version));
            menu.addItem(&entry);
        }
    }

    /// Runs the entry `item` of the context menu on the commit it was made for.
    pub(crate) fn run_item(&self, item: &NSMenuItem) {
        let entry = usize::try_from(item.tag())
            .ok()
            .and_then(|index| commit_actions::entries().into_iter().nth(index));
        let hash = item
            .representedObject()
            .and_then(|object| object.downcast::<objc2_foundation::NSString>().ok())
            .and_then(|hash| CommitId::parse(&hash.to_string()));
        if let (Some((_, Some(action))), Some(hash)) = (entry, hash) {
            self.run(action, &hash);
        }
    }

    /// Whether `action` can run now on `version`: one that changes the repository only where the workspace's Git panel
    /// shows it, as the panel runs it and says how it ended.
    fn can(&self, action: Sel, version: &FileCommit) -> bool {
        if !commit_actions::changes(action) {
            return true;
        }
        let state = self.ivars().state.borrow();
        let root = state.root();
        root.is_some_and(|root| self.ivars().panel.can(root, action, version))
    }

    pub(crate) fn run(&self, action: Sel, hash: &CommitId) {
        let (version, root) = {
            let state = self.ivars().state.borrow();
            let found = state.versions.find(hash).cloned();
            (found, state.root().map(Path::to_path_buf))
        };
        let (Some(version), Some(root)) = (version, root) else {
            return;
        };
        let workspace = self.ivars().controller;
        if !self.can(action, &version) || commit_actions::copy(Some(workspace), &root, action, &version.commit) {
            return;
        }
        crate::host::host().show_panel(workspace.id());
        self.ivars().panel.run(action, &version.commit);
    }
}

/// The entry `title` of the menu of the commit `hash` in `tab` as an action for VoiceOver, which reaches no context
/// menu.
fn custom_action(
    tab: &Handle<Weak<HistoryTab>>,
    title: &str,
    action: Sel,
    hash: CommitId,
) -> Retained<NSAccessibilityCustomAction> {
    let tab = tab.clone();
    let handler = RcBlock::new(move || -> Bool {
        guarded((), || tab.with(|tab| tab.run(action, &hash)));
        Bool::YES
    });
    NSAccessibilityCustomAction::initWithName_handler(NSAccessibilityCustomAction::alloc(), &ns(title), Some(&handler))
}

/// How many times more commits a read asks for while it misses the one it looks for: git starts at the top each time.
const DEEPER: usize = 4;

/// The place of `file` with the links on the way to it resolved, if it lies in one of the folders `trusted`. The file
/// itself keeps its name, as a link git tracks has a history of its own.
fn resolved(file: &Path, trusted: &[PathBuf]) -> ide_git::Result<PathBuf> {
    ide_core::main_guard::blocking("the real path of a file with a history");
    let place = file.parent().and_then(|folder| folder.canonicalize().ok());
    let (Some(folder), Some(name)) = (place, file.file_name()) else {
        return Err(ide_git::Error::NotARepository {
            path: file.to_path_buf(),
        });
    };
    let mut roots = trusted.iter().filter_map(|root| root.canonicalize().ok());
    if roots.any(|root| folder.starts_with(root)) {
        Ok(folder.join(name))
    } else {
        Err(ide_git::Error::OutsideFolder {
            path: file.to_path_buf(),
        })
    }
}

/// The commits that changed `file`, read as `at` says in the repository `from` lies in: up to the given limit, or as
/// many more as reach the commit looked for. With folders `trusted`, a file whose place is in none of them is refused.
/// `known` is what the list on view was read from, which it still shows while HEAD stays there.
fn read(
    at: &At,
    (from, trusted): (&Path, &[PathBuf]),
    file: &Path,
    start: Option<&CommitId>,
    (limit, sought): (usize, Option<CommitId>),
    known: Option<Basis>,
) -> Result<Found, Problem> {
    let read = || -> ide_git::Result<Found> {
        // The paths of a remote workspace name its copy; git resolves links on the server, and a repository outside the
        // workspace there is refused as it is found.
        let place = if trusted.is_empty() || at.place.is_remote() {
            None
        } else {
            Some(resolved(file, trusted)?)
        };
        let (from, file) = place.as_deref().map_or((from, file), |place| (place, place));
        let repo = at.discover(from)?;
        let renamed = match start {
            Some(_) => None,
            None => repo.uncommitted_rename(file)?,
        };
        let mut basis = Basis {
            head: repo.head()?,
            limit,
            former: renamed.as_ref().and_then(|file| file.from.clone()),
        };
        if sought.is_none() && known.as_ref() == Some(&basis) {
            return Ok(Found::Same);
        }
        let misses = |history: &FileHistory| {
            history.more && (sought.as_ref()).is_some_and(|hash| history.commits.iter().all(|c| c.commit.hash != *hash))
        };
        let known_as = basis.former.clone().unwrap_or_else(|| file.to_path_buf());
        let mut history = repo.file_history(&known_as, limit, start)?;
        while misses(&history) {
            basis.limit = basis.limit.saturating_mul(DEEPER);
            history = repo.file_history(&known_as, basis.limit, start)?;
        }
        if let Some(renamed) = renamed {
            history.path = renamed.path;
        }
        Ok(Found::History {
            root: repo.root().to_path_buf(),
            basis,
            history,
            sought,
        })
    };
    read().map_err(|error| problem(&error))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use ide_git::Error;

    use super::*;

    #[test]
    fn a_link_out_of_the_trusted_folders_is_refused_and_a_linked_file_keeps_its_name() {
        let scratch = ide_core::testing::scratch("git-history-links").canonicalize().unwrap();
        let (project, elsewhere) = (scratch.join("project"), scratch.join("elsewhere"));
        for folder in [project.join("src"), elsewhere.clone()] {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("a.rs"), "a").unwrap();
        }
        symlink(&elsewhere, project.join("out")).unwrap();
        symlink("src", project.join("in")).unwrap();
        symlink(elsewhere.join("a.rs"), project.join("tracked.rs")).unwrap();
        symlink(&project, scratch.join("way")).unwrap();
        let place = |path: &str, trusted: &str| resolved(&scratch.join(path), &[scratch.join(trusted)]);
        for trusted in ["project", "way"] {
            let of = |file: &str| place(&format!("{trusted}/{file}"), trusted);
            assert_eq!(of("src/a.rs").unwrap(), project.join("src/a.rs"));
            assert_eq!(of("in/a.rs").unwrap(), project.join("src/a.rs"));
            assert_eq!(of("tracked.rs").unwrap(), project.join("tracked.rs"));
            assert_eq!(of("src/deleted.rs").unwrap(), project.join("src/deleted.rs"));
            assert!(matches!(of("out/a.rs"), Err(Error::OutsideFolder { .. })));
            assert!(matches!(of("gone/a.rs"), Err(Error::NotARepository { .. })));
        }
        assert!(place("elsewhere/a.rs", "project").is_err());
        assert!(place("project/src/a.rs", "gone").is_err());
    }
}
