//! The mouse: selecting text, reporting to programs that asked for the mouse, the wheel, and ⌘-click on links.
//!
//! ⌥ held keeps the mouse with the terminal while a program has it, so text can still be selected; ⌥-drag selects a
//! rectangle (F113), and ⌘⌥-drag does while a program has the mouse. A double click selects what smart selection
//! recognises (F112), else a word.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use block2::RcBlock;

use ide_terminal::input::MouseTracking;
use ide_terminal::{CellSide, Modifiers, MouseAction, MouseButton, MouseEvent, Point, Scroll, SelectionKind};
use objc2::DefinedClass;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{NSCursor, NSEvent, NSEventModifierFlags};
use objc2_foundation::{NSPoint, NSTimer};

use super::view::TerminalView;
use crate::links;
use ide_ui_common::util::{guarded, main_soon};
use ide_ui_terminal_render::render::clamp_to;

/// How often a selection dragged beyond the top or bottom scrolls on.
const AUTOSCROLL: f64 = 0.05;

/// The mouse in a terminal view: the selection a button drags, what the program was told, the wheel and ⌘ over links.
#[derive(Default)]
pub(crate) struct MouseState {
    drag: Cell<Option<Drag>>,
    /// The button the program was told is held.
    reported: Cell<Option<MouseButton>>,
    /// The cell of the last movement reported.
    last_cell: Cell<Option<Point>>,
    /// Wheel turns not yet a whole line.
    scroll: Cell<f64>,
    /// Scrolls while a selection is dragged beyond the top or bottom.
    autoscroll: RefCell<Option<Retained<NSTimer>>>,
    /// How far beyond the lines the dragging pointer is, above when negative, and its column.
    beyond: Cell<Option<(f64, usize, CellSide)>>,
    /// The cell under the pointer while ⌘ is held, and whether a link or file is there.
    hover: Cell<Option<(Point, bool)>>,
    /// The resolved files, missing paths and lookups in progress while ⌘ is held.
    files: RefCell<HashMap<PathBuf, FileLookup>>,
    /// Where the pointer was last seen, in the window's coordinates.
    pointer: Cell<Option<NSPoint>>,
    /// The pointing hand shows rather than the I-beam.
    hand: Cell<bool>,
}

enum FileLookup {
    Pending,
    Missing,
    Found(PathBuf),
}

impl MouseState {
    pub(crate) fn stop_autoscroll(&self) {
        if let Some(timer) = self.autoscroll.borrow_mut().take() {
            timer.invalidate();
        }
    }
}

/// A selection the pressed button is making.
#[derive(Debug, Clone, Copy)]
struct Drag {
    origin: Point,
    side: CellSide,
    kind: SelectionKind,
    /// The selection exists; a plain click starts one only once the mouse moves.
    started: bool,
    last: Option<(Point, CellSide)>,
}

/// Where an event happened on the grid.
#[derive(Debug, Clone, Copy)]
struct Spot {
    /// The nearest cell.
    point: Point,
    side: CellSide,
    /// How far beyond the lines the pointer is, in points: negative above them, positive below, else 0.
    beyond: f64,
}

fn modifiers(flags: NSEventModifierFlags) -> Modifiers {
    Modifiers {
        shift: flags.contains(NSEventModifierFlags::Shift),
        control: flags.contains(NSEventModifierFlags::Control),
        alt: flags.contains(NSEventModifierFlags::Option),
        command: flags.contains(NSEventModifierFlags::Command),
    }
}

/// Whole lines out of `lines`, at most ten thousand either way.
fn whole_lines(lines: f64) -> i32 {
    let count = i32::try_from(clamp_to(lines.abs().trunc(), 10_000)).unwrap_or(0);
    if lines < 0.0 { -count } else { count }
}

static LINK_OPEN: ide_core::lane::Lane =
    ide_core::lane::Lane::with_start("term-link-open", 2, 32, ide_core::priority::user_initiated);

fn spot(view: &TerminalView, event: &NSEvent) -> Option<Spot> {
    spot_at(view, view.convertPoint_fromView(event.locationInWindow(), None))
}

fn spot_at(view: &TerminalView, location: NSPoint) -> Option<Spot> {
    let location = view.ivars().view3d.flat_location(view, location)?;
    let size = view.ivars().state.size.get()?;
    let (columns, lines) = (usize::from(size.columns), usize::from(size.lines));
    let m = view.metrics();
    let (column, line) = m.position(location.x, location.y);
    let side = if column >= columns as f64 || (column >= 0.0 && column.fract() >= 0.5) {
        CellSide::Right
    } else {
        CellSide::Left
    };
    Some(Spot {
        point: Point {
            line: clamp_to(line.floor(), lines.saturating_sub(1)),
            column: clamp_to(column.floor(), columns.saturating_sub(1)),
        },
        side,
        beyond: if line < 0.0 {
            line * m.cell_height
        } else {
            (line - lines as f64).max(0.0) * m.cell_height
        },
    })
}

