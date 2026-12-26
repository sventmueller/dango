//! The exports that run and what each holds, and how one ends; `pdf` and the crate's root carry them out.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSMutableAttributedString, NSSize};
use splat_preview::layout::Layout;
use splat_render::Viewer;
use splat_render::images::{ImageFile, ImageStore};
use splat_render::js::Key;

use crate::sheet::Sheet;
use ide_core::explain::Explained;
use ide_ui_common::back::Back;
use ide_ui_common::util::main_soon;

/// The format of an exported file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    Html,
    Word,
}

impl Kind {
    /// The extension of the files of this kind.
    ///
    /// ```
    /// use ide_ui_export::Kind;
    ///
    /// assert_eq!(Kind::Word.extension(), "docx");
    /// ```
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Pdf => "pdf",
            Kind::Html => "html",
            Kind::Word => "docx",
        }
    }
}

/// How an export ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Written,
    /// The user cancelled the export, in the save panel or its sheet.
    Cancelled,
    /// Why it failed, in words for the user.
    Failed(String),
}

/// Puts `data`, where it could be built, over the file at `path` or as a new one.
pub(crate) fn written(path: &Path, data: Result<Vec<u8>, Explained>) -> Outcome {
    let written =
        data.and_then(|data| ide_core::atomic_write::write_chosen(path, &data).map_err(|e| Explained::of(&e)));
    match written {
        Ok(()) => Outcome::Written,
        Err(Explained(reason)) => Outcome::Failed(reason),
    }
}

/// What an export makes a file of.
pub struct Source {
    /// The Markdown of the document.
    pub text: String,
    /// Where its relative links and pictures start.
    pub doc_dir: Option<PathBuf>,
    /// The name of the page or document, the file's name without its extension.
    pub title: String,
    /// Whether its folder is trusted, the only case in which pictures from the web go along.
    pub trusted: bool,
}

/// Stops the export `number` of `state`: what it built so far is dropped and no file is written.
pub fn cancel(state: &State, number: u64) {
    finish(state, number, Outcome::Cancelled);
}

/// The button of the sheet of the export `number`: it cancels a running export and closes a failed one's sheet.
pub(crate) fn sheet_button(state: &State, number: u64, failed: bool) {
    if failed {
        let mut failed = state.failed.borrow_mut();
        if let Some(at) = failed.iter().position(|(n, _)| *n == number) {
            failed.remove(at).1.close();
        }
    } else {
        cancel(state, number);
    }
}

/// The exports that run and the sheets of those that failed, which whoever starts exports holds.
pub struct State {
    pub(crate) runs: RefCell<Vec<Rc<Run>>>,
    /// The sheets of exports that failed, which stay until the user closes them.
    pub(crate) failed: RefCell<Vec<(u64, Sheet)>>,
    pub(crate) next: Cell<u64>,
}

impl Default for State {
    fn default() -> Self {
        State {
            runs: RefCell::new(Vec::new()),
            failed: RefCell::new(Vec::new()),
            next: Cell::new(1),
        }
    }
}

/// An export as its work knows it, on whatever thread: its number and the way back to the exports.
#[derive(Clone)]
pub(crate) struct Handle {
    number: u64,
    back: Back<State>,
}

impl Handle {
    /// The handle of the next export of `state`.
    pub(crate) fn next(state: &Rc<State>, mtm: MainThreadMarker) -> Handle {
        Handle {
            number: state.next.replace(state.next.get() + 1),
            back: Back::new(state, mtm),
        }
    }

    pub(crate) fn number(&self) -> u64 {
        self.number
    }

    /// The export while it runs, on the main thread.
    pub(crate) fn run(&self) -> Option<Rc<Run>> {
        self.back.with(|state| find(state, self.number)).flatten()
    }

    /// The export ended as `outcome`, if it still runs.
    pub(crate) fn finish(&self, outcome: Outcome) {
        self.back.with(|state| finish(state, self.number, outcome));
    }

