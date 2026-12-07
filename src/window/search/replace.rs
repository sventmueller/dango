//! Replacing the matches of a search. An open document takes the replacement through its editor as one undo step per
//! file (E24), a tab restored from the last run but not shown yet loads its editor for it; a closed file is read,
//! changed and written through the document model as saving writes it, keeping its encoding, byte order mark and line
//! endings, on a thread of its own.

use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use dispatch2::MainThreadBound;
use objc2::MainThreadMarker;

use ide_core::explain::Explain;
use ide_document::{Document, Edit, EditError, ReadOnly, SaveError, Store};
use ide_project::{Replacement, SearchError, SearchOptions, replacements};
use objc2::rc::Retained;

use super::model::Only;
use crate::editor::EditorTextView;
use crate::util::main_soon;
use crate::window::documents;

/// What a replacement did.
#[derive(Debug, Default)]
pub(super) struct Done {
    pub(super) replaced: usize,
    pub(super) files: usize,
    pub(super) problems: Vec<String>,
}

impl Done {
    fn merge(&mut self, other: Done) {
        self.replaced += other.replaced;
        self.files += other.files;
        self.problems.extend(other.problems);
    }

    fn count(&mut self, path: &Path, result: Result<usize, Failure>) {
        match result {
            Ok(0) => {}
            Ok(n) => {
                self.replaced += n;
                self.files += 1;
            }
            Err(error) => self.problems.push(format!("{}: {}", path.display(), error.explain())),
        }
    }
}

/// Why a file kept its matches.
#[derive(Debug)]
enum Failure {
    /// Its editor does not let the user change it.
    ReadOnly,
    Search(SearchError),
    Open(io::Error),
    Edit(EditError),
    Save(SaveError),
}

impl Explain for Failure {
    fn explain(&self) -> String {
        match self {
            Failure::ReadOnly => ReadOnly::Protected.explain(),
            Failure::Search(error) => error.explain(),
            Failure::Open(error) => error.explain(),
            Failure::Edit(error) => error.explain(),
            Failure::Save(error) => error.explain(),
        }
    }
}

/// What a replacement replaces with what, and where the files it saves go.
pub(super) struct How {
    pub(super) options: SearchOptions,
    pub(super) with: String,
    pub(super) only: Only,
    /// The server of a remote workspace, which its closed files are saved to.
    pub(super) store: Option<Arc<dyn Store>>,
}

type Report = Box<dyn FnOnce(Done)>;

/// What a replacement still waits for before it says what it did, on the main thread.
struct Gather {
    result: RefCell<Done>,
    waiting: Cell<usize>,
    done: RefCell<Option<Report>>,
}

impl Gather {
    fn count(&self, path: &Path, result: Result<usize, Failure>) {
        self.result.borrow_mut().count(path, result);
    }

    fn wait(&self) {
        self.waiting.set(self.waiting.get() + 1);
    }

    fn release(&self) {
        let left = self.waiting.get().saturating_sub(1);
        self.waiting.set(left);
        if left == 0
            && let Some(done) = self.done.borrow_mut().take()
        {
            done(std::mem::take(&mut *self.result.borrow_mut()));
        }
    }
}

/// The file of a restored tab whose editor loads for the replacement; dropped unused, as when the file no longer
/// opens or the tab closed meanwhile, it replaces in the file itself.
struct Waiting {
    path: PathBuf,
    how: Rc<How>,
    gather: Rc<Gather>,
    used: bool,
}

impl Waiting {
    fn take(mut self, view: &EditorTextView) {
        self.used = true;
        let How {
            options, with, only, ..
        } = &*self.how;
        self.gather.count(&self.path, in_editor(view, options, with, only));
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if !self.used {
            let How {
                options,
                with,
                only,
                store,
            } = &*self.how;
            self.gather
                .count(&self.path, in_file(&self.path, options, with, only, store.clone()));
        }
        self.gather.release();
    }
}

/// Replaces in `closed`, the files no editor shows, on a thread of its own and counts them into `gather` then.
fn in_closed(closed: Vec<PathBuf>, how: &How, gather: &Rc<Gather>) {
    if closed.is_empty() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else { return };
    let (options, with, only, store) = (
        how.options.clone(),
        how.with.clone(),
        how.only.clone(),
        how.store.clone(),
    );
    gather.wait();
    let bound = MainThreadBound::new(Rc::clone(gather), mtm);
    let spawned = crate::util::spawn("ide-replace", move || {
        ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
        let mut result = Done::default();
        for path in &closed {
            result.count(path, in_file(path, &options, &with, &only, store.clone()));
        }
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let gather = bound.get(mtm);
                gather.result.borrow_mut().merge(result);
                gather.release();
            }
        });
    });
    if let Err(error) = spawned {
        crate::diag::report("replacing in closed files", error);
        gather.release();
    }
}

