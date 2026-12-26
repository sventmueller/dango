//! The search the user runs on a session's screen and history (F104): its matches, the one shown, and the steps of a
//! new search, between which whoever runs it lets go of the screen.

use ide_core::explain::Explained;
use ide_vt::search::{self, Match, Options, Regex, Scan};

use super::Own;
use crate::shown::Found;

const MOST_MATCHES: usize = 10_000;

/// How many rows a step reads while it holds the screen, some hundred microseconds of a wide window.
const STEP_ROWS: usize = 256;

/// Hears what a search found once it is through.
pub(crate) type Hears = Box<dyn FnOnce(Found) + Send>;

/// The search the user runs: the one whose matches are known, and the one still going through the rows.
#[derive(Debug, Default)]
pub(crate) struct Find {
    known: Option<Known>,
    running: Option<Running>,
    /// Counts the searches begun, which gives each its number.
    begun: u64,
}

/// A search with its matches and the one shown.
#[derive(Debug)]
struct Known {
    pattern: String,
    options: Options,
    /// The screen the matches are on.
    screen: Screen,
    matches: Vec<Match>,
    current: Option<usize>,
}

/// A search on its way.
struct Running {
    number: u64,
    pattern: String,
    options: Options,
    /// How many matches on from the first one the user asked for meanwhile, back where negative.
    steps: isize,
    hears: Option<Hears>,
}

impl std::fmt::Debug for Running {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Running")
            .field("number", &self.number)
            .field("pattern", &self.pattern)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub(crate) enum Asked {
    /// The matches are known, and this one shows.
    Shown(Found),
    /// A new search, which the caller takes through its steps.
    Begun(Search),
    /// The search runs already and shows the match when it is through.
    Joined,
}

/// A new search as whoever runs it holds it, apart from the screen.
#[derive(Debug)]
pub(crate) struct Search {
    number: u64,
    expression: Regex,
    /// The rows read so far, with the screen they are of; none before the first step.
    scan: Option<(Screen, Scan)>,
}

/// Which screen a search reads, whose rows keep their numbers while it stays the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Screen {
    resizes: u64,
    alternate: bool,
}

impl Screen {
    fn of(own: &Own) -> Screen {
        Screen {
            resizes: own.resizes,
            alternate: own.input_modes().alternate_screen,
        }
    }
}

/// How a step of a search ended.
pub(crate) enum Step {
    /// More rows are left.
    More,
    /// It is through; the first match shows, and whoever asked last hears of it, if someone does.
    Done(Found, Option<Hears>),
    /// Another search took its place, or the user ended it.
    Stale,
}

impl Search {
    /// Reads the next rows of the screen in `own`, or shows what was found once all are searched.
    pub(crate) fn read(&mut self, own: &mut Own) -> Step {
        if own
            .find
            .running
            .as_ref()
            .is_none_or(|running| running.number != self.number)
        {
            return Step::Stale;
        }
        let screen = Screen::of(own);
        let grid = own.terminal.grid();
        let mut scan = match self.scan.take() {
            Some((read, scan)) if read == screen => scan,
            _ => Scan::new(grid, MOST_MATCHES),
        };
        if scan.is_done() {
            return own.found(screen, scan.into_matches());
        }
        scan.read(grid, STEP_ROWS);
        self.scan = Some((screen, scan));
        Step::More
    }

    /// Searches the rows the last `read` took, without the screen.
    pub(crate) fn search(&mut self) {
        if let Some((_, scan)) = &mut self.scan {
            scan.search(&self.expression);
        }
    }
}

impl Find {
    /// The matches name cells that no longer hold what they did, so they go; a search on its way holds none.
    pub(crate) fn forget_matches(&mut self) {
        self.known = None;
    }

    /// Has `hears` hear what the running search finds, in place of whoever asked before; it comes back when none runs.
    pub(crate) fn tell(&mut self, hears: Hears) -> Result<(), Hears> {
        match &mut self.running {
            Some(running) => {
                running.hears = Some(hears);
                Ok(())
            }
            None => Err(hears),
        }
    }
}

