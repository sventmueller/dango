//! A workspace edit as its lane reaches the app's editors (E328): the paths the open editors show are resolved here,
//! off the main thread, once for the whole edit and again only when the editors changed; each question to the main
//! thread checks that they still show what the index says, and each change checks trust and the version the checks
//! saw again, so that typing, closing or renaming while the edit waits never lets it change the wrong text.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_lsp::lsp_types::TextEdit;
use ide_lsp::workspace_edit::{Editors, StepError};
use ide_project::open_files::{OpenFiles, rebased};
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::util::{guarded, main_in_modal_too, ns};
use objc2::MainThreadMarker;
use objc2_foundation::{NSFileManager, NSURL};

use crate::editor::Editor;
use crate::held::commands::Asked;
use crate::held::joint::{Delta, Joint};
use crate::host as editor;
use crate::servers::{serves, version};

/// Applies workspace edits: their thread waits for the main thread at each open editor, so it is not the disk lane,
/// which the main thread itself waits for when a file closes or the app quits.
pub(super) static EDITS: ide_core::lane::Lane =
    ide_core::lane::Lane::with_start("ide-workspace-edits", 1, 16, ide_core::priority::user_initiated);

/// How often the open editors may change under one question before the edit ends as not run.
const ROUNDS: usize = 8;
/// How long a rename waits for the running save of a file it moves before the edit ends as not run.
const LONGEST_WRITE: Duration = Duration::from_secs(30);

/// What the checks saw of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// An editor showed it at this version.
    Open(i32),
    /// No editor showed it.
    Closed,
}

/// Where a change to a file goes now.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Into the editor that shows it.
    Editor,
    /// Into the file, which no editor shows.
    File,
    /// Nowhere: the text changed since the checks, or an editor closed with the text the change was meant for.
    Changed,
}

/// Where a change goes, given what the checks saw of its file and `now`, the version of the editor that shows it now
/// and whether that one has unsaved changes.
fn verdict(seen: Option<Seen>, now: Option<(i32, bool)>) -> Verdict {
    match (seen, now) {
        (Some(Seen::Open(seen)), Some((now, _))) if seen == now => Verdict::Editor,
        (Some(Seen::Open(_)), _) | (Some(Seen::Closed), Some((_, true))) => Verdict::Changed,
        (_, Some(_)) => Verdict::Editor,
        (_, None) => Verdict::File,
    }
}

/// The open editors with the paths they show, as the main thread reads them without touching the file system.
fn shown() -> Vec<(EditorSerial, PathBuf)> {
    let Asked(known) = Asked::now();
    known.into_iter().map(|(serial, path, _)| (serial, path)).collect()
}

/// What `f` answers on the main thread, for a worker thread that waits for it. A panic there, which the panic hook
/// already reported, unwinds this thread without a second report, so the lane ends the edit as not run instead of
/// carrying on as if no editor showed the file.
fn on_main<R: Send>(f: impl FnOnce(MainThreadMarker) -> R + Send) -> R {
    let mut answer = None;
    dispatch2::DispatchQueue::main().exec_sync(|| {
        answer = MainThreadMarker::new().and_then(|mtm| guarded(None, || Some(f(mtm))));
    });
    answer.unwrap_or_else(|| std::panic::resume_unwind(Box::new("a workspace edit failed on the main thread")))
}

impl Asked {
    /// The editors as they are now, on the main thread, right before the server is asked.
    pub(crate) fn now() -> Asked {
        let views = editor::all_editors();
        let known = views.iter().filter_map(|view| {
            let path = view.document().path()?.to_path_buf();
            Some((view.serial(), path, version(&**view)))
        });
        Asked(known.collect())
    }
}

/// `Asked` with its paths resolved.
struct Known {
    open: OpenFiles<EditorSerial>,
    versions: HashMap<EditorSerial, i32>,
}