    /// The button of its sheet, as [`sheet_button`] does it.
    pub(crate) fn sheet_button(&self, failed: bool) {
        self.back.with(|state| sheet_button(state, self.number, failed));
    }
}

/// Who hears how an export ended.
pub(crate) type Done = Box<dyn FnOnce(Outcome)>;

pub(crate) struct Run {
    pub(crate) handle: Handle,
    /// Read by the export's thread, which stops at the next picture or page once it is set.
    pub(crate) cancelled: Arc<AtomicBool>,
    pub(crate) kind: Kind,
    pub(crate) path: PathBuf,
    pub(crate) source: RefCell<Option<Source>>,
    pub(crate) keys: Vec<Key>,
    pub(crate) viewer: OnceCell<Rc<dyn Viewer>>,
    /// Past waiting for formulas and diagrams.
    pub(crate) started: Cell<bool>,
    pub(crate) pdf: RefCell<Option<Work>>,
    pub(crate) sheet: RefCell<Option<Sheet>>,
    pub(crate) done: RefCell<Option<Done>>,
}

impl Run {
    pub(crate) fn end(&self, outcome: Outcome) {
        if let Some(viewer) = self.viewer.get() {
            splat_render::stops_showing(viewer);
        }
        let done = self.done.borrow_mut().take();
        if let Some(done) = done {
            done(outcome);
        }
    }
}

/// The export `number` of `state`, while it runs.
pub(crate) fn find(state: &State, number: u64) -> Option<Rc<Run>> {
    state
        .runs
        .borrow()
        .iter()
        .find(|run| run.handle.number == number)
        .cloned()
}

/// The export `number` of `state`, which no longer runs from then on.
fn take(state: &State, number: u64) -> Option<Rc<Run>> {
    let mut runs = state.runs.borrow_mut();
    let at = runs.iter().position(|run| run.handle.number == number)?;
    Some(runs.remove(at))
}

/// The export `number` of `state` ended as `outcome`, if it still runs.
fn finish(state: &State, number: u64, outcome: Outcome) {
    let Some(run) = take(state, number) else { return };
    if matches!(outcome, Outcome::Cancelled) {
        run.cancelled.store(true, Ordering::SeqCst);
    }
    let sheet = run.sheet.borrow_mut().take();
    if let Some(sheet) = sheet {
        match &outcome {
            Outcome::Failed(reason) => {
                sheet.failed(reason);
                state.failed.borrow_mut().push((number, sheet));
            }
            _ => sheet.close(),
        }
    }
    run.end(outcome);
}

/// What the export's thread needs.
pub(crate) struct Job {
    pub(crate) source: Source,
    pub(crate) kind: Kind,
    pub(crate) path: PathBuf,
    pub(crate) cancelled: Arc<AtomicBool>,
}

impl Job {
    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Runs `step` on the main thread and waits for it; `None` once the export is cancelled.
    pub(crate) fn on_main<T: Send + 'static>(&self, step: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
        if self.is_cancelled() {
            return None;
        }
        let (answer, answered) = std::sync::mpsc::channel();
        main_soon(move || {
            let _ = answer.send(step());
        });
        loop {
            match answered.recv_timeout(Duration::from_millis(100)) {
                Ok(value) => return value,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !self.is_cancelled() => {}
                Err(_) => return None,
            }
        }
    }
}

/// What a PDF export holds on the main thread while it sets the text.
pub(crate) struct Work {
    pub(crate) job: Job,
    pub(crate) laid: Layout,
    pub(crate) macros: Arc<str>,
    pub(crate) images: RefCell<ImageStore>,
    /// The picture files asked for and not read yet.
    pub(crate) pending: RefCell<HashSet<PathBuf>>,
    pub(crate) text: Retained<NSMutableAttributedString>,
    pub(crate) next_block: Cell<usize>,
    pub(crate) paper: NSSize,
}

impl Work {
    /// A picture file the export asked for was read.
    pub(crate) fn picture_read(&self, path: PathBuf, file: ImageFile) {
        self.pending.borrow_mut().remove(&path);
        self.images.borrow_mut().finish(path, file);
    }
}
