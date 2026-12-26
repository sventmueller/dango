//! Searching the screen and its history (F104): a regular expression or plain text, with or without case and at
//! word boundaries, over logical lines, so a match may span rows that wrapped. Matches are anchored in global line
//! numbers like a selection.

use std::collections::VecDeque;

pub use regex::Regex;
use regex::RegexBuilder;

use crate::cell::{CellFlags, Row};
use crate::grid::Grid;
use crate::selection::Anchor;

/// How to search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// The pattern is a regular expression, else plain text.
    pub regex: bool,
    /// Upper and lower case count.
    pub case_sensitive: bool,
    pub whole_word: bool,
}

/// A match, first to last cell inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub start: Anchor,
    pub end: Anchor,
}

/// The expression `pattern` stands for with `options`; an error for an invalid regular expression.
pub fn compile(pattern: &str, options: Options) -> Result<Regex, regex::Error> {
    let body = if options.regex {
        pattern.to_string()
    } else {
        regex::escape(pattern)
    };
    let body = if options.whole_word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    RegexBuilder::new(&body)
        .case_insensitive(!options.case_sensitive)
        .size_limit(1 << 20)
        .build()
}

/// Every match of `expression` in `grid`, oldest first; at most the newest `limit`.
pub fn find_all(grid: &Grid, expression: &Regex, limit: usize) -> Vec<Match> {
    let mut scan = Scan::new(grid, limit);
    while !scan.is_done() {
        scan.read(grid, STEP);
        scan.search(expression);
    }
    scan.into_matches()
}

/// How many rows `find_all` reads before it searches them.
const STEP: usize = 256;

/// A search for all matches in steps: [`Scan::read`] needs the grid and takes a bounded number of rows,
/// [`Scan::search`] works on what was read, so a caller that shares the grid lets go of it in between. It covers the
/// rows the grid held at its start; output that comes meanwhile is left out, and rows the history drops before they
/// are read are skipped. A grid that rewraps gives its rows other numbers, so its search starts anew.
#[derive(Debug)]
pub struct Scan {
    /// The global number of the row to read next, and of the first one left out.
    next: u64,
    end: u64,
    /// The logical line whose rows are not all read yet.
    open: Line,
    /// The logical lines read and not searched yet.
    lines: Vec<Line>,
    found: VecDeque<Match>,
    limit: usize,
}

/// The text of a logical line and the cell of every character.
#[derive(Debug, Default)]
struct Line {
    text: String,
    places: Vec<Place>,
}

#[derive(Debug, Clone, Copy)]
struct Place {
    /// Where the character starts in the text.
    byte: usize,
    cell: Anchor,
    /// The spacer of a wide character follows, which a match covers with it.
    wide: bool,
}

impl Scan {
    /// A search of the rows `grid` holds now, for at most `limit` matches, the newest ones.
    pub fn new(grid: &Grid, limit: usize) -> Scan {
        Scan {
            next: grid.dropped(),
            end: grid.global(grid.history().len() + grid.lines()),
            open: Line::default(),
            lines: Vec::new(),
            found: VecDeque::new(),
            limit,
        }
    }

    /// Whether all matches are found.
    pub fn is_done(&self) -> bool {
        self.lines.is_empty() && self.next >= self.end
    }

    /// Reads up to `rows` more rows of `grid`.
    pub fn read(&mut self, grid: &Grid, rows: usize) {
        if grid.dropped() > self.next {
            self.next = grid.dropped();
            self.open = Line::default();
        }
        let left = usize::try_from(self.end.saturating_sub(self.next)).unwrap_or(usize::MAX);
        let wanted = rows.min(left);
        let from = usize::try_from(self.next.saturating_sub(grid.dropped())).unwrap_or(usize::MAX);
        let mut read = 0;
        for row in grid.rows_from(from).take(wanted) {
            self.open.push(&row, self.next);
            self.next += 1;
            read += 1;
            if !row.wrapped() {
                self.lines.push(std::mem::take(&mut self.open));
            }
        }
        if read < wanted {
            self.next = self.end;
        }
        if self.next >= self.end && !self.open.places.is_empty() {
            self.lines.push(std::mem::take(&mut self.open));
        }
    }

    /// Searches the logical lines read since the last call for `expression`.
    pub fn search(&mut self, expression: &Regex) {
        for line in std::mem::take(&mut self.lines) {
            for hit in line.matches(expression) {
                self.found.push_back(hit);
                if self.found.len() > self.limit {
                    self.found.pop_front();
                }
            }
        }
    }

    /// The matches found, oldest first.
    pub fn into_matches(self) -> Vec<Match> {
        self.found.into()
    }
}

impl Line {
    /// Adds the characters of `row`, whose global number is `line`.
    fn push(&mut self, row: &Row, line: u64) {
        for (column, cell) in row.cells.iter().enumerate() {
            if cell.flags.contains(CellFlags::WIDE_SPACER) {
                if let Some(last) = self.places.last_mut()
                    && last.cell.line == line
                    && last.cell.column + 1 == column
                {
                    last.wide = true;
                }
                continue;
            }
            if cell.flags.contains(CellFlags::LEADING_WIDE_SPACER) {
                continue;
            }
            self.places.push(Place {
                byte: self.text.len(),
                cell: Anchor { line, column },
                wide: false,
            });
            self.text.push(if cell.c == '\t' { ' ' } else { cell.c });
            if cell.flags.contains(CellFlags::EXTRA)
                && let Some(extra) = row.extra(column)
            {
                self.text.push_str(&extra.zero_width);
            }
        }
    }

