//! Replacing the matches of a search. An open document takes the replacement through its editor as one undo step per
//! file (E24), a tab restored from the last run but not shown yet loads its editor for it; a closed file is read,
//! changed and written through the document model as saving writes it, keeping its encoding, byte order mark and line
//! endings, on a thread of its own.
//!
//! Which files are open is found off the main thread, the paths of all open documents and replaced files resolved at
//! once (E328); the replacement applies once the open documents still show what they showed then, else their paths
//! are resolved again, and replacements apply in the order they were asked for (E322).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_core::explain::Explain;
use ide_document::{Document, Edit, EditError, ReadOnly, SaveError, Store};
use ide_project::open_files::OpenFiles;
use ide_project::{Replacement, SearchError, SearchOptions, replacements};
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{TabId, WindowId};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker};

use super::model::{Due, Only};
use super::panel::SearchPanel;
use crate::editor::EditorTextView;
use crate::util::main_soon;
use crate::window::AppContext;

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
    Busy,
    Search(SearchError),
    Open(io::Error),
    Edit(EditError),
    Save(SaveError),
}

impl Explain for Failure {
    fn explain(&self) -> String {
        match self {
            Failure::ReadOnly => ReadOnly::Protected.explain(),
            Failure::Busy => busy().to_string(),
            Failure::Search(error) => error.explain(),
            Failure::Open(error) => error.explain(),
            Failure::Edit(error) => error.explain(),
            Failure::Save(error) => error.explain(),
        }
    }
}

fn busy() -> &'static str {
    splat_i18n::t("Die App ist gerade ausgelastet. Versuch es gleich noch einmal.")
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
            let result = std::mem::take(&mut *self.result.borrow_mut());
            done(result);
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
    fn take(mut self, view: Option<&EditorTextView>) {
        self.used = true;
        let How {
            options, with, only, ..
        } = &*self.how;
        let result = view.map_or(Err(Failure::Busy), |view| in_editor(view, options, with, only));
        self.gather.count(&self.path, result);
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if !self.used {
            in_closed(vec![self.path.clone()], &self.how, &self.gather);
        }
        self.gather.release();
    }
}

/// Replaces in `closed`, the files no editor shows, on a thread of its own and counts them into `gather` then.
fn in_closed(closed: Vec<PathBuf>, how: &How, gather: &Rc<Gather>) {
    if closed.is_empty() {
        return;
    }
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let (options, with, only, store) = (
        how.options.clone(),
        how.with.clone(),
        how.only.clone(),
        how.store.clone(),
    );
    gather.wait();
    let waiting = MainThreadBound::new(Rc::clone(gather), mtm);
    let then = move |result: Done| {
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let waiting = waiting.get(mtm);
                waiting.result.borrow_mut().merge(result);
                waiting.release();
            }
        });
    };
    ide_core::thread::detach_answering(
        "ide-replace",
        then,
        move |then| {
            ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
            let mut result = Done::default();
            for path in &closed {
                let replaced = ide_core::lane::contained(|| in_file(path, &options, &with, &only, store.clone()));
                result.count(path, replaced.unwrap_or(Err(Failure::Busy)));
            }
            then(result);
        },
        |then, error| {
            crate::diag::report("replacing in closed files", error);
            then(Done {
                problems: vec![busy().into()],
                ..Done::default()
            });
        },
    );
}

/// What shows a file the replacement changes: an editor, or a restored tab whose editor loads once it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Holder {
    Editor(EditorSerial),
    Restored(WindowId, TabId),
}

/// Where the files of a replacement are, found off the main thread: the open documents' paths resolved, and what shows
/// each file, by its place among the files.
pub(super) struct Resolved {
    open: OpenFiles<Holder>,
    holders: Vec<Option<Holder>>,
}

/// A replacement asked for: in which files, how, and who hears what it did.
pub(super) struct Job {
    files: Vec<PathBuf>,
    how: How,
    done: Report,
}

/// The editors and restored tabs of `cx` with the paths of their files, editors first, as the main thread reads them
/// without touching the file system.
fn shown(cx: &AppContext) -> Vec<(Holder, PathBuf)> {
    let editors = cx
        .editors()
        .live()
        .into_iter()
        .filter_map(|view| Some((Holder::Editor(view.serial()), view.document().path()?.to_path_buf())));
    let restored = cx.windows().all().into_iter().flat_map(|window| {
        let id = window.id();
        window
            .restoring()
            .pending_editors()
            .into_iter()
            .map(move |(tab, path)| (Holder::Restored(id, tab), path))
    });
    editors.chain(restored).collect()
}

