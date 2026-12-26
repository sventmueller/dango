//! The request of a rewriting on its way (E571, E572): built from a snapshot of the document on a worker, checked there
//! by gitleaks, sent, and its answer brought back to the editor as diffs.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_core::Cancel;
use ide_core::explain::Explained;
use ide_document::Text;
use ide_ui_common::text_view::EditorSerial;
use ide_writer::rewrite::{Earlier, File, LINES, Passage, Request};
use ide_writer::{Failure, Source, secrets};
use objc2::{MainThreadMarker, MainThreadOnly};
use splat_i18n::t;

use super::source::{PURPOSE, Providers};
use crate::held::rewrite::diff::Sheet;
use crate::held::rewrite::flow::Outcome;
use crate::prediction::links::{Barred, may_go};
use crate::util::main_soon;
use crate::view::{EditorTextView, State, find_editor_in};

/// How often the proposal shows anew while the answer comes in.
const EVERY: Duration = Duration::from_millis(60);

/// What a worker needs to ask for a rewriting.
pub(super) struct Job {
    pub(super) text: Text,
    /// The passage in bytes of `text`.
    pub(super) range: Range<usize>,
    pub(super) file: File,
    pub(super) earlier: Option<Earlier>,
    pub(super) instruction: String,
    pub(super) source: Source,
    pub(super) cancel: Cancel,
    /// The file as the editor knows it, and the project's folder.
    pub(super) path: PathBuf,
    pub(super) root: PathBuf,
    /// The patterns of the files that never leave the Mac.
    pub(super) exclude: Vec<String>,
}

/// The way back from the worker to the editor and the request it works for; the last one goes with the request's end,
/// on the main thread.
#[derive(Clone)]
pub(super) struct Back {
    cx: Arc<MainThreadBound<Weak<State>>>,
    serial: EditorSerial,
    run: u64,
}

impl Back {
    pub(super) fn new(view: &EditorTextView, run: u64) -> Back {
        Back {
            cx: Arc::new(MainThreadBound::new(Rc::downgrade(view.cx()), view.mtm())),
            serial: view.serial(),
            run,
        }
    }

    /// Runs `f` with the editor and the request's number on the main thread, if the editor is still open.
    fn tell(self, f: impl FnOnce(&EditorTextView, u64) + Send + 'static) {
        main_soon(move || {
            let cx = MainThreadMarker::new().and_then(|mtm| self.cx.get(mtm).upgrade());
            if let Some(view) = cx.and_then(|cx| find_editor_in(&cx, self.serial)) {
                f(&view, self.run);
            }
        });
    }
}

/// Asks for what `job` describes and tells the editor `back` leads to how it goes; blocks, for a worker.
pub(super) fn work(job: &Job, back: Back) {
    let outcome = ask(job, &back);
    back.tell(move |view, run| super::finished(view, run, outcome));
}

/// Why a file on the exclusion list is not rewritten.
pub(super) fn on_the_list() -> &'static str {
    t("Diese Datei steht auf der Ausschlussliste der Vorschläge und wird deshalb nicht umgeschrieben.")
}

/// Why the file of a request is not rewritten.
fn told(barred: Barred) -> String {
    match barred {
        Barred::Outside => t("Der Pfad liegt außerhalb des Projekts.").to_string(),
        Barred::Excluded => on_the_list().to_string(),
        Barred::Unknown(Explained(why)) => why,
    }
}

