//! The nesting depth of brackets, and whether a bracket has a partner (E351).
//!
//! Each lexed line keeps its `Balance`: per kind of bracket, how many closing ones in it find no partner in the line
//! and how many opening ones stay open after it. From these, `Depths` keeps the brackets each line starts inside of
//! and how many brackets still open in front of a line the lines from it to the end close; an edit only marks those
//! of the lines it can change, and they are worked out again from the nearest known one when a range is asked for.

use std::ops::Range;

use super::{Bracket, Line, LineEdit, splice_lines};

/// Round, square and curly brackets.
const KINDS: usize = 3;

fn kind_of(ch: u8) -> Option<(usize, bool)> {
    match ch {
        b'(' => Some((0, true)),
        b')' => Some((0, false)),
        b'[' => Some((1, true)),
        b']' => Some((1, false)),
        b'{' => Some((2, true)),
        b'}' => Some((2, false)),
        _ => None,
    }
}

/// What a line does to the brackets open in front of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Balance {
    /// Closing brackets without a partner in the line, which close brackets open in front of it.
    closes: [u32; KINDS],
    /// Opening brackets without a partner in the line.
    opens: [u32; KINDS],
}

impl Balance {
    pub(crate) fn of(brackets: &[Bracket]) -> Balance {
        let mut balance = Balance::default();
        for bracket in brackets {
            let Some((kind, open)) = kind_of(bracket.ch) else {
                continue;
            };
            if open {
                balance.opens[kind] += 1;
            } else if balance.opens[kind] > 0 {
                balance.opens[kind] -= 1;
            } else {
                balance.closes[kind] += 1;
            }
        }
        balance
    }

    /// What this line followed by a line of `next` do together.
    fn then(self, next: Balance) -> Balance {
        Balance {
            closes: std::array::from_fn(|k| self.closes[k] + next.closes[k].saturating_sub(self.opens[k])),
            opens: std::array::from_fn(|k| next.opens[k] + self.opens[k].saturating_sub(next.closes[k])),
        }
    }

    /// What `range` of `lines` do together, if all of them are lexed.
    pub(crate) fn of_lines(lines: &[Option<Line>], mut range: Range<usize>) -> Option<Balance> {
        range.try_fold(Balance::default(), |sum, n| Some(sum.then(balance(lines, n)?)))
    }
}

/// Counts per kind of bracket, and whether every line they were counted over is lexed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Counts {
    n: [u32; KINDS],
    lexed: bool,
}

const START: Counts = Counts {
    n: [0; KINDS],
    lexed: true,
};

/// Whether a bracket has a partner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Partner {
    /// It has one.
    Found,
    /// It has none, which is certain: every line it could be in is lexed from its true state.
    Missing,
    /// Not decided yet, or not decidable, as when a line too long to lex lies where the partner could be.
    Unknown,
}

/// A bracket outside strings and comments, with its depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BracketDepth {
    /// The UTF-16 column in its line.
    pub column: u32,
    /// How many brackets are open around it, itself included for an opening one and its partner for a closing one;
    /// 0 for a closing one without a partner.
    pub depth: u32,
    /// Whether it has a partner.
    pub partner: Partner,
}

/// The brackets open at each line's start and those its lines to the end close, for the lines known so far.
#[derive(Debug, Clone, Default)]
pub(crate) struct Depths {
    /// The brackets open at the start of each line, right for lines `..before_known`.
    before: Vec<Option<Counts>>,
    before_known: usize,
    /// The brackets open in front of each line that the lines from it to the end close, right for the last
    /// `after_known` lines.
    after: Vec<Option<Counts>>,
    after_known: usize,
}

impl Depths {
    pub(crate) fn new(line_count: usize) -> Depths {
        Depths {
            before: vec![None; line_count],
            before_known: 0,
            after: vec![None; line_count],
            after_known: 0,
        }
    }

    /// The lines of `edits` were replaced, one edit after the other.
    pub(crate) fn edited(&mut self, edits: &[LineEdit]) {
        for edit in edits {
            splice_lines(&mut self.before, std::slice::from_ref(edit));
            splice_lines(&mut self.after, std::slice::from_ref(edit));
            self.before_known = self.before_known.min(edit.first).min(self.before.len());
            let below = self.after.len().saturating_sub(edit.first + edit.added);
            self.after_known = self.after_known.min(below);
        }
    }

    /// Line `n` has a new balance.
    pub(crate) fn changed(&mut self, n: usize) {
        self.before_known = self.before_known.min(n + 1);
        self.after_known = self.after_known.min(self.after.len().saturating_sub(n + 1));
    }

    /// Works out what `depths` needs for `range` of `lines`: the brackets open at the start of each line of it, and
    /// those the lines below each close.
    pub(crate) fn prepare(&mut self, lines: &[Option<Line>], range: Range<usize>) {
        let len = self.before.len().min(lines.len());
        let end = range.end.min(len);
        let start = range.start.min(end);
        if start == end {
            return;
        }
        while self.before_known < end {
            let at = self.before_known;
            let counts = match at.checked_sub(1) {
                None => START,
                Some(previous) => open_after(self.before[previous].unwrap_or_default(), balance(lines, previous)),
            };
            self.before[at] = Some(counts);
            self.before_known += 1;
        }
        let len = self.after.len();
        while len - self.after_known > start {
            let at = len - self.after_known - 1;
            let below = if at + 1 < len {
                self.after[at + 1].unwrap_or_default()
            } else {
                START
            };
            self.after[at] = Some(closed_by(balance(lines, at), below));
            self.after_known += 1;
        }
    }

