//! The simple-glyph record of OpenType's `glyf` table (§8.1 to §8.3): contours of on-curve and off-curve points,
//! walked into lines and quadratic curves. Composite glyphs and hinting are refused, and the point count is checked
//! against the decoded-size budget before any point is stored.

use super::{Op, Refusal};

/// What one decoded point costs against the budget (§8.2).
const POINT_BYTES: usize = 12;
/// The decoded-size budget of an outline, and of all outlines of a colour glyph together.
pub(crate) const BUDGET: usize = 64 << 10;

/// An outline's path, the bounds of its points (x0, y0, x1, y1; none for an empty glyph) and its decoded size.
pub(crate) type Outline = (Vec<Op>, Option<[f64; 4]>, usize);

const ON_CURVE: u8 = 1;
const X_SHORT: u8 = 1 << 1;
const Y_SHORT: u8 = 1 << 2;
const REPEAT: u8 = 1 << 3;
const X_SAME_OR_POSITIVE: u8 = 1 << 4;
const Y_SAME_OR_POSITIVE: u8 = 1 << 5;

/// The outline of the simple-glyph record `bytes` as a path in its units, with the bounds of its points (x0, y0,
/// x1, y1; none for an empty glyph) and its decoded size; `spent` is what earlier outlines of the same registration
/// used of the budget.
pub(crate) fn outline(bytes: &[u8], spent: usize) -> Result<Outline, Refusal> {
    let mut read = Reader { bytes, at: 0 };
    let contours = read.i16()?;
    if contours < 0 {
        return Err(Refusal::CompositeUnsupported);
    }
    read.skip(8)?;
    let contours = usize::try_from(contours).map_err(|_| Refusal::MalformedPayload)?;
    let mut ends = Vec::with_capacity(contours.min(bytes.len() / 2));
    for _ in 0..contours {
        let end = usize::from(read.u16()?);
        if ends.last().is_some_and(|&last| end <= last) {
            return Err(Refusal::MalformedPayload);
        }
        ends.push(end);
    }
    let instructions = read.u16()?;
    if instructions != 0 {
        return Err(Refusal::HintingUnsupported);
    }
    let points = ends.last().map_or(0, |&last| last + 1);
    let size = points * POINT_BYTES;
    if size > BUDGET || spent + size > BUDGET {
        return Err(Refusal::OutlineTooLarge);
    }
    let mut flags = Vec::with_capacity(points);
    while flags.len() < points {
        let flag = read.u8()?;
        flags.push(flag);
        if flag & REPEAT != 0 {
            let times = read.u8()?;
            for _ in 0..times {
                if flags.len() == points {
                    return Err(Refusal::MalformedPayload);
                }
                flags.push(flag);
            }
        }
    }
    let xs = read.coordinates(&flags, X_SHORT, X_SAME_OR_POSITIVE)?;
    let ys = read.coordinates(&flags, Y_SHORT, Y_SAME_OR_POSITIVE)?;
    let mut bounds: Option<[f64; 4]> = None;
    for (&x, &y) in xs.iter().zip(&ys) {
        let (x, y) = (f64::from(x), f64::from(y));
        bounds = Some(bounds.map_or([x, y, x, y], |[x0, y0, x1, y1]| {
            [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
        }));
    }
    let mut path = Vec::new();
    let mut start = 0;
    for end in ends {
        let contour: Vec<([f32; 2], bool)> = (start..=end)
            .map(|i| ([f32::from(xs[i]), f32::from(ys[i])], flags[i] & ON_CURVE != 0))
            .collect();
        walk(&contour, &mut path);
        start = end + 1;
    }
    Ok((path, bounds, size))
}

/// The lines and quadratic curves of one closed contour (§8.3).
fn walk(contour: &[([f32; 2], bool)], path: &mut Vec<Op>) {
    let Some(first_on) = contour.iter().position(|(_, on)| *on) else {
        // Only off-curve points: every curve ends at the midpoint of two of them.
        if contour.is_empty() {
            return;
        }
        let mid = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let count = contour.len();
        path.push(Op::Move(mid(contour[count - 1].0, contour[0].0)));
        for i in 0..count {
            path.push(Op::Quad(contour[i].0, mid(contour[i].0, contour[(i + 1) % count].0)));
        }
        path.push(Op::Close);
        return;
    };
    let count = contour.len();
    let start = contour[first_on].0;
    path.push(Op::Move(start));
    let mut control: Option<[f32; 2]> = None;
    for step in 1..=count {
        let (point, on) = contour[(first_on + step) % count];
        match (on, control) {
            (true, None) => path.push(Op::Line(point)),
            (true, Some(c)) => {
                path.push(Op::Quad(c, point));
                control = None;
            }
            (false, None) => control = Some(point),
            (false, Some(c)) => {
                let mid = [(c[0] + point[0]) / 2.0, (c[1] + point[1]) / 2.0];
                path.push(Op::Quad(c, mid));
                control = Some(point);
            }
        }
    }
    path.push(Op::Close);
}

/// A cursor over the record's big-endian fields.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, count: usize) -> Result<&[u8], Refusal> {
        let end = self.at.checked_add(count).ok_or(Refusal::MalformedPayload)?;
        let taken = self.bytes.get(self.at..end).ok_or(Refusal::MalformedPayload)?;
        self.at = end;
        Ok(taken)
    }

    fn skip(&mut self, count: usize) -> Result<(), Refusal> {
        self.take(count).map(drop)
    }

    fn u8(&mut self) -> Result<u8, Refusal> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, Refusal> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn i16(&mut self) -> Result<i16, Refusal> {
        let bytes = self.take(2)?;
        Ok(i16::from_be_bytes([bytes[0], bytes[1]]))
    }

    /// The x or y coordinates of `flags`' points, each a delta from the one before.
    fn coordinates(&mut self, flags: &[u8], short: u8, same_or_positive: u8) -> Result<Vec<i16>, Refusal> {
        let mut value: i32 = 0;
        let mut out = Vec::with_capacity(flags.len());
        for &flag in flags {
            let delta = match (flag & short != 0, flag & same_or_positive != 0) {
                (true, true) => i32::from(self.u8()?),
                (true, false) => -i32::from(self.u8()?),
                (false, true) => 0,
                (false, false) => i32::from(self.i16()?),
            };
            value += delta;
            out.push(i16::try_from(value).map_err(|_| Refusal::MalformedPayload)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A square from (0, 0) to (100, 100) of four on-curve points.
    pub(crate) fn square() -> Vec<u8> {
        let mut bytes = vec![0, 1, 0, 0, 0, 0, 0, 100, 0, 100];
        bytes.extend([0, 3, 0, 0]);
        // Flags: on-curve; x short positive (100), y same; y short positive, x same; x short negative, y same.
        bytes.extend([ON_CURVE | X_SAME_OR_POSITIVE | Y_SAME_OR_POSITIVE]);
        bytes.extend([ON_CURVE | X_SHORT | X_SAME_OR_POSITIVE | Y_SAME_OR_POSITIVE]);
        bytes.extend([ON_CURVE | Y_SHORT | Y_SAME_OR_POSITIVE | X_SAME_OR_POSITIVE]);
        bytes.extend([ON_CURVE | X_SHORT | Y_SAME_OR_POSITIVE]);
        bytes.extend([100, 100]);
        bytes.extend([100]);
        bytes
    }

    #[test]
    fn a_square_walks_into_four_lines() {
        let (path, bounds, size) = outline(&square(), 0).unwrap();
        assert_eq!(
            path,
            vec![
                Op::Move([0.0, 0.0]),
                Op::Line([100.0, 0.0]),
                Op::Line([100.0, 100.0]),
                Op::Line([0.0, 100.0]),
                Op::Line([0.0, 0.0]),
                Op::Close,
            ]
        );
        assert_eq!(bounds, Some([0.0, 0.0, 100.0, 100.0]));
        assert_eq!(size, 48);
    }

    #[test]
    fn composites_hinting_and_too_many_points_are_refused_before_points_are_read() {
        assert_eq!(
            outline(&[0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0], 0).unwrap_err(),
            Refusal::CompositeUnsupported
        );
        let mut hinted = square();
        hinted[13] = 1;
        assert_eq!(outline(&hinted, 0).unwrap_err(), Refusal::HintingUnsupported);
        let huge = [0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0x15, 0x55, 0, 0];
        assert_eq!(outline(&huge, 0).unwrap_err(), Refusal::OutlineTooLarge, "5462 points");
        assert_eq!(
            outline(&square(), BUDGET - 40).unwrap_err(),
            Refusal::OutlineTooLarge,
            "past what is left"
        );
        assert_eq!(outline(&square()[..20], 0).unwrap_err(), Refusal::MalformedPayload);
    }

    #[test]
    fn two_off_curve_points_in_a_row_meet_at_their_midpoint() {
        let mut path = Vec::new();
        walk(
            &[
                ([0.0, 0.0], true),
                ([10.0, 10.0], false),
                ([20.0, 10.0], false),
                ([30.0, 0.0], true),
            ],
            &mut path,
        );
        assert_eq!(path[1], Op::Quad([10.0, 10.0], [15.0, 10.0]));
        assert_eq!(path[2], Op::Quad([20.0, 10.0], [30.0, 0.0]));
    }
}
