//! The pointer over a terminal view: the pointing hand while ⌘ is held over a link or a file, and what a ⌘-click
//! there opens.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use ide_terminal::Point;
use objc2::DefinedClass;
use objc2_app_kit::{NSCursor, NSEvent, NSEventModifierFlags};
use objc2_foundation::NSPoint;

use super::model::{Lookup, Lookups};
use super::{held, spot_at};
use crate::links::{self, FileAt};
use crate::view::TerminalView;
use ide_ui_common::util::main_soon;

static LINK_OPEN: ide_core::lane::Lane =
    ide_core::lane::Lane::with_start("term-link-open", 2, 32, ide_core::priority::user_initiated);

#[derive(Default)]
pub(super) struct Pointer {
    /// The cell under the pointer while ⌘ is held, and whether a link or file is there.
    hover: Cell<Option<(Point, bool)>>,
    files: Lookups,
    /// Where the pointer was last seen, in the window's coordinates.
    seen: Cell<Option<NSPoint>>,
    /// The pointing hand shows rather than the I-beam.
    hand: Cell<bool>,
}

/// What a ⌘-click may open.
enum Target {
    Url(String),
    /// A word that names a file if there is one at its path.
    File(FileAt),
}

fn target_at(view: &TerminalView, point: Point) -> Option<Target> {
    let screen = view.ivars().screen.snapshot()?;
    match links::url_at(&screen.rows, point) {
        Some(url) => Some(Target::Url(url)),
        None => links::path_at(&screen.rows, point).map(Target::File),
    }
}

impl Pointer {
    /// The pointing hand while ⌘ is held over a link or a file ⌘-click opens, else the I-beam.
    /// `seen` is the pointer's place in the window when the event has one; a key event has none.
    pub(super) fn update(&self, view: &TerminalView, flags: NSEventModifierFlags, seen: Option<NSPoint>) {
        let Some(window) = view.window() else { return };
        if seen.is_some() {
            self.seen.set(seen);
        }
        let in_window = self
            .seen
            .get()
            .unwrap_or_else(|| window.mouseLocationOutsideOfEventStream());
        let location = view.convertPoint_fromView(in_window, None);
        if !objc2_foundation::NSPointInRect(location, view.bounds()) {
            return;
        }
        let link = match spot_at(view, location).filter(|_| held(flags).opens()) {
            Some(spot) => match self.hover.get() {
                Some((point, link)) if point == spot.point => link,
                _ => {
                    let link = self.link_at(view, spot.point);
                    self.hover.set(Some((spot.point, link)));
                    link
                }
            },
            None => {
                self.hover.set(None);
                self.files.clear();
                false
            }
        };
        self.hand.set(link);
        if link {
            NSCursor::pointingHandCursor().set();
        } else {
            NSCursor::IBeamCursor().set();
        }
    }

    /// Whether ⌘-click at `point` opens something, as far as that is known yet.
    fn link_at(&self, view: &TerminalView, point: Point) -> bool {
        let file = match target_at(view, point) {
            Some(Target::Url(_)) => return true,
            Some(Target::File(file)) => file,
            None => return false,
        };
        let named = named_at(view, &file.path, point);
        match self.files.of(&named) {
            Some(known) => matches!(known, Lookup::Found(_)),
            None => {
                self.look_up(view, named);
                false
            }
        }
    }

    /// Looks for the file at `named` on the preview lane, so that a pointer over a terminal's output never holds up a
    /// save; the pointer turns into a hand once it is found.
    fn look_up(&self, view: &TerminalView, named: PathBuf) {
        self.files.begin(named.clone());
        let id = view.id();
        let path = named.clone();
        let asked = named.clone();
        let queued = ide_core::lane::PREVIEW.ask(
            move || existing_file(&path),
            move |result| {
                let Some(found) = result else { return };
                main_soon(move || {
                    let Some(view) = crate::find(id) else { return };
                    let pointer = &view.ivars().mouse.pointer;
                    if pointer.files.answer(&asked, found) {
                        pointer.hover.set(None);
                        pointer.update(&view, NSEvent::modifierFlags_class(), None);
                    }
                });
            },
        );
        if queued.is_err() {
            self.files.give_up(&named);
            ide_core::diag::report("looking for a file under the pointer", "the preview lane is full");
        }
    }