impl Known {
    /// Resolves the paths of `asked`, so it runs on the lane.
    fn of(asked: Asked) -> Known {
        let versions = asked.0.iter().map(|(serial, _, version)| (*serial, *version)).collect();
        let shown = asked.0.into_iter().map(|(serial, path, _)| (serial, path)).collect();
        Known {
            open: OpenFiles::resolve(shown),
            versions,
        }
    }

    /// How `path` was held when the server was asked, by the editor `now` where that one was open then.
    fn seen(&self, path: &Path, now: Option<EditorSerial>) -> Seen {
        let version = |serial: EditorSerial| self.versions.get(&serial).copied();
        now.and_then(version)
            .or_else(|| self.open.find(path).and_then(version))
            .map_or(Seen::Closed, Seen::Open)
    }
}

/// The app's editors as the workspace edits' lane reaches them.
pub(super) struct FromLane {
    /// The window folder the edit is for, whose trust each change asks for again.
    folder: PathBuf,
    /// Whether servers must be allowed to run for the folder, as for an edit a server asked for.
    needs_trust: bool,
    joint: Option<MainThreadBound<Rc<Joint>>>,
    /// The closed files written, with their text.
    wrote: Arc<Mutex<Vec<(PathBuf, String)>>>,
    open: RefCell<OpenFiles<EditorSerial>>,
    /// What the checks saw of each file, and the version each editor had when the edit last looked or changed it.
    seen: RefCell<HashMap<PathBuf, Seen>>,
    versions: RefCell<HashMap<EditorSerial, i32>>,
    /// The editors as the server that was asked for the edit knew them.
    asked: Option<Known>,
    /// The editors whose saves wait until the edit is over, as their files move.
    held: Vec<EditorSerial>,
}

impl Drop for FromLane {
    fn drop(&mut self) {
        let held = std::mem::take(&mut self.held);
        if held.is_empty() {
            return;
        }
        main_in_modal_too(move || {
            for view in held.into_iter().filter_map(editor::find_editor) {
                view.release_saves();
            }
        });
    }
}

impl FromLane {
    /// The editors as the edit for `folder` finds them; resolves their paths, so it runs on the lane.
    pub(super) fn new(
        folder: PathBuf,
        needs_trust: bool,
        joint: Option<MainThreadBound<Rc<Joint>>>,
        wrote: Arc<Mutex<Vec<(PathBuf, String)>>>,
        asked: Option<Asked>,
    ) -> FromLane {
        let open = OpenFiles::resolve(on_main(|_| shown()));
        FromLane {
            folder,
            needs_trust,
            joint,
            wrote,
            open: RefCell::new(open),
            seen: RefCell::default(),
            versions: RefCell::default(),
            asked: asked.map(Known::of),
            held: Vec::new(),
        }
    }

    /// What `f` answers on the main thread with the editors indexed as they are there; resolves their paths again
    /// here whenever they changed.
    fn checked<R: Send>(&self, f: impl FnOnce(MainThreadMarker, &OpenFiles<EditorSerial>) -> R + Send) -> R {
        let mut f = Some(f);
        for _ in 0..ROUNDS {
            let answer = {
                let open = self.open.borrow();
                let open: &OpenFiles<EditorSerial> = &open;
                let f = &mut f;
                on_main(move |mtm| {
                    let now = shown();
                    if open.holds(&now) {
                        Ok(f.take().map(|f| f(mtm, open)))
                    } else {
                        Err(now)
                    }
                })
            };
            match answer {
                Ok(Some(answer)) => return answer,
                Ok(None) => break,
                Err(now) => *self.open.borrow_mut() = OpenFiles::resolve(now),
            }
        }
        std::panic::resume_unwind(Box::new("the open editors kept changing under a workspace edit"))
    }
}

