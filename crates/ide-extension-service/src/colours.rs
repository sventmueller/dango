//! From the captures a query finds to pieces of text that do not overlap.

use std::cmp::Reverse;
use std::ops::Range;

use ide_extension_wire::Span;

/// A capture as the query found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) pattern: usize,
    pub(crate) capture: u32,
}

/// The pieces of `range` with the capture that colours each: the innermost one, and of several on the same text the one
/// whose pattern stands last in the query, as the queries of extensions expect.
pub(crate) fn flatten(mut found: Vec<Found>, range: Range<u32>) -> Vec<Span> {
    found.sort_by_key(|one| (one.start, Reverse(one.end), one.pattern));
    let mut spans = Vec::new();
    let mut open: Vec<Found> = Vec::new();
    let mut at = range.start;
    let mut upto = |at: &mut u32, end: u32, capture: u32| {
        let end = end.min(range.end);
        if end > *at {
            spans.push(Span {
                start: *at,
                end,
                capture,
            });
            *at = end;
        }
    };
    let mut close = |open: &mut Vec<Found>, at: &mut u32, next: u32| {
        while let Some(top) = open.last() {
            upto(at, top.end.min(next), top.capture);
            if top.end > next {
                break;
            }
            open.pop();
        }
        *at = (*at).max(next.min(range.end));
    };
    for one in found {
        close(&mut open, &mut at, one.start);
        open.push(one);
    }
    close(&mut open, &mut at, u32::MAX);
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(start: u32, end: u32, pattern: usize, capture: u32) -> Found {
        Found {
            start,
            end,
            pattern,
            capture,
        }
    }

    fn flat(all: &[Found], range: Range<u32>) -> Vec<(u32, u32, u32)> {
        flatten(all.to_vec(), range)
            .iter()
            .map(|span| (span.start, span.end, span.capture))
            .collect()
    }

    #[test]
    fn the_innermost_capture_colours_and_the_later_pattern_wins() {
        let string = found(2, 12, 0, 0);
        let escape = found(5, 7, 1, 1);
        assert_eq!(flat(&[escape, string], 0..20), [(2, 5, 0), (5, 7, 1), (7, 12, 0)]);
        assert_eq!(flat(&[found(2, 12, 3, 2), string], 0..20), [(2, 12, 2)]);
        assert_eq!(flat(&[string, found(12, 14, 0, 3)], 0..20), [(2, 12, 0), (12, 14, 3)]);
        assert_eq!(flat(&[string, found(15, 16, 0, 3)], 0..20), [(2, 12, 0), (15, 16, 3)]);
    }

    #[test]
    fn captures_are_cut_to_the_range() {
        assert_eq!(
            flat(&[found(0, 100, 0, 0), found(8, 12, 1, 1)], 10..20),
            [(10, 12, 1), (12, 20, 0)]
        );
        assert_eq!(flat(&[found(0, 5, 0, 0), found(30, 40, 0, 0)], 10..20), []);
        assert_eq!(flat(&[found(12, 12, 0, 0)], 10..20), []);
    }
}