    /// Opens the link or file at `point`; whether there was one.
    pub(super) fn open(&self, view: &TerminalView, point: Point) -> bool {
        let file = match target_at(view, point) {
            Some(Target::Url(url)) => {
                crate::link_policy::open(view, &url);
                return true;
            }
            Some(Target::File(file)) => file,
            None => return false,
        };
        let (line, column) = (file.line.unwrap_or(1), file.column.unwrap_or(1));
        let named = named_at(view, &file.path, point);
        let window = view.window_id();
        match self.files.of(&named) {
            Some(Lookup::Found(path)) => {
                crate::host::events_host().opened(window, crate::Opened::File { path, line, column });
                return true;
            }
            Some(Lookup::Missing) => return false,
            Some(Lookup::Pending) | None => {}
        }
        let id = view.id();
        LINK_OPEN
            .ask(
                move || existing_file(&named),
                move |path| {
                    if let Some(path) = path.flatten() {
                        main_soon(move || {
                            if crate::find(id).is_some_and(|view| view.window_id() == window) {
                                crate::host::events_host().opened(window, crate::Opened::File { path, line, column });
                            }
                        });
                    }
                },
            )
            .is_ok()
    }
}

/// The path `word` at `point` names: relative to the folder of the command whose output holds it, as a program prints
/// paths in its own folder even after the shell moved on, else to the shell's working directory.
fn named_at(view: &TerminalView, word: &str, point: Point) -> PathBuf {
    let folder = view
        .with_session(|session| folder_at(&session.blocks_view(), point.line))
        .flatten();
    view.ivars().process.named_in(word, folder)
}

/// The folder on this Mac the command of the block over view line `line` ran in.
fn folder_at(shown: &ide_terminal::session::BlocksView, line: usize) -> Option<PathBuf> {
    let block = shown
        .blocks
        .iter()
        .find(|block| (block.lines.0..=block.lines.1).contains(&line))?;
    let directory = block.block.directory.as_ref()?;
    directory.is_local().then(|| directory.path.clone())
}

/// The file at `path` as editor tabs know it by, if there is one.
fn existing_file(path: &Path) -> Option<PathBuf> {
    ide_core::main_guard::blocking("looking for the file under the pointer");
    path.canonicalize().ok().filter(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_resolve_in_the_folder_of_the_block_that_printed_them() {
        use ide_terminal::WorkingDirectory;
        use ide_terminal::session::{Block, BlockState, BlocksView, ShownBlock};
        let shown = |lines: (usize, usize), host: &str, path: &str| ShownBlock {
            block: Block {
                id: u64::try_from(lines.0).unwrap_or_default(),
                prompt: 0,
                input: None,
                output: None,
                finish: None,
                end: None,
                command: None,
                exit_code: None,
                state: BlockState::Finished,
                started: None,
                finished: None,
                directory: Some(std::sync::Arc::new(WorkingDirectory {
                    host: host.into(),
                    path: path.into(),
                })),
            },
            lines,
            prompt_line: None,
            folded: false,
            output_lines: 0,
            heading: String::new(),
        };
        let view = BlocksView {
            blocks: vec![shown((0, 4), "", "/work/a"), shown((5, 9), "far.example.org", "/srv/b")],
            ..BlocksView::default()
        };
        assert_eq!(folder_at(&view, 3), Some(PathBuf::from("/work/a")));
        assert_eq!(folder_at(&view, 6), None, "a folder at the other end of ssh");
        assert_eq!(folder_at(&view, 12), None, "below every block");
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