impl Editors for FromLane {
    fn version(&self, path: &Path) -> Option<i32> {
        let found = self.checked(|_, open| {
            let view = editor::find_editor(open.find(path)?)?;
            Some((view.serial(), version(&*view)))
        });
        let seen = match found {
            Some((serial, version)) => {
                self.versions.borrow_mut().insert(serial, version);
                Seen::Open(version)
            }
            None => Seen::Closed,
        };
        self.seen.borrow_mut().insert(path.to_path_buf(), seen);
        found.map(|(_, version)| version)
    }

    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        let (folder, needs_trust, joint) = (&self.folder, self.needs_trust, &self.joint);
        let seen = self.seen.borrow().get(path).copied();
        let versions = self.versions.borrow().clone();
        let (result, changed) = self.checked(move |mtm, open| {
            if needs_trust && !serves(folder) {
                return (Some(Err(StepError::Untrusted(folder.clone()))), None);
            }
            let Some(view) = open.find(path).and_then(editor::find_editor) else {
                return match verdict(seen, None) {
                    Verdict::File => (None, None),
                    _ => (Some(Err(StepError::Changed(path.to_path_buf()))), None),
                };
            };
            let serial = view.serial();
            let seen = versions.get(&serial).copied().map(Seen::Open).or(seen);
            let now = (version(&*view), view.document().is_dirty());
            if verdict(seen, Some(now)) != Verdict::Editor {
                return (Some(Err(StepError::Changed(path.to_path_buf()))), None);
            }
            let joint = joint.as_ref().map(|joint| joint.get(mtm));
            let result = edit_open(&*view, path, edits, joint);
            (Some(result), Some((serial, version(&*view))))
        });
        if let Some((serial, version)) = changed {
            self.versions.borrow_mut().insert(serial, version);
            self.seen.borrow_mut().insert(path.to_path_buf(), Seen::Open(version));
        }
        result
    }

    fn unchanged(&self, path: &Path) -> bool {
        let Some(asked) = &self.asked else { return true };
        let now = self.checked(|_, open| {
            let view = editor::find_editor(open.find(path)?)?;
            let dirty = view.document().is_dirty();
            Some((view.serial(), version(&*view), dirty))
        });
        let seen = asked.seen(path, now.map(|(serial, ..)| serial));
        verdict(Some(seen), now.map(|(_, version, dirty)| (version, dirty))) != Verdict::Changed
    }

    fn moving(&mut self, from: &Path) {
        loop {
            let held = &self.held;
            let (over, wait) = mpsc::channel();
            let new = self.checked(move |_, open| {
                let mut new = Vec::new();
                for serial in open
                    .moved(from, from)
                    .into_keys()
                    .filter(|serial| !held.contains(serial))
                {
                    if let Some(view) = editor::find_editor(serial) {
                        let over = over.clone();
                        view.hold_saves(Box::new(move || over.send(()).is_ok()));
                        new.push(serial);
                    }
                }
                new
            });
            // An editor may have opened the file while the writes of the others ended.
            if new.is_empty() {
                return;
            }
            let deadline = Instant::now() + LONGEST_WRITE;
            for _ in &new {
                if wait
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .is_err()
                {
                    self.held.extend(new);
                    std::panic::resume_unwind(Box::new("a save of a file a workspace edit moves did not end"));
                }
            }
            self.held.extend(new);
        }
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        self.checked(|_, open| {
            for (serial, path) in open.moved(from, to) {
                if let Some(view) = editor::find_editor(serial) {
                    view.document_mut().set_path(path);
                    view.path_changed();
                }
            }
        });
        let mut wrote = self.wrote.lock_repairing("the files a workspace edit wrote", |_| {});
        for (path, _) in wrote.iter_mut() {
            if let Some(now) = rebased(path, from, to) {
                *path = now;
            }
        }
        drop(wrote);
        let mut seen = self.seen.borrow_mut();
        *seen = std::mem::take(&mut *seen)
            .into_iter()
            .map(|(path, seen)| (rebased(&path, from, to).unwrap_or(path), seen))
            .collect();
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        let url = NSURL::fileURLWithPath(&ns(&path.to_string_lossy()));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e| StepError::Trash {
                path: path.to_path_buf(),
                why: e.localizedDescription().to_string(),
            })
    }

    fn store(&self, path: &Path) -> Option<Arc<dyn ide_document::Store>> {
        on_main(|_| editor::store(path))
    }

    fn written(&mut self, path: &Path, bytes: Option<(Vec<u8>, Vec<u8>)>) {
        if let Some((_, after)) = &bytes
            && let Ok(text) = std::str::from_utf8(after)
        {
            self.wrote
                .lock_ignoring_poison()
                .push((path.to_path_buf(), text.to_string()));
        }
        let delta = bytes.map(|(before, after)| Delta::between(&before, &after));
        let joint = &self.joint;
        on_main(move |mtm| {
            if let Some(joint) = joint {
                joint.get(mtm).written(path, delta);
            }
        });
    }

    fn permitted(&self, _folder: &Path) -> Result<(), StepError> {
        let folder = &self.folder;
        if !self.needs_trust || on_main(|_| serves(folder)) {
            Ok(())
        } else {
            Err(StepError::Untrusted(folder.clone()))
        }
    }
}