fn ask(job: &Job, back: &Back) -> Outcome {
    if let Err(barred) = may_go(&job.path, &job.root, &job.exclude) {
        return Outcome::Blocked(told(barred));
    }
    let request = Request::new(passage(job), job.earlier.as_ref(), &job.instruction);
    let Some(git) = ide_ui_git::git() else {
        return Outcome::Blocked(t("Die Umgebung der Login-Shell fehlt.").to_string());
    };
    let checked = match secrets::check(&git, request.text().to_string(), |line| request.place(line)) {
        Ok(checked) => checked,
        Err(Explained(why)) => return Outcome::Blocked(why),
    };
    if job.cancel.is_cancelled() {
        return Outcome::Failed(Failure::Cancelled);
    }
    if let Some(why) = PURPOSE.withdrawn(&job.source) {
        return Outcome::Blocked(why);
    }
    back.clone().tell(super::sent);
    let selection = request.passage().selection();
    let mut coming = String::new();
    let mut shown: Option<Instant> = None;
    let mut show = |piece: &str| {
        coming.push_str(piece);
        if shown.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        if let Some(proposal) = request.proposal(&coming) {
            shown = Some(Instant::now());
            let sheet = Sheet::new(selection, &proposal, false);
            back.clone().tell(move |view, run| super::piece(view, run, sheet));
        }
    };
    let answer = job
        .source
        .send(&PURPOSE, &Providers, checked.text(), &job.cancel, &mut show);
    match answer {
        Ok(answer) => {
            let proposal = request.proposal(&answer.text).map(|text| {
                let sheet = Sheet::new(selection, &text, true);
                (text, sheet)
            });
            Outcome::Answered(proposal, answer.ended)
        }
        Err(failure) => Outcome::Failed(failure),
    }
}

/// The passage of `job` with the lines around it that may go along, cut out of the text without copying the rest.
fn passage(job: &Job) -> Passage {
    let Job { text, range, file, .. } = job;
    let first = text.line_of(range.start).saturating_sub(LINES);
    let from = text.line_content(first).map_or(range.start, |line| line.start);
    // One line more than goes along, as a passage that ends with its line leaves the one it is on to them.
    let last = (text.line_of(range.end) + LINES + 1).min(text.line_count().saturating_sub(1));
    let to = text.line_content(last).map_or(range.end, |line| line.end);
    let cut = |range: Range<usize>| text.rope().byte_slice(range).to_string();
    Passage::new(
        file.clone(),
        &cut(from..range.start),
        &cut(range.clone()),
        &cut(range.end..to),
        first + 1,
    )
}

/// What the request says of the file at `path` in the project at `root`, whose language is `name`.
pub(super) fn file(path: &Path, root: &Path, name: Option<String>, prose: bool) -> File {
    File {
        path: path.strip_prefix(root).unwrap_or(path).display().to_string(),
        language: name.unwrap_or_default(),
        prose,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(text: &str, range: Range<usize>) -> Job {
        Job {
            text: Text::new(text),
            range,
            file: file(Path::new("/p/src/a.txt"), Path::new("/p"), None, false),
            earlier: None,
            instruction: "shorter".into(),
            source: Source::Claude(PathBuf::from("/nowhere/claude")),
            cancel: Cancel::new(),
            path: PathBuf::from("/p/src/a.txt"),
            root: PathBuf::from("/p"),
            exclude: Vec::new(),
        }
    }

    #[test]
    fn the_request_holds_the_path_in_the_project_the_passage_and_200_lines_on_either_side() {
        let text: String = (1..=1000).map(|n| format!("line {n}.\n")).collect();
        let start = text.find("line 500.").unwrap();
        let end = text.find("line 502.").unwrap();
        let passage = passage(&job(&text, start..end));
        assert_eq!(passage.selection(), "line 500.\nline 501.\n");
        let request = Request::new(passage, None, "shorter");
        let sent = request.text();
        assert!(sent.contains("line 300.\n") && !sent.contains("line 299.\n"), "{sent}");
        assert!(sent.contains("line 701.") && !sent.contains("line 702."), "{sent}");
        assert!(sent.contains("src/a.txt") && !sent.contains("/p/src"), "{sent}");
    }

    #[test]
    fn a_passage_at_either_end_of_the_text_takes_what_there_is() {
        let whole = passage(&job("one\ntwo", 0..7));
        assert_eq!(whole.selection(), "one\ntwo");
        let empty = passage(&job("", 0..0));
        assert_eq!(empty.selection(), "");
        let caret = passage(&job("ä\nb\n", 3..3));
        assert_eq!(caret.selection(), "");
        assert!(Request::new(caret, None, "x").text().contains("ä\n"));
    }
}
