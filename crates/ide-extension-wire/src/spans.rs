//! Coloured pieces of a text, packed for the way: twelve bytes each.

/// A piece of a document's text and the capture that names its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The first byte.
    pub start: u32,
    /// The byte after the last.
    pub end: u32,
    /// The place of the capture's name in the grammar's list.
    pub capture: u32,
}

const PACKED: usize = 12;

impl Span {
    pub fn pack(spans: &[Span]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(spans.len() * PACKED);
        for span in spans {
            for number in [span.start, span.end, span.capture] {
                bytes.extend(number.to_le_bytes());
            }
        }
        bytes
    }

    /// The spans in `bytes`, for a text of `length` bytes and a grammar with `captures` names; none when they are not
    /// in order, overlap, or name what is not there.
    pub fn unpack(bytes: &[u8], length: usize, captures: usize) -> Option<Vec<Span>> {
        let (packed, rest) = bytes.as_chunks::<PACKED>();
        if !rest.is_empty() || packed.len() > crate::limits::SPANS {
            return None;
        }
        let mut end = 0;
        let mut spans = Vec::with_capacity(packed.len());
        for [a, b, c, d, e, f, g, h, i, j, k, l] in packed {
            let span = Span {
                start: u32::from_le_bytes([*a, *b, *c, *d]),
                end: u32::from_le_bytes([*e, *f, *g, *h]),
                capture: u32::from_le_bytes([*i, *j, *k, *l]),
            };
            let fits = span.start >= end
                && span.end > span.start
                && span.end as usize <= length
                && (span.capture as usize) < captures;
            if !fits {
                return None;
            }
            end = span.end;
            spans.push(span);
        }
        Some(spans)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_come_back_only_if_they_fit_the_text_and_the_grammar() {
        let span = |start, end, capture| Span { start, end, capture };
        let good = [span(0, 2, 1), span(2, 3, 0), span(7, 9, 1)];
        assert_eq!(Span::unpack(&Span::pack(&good), 9, 2), Some(good.to_vec()));
        for bad in [
            vec![span(0, 10, 0)],
            vec![span(3, 3, 0)],
            vec![span(4, 3, 0)],
            vec![span(0, 1, 2)],
            vec![span(0, 4, 0), span(3, 5, 0)],
            vec![span(5, 6, 0), span(0, 1, 0)],
        ] {
            assert_eq!(Span::unpack(&Span::pack(&bad), 9, 2), None, "{bad:?}");
        }
        assert_eq!(Span::unpack(&[0; 13], 9, 2), None);
    }
}