/// Makes `edits` in `view`, which shows `path`, as one undo step that `joint` records.
fn edit_open(view: &dyn Editor, path: &Path, edits: &[TextEdit], joint: Option<&Rc<Joint>>) -> Result<(), StepError> {
    let refused = || StepError::Refused(path.to_path_buf());
    if view.document().read_only().is_some() {
        return Err(refused());
    }
    let ranges = super::ranges(view, edits);
    let before = view.document().text().clone();
    let mut took = false;
    ide_ui_common::util::undo_step(view, || {
        took = super::apply_text_edits(view, ranges);
        if took && let Some(joint) = joint {
            joint.opened(view, before);
        }
    });
    if took { Ok(()) } else { Err(refused()) }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use ide_ui_common::text_view::EditorSerial;

    use super::{Asked, Known, Seen, Verdict, verdict};

    #[test]
    fn a_file_is_compared_with_what_the_server_was_asked_about() {
        let (shown, other) = (EditorSerial::new(1), EditorSerial::new(2));
        let path = PathBuf::from("/nowhere/a.rs");
        let known = Known::of(Asked(vec![(shown, path.clone(), 4)]));
        assert_eq!(known.seen(&path, Some(shown)), Seen::Open(4));
        assert_eq!(known.seen(&path, None), Seen::Open(4), "closed since");
        assert_eq!(known.seen(&path, Some(other)), Seen::Open(4), "closed and opened again");
        assert_eq!(
            known.seen(Path::new("/nowhere/b.rs"), Some(shown)),
            Seen::Open(4),
            "renamed since"
        );
        assert_eq!(known.seen(Path::new("/nowhere/b.rs"), Some(other)), Seen::Closed);
    }

    #[test]
    fn a_change_goes_into_the_editor_only_at_the_version_the_checks_saw() {
        assert_eq!(verdict(Some(Seen::Open(4)), Some((4, true))), Verdict::Editor);
        assert_eq!(
            verdict(Some(Seen::Open(4)), Some((5, true))),
            Verdict::Changed,
            "typed into after the checks"
        );
        assert_eq!(
            verdict(Some(Seen::Open(4)), None),
            Verdict::Changed,
            "closed after the checks: the change was for its unsaved text"
        );
    }

    #[test]
    fn a_file_opened_after_the_checks_takes_the_change_only_without_unsaved_text() {
        assert_eq!(verdict(Some(Seen::Closed), None), Verdict::File);
        assert_eq!(verdict(Some(Seen::Closed), Some((1, false))), Verdict::Editor);
        assert_eq!(verdict(Some(Seen::Closed), Some((2, true))), Verdict::Changed);
    }

    #[test]
    fn a_file_the_checks_did_not_ask_for_goes_where_it_is_now() {
        assert_eq!(verdict(None, None), Verdict::File);
        assert_eq!(verdict(None, Some((3, true))), Verdict::Editor);
    }
}