    fn matches<'a>(&'a self, expression: &'a Regex) -> impl Iterator<Item = Match> + 'a {
        expression.find_iter(&self.text).filter_map(|hit| {
            if hit.is_empty() {
                return None;
            }
            let start = self.places.partition_point(|place| place.byte <= hit.start());
            let end = self.places.partition_point(|place| place.byte < hit.end());
            let start = self.places.get(start.saturating_sub(1))?.cell;
            let last = self.places.get(end.saturating_sub(1))?;
            Some(Match {
                start,
                end: Anchor {
                    column: last.cell.column + usize::from(last.wide),
                    ..last.cell
                },
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{WORK, Work};
    use crate::term::{Size, Terminal};

    #[test]
    fn matches_are_found_across_wrapped_rows_and_with_options() {
        let mut terminal = Terminal::new(Size { columns: 6, lines: 3 }, 100);
        terminal.advance(b"error here\r\nError again\r\nterror\r\n");
        let grid = terminal.grid();
        let plain = compile("error", Options::default()).unwrap();
        let all = find_all(grid, &plain, 100);
        assert_eq!(all.len(), 3);
        assert_eq!((all[0].start.column, all[0].end.column), (0, 4));
        let words = compile(
            "error",
            Options {
                whole_word: true,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(find_all(grid, &words, 100).len(), 2);
        let exact = compile(
            "Error",
            Options {
                case_sensitive: true,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(find_all(grid, &exact, 100).len(), 1);
        let spanning = compile("rror h", Options::default()).unwrap();
        let hit = find_all(grid, &spanning, 100)[0];
        assert_ne!(hit.start.line, hit.end.line, "the match wraps");
        assert!(
            compile(
                "(",
                Options {
                    regex: true,
                    ..Options::default()
                }
            )
            .is_err()
        );
    }
    fn plain(pattern: &str) -> Regex {
        compile(pattern, Options::default()).unwrap()
    }

    /// A terminal whose history holds `rows` rows with a match each, all but the newest packed.
    fn filled(rows: usize) -> Terminal {
        let mut terminal = Terminal::new(Size { columns: 40, lines: 4 }, rows);
        for n in 0..rows + 3 {
            terminal.advance(format!("row {n} needle\r\n").as_bytes());
        }
        terminal.pack_history(usize::MAX);
        assert_eq!(terminal.grid().history().len(), rows);
        terminal
    }

    #[test]
    fn a_search_reads_each_row_once_and_walks_no_pages_for_it() {
        for rows in [4_000, 16_000] {
            let terminal = filled(rows);
            WORK.set(Work::default());
            let found = find_all(terminal.grid(), &plain("needle"), usize::MAX);
            let work = WORK.get();
            assert_eq!(found.len(), rows + 3);
            assert_eq!(work.copies, rows, "each row of the history once, also where it matches");
            assert!(work.looks < rows / 10, "{} looks at pages for {rows} rows", work.looks);
        }
    }

    #[test]
    fn steps_find_what_one_pass_finds_with_lines_that_span_them_and_wide_characters() {
        let mut terminal = Terminal::new(Size { columns: 5, lines: 3 }, 1_000);
        for _ in 0..20 {
            terminal.advance("ab漢字 needle and 漢字\r\n".as_bytes());
        }
        let grid = terminal.grid();
        for pattern in ["needle", "漢字", "字"] {
            let expression = plain(pattern);
            let whole = find_all(grid, &expression, 1_000);
            let mut scan = Scan::new(grid, 1_000);
            while !scan.is_done() {
                scan.read(grid, 1);
                scan.search(&expression);
            }
            assert_eq!(whole.len(), if pattern == "needle" { 20 } else { 40 }, "{pattern}");
            assert_eq!(scan.into_matches(), whole, "{pattern}");
        }
        let hit = find_all(grid, &plain("字"), 1)[0];
        assert_eq!(
            (hit.end.line, hit.end.column),
            (hit.start.line, hit.start.column + 1),
            "both cells of the wide character"
        );
    }

    #[test]
    fn output_and_dropped_rows_between_the_steps_neither_prolong_a_search_nor_shift_its_matches() {
        let mut terminal = filled(100);
        let expression = plain("needle");
        let mut scan = Scan::new(terminal.grid(), 1_000);
        scan.read(terminal.grid(), 10);
        scan.search(&expression);
        for _ in 0..30 {
            terminal.advance(b"later needle\r\n");
        }
        while !scan.is_done() {
            scan.read(terminal.grid(), 10);
            scan.search(&expression);
        }
        let grid = terminal.grid();
        let found = scan.into_matches();
        assert_eq!(
            found.len(),
            10 + 104 - 30,
            "ten before the rows went, then the rows of the start still there"
        );
        for hit in found.iter().filter(|hit| hit.start.line >= grid.dropped()) {
            let text = grid.row_global(hit.start.line).unwrap().text();
            assert!(text.contains("needle"), "{text}");
        }
    }

    #[test]
    fn a_search_keeps_the_newest_up_to_its_limit_and_stops_where_the_history_was_cleared() {
        let mut terminal = filled(1_000);
        let expression = plain("needle");
        let all = find_all(terminal.grid(), &expression, usize::MAX);
        assert_eq!(find_all(terminal.grid(), &expression, 7), all[all.len() - 7..]);
        let mut scan = Scan::new(terminal.grid(), usize::MAX);
        scan.read(terminal.grid(), 10);
        terminal.clear_for_user(true);
        while !scan.is_done() {
            scan.search(&expression);
            scan.read(terminal.grid(), 10);
        }
        assert_eq!(scan.into_matches().len(), 10);
    }
}