impl Own {
    /// Shows the next match of `pattern` after the one shown, or the previous one, if its matches are known; a pattern
    /// or options other than before begin a new search in place of the last.
    pub(crate) fn find(&mut self, pattern: &str, options: Options, forward: bool) -> Result<Asked, Explained> {
        let step = if forward { 1 } else { -1 };
        if let Some(running) = &mut self.find.running
            && running.pattern == pattern
            && running.options == options
        {
            running.steps += step;
            return Ok(Asked::Joined);
        }
        self.find.running = None;
        if let Some(known) = &self.find.known
            && known.pattern == pattern
            && known.options == options
            && known.screen == Screen::of(self)
        {
            return Ok(Asked::Shown(self.show_match(step)));
        }
        let expression = search::compile(pattern, options).map_err(|error| Explained(error.to_string()))?;
        if pattern.is_empty() {
            self.find.known = None;
            self.selection = None;
            return Ok(Asked::Shown(Found::default()));
        }
        self.find.known = None;
        self.find.begun += 1;
        let number = self.find.begun;
        self.find.running = Some(Running {
            number,
            pattern: pattern.to_string(),
            options,
            steps: 0,
            hears: None,
        });
        Ok(Asked::Begun(Search {
            number,
            expression,
            scan: None,
        }))
    }

    /// The running search found `matches` on `screen`: the first one shows, or the one the user went on to meanwhile.
    fn found(&mut self, screen: Screen, matches: Vec<Match>) -> Step {
        let Some(running) = self.find.running.take() else {
            return Step::Stale;
        };
        self.find.known = Some(Known {
            pattern: running.pattern,
            options: running.options,
            screen,
            matches,
            current: None,
        });
        Step::Done(self.show_match(running.steps), running.hears)
    }

    /// Shows the match `steps` on from the one shown, selected and scrolled into view; a new search starts at the
    /// newest match at or above the view's bottom, looking back from what shows. How many matches there are and which
    /// one shows.
    fn show_match(&mut self, steps: isize) -> Found {
        let grid = self.terminal.grid();
        let bottom = grid.global_of_view(0) + grid.lines() as u64;
        let Some(known) = self.find.known.as_mut() else {
            return Found::default();
        };
        let count = known.matches.len();
        if count == 0 {
            self.selection = None;
            return Found { count, current: None };
        }
        let from = known.current.unwrap_or_else(|| {
            known
                .matches
                .iter()
                .rposition(|hit| hit.start.line < bottom)
                .unwrap_or(count - 1)
        });
        let next = stepped(from, steps, count);
        known.current = Some(next);
        let hit = known.matches[next];
        self.selection = Some(ide_vt::selection::Selection {
            kind: ide_vt::selection::Kind::Simple,
            start: (hit.start, ide_vt::selection::Side::Left),
            end: (hit.end, ide_vt::selection::Side::Right),
        });
        self.unfold_line(hit.start.line);
        let grid = self.terminal.grid_mut();
        if grid.view_of_global(hit.start.line).is_none() {
            let middle = grid.lines() as u64 / 2;
            grid.scroll_view_to(hit.start.line.saturating_sub(middle));
        }
        Found {
            count,
            current: Some(next),
        }
    }

    /// The rows the search's matches start on, none while the other screen shows.
    pub(crate) fn search_lines(&self) -> Vec<u64> {
        self.find
            .known
            .as_ref()
            .filter(|known| known.screen == Screen::of(self))
            .map(|known| known.matches.iter().map(|hit| hit.start.line).collect())
            .unwrap_or_default()
    }

    /// Ends the search and its highlight.
    pub(crate) fn end_find(&mut self) {
        let running = self.find.running.take().is_some();
        if self.find.known.take().is_some() || running {
            self.selection = None;
        }
    }
}

/// The match `steps` on from match `from` of `count`, around the ends.
fn stepped(from: usize, steps: isize, count: usize) -> usize {
    let count = count.max(1);
    let on = steps.unsigned_abs() % count;
    if steps < 0 {
        (from + count - on) % count
    } else {
        (from + on) % count
    }
}

#[cfg(test)]
mod tests;
