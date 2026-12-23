//! What the mouse means in a terminal view, without AppKit: which cell it is over, what a press begins, how far a
//! selection reaches and what a program that follows the mouse hears.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_terminal::{CellSide, MouseButton, Point, SelectionKind};
use ide_ui_terminal_render::render::clamp_to;

/// Where an event happened on the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    /// The nearest cell.
    pub(crate) point: Point,
    pub(crate) side: CellSide,
    /// How far beyond the lines the pointer is, in points: negative above them, positive below, else 0.
    pub(crate) beyond: f64,
}

impl Spot {
    /// The spot at `column` and `line`, counted in cells of `cell_height` points, of a grid of `columns` and `lines`.
    pub(crate) fn at((column, line): (f64, f64), (columns, lines): (usize, usize), cell_height: f64) -> Spot {
        let side = if column >= columns as f64 || (column >= 0.0 && column.fract() >= 0.5) {
            CellSide::Right
        } else {
            CellSide::Left
        };
        Spot {
            point: Point {
                line: clamp_to(line.floor(), lines.saturating_sub(1)),
                column: clamp_to(column.floor(), columns.saturating_sub(1)),
            },
            side,
            beyond: if line < 0.0 {
                line * cell_height
            } else {
                (line - lines as f64).max(0.0) * cell_height
            },
        }
    }
}

/// The modifier keys held during a press that decide what it does.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Held {
    pub(crate) shift: bool,
    pub(crate) option: bool,
    pub(crate) command: bool,
}

impl Held {
    /// Whether the press may open what is under the pointer.
    pub(crate) fn opens(self) -> bool {
        self.command && !self.option
    }
}

/// What a press of the left button begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    /// The program hears of it.
    Report,
    /// A selection of this kind that exists at once.
    Select(SelectionKind),
    /// A selection of this kind once the mouse moves.
    Begin(SelectionKind),
    /// The selection that is there reaches up to here.
    Extend,
}

impl Press {
    /// What the press number `clicks` in a row does. ⌥ keeps the mouse with the terminal where the program
    /// `takes_mouse`; a rectangle then needs ⌘ too.
    pub(crate) fn of(
        clicks: isize,
        held: Held,
        takes_mouse: impl Fn() -> bool,
        selected: impl FnOnce() -> bool,
    ) -> Press {
        if !held.option && takes_mouse() {
            return Press::Report;
        }
        match clicks {
            2 => Press::Select(SelectionKind::Word),
            3.. => Press::Select(SelectionKind::Line),
            _ if held.shift && selected() => Press::Extend,
            _ if held.option && (held.command || !takes_mouse()) => Press::Begin(SelectionKind::Block),
            _ => Press::Begin(SelectionKind::Simple),
        }
    }
}

/// A selection the pressed button is making.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Drag {
    pub(crate) origin: Point,
    pub(crate) side: CellSide,
    pub(crate) kind: SelectionKind,
    /// The selection exists; a plain click starts one only once the mouse moves.
    pub(crate) started: bool,
    last: Option<(Point, CellSide)>,
}

impl Drag {
    pub(crate) fn new(spot: Spot, kind: SelectionKind, started: bool) -> Drag {
        Drag {
            origin: spot.point,
            side: spot.side,
            kind,
            started,
            last: None,
        }
    }

    /// The pointer moved to `spot`; whether the selection reaches elsewhere now.
    pub(crate) fn reach(&mut self, spot: Spot) -> bool {
        let end = Some((spot.point, spot.side));
        std::mem::replace(&mut self.last, end) != end
    }
}

/// How a selection dragged `beyond` the lines of a grid of `lines` scrolls on: by how many lines, faster the farther
/// the pointer is, and the line it then reaches; none once the pointer is back.
pub(crate) fn scroll_on(beyond: f64, cell_height: f64, lines: u16) -> Option<(i32, usize)> {
    if beyond == 0.0 {
        return None;
    }
    let step = 1 + whole_lines((beyond / cell_height).abs()).min(9);
    Some(if beyond < 0.0 {
        (step, 0)
    } else {
        (-step, usize::from(lines).saturating_sub(1))
    })
}

/// Whole lines out of `lines`, at most ten thousand either way.
fn whole_lines(lines: f64) -> i32 {
    let count = i32::try_from(clamp_to(lines.abs().trunc(), 10_000)).unwrap_or(0);
    if lines < 0.0 { -count } else { count }
}

/// The turns of the wheel not yet a whole line.
#[derive(Default)]
pub(crate) struct Wheel(Cell<f64>);

impl Wheel {
    /// The whole lines the wheel made with `lines` more.
    pub(crate) fn turn(&self, lines: f64) -> i32 {
        let total = self.0.get() + lines;
        let whole = whole_lines(total);
        self.0.set(total - f64::from(whole));
        whole
    }
}

/// What a program that takes the mouse was told of it.
#[derive(Default)]
pub(crate) struct Told {
    button: Cell<Option<MouseButton>>,
    cell: Cell<Option<Point>>,
}

impl Told {
    /// The button it knows as held.
    pub(crate) fn held(&self) -> Option<MouseButton> {
        self.button.get()
    }

    pub(crate) fn pressed(&self, button: MouseButton) {
        self.button.set(Some(button));
    }

    /// The button it knows as held comes up.
    pub(crate) fn released(&self) -> Option<MouseButton> {
        self.button.take()
    }

    /// The pointer is at `point`; whether that is another cell than the last.
    pub(crate) fn moved(&self, point: Point) -> bool {
        self.cell.replace(Some(point)) != Some(point)
    }
}

/// What is known of a path under the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lookup {
    /// It is being looked for.
    Pending,
    Missing,
    Found(PathBuf),
}

/// The paths looked for while ⌘ is held.
#[derive(Default)]
pub(crate) struct Lookups(RefCell<HashMap<PathBuf, Lookup>>);

impl Lookups {
    pub(crate) fn of(&self, named: &Path) -> Option<Lookup> {
        self.0.borrow().get(named).cloned()
    }

    pub(crate) fn begin(&self, named: PathBuf) {
        self.0.borrow_mut().insert(named, Lookup::Pending);
    }

    /// The file `named` is, if any; whether anyone still waits for it.
    pub(crate) fn answer(&self, named: &Path, file: Option<PathBuf>) -> bool {
        let mut known = self.0.borrow_mut();
        let Some(entry @ Lookup::Pending) = known.get_mut(named) else {
            return false;
        };
        *entry = file.map_or(Lookup::Missing, Lookup::Found);
        true
    }

    /// `named` cannot be looked for now; the next look may.
    pub(crate) fn give_up(&self, named: &Path) {
        self.0.borrow_mut().remove(named);
    }

    pub(crate) fn clear(&self) {
        self.0.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests;