    /// The brackets open at the start of line `n`, if `prepare` worked them out.
    fn before(&self, n: usize) -> Option<Counts> {
        if n < self.before_known {
            self.before.get(n).copied().flatten()
        } else {
            None
        }
    }

    /// The brackets open in front of line `n` that the lines from it to the end close, if `prepare` worked them out;
    /// `n` may be the line count.
    fn after(&self, n: usize) -> Option<Counts> {
        let len = self.after.len();
        if n >= len {
            Some(START)
        } else if n >= len - self.after_known {
            self.after[n]
        } else {
            None
        }
    }

    /// The brackets of `range` of `lines` with their depth, as far as `prepare` worked out what they need;
    /// `true_until` is the count of lines lexed from their true state.
    pub(crate) fn depths(
        &self,
        lines: &[Option<Line>],
        range: Range<usize>,
        true_until: usize,
    ) -> Vec<Vec<BracketDepth>> {
        let len = self.before.len().min(lines.len());
        let end = range.end.min(len);
        let start = range.start.min(end);
        let ends_true = true_until >= len;
        (start..end)
            .map(|n| match (&lines[n], self.before(n), self.after(n + 1)) {
                (Some(line), Some(before), Some(after)) if line.balance.is_some() && !line.brackets.is_empty() => {
                    let context = Context {
                        before,
                        after,
                        before_true: before.lexed && n < true_until,
                        after_true: after.lexed && ends_true,
                    };
                    line_depths(&line.brackets, &context)
                }
                _ => Vec::new(),
            })
            .collect()
    }
}

/// The balance of line `n`, if it is lexed.
fn balance(lines: &[Option<Line>], n: usize) -> Option<Balance> {
    lines.get(n).and_then(Option::as_ref).and_then(|line| line.balance)
}

/// `counts` open in front of a line of `balance`, and those open after it.
fn open_after(counts: Counts, balance: Option<Balance>) -> Counts {
    match balance {
        Some(balance) => Counts {
            n: std::array::from_fn(|k| counts.n[k].saturating_sub(balance.closes[k]) + balance.opens[k]),
            lexed: counts.lexed,
        },
        None => Counts {
            n: counts.n,
            lexed: false,
        },
    }
}

/// What a line of `balance` and the lines below it, which close `below`, close of the brackets open in front of it.
fn closed_by(balance: Option<Balance>, below: Counts) -> Counts {
    match balance {
        Some(balance) => Counts {
            n: std::array::from_fn(|k| balance.closes[k] + below.n[k].saturating_sub(balance.opens[k])),
            lexed: below.lexed,
        },
        None => Counts {
            n: below.n,
            lexed: false,
        },
    }
}

/// What a line's brackets depend on outside it.
struct Context {
    /// The brackets open at the line's start.
    before: Counts,
    /// The brackets open after the line that the lines below close.
    after: Counts,
    /// Whether every line in front, and the line itself, is lexed from its true state.
    before_true: bool,
    /// Whether every line from this one to the end is lexed from its true state.
    after_true: bool,
}

/// The depth of each of `brackets`, a line's, in `context`.
fn line_depths(brackets: &[Bracket], context: &Context) -> Vec<BracketDepth> {
    let mut open = context.before.n;
    let mut total: u32 = open.iter().fold(0, |sum, n| sum.saturating_add(*n));
    let mut stacks: [Vec<usize>; KINDS] = Default::default();
    let mut depths: Vec<BracketDepth> = Vec::with_capacity(brackets.len());
    for bracket in brackets {
        let Some((kind, opening)) = kind_of(bracket.ch) else {
            continue;
        };
        let (depth, partner) = if opening {
            stacks[kind].push(depths.len());
            total = total.saturating_add(1);
            (total, Partner::Unknown)
        } else if let Some(index) = stacks[kind].pop() {
            depths[index].partner = Partner::Found;
            total = total.saturating_sub(1);
            (total + 1, Partner::Found)
        } else if open[kind] > 0 {
            open[kind] -= 1;
            total = total.saturating_sub(1);
            (total + 1, Partner::Found)
        } else if context.before_true {
            (0, Partner::Missing)
        } else {
            (0, Partner::Unknown)
        };
        depths.push(BracketDepth {
            column: bracket.utf16,
            depth,
            partner,
        });
    }
    for (kind, stack) in stacks.iter().enumerate() {
        let closed = usize::try_from(context.after.n[kind])
            .unwrap_or(usize::MAX)
            .min(stack.len());
        let (unclosed, closed_below) = stack.split_at(stack.len() - closed);
        for &index in closed_below {
            if context.after.lexed {
                depths[index].partner = Partner::Found;
            }
        }
        for &index in unclosed {
            if context.after_true {
                depths[index].partner = Partner::Missing;
            }
        }
    }
    if !context.before.lexed {
        // The depths count from a guess of what is open in front of the line.
        for depth in &mut depths {
            depth.partner = Partner::Unknown;
        }
    }
    depths
}

#[cfg(test)]
mod tests;