/// Replaces in `files` as `how` says, in the editors of `cx` where one shows a file or a restored tab waits to show
/// one, after the replacements `panel` asked for before; `done` runs on the main thread once every file is done.
pub(super) fn replace(
    cx: &AppContext,
    panel: &SearchPanel,
    files: Vec<PathBuf>,
    how: How,
    done: impl FnOnce(Done) + 'static,
) {
    let job = Job {
        files: files.clone(),
        how,
        done: Box::new(done),
    };
    let ticket = panel.ivars().replacing.borrow_mut().ask(job);
    resolve(cx, panel.ivars().id, ticket, files);
}

/// Finds off the main thread where `files`, those of the replacement `ticket` of the panel `panel`, are open.
fn resolve(cx: &AppContext, panel: u64, ticket: u64, files: Vec<PathBuf>) {
    let shown = shown(cx);
    let (back, refused) = (cx.back(), cx.back());
    let queued = ide_core::lane::READS.ask(
        move || {
            let open = OpenFiles::resolve(shown);
            let holders = files.iter().map(|file| open.find_resolved(file)).collect();
            Resolved { open, holders }
        },
        move |resolved| {
            main_soon(move || {
                back.with(|cx| resolved_for(cx, panel, ticket, resolved));
            });
        },
    );
    if queued.is_err() {
        main_soon(move || {
            refused.with(|cx| resolved_for(cx, panel, ticket, None));
        });
    }
}

/// The paths of the replacement `ticket` of the panel `panel` were resolved, `None` when that failed: the
/// replacements whose turn it is now apply. Those of a panel that closed meanwhile went with it.
fn resolved_for(cx: &AppContext, panel: u64, ticket: u64, resolved: Option<Resolved>) {
    let Some(panel) = super::panel(cx.search_panels(), panel) else {
        return;
    };
    panel.ivars().replacing.borrow_mut().resolved(ticket, resolved);
    next(cx, &panel);
}

fn next(cx: &AppContext, panel: &SearchPanel) {
    let due = panel.ivars().replacing.borrow_mut().next_due();
    let Some(Due {
        ticket,
        mut job,
        resolved,
    }) = due
    else {
        return;
    };
    let id = panel.ivars().id;
    if resolved
        .as_ref()
        .is_some_and(|resolved| !resolved.open.holds(&shown(cx)))
    {
        let files = job.files.clone();
        panel.ivars().replacing.borrow_mut().again(ticket, job);
        return resolve(cx, id, ticket, files);
    }
    let back = cx.back();
    let done = job.done;
    job.done = Box::new(move |result| {
        main_soon(move || {
            back.with(|cx| {
                if let Some(panel) = super::panel(cx.search_panels(), id) {
                    let finished = panel.ivars().replacing.borrow_mut().finish(ticket);
                    if finished {
                        next(cx, &panel);
                    }
                }
            });
        });
        done(result);
    });
    match resolved {
        Some(resolved) => run(cx, job, &resolved),
        None => (job.done)(Done {
            problems: vec![busy().into()],
            ..Done::default()
        }),
    }
}

/// Replaces as `job` says, in the editors and restored tabs `resolved` found, which still show the same files.
fn run(cx: &AppContext, job: Job, resolved: &Resolved) {
    let Job { files, how, done } = job;
    let gather = Rc::new(Gather {
        result: RefCell::new(Done::default()),
        waiting: Cell::new(1),
        done: RefCell::new(Some(done)),
    });
    let how = Rc::new(how);
    let mut closed = Vec::new();
    let editors: HashMap<EditorSerial, Retained<EditorTextView>> = cx
        .editors()
        .live()
        .into_iter()
        .map(|view| (view.serial(), view))
        .collect();
    for (path, holder) in files.into_iter().zip(&resolved.holders) {
        let view = match holder {
            Some(Holder::Editor(serial)) => editors.get(serial),
            _ => None,
        };
        let restored = match holder {
            Some(Holder::Restored(window, tab)) => cx.windows().get(window.get()).map(|window| (window, *tab)),
            _ => None,
        };
        if let Some(view) = view {
            gather.count(&path, in_editor(view, &how.options, &how.with, &how.only));
        } else if let Some((window, tab)) = restored {
            gather.wait();
            let waiting = Waiting {
                path: path.clone(),
                how: Rc::clone(&how),
                gather: Rc::clone(&gather),
                used: false,
            };
            window.restoring().load_editor_now(tab, move |view| waiting.take(view));
        } else {
            closed.push(path);
        }
    }
    in_closed(closed, &how, &gather);
    gather.release();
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
    fn a_closed_file_keeps_its_byte_order_mark_and_line_endings() {
        let scratch = Scratch::new("replace-crlf");
        let path = file(&scratch, "\u{FEFF}a needle\r\nsecond line\r\n");
        let count = in_file(&path, &SearchOptions::new("needle"), "pin", &Only::All, None).unwrap();
        assert_eq!(count, 1);
        assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBFa pin\r\nsecond line\r\n");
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