/// Whether the program takes the mouse for this event: it asked for it and ⌥ is not held.
fn reporting(view: &TerminalView, event: &NSEvent) -> bool {
    !event.modifierFlags().contains(NSEventModifierFlags::Option) && program_takes_mouse(view)
}

/// Whether the program asked for the mouse.
fn program_takes_mouse(view: &TerminalView) -> bool {
    view.with_session(|session| session.input_modes().mouse != MouseTracking::Off)
        .unwrap_or(false)
}

/// Selects what a recogniser of smart selection (F112) finds at `point`; whether one did.
pub(super) fn select_smart(view: &TerminalView, point: Point) -> bool {
    let range = {
        let Some(screen) = view.ivars().screen.snapshot() else {
            return false;
        };
        crate::smart::range_at(&screen.rows, point)
    };
    let Some((first, last)) = range else { return false };
    view.with_session(|session| {
        session.select(SelectionKind::Simple, first, CellSide::Left);
        session.extend_selection(last, CellSide::Right);
    });
    true
}

fn report(view: &TerminalView, action: MouseAction, point: Point, event: &NSEvent) {
    let report = MouseEvent {
        action,
        line: point.line,
        column: point.column,
        modifiers: modifiers(event.modifierFlags()),
    };
    view.with_session(|session| session.mouse(&report));
}