/// Replaces in `files` as `how` says, in the editors of `cx` where one shows a file or a restored tab waits to show
/// one; `done` runs on the main thread once every file is done.
pub(super) fn replace(
    cx: &crate::context::AppContext,
    files: Vec<PathBuf>,
    how: How,
    done: impl FnOnce(Done) + 'static,
) {
    let gather = Rc::new(Gather {
        result: RefCell::new(Done::default()),
        waiting: Cell::new(1),
        done: RefCell::new(Some(Box::new(done))),
    });
    let how = Rc::new(how);
    let mut closed = Vec::new();
    let editors = with_files(cx.editors().live());
    let windows = cx.windows().all();
    for path in files {
        if let Some(view) = editor_of(&editors, &path) {
            gather.count(&path, in_editor(view, &how.options, &how.with, &how.only));
        } else if let Some((window, id)) = windows
            .iter()
            .find_map(|window| documents::restored_waiting(window, &path).map(|id| (window, id)))
        {
            gather.wait();
            let waiting = Waiting {
                path: path.clone(),
                how: Rc::clone(&how),
                gather: Rc::clone(&gather),
                used: false,
            };
            documents::load_restored_now(window, id, move |view| waiting.take(view));
        } else {
            closed.push(path);
        }
    }
    in_closed(closed, &how, &gather);
    gather.release();
}

/// The editors of files among `editors`, each with the resolved path of its file, read once for all the files of a
/// replacement.
fn with_files(editors: Vec<Retained<EditorTextView>>) -> Vec<(PathBuf, Retained<EditorTextView>)> {
    editors
        .into_iter()
        .filter_map(|view| {
            let path = view
                .document()
                .path()
                .map(|p| p.canonicalize().unwrap_or_else(|_| p.to_path_buf()))?;
            Some((path, view))
        })
        .collect()
}

/// The editor among `editors` that shows the file at `path`, whose document all its editors share.
fn editor_of<'a>(editors: &'a [(PathBuf, Retained<EditorTextView>)], path: &Path) -> Option<&'a EditorTextView> {
    let wanted = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    editors
        .iter()
        .find(|(file, _)| *file == wanted)
        .map(|(_, view)| &**view)
}

fn chosen(found: Vec<Replacement>, only: &Only) -> Vec<Replacement> {
    match only {
        Only::All => found,
        Only::Line(line, columns) => found
            .into_iter()
            .filter(|r| r.line == *line && columns.contains(&r.columns))
            .collect(),
    }
}

/// Replaces in the text of an open document, as one undo step of its editor.
fn in_editor(view: &EditorTextView, options: &SearchOptions, with: &str, only: &Only) -> Result<usize, Failure> {
    if !view.isEditable() {
        return Err(Failure::ReadOnly);
    }
    let text = view.document().text().to_string();
    let found = chosen(replacements(&text, options, with).map_err(Failure::Search)?, only);
    let count = found.len();
    if count > 0 {
        ide_ui_lsp::apply_text_edits(view, found.into_iter().map(|r| (r.range_utf16, r.text)).collect());
    }
    Ok(count)
}

/// Replaces in a file no editor shows and saves it, through `store` where it has one.
fn in_file(
    path: &Path,
    options: &SearchOptions,
    with: &str,
    only: &Only,
    store: Option<Arc<dyn Store>>,
) -> Result<usize, Failure> {
    let mut document = Document::open(path).map_err(Failure::Open)?;
    let text = document.text().to_string();
    let found = chosen(replacements(&text, options, with).map_err(Failure::Search)?, only);
    if found.is_empty() {
        return Ok(0);
    }
    for replacement in found.iter().rev() {
        document
            .apply(Edit {
                range_utf16: replacement.range_utf16.clone(),
                text: replacement.text.clone(),
            })
            .map_err(Failure::Edit)?;
    }
    document.save_through(store).map_err(Failure::Save)?;
    Ok(found.len())
}

#[cfg(test)]
mod tests {
    use ide_core::testing::Scratch;

    use super::*;

    fn file(scratch: &Scratch, text: &str) -> PathBuf {
        let path = scratch.path().join("a.txt");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn a_closed_file_gets_every_match_replaced_and_saved() {
        let scratch = Scratch::new("replace-all");
        let path = file(&scratch, "cat\r\nCat cat\r\n");
        let count = in_file(&path, &SearchOptions::new("cat"), "dog", &Only::All, None).unwrap();
        assert_eq!(count, 3);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "dog\r\ndog dog\r\n");
    }

    #[test]
    fn replacing_one_line_leaves_the_other_matches() {
        let scratch = Scratch::new("replace-line");
        let path = file(&scratch, "cat\ncat cat\n");
        let match_columns = 4..7;
        let only = Only::Line(2, vec![match_columns]);
        assert_eq!(
            in_file(&path, &SearchOptions::new("cat"), "dog", &only, None).unwrap(),
            1
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "cat\ncat dog\n");
    }

    #[test]
    fn a_file_without_matches_is_not_written() {
        let scratch = Scratch::new("replace-none");
        let path = file(&scratch, "nothing\n");
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(
            in_file(&path, &SearchOptions::new("cat"), "dog", &Only::All, None).unwrap(),
            0
        );
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn the_tally_counts_files_that_changed_and_names_those_that_failed() {
        let mut done = Done::default();
        done.count(Path::new("/a"), Ok(2));
        done.count(Path::new("/b"), Ok(0));
        done.count(Path::new("/c"), Err(Failure::ReadOnly));
        assert_eq!((done.replaced, done.files), (2, 1));
        assert_eq!(done.problems, [format!("/c: {}", Failure::ReadOnly.explain())]);
    }

    #[test]
    fn a_missing_file_is_a_problem_not_a_panic() {
        let scratch = Scratch::new("replace-missing");
        let path = scratch.path().join("gone.txt");
        assert!(in_file(&path, &SearchOptions::new("cat"), "dog", &Only::All, None).is_err());
    }
}