impl MouseState {
    pub(crate) fn mouse_down(&self, view: &TerminalView, event: &NSEvent) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("terminal mouse down"));
        if let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
        let Some(spot) = spot(view, event) else { return };
        let flags = event.modifierFlags();
        if flags.contains(NSEventModifierFlags::Command)
            && !flags.contains(NSEventModifierFlags::Option)
            && self.open_link(view, spot.point)
        {
            return;
        }
        if reporting(view, event) {
            report(view, MouseAction::Press(MouseButton::Left), spot.point, event);
            self.reported.set(Some(MouseButton::Left));
            self.last_cell.set(Some(spot.point));
            return;
        }
        let selecting = |kind| Drag {
            origin: spot.point,
            side: spot.side,
            kind,
            started: true,
            last: None,
        };
        let drag = match event.clickCount() {
            2 => selecting(SelectionKind::Word),
            3.. => selecting(SelectionKind::Line),
            _ if flags.contains(NSEventModifierFlags::Shift) && view.ivars().process.selected_text().is_some() => {
                view.with_session(|session| session.extend_selection(spot.point, spot.side));
                selecting(SelectionKind::Simple)
            }
            _ => {
                view.with_session(ide_terminal::Session::clear_selection);
                let block = flags.contains(NSEventModifierFlags::Option)
                    && (flags.contains(NSEventModifierFlags::Command) || !program_takes_mouse(view));
                Drag {
                    started: false,
                    ..selecting(if block {
                        SelectionKind::Block
                    } else {
                        SelectionKind::Simple
                    })
                }
            }
        };
        if drag.started
            && event.clickCount() >= 2
            && !(drag.kind == SelectionKind::Word && select_smart(view, spot.point))
        {
            view.with_session(|session| session.select(drag.kind, spot.point, spot.side));
        }
        self.drag.set(Some(drag));
        view.ivars().screen.refresh_interactive(view);
    }

    pub(crate) fn mouse_dragged(&self, view: &TerminalView, event: &NSEvent) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("terminal selection drag"));
        let Some(spot) = spot(view, event) else { return };
        if let Some(button) = self.reported.get() {
            if self.last_cell.replace(Some(spot.point)) != Some(spot.point) {
                report(view, MouseAction::Move(Some(button)), spot.point, event);
            }
            return;
        }
        let Some(mut drag) = self.drag.get() else { return };
        self.beyond.set(Some((spot.beyond, spot.point.column, spot.side)));
        if spot.beyond == 0.0 {
            self.stop_autoscroll();
        } else {
            self.start_autoscroll(view);
        }
        let end = (spot.point, spot.side);
        if drag.last == Some(end) {
            return;
        }
        view.with_session(|session| {
            if !drag.started {
                session.select(drag.kind, drag.origin, drag.side);
                drag.started = true;
            }
            session.extend_selection(spot.point, spot.side);
        });
        drag.last = Some(end);
        self.drag.set(Some(drag));
        view.ivars().screen.refresh_interactive(view);
    }

    fn start_autoscroll(&self, view: &TerminalView) {
        let mut timer = self.autoscroll.borrow_mut();
        if timer.is_some() {
            return;
        }
        let view = Weak::from(view);
        let block = RcBlock::new(move |_: NonNull<NSTimer>| {
            guarded((), || {
                if let Some(view) = view.load() {
                    view.ivars().mouse.autoscroll(&view);
                }
            });
        });
        // SAFETY: The block holds the view weakly; the main run loop fires the timer on the main thread.
        *timer = Some(unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(AUTOSCROLL, true, &block) });
    }

    /// Scrolls the history under a selection dragged beyond the lines, faster the farther the pointer is.
    fn autoscroll(&self, view: &TerminalView) {
        let size = view.ivars().state.size.get();
        let (Some((beyond, column, side)), Some(size), Some(_)) = (self.beyond.get(), size, self.drag.get()) else {
            self.stop_autoscroll();
            return;
        };
        if beyond == 0.0 {
            self.stop_autoscroll();
            return;
        }
        let step = 1 + whole_lines((beyond / view.metrics().cell_height).abs()).min(9);
        let (lines, line) = if beyond < 0.0 {
            (step, 0)
        } else {
            (-step, usize::from(size.lines).saturating_sub(1))
        };
        view.with_session(|session| {
            session.scroll(Scroll::Lines(lines));
            session.extend_selection(Point { line, column }, side);
        });
        view.ivars().screen.refresh_interactive(view);
    }

    pub(crate) fn mouse_up(&self, view: &TerminalView, event: &NSEvent) {
        let drag = self.drag.take();
        let selected = drag.is_some();
        self.stop_autoscroll();
        let plain = !event
            .modifierFlags()
            .intersects(NSEventModifierFlags::DeviceIndependentFlagsMask);
        if let Some(drag) = drag
            && !drag.started
            && plain
            && event.clickCount() == 1
        {
            crate::blocks::Blocks::click_in_prompt(view, drag.origin);
        }
        if selected && super::host().config().terminal.copy_on_select {
            view.ivars().process.copy_selection();
        }
        if let Some(button) = self.reported.take()
            && let Some(spot) = spot(view, event)
        {
            report(view, MouseAction::Release(button), spot.point, event);
        }
        view.ivars().field.pass_keys(view);
    }

    /// Whether a button is held in the view, for a selection or for the program.
    pub(crate) fn held(&self) -> bool {
        self.drag.get().is_some() || self.reported.get().is_some()
    }

    /// The right, middle and side buttons; whether the program took the event, else the right button opens the menu.
    pub(crate) fn other_button(&self, view: &TerminalView, event: &NSEvent, down: bool) -> bool {
        let button = match event.buttonNumber() {
            1 => MouseButton::Right,
            2 => MouseButton::Middle,
            3 => MouseButton::Back,
            4 => MouseButton::Forward,
            _ => return false,
        };
        let Some(spot) = spot(view, event) else { return false };
        if down {
            if !reporting(view, event) {
                return false;
            }
            report(view, MouseAction::Press(button), spot.point, event);
            self.reported.set(Some(button));
            return true;
        }
        if self.reported.get() != Some(button) {
            return false;
        }
        self.reported.set(None);
        report(view, MouseAction::Release(button), spot.point, event);
        true
    }

    /// Movement, reported to a program that follows the mouse whenever it enters another cell.
    pub(crate) fn mouse_moved(&self, view: &TerminalView, event: &NSEvent) {
        self.update_pointer(view, event.modifierFlags(), Some(event.locationInWindow()));
        if event.modifierFlags().contains(NSEventModifierFlags::Option) {
            return;
        }
        let Some(spot) = spot(view, event) else { return };
        if self.last_cell.replace(Some(spot.point)) == Some(spot.point) {
            return;
        }
        report(view, MouseAction::Move(self.reported.get()), spot.point, event);
    }

    /// The wheel and trackpad: the history, or the program when it takes the mouse or shows the alternate screen.
    pub(crate) fn scroll_wheel(&self, view: &TerminalView, event: &NSEvent) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("terminal scroll wheel"));
        let delta = event.scrollingDeltaY();
        let lines = if event.hasPreciseScrollingDeltas() {
            delta / view.metrics().cell_height
        } else {
            delta
        };
        let total = self.scroll.get() + lines;
        let whole = whole_lines(total);
        self.scroll.set(total - f64::from(whole));
        if whole == 0 {
            return;
        }
        let Some(spot) = spot(view, event) else { return };
        let flags = event.modifierFlags();
        view.with_session(|session| {
            if flags.contains(NSEventModifierFlags::Option) {
                session.scroll(Scroll::Lines(whole));
            } else {
                session.wheel(whole, spot.point, modifiers(flags));
            }
        });
        view.ivars().screen.refresh_interactive(view);
    }

    /// The pointing hand while ⌘ is held over a link or a file ⌘-click opens, else the I-beam.
    /// `seen` is the pointer's place in the window when the event has one; a key event has none.
    pub(crate) fn update_pointer(&self, view: &TerminalView, flags: NSEventModifierFlags, seen: Option<NSPoint>) {
        let Some(window) = view.window() else { return };
        if seen.is_some() {
            self.pointer.set(seen);
        }
        let in_window = self
            .pointer
            .get()
            .unwrap_or_else(|| window.mouseLocationOutsideOfEventStream());
        let location = view.convertPoint_fromView(in_window, None);
        if !objc2_foundation::NSPointInRect(location, view.bounds()) {
            return;
        }
        let command = flags.contains(NSEventModifierFlags::Command) && !flags.contains(NSEventModifierFlags::Option);
        let link = match spot_at(view, location).filter(|_| command) {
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
                self.files.borrow_mut().clear();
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

    /// Whether ⌘-click at `point` opens something.
    fn link_at(&self, view: &TerminalView, point: Point) -> bool {
        let (url, word) = {
            let Some(screen) = view.ivars().screen.snapshot() else {
                return false;
            };
            (links::url_at(&screen.rows, point), links::path_at(&screen.rows, point))
        };
        if url.is_some() {
            return true;
        }
        let Some(file) = word else { return false };
        let named = named_at(view, &file.path, point);
        if let Some(found) = self.files.borrow().get(&named) {
            return matches!(found, FileLookup::Found(_));
        }
        self.look_up(view, named);
        false
    }

    /// Looks for the file at `named` on the preview lane, so that a pointer over a terminal's output never holds up a
    /// save (E331); the pointer turns into a hand once it is found.
    fn look_up(&self, view: &TerminalView, named: PathBuf) {
        self.files.borrow_mut().insert(named.clone(), FileLookup::Pending);
        let id = view.id();
        let path = named.clone();
        let result_path = named.clone();
        let queued = ide_core::lane::PREVIEW.ask(
            move || existing_file(&path),
            move |result| {
                let Some(found) = result else { return };
                main_soon(move || {
                    let Some(view) = super::find(id) else { return };
                    let mouse = &view.ivars().mouse;
                    {
                        let mut files = mouse.files.borrow_mut();
                        let Some(entry @ FileLookup::Pending) = files.get_mut(&result_path) else {
                            return;
                        };
                        *entry = found.map_or(FileLookup::Missing, FileLookup::Found);
                    }
                    mouse.hover.set(None);
                    mouse.update_pointer(&view, NSEvent::modifierFlags_class(), None);
                });
            },
        );
        if queued.is_err() {
            self.files.borrow_mut().remove(&named);
            ide_core::diag::report("looking for a file under the pointer", "the preview lane is full");
        }
    }

    /// Opens the link or file at `point`; whether there was one.
    fn open_link(&self, view: &TerminalView, point: Point) -> bool {
        let (url, word) = {
            let Some(screen) = view.ivars().screen.snapshot() else {
                return false;
            };
            (links::url_at(&screen.rows, point), links::path_at(&screen.rows, point))
        };
        if let Some(url) = url {
            crate::link_policy::open(view, &url);
            return true;
        }
        let Some(file) = word else { return false };
        let (line, column) = (file.line.unwrap_or(1), file.column.unwrap_or(1));
        let named = named_at(view, &file.path, point);
        let window = view.window_id();
        let cached = {
            let files = self.files.borrow();
            match files.get(&named) {
                Some(FileLookup::Found(path)) => Some(path.clone()),
                Some(FileLookup::Missing) => return false,
                _ => None,
            }
        };
        if let Some(path) = cached {
            super::host().opened(window, super::Opened::File { path, line, column });
            return true;
        }
        let id = view.id();
        LINK_OPEN
            .ask(
                move || existing_file(&named),
                move |path| {
                    if let Some(path) = path.flatten() {
                        main_soon(move || {
                            if super::find(id).is_some_and(|view| view.window_id() == window) {
                                super::host().opened(window, super::Opened::File { path, line, column });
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
    path.canonicalize().ok().filter(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_turns_become_whole_lines_toward_zero() {
        assert_eq!(whole_lines(2.7), 2);
        assert_eq!(whole_lines(-2.7), -2);
        assert_eq!(whole_lines(0.4), 0);
        assert_eq!(whole_lines(1e9), 10_000);
    }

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
