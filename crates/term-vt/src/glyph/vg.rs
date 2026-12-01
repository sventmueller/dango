//! The `vg` payload (§8.9): layers of SVG 2 path data filled, stroked or used as a clip, painted with the
//! foreground, a fixed colour or a gradient, each checked against the limits of §8.9.5 in the units of the viewBox
//! size. Any error anywhere refuses the whole registration.

use std::sync::Arc;

use super::{Cap, Color, Gradient, IDENTITY, Join, Kind, Layer, Op, Paint, Refusal, Spread};

const MOST_LAYERS: usize = 128;
const MOST_SEGMENTS: usize = 2048;
const MOST_STOPS: usize = 16;
/// The most path, in viewBox sizes.
const MOST_LENGTH: f64 = 64.0;
/// The most a matrix may stretch or shrink lengths.
const MOST_STRETCH: f64 = 4096.0;

/// The layers of the `vg` payload `text` for a viewBox `view` (x, y, width, height) whose size, the side the fit
/// maps onto the cell, is `size`.
pub(crate) fn layers(text: &[u8], view: [f64; 4], size: f64) -> Result<Vec<Layer>, Refusal> {
    if text.iter().any(|&b| !(0x20..=0x7e).contains(&b)) {
        return Err(Refusal::MalformedPayload);
    }
    let text = std::str::from_utf8(text).map_err(|_| Refusal::MalformedPayload)?;
    let parts: Vec<&str> = text.split('|').collect();
    if parts.len() > MOST_LAYERS {
        return Err(Refusal::OutlineTooLarge);
    }
    let mut budget = Budget {
        view,
        size,
        segments: 0,
        length: 0.0,
    };
    let mut layers = Vec::with_capacity(parts.len());
    for part in parts {
        let (header, data) = part.split_once(':').ok_or(Refusal::MalformedPayload)?;
        let (kind, matrix, paint) = header_of(header, size)?;
        let path = path(data)?;
        let pen = match kind {
            Kind::Stroke { width, .. } => Some(width),
            _ => None,
        };
        budget.spend(&path, matrix, pen)?;
        layers.push(Layer {
            kind,
            path: Arc::from(path),
            matrix,
            paint,
        });
    }
    for (index, layer) in layers.iter().enumerate() {
        if let Kind::Clip { layers: count, .. } = layer.kind {
            let covered = layers
                .get(index + 1..=index + usize::from(count))
                .ok_or(Refusal::MalformedPayload)?;
            if covered.iter().any(|layer| matches!(layer.kind, Kind::Clip { .. })) {
                return Err(Refusal::MalformedPayload);
            }
        }
    }
    Ok(layers)
}

/// A layer's header: what it does, its matrix and its paint.
fn header_of(header: &str, size: f64) -> Result<(Kind, [f64; 6], Paint), Refusal> {
    let (name, rest) = header.split_once('=').ok_or(Refusal::MalformedPayload)?;
    let mut scan = Scan::new(rest);
    let (kind, paint) = match name {
        "fill" => {
            let even_odd = rule(&mut scan)?;
            scan.expect(',')?;
            (Kind::Fill { even_odd }, colour_or_gradient(&mut scan)?)
        }
        "stroke" => {
            let width = scan.number()?.ok_or(Refusal::MalformedPayload)?;
            let (cap, join, miter) = styles(&mut scan)?;
            scan.expect(',')?;
            if width <= 0.0 {
                return Err(Refusal::MalformedPayload);
            }
            (
                Kind::Stroke {
                    width,
                    cap,
                    join,
                    miter,
                },
                colour_or_gradient(&mut scan)?,
            )
        }
        "clip" => {
            let count = scan.number()?.ok_or(Refusal::MalformedPayload)?;
            scan.expect(',')?;
            let even_odd = rule(&mut scan)?;
            if count.fract() != 0.0 || !(1.0..=127.0).contains(&count) {
                return Err(Refusal::MalformedPayload);
            }
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a whole number from 1 to 127"
            )]
            let layers = count as u8;
            (Kind::Clip { layers, even_odd }, Paint::Solid(Color::Foreground(1.0)))
        }
        _ => return Err(Refusal::MalformedPayload),
    };
    let matrix = if scan.eat(',') {
        scan.expect('m')?;
        matrix(&mut scan)?
    } else {
        IDENTITY
    };
    if !scan.done() {
        return Err(Refusal::MalformedPayload);
    }
    if let Kind::Stroke { width, .. } = kind
        && width * stretch(matrix).1 > size
    {
        return Err(Refusal::MalformedPayload);
    }
    Ok((kind, matrix, paint))
}

fn rule(scan: &mut Scan) -> Result<bool, Refusal> {
    match scan.word() {
        "nonzero" => Ok(false),
        "evenodd" => Ok(true),
        _ => Err(Refusal::MalformedPayload),
    }
}

/// A stroke's cap, join and miter limit after its width: at most two styles, `/` before each, at most one cap and
/// one join among them; `round` stands for whichever of the two is not given, so `round/round` is both.
fn styles(scan: &mut Scan) -> Result<(Cap, Join, f64), Refusal> {
    let (mut cap, mut join, mut miter) = (None, None, 4.0);
    let mut count = 0;
    while scan.eat('/') {
        count += 1;
        let word = scan.word();
        match word {
            "butt" | "square" if cap.is_none() => {
                cap = Some(if word == "butt" { Cap::Butt } else { Cap::Square });
            }
            "bevel" if join.is_none() => join = Some(Join::Bevel),
            "round" => {}
            _ if word.starts_with("miter") && join.is_none() => {
                let limit = &word["miter".len()..];
                if !limit.is_empty() {
                    miter = number_of(limit)?;
                    if !(1.0..=1000.0).contains(&miter) {
                        return Err(Refusal::MalformedPayload);
                    }
                }
                join = Some(Join::Miter);
            }
            _ => return Err(Refusal::MalformedPayload),
        }
    }
    if count > 2 {
        return Err(Refusal::MalformedPayload);
    }
    Ok((cap.unwrap_or(Cap::Round), join.unwrap_or(Join::Round), miter))
}

fn colour_or_gradient(scan: &mut Scan) -> Result<Paint, Refusal> {
    if scan.eat_word("lin(") {
        let numbers = scan.numbers(4)?;
        let gradient = gradient(scan)?;
        return Ok(Paint::Linear {
            points: [[numbers[0], numbers[1]], [numbers[2], numbers[3]]],
            gradient,
        });
    }
    if scan.eat_word("rad(") {
        let numbers = scan.numbers(6)?;
        if numbers[2] < 0.0 || numbers[5] < 0.0 {
            return Err(Refusal::MalformedPayload);
        }
        let gradient = gradient(scan)?;
        return Ok(Paint::Radial {
            focal: [numbers[0], numbers[1], numbers[2]],
            outer: [numbers[3], numbers[4], numbers[5]],
            gradient,
        });
    }
    Ok(Paint::Solid(colour(scan)?))
}

/// The rest of a gradient after its points: spread, matrix and stops up to its `)`.
fn gradient(scan: &mut Scan) -> Result<Gradient, Refusal> {
    scan.spaces();
    let spread = match scan.peek_word() {
        "pad" | "reflect" | "repeat" => match scan.word() {
            "reflect" => Spread::Reflect,
            "repeat" => Spread::Repeat,
            _ => Spread::Pad,
        },
        _ => Spread::Pad,
    };
    scan.spaces();
    let matrix = if scan.eat('m') { matrix(scan)? } else { IDENTITY };
    let mut stops: Vec<(f32, Color)> = Vec::new();
    loop {
        scan.spaces();
        if scan.eat(')') {
            break;
        }
        scan.expect('/')?;
        scan.spaces();
        let offset = scan.number()?.ok_or(Refusal::MalformedPayload)?;
        scan.spaces();
        let colour = colour(scan)?;
        #[expect(clippy::cast_possible_truncation, reason = "an offset from 0 to 1")]
        let offset = offset as f32;
        if !(0.0..=1.0).contains(&offset) || stops.last().is_some_and(|(last, _)| offset < *last) {
            return Err(Refusal::MalformedPayload);
        }
        stops.push((offset, colour));
        if stops.len() > MOST_STOPS {
            return Err(Refusal::OutlineTooLarge);
        }
    }
    if stops.len() < 2 {
        return Err(Refusal::MalformedPayload);
    }
    Ok(Gradient { stops, spread, matrix })
}

fn colour(scan: &mut Scan) -> Result<Color, Refusal> {
    if scan.eat_word("fg@") {
        let alpha = scan.number()?.ok_or(Refusal::MalformedPayload)?;
        if !(0.0..=1.0).contains(&alpha) {
            return Err(Refusal::MalformedPayload);
        }
        #[expect(clippy::cast_possible_truncation, reason = "an alpha from 0 to 1")]
        return Ok(Color::Foreground(alpha as f32));
    }
    if scan.eat_word("fg") {
        return Ok(Color::Foreground(1.0));
    }
    scan.expect('#')?;
    let hex = scan.hex();
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| Refusal::MalformedPayload);
    match hex.len() {
        6 => Ok(Color::Rgba([byte(0)?, byte(2)?, byte(4)?, 255])),
        8 => Ok(Color::Rgba([byte(0)?, byte(2)?, byte(4)?, byte(6)?])),
        _ => Err(Refusal::MalformedPayload),
    }
}

fn matrix(scan: &mut Scan) -> Result<[f64; 6], Refusal> {
    let n = scan.numbers(6)?;
    let matrix = [n[0], n[1], n[2], n[3], n[4], n[5]];
    let (least, most) = stretch(matrix);
    if !(1.0 / MOST_STRETCH..=MOST_STRETCH).contains(&least) || !(1.0 / MOST_STRETCH..=MOST_STRETCH).contains(&most) {
        return Err(Refusal::MalformedPayload);
    }
    Ok(matrix)
}

/// The least and most a matrix stretches lengths: its singular values.
fn stretch([a, b, c, d, _, _]: [f64; 6]) -> (f64, f64) {
    let sum = a * a + b * b + c * c + d * d;
    let det = (a * d - b * c).abs();
    let root = (sum * sum - 4.0 * det * det).max(0.0).sqrt();
    (((sum - root) / 2.0).max(0.0).sqrt(), ((sum + root) / 2.0).sqrt())
}

fn apply([a, b, c, d, e, f]: [f64; 6], [x, y]: [f32; 2]) -> [f64; 2] {
    let (x, y) = (f64::from(x), f64::from(y));
    [a * x + c * y + e, b * x + d * y + f]
}

/// What the layers spent of the limits of §8.9.5.
struct Budget {
    view: [f64; 4],
    size: f64,
    segments: usize,
    length: f64,
}

impl Budget {
    fn spend(&mut self, path: &[Op], matrix: [f64; 6], pen: Option<f64>) -> Result<(), Refusal> {
        let (low, high) = (
            [self.view[0] - self.size, self.view[1] - self.size],
            [
                self.view[0] + self.view[2] + self.size,
                self.view[1] + self.view[3] + self.size,
            ],
        );
        let near = |p: [f64; 2]| p[0] >= low[0] && p[0] <= high[0] && p[1] >= low[1] && p[1] <= high[1];
        let distance = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let mut at = [0.0, 0.0];
        let mut start = [0.0, 0.0];
        let pen = pen.map_or(0.0, |width| width * stretch(matrix).1);
        for op in path {
            let points: Vec<[f64; 2]> = match *op {
                Op::Move(p) => {
                    let p = apply(matrix, p);
                    start = p;
                    vec![p]
                }
                Op::Line(p) => vec![apply(matrix, p)],
                Op::Quad(c, p) => vec![apply(matrix, c), apply(matrix, p)],
                Op::Cubic(c1, c2, p) => vec![apply(matrix, c1), apply(matrix, c2), apply(matrix, p)],
                Op::Close => vec![start],
            };
            if !matches!(op, Op::Close) && !points.iter().all(|&p| near(p)) {
                return Err(Refusal::OutlineTooLarge);
            }
            if !matches!(op, Op::Move(_)) {
                let mut from = at;
                for &p in &points {
                    self.length += distance(from, p);
                    from = p;
                }
            }
            self.length += pen;
            self.segments += 1;
            at = *points.last().unwrap_or(&at);
        }
        if self.segments > MOST_SEGMENTS || self.length > MOST_LENGTH * self.size {
            return Err(Refusal::OutlineTooLarge);
        }
        Ok(())
    }
}

/// The path data `data` as moves, lines, quadratic and cubic curves and closes (§8.9.2).
fn path(data: &str) -> Result<Vec<Op>, Refusal> {
    let mut scan = Scan::new(data);
    let mut pen = Pen::default();
    let mut command: Option<char> = None;
    loop {
        scan.separators();
        if scan.done() {
            break;
        }
        let letter = match scan.peek() {
            Some(c) if c.is_ascii_alphabetic() => {
                scan.next();
                Some(c)
            }
            _ => None,
        };
        let c = match (letter, command) {
            (Some(c), _) => c,
            // A moveto's further pairs are linetos.
            (None, Some('M')) => 'L',
            (None, Some('m')) => 'l',
            (None, Some(c)) if !matches!(c, 'Z' | 'z') => c,
            _ => return Err(Refusal::MalformedPayload),
        };
        if pen.ops.is_empty() && !matches!(c, 'M' | 'm') {
            return Err(Refusal::MalformedPayload);
        }
        command = Some(c);
        pen.command(c, &mut scan)?;
    }
    if pen.ops.is_empty() {
        return Err(Refusal::MalformedPayload);
    }
    Ok(pen.ops)
}

/// Where path data has got to.
#[derive(Default)]
struct Pen {
    ops: Vec<Op>,
    at: [f32; 2],
    /// Where the subpath started, where a close goes back to.
    start: [f32; 2],
    /// The last curve's kind and second control point, which `S` and `T` reflect.
    previous: Option<(char, [f32; 2])>,
    /// A close came last, so drawing on starts a subpath there.
    closed: bool,
}

impl Pen {
    /// Carries out one command `c` with its numbers from `scan`.
    fn command(&mut self, c: char, scan: &mut Scan) -> Result<(), Refusal> {
        let relative = c.is_ascii_lowercase();
        let base = if relative { self.at } else { [0.0, 0.0] };
        let point = |scan: &mut Scan| -> Result<[f32; 2], Refusal> {
            let x = scan.path_number()?;
            let y = scan.path_number()?;
            Ok([base[0] + x, base[1] + y])
        };
        if self.closed && !matches!(c, 'M' | 'm' | 'Z' | 'z') {
            self.ops.push(Op::Move(self.start));
        }
        self.closed = false;
        let at = self.at;
        let reflect = |kind: char, previous: Option<(char, [f32; 2])>| match previous {
            Some((last, control)) if last == kind => [2.0 * at[0] - control[0], 2.0 * at[1] - control[1]],
            _ => at,
        };
        self.previous = match c.to_ascii_uppercase() {
            'M' => {
                self.at = point(scan)?;
                self.start = self.at;
                self.ops.push(Op::Move(self.at));
                None
            }
            'L' => {
                self.at = point(scan)?;
                self.ops.push(Op::Line(self.at));
                None
            }
            'H' => {
                let x = scan.path_number()?;
                self.at = [if relative { at[0] + x } else { x }, at[1]];
                self.ops.push(Op::Line(self.at));
                None
            }
            'V' => {
                let y = scan.path_number()?;
                self.at = [at[0], if relative { at[1] + y } else { y }];
                self.ops.push(Op::Line(self.at));
                None
            }
            'C' | 'S' => {
                let c1 = if c.eq_ignore_ascii_case(&'C') {
                    point(scan)?
                } else {
                    reflect('C', self.previous)
                };
                let (c2, p) = (point(scan)?, point(scan)?);
                self.ops.push(Op::Cubic(c1, c2, p));
                self.at = p;
                Some(('C', c2))
            }
            'Q' | 'T' => {
                let c1 = if c.eq_ignore_ascii_case(&'Q') {
                    point(scan)?
                } else {
                    reflect('Q', self.previous)
                };
                let p = point(scan)?;
                self.ops.push(Op::Quad(c1, p));
                self.at = p;
                Some(('Q', c1))
            }
            'A' => {
                let radii = [scan.path_number()?, scan.path_number()?];
                let rotation = scan.path_number()?;
                let large = scan.flag()?;
                let sweep = scan.flag()?;
                let p = point(scan)?;
                arc(&mut self.ops, at, p, radii, rotation, large, sweep);
                self.at = p;
                None
            }
            'Z' => {
                if !matches!(self.ops.last(), Some(Op::Close)) {
                    self.ops.push(Op::Close);
                }
                self.at = self.start;
                self.closed = true;
                None
            }
            _ => return Err(Refusal::MalformedPayload),
        };
        Ok(())
    }
}

/// An elliptical arc from `from` to `to` as cubic curves, one for each quarter turn or part of one, as SVG 2's
/// implementation notes say: a zero radius draws a line, equal ends draw nothing, too small radii are scaled up.
fn arc(ops: &mut Vec<Op>, from: [f32; 2], to: [f32; 2], radii: [f32; 2], rotation: f32, large: bool, sweep: bool) {
    if from == to {
        return;
    }
    let (mut rx, mut ry) = (f64::from(radii[0]).abs(), f64::from(radii[1]).abs());
    if rx == 0.0 || ry == 0.0 {
        ops.push(Op::Line(to));
        return;
    }
    let (x1, y1, x2, y2) = (
        f64::from(from[0]),
        f64::from(from[1]),
        f64::from(to[0]),
        f64::from(to[1]),
    );
    let phi = f64::from(rotation).to_radians();
    let (sin, cos) = phi.sin_cos();
    let (dx, dy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
    let (x1p, y1p) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let numerator = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let denominator = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut factor = if denominator == 0.0 {
        0.0
    } else {
        (numerator / denominator).sqrt()
    };
    if large == sweep {
        factor = -factor;
    }
    let (cxp, cyp) = (factor * rx * y1p / ry, -factor * ry * x1p / rx);
    let (cx, cy) = (
        cos * cxp - sin * cyp + (x1 + x2) / 2.0,
        sin * cxp + cos * cyp + (y1 + y2) / 2.0,
    );
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| {
        let dot = ux * vx + uy * vy;
        let len = ux.hypot(uy) * vx.hypot(vy);
        let a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 { -a } else { a }
    };
    let theta = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut delta = angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if !sweep && delta > 0.0 {
        delta -= std::f64::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f64::consts::TAU;
    }
    let quarters = (delta.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
        .ceil()
        .clamp(1.0, 4.0);
    let step = delta / quarters;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |t: f64| {
        let (s, c) = t.sin_cos();
        let (x, y) = (rx * c, ry * s);
        ([cos * x - sin * y + cx, sin * x + cos * y + cy], [-rx * s, ry * c])
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "coordinates that fit f32, as the path's own do"
    )]
    let narrow = |p: [f64; 2]| [p[0] as f32, p[1] as f32];
    let mut t = theta;
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "one to four")]
    for i in 0..quarters as usize {
        let next = if i + 1 == quarters as usize {
            theta + delta
        } else {
            t + step
        };
        let (p0, d0) = point(t);
        let (p1, d1) = point(next);
        let rotate = |d: [f64; 2]| [cos * d[0] - sin * d[1], sin * d[0] + cos * d[1]];
        let (d0, d1) = (rotate(d0), rotate(d1));
        let c1 = [p0[0] + k * d0[0], p0[1] + k * d0[1]];
        let c2 = [p1[0] - k * d1[0], p1[1] - k * d1[1]];
        let end = if i + 1 == quarters as usize { to } else { narrow(p1) };
        ops.push(Op::Cubic(narrow(c1), narrow(c2), end));
        t = next;
    }
}

fn number_of(text: &str) -> Result<f64, Refusal> {
    let mut scan = Scan::new(text);
    let value = scan.number()?.ok_or(Refusal::MalformedPayload)?;
    if scan.done() {
        Ok(value)
    } else {
        Err(Refusal::MalformedPayload)
    }
}

/// A cursor over header or path text.
struct Scan<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Scan<'a> {
    fn new(text: &'a str) -> Scan<'a> {
        Scan {
            text: text.as_bytes(),
            at: 0,
        }
    }

    fn done(&self) -> bool {
        self.at >= self.text.len()
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.at).map(|&b| char::from(b))
    }

    fn next(&mut self) {
        self.at += 1;
    }

    fn spaces(&mut self) {
        while self.peek() == Some(' ') {
            self.next();
        }
    }

    /// Spaces and at most one comma between numbers.
    fn separators(&mut self) {
        self.spaces();
        if self.peek() == Some(',') {
            self.next();
            self.spaces();
        }
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.next();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<(), Refusal> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(Refusal::MalformedPayload)
        }
    }

    fn eat_word(&mut self, word: &str) -> bool {
        if self.text[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            true
        } else {
            false
        }
    }

    /// The letters and digits from here on.
    fn word(&mut self) -> &'a str {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '.') {
            self.next();
        }
        std::str::from_utf8(&self.text[start..self.at]).unwrap_or("")
    }

    fn peek_word(&self) -> &'a str {
        let end = self.text[self.at..]
            .iter()
            .position(|b| !b.is_ascii_alphabetic())
            .map_or(self.text.len(), |n| self.at + n);
        std::str::from_utf8(&self.text[self.at..end]).unwrap_or("")
    }

    fn hex(&mut self) -> &'a str {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
            self.next();
        }
        std::str::from_utf8(&self.text[start..self.at]).unwrap_or("")
    }

    /// `count` numbers separated as in path data.
    fn numbers(&mut self, count: usize) -> Result<Vec<f64>, Refusal> {
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            if i > 0 {
                self.separators();
            } else {
                self.spaces();
            }
            out.push(self.number()?.ok_or(Refusal::MalformedPayload)?);
        }
        Ok(out)
    }

    /// A number of path data after its separators.
    fn path_number(&mut self) -> Result<f32, Refusal> {
        self.separators();
        let value = self.number()?.ok_or(Refusal::MalformedPayload)?;
        #[expect(clippy::cast_possible_truncation, reason = "checked to fit f32 when read")]
        Ok(value as f32)
    }

    /// An arc flag, `0` or `1`, which needs no separator after it.
    fn flag(&mut self) -> Result<bool, Refusal> {
        self.separators();
        match self.peek() {
            Some('0') => {
                self.next();
                Ok(false)
            }
            Some('1') => {
                self.next();
                Ok(true)
            }
            _ => Err(Refusal::MalformedPayload),
        }
    }

    /// A number here: sign, digits with a fraction or a fraction alone, exponent; none where there is no digit.
    /// One past f32's range is a limit, not a syntax error.
    fn number(&mut self) -> Result<Option<f64>, Refusal> {
        let start = self.at;
        if matches!(self.peek(), Some('+' | '-')) {
            self.next();
        }
        let digits = |scan: &mut Scan| {
            let from = scan.at;
            while scan.peek().is_some_and(|c| c.is_ascii_digit()) {
                scan.next();
            }
            scan.at - from
        };
        let whole = digits(self);
        let mut fraction = 0;
        if self.peek() == Some('.') {
            self.next();
            fraction = digits(self);
            if fraction == 0 {
                return Err(Refusal::MalformedPayload);
            }
        }
        if whole == 0 && fraction == 0 {
            self.at = start;
            return Ok(None);
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            let mark = self.at;
            self.next();
            if matches!(self.peek(), Some('+' | '-')) {
                self.next();
            }
            if digits(self) == 0 {
                self.at = mark;
            }
        }
        let text = std::str::from_utf8(&self.text[start..self.at]).map_err(|_| Refusal::MalformedPayload)?;
        let value: f64 = text.parse().map_err(|_| Refusal::MalformedPayload)?;
        if !value.is_finite() || value.abs() > f64::from(f32::MAX) {
            return Err(Refusal::OutlineTooLarge);
        }
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: [f64; 4] = [0.0, 0.0, 24.0, 24.0];

    #[test]
    fn a_filled_square_and_a_stroked_line_parse_with_their_paints() {
        let layers = layers(
            b"fill=nonzero,fg:M2 2h20v20H2z|stroke=2/butt,#ff000080:M0,12 24 12",
            VIEW,
            24.0,
        )
        .unwrap();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].paint, Paint::Solid(Color::Foreground(1.0)));
        assert_eq!(
            &layers[0].path[..],
            [
                Op::Move([2.0, 2.0]),
                Op::Line([22.0, 2.0]),
                Op::Line([22.0, 22.0]),
                Op::Line([2.0, 22.0]),
                Op::Close
            ]
        );
        assert_eq!(
            layers[1].path[1],
            Op::Line([24.0, 12.0]),
            "a moveto's second pair is a lineto"
        );
        assert!(matches!(
            layers[1].kind,
            Kind::Stroke {
                width: 2.0,
                cap: Cap::Butt,
                join: Join::Round,
                ..
            }
        ));
        assert_eq!(layers[1].paint, Paint::Solid(Color::Rgba([255, 0, 0, 128])));
    }

    #[test]
    fn gradients_matrices_and_clips_parse() {
        let text = b"clip=1,evenodd,m 1 0 0 1 2 2:M0 0h10v10z|fill=nonzero,lin(0 0 24 0 reflect / 0 #000 / 1 fg@0.5):M0 0h24v24h-24z";
        assert_eq!(
            layers(text, VIEW, 24.0).unwrap_err(),
            Refusal::MalformedPayload,
            "#000 is no colour"
        );
        let text = b"clip=1,evenodd,m 1 0 0 1 2 2:M0 0h10v10z|fill=nonzero,lin(0 0 24 0 reflect / 0 #000000 / 1 fg@0.5):M0 0h24v24h-24z";
        let layers = layers(text, VIEW, 24.0).unwrap();
        assert_eq!(
            layers[0].kind,
            Kind::Clip {
                layers: 1,
                even_odd: true
            }
        );
        assert_eq!(layers[0].matrix, [1.0, 0.0, 0.0, 1.0, 2.0, 2.0]);
        let Paint::Linear { gradient, .. } = &layers[1].paint else {
            panic!("{:?}", layers[1].paint)
        };
        assert_eq!(gradient.spread, Spread::Reflect);
        assert_eq!(gradient.stops[1], (1.0, Color::Foreground(0.5)));
    }

    #[test]
    fn arcs_become_one_cubic_per_quarter_turn() {
        let layers = layers(b"fill=nonzero,fg:M2 12A10 10 0 1 1 22 12A10 10 0 1 1 2 12z", VIEW, 24.0).unwrap();
        let cubics = layers[0].path.iter().filter(|op| matches!(op, Op::Cubic(..))).count();
        assert_eq!(cubics, 4, "two half circles of two quarters each");
        // Clockwise on screen from the left to the top: the control points sit 4/3·tan(π/8) of the radius along
        // the tangents.
        let Op::Cubic(c1, c2, end) = layers[0].path[1] else {
            panic!("{:?}", layers[0].path)
        };
        let k = 10.0 * 4.0 / 3.0 * (std::f32::consts::PI / 8.0).tan();
        let close = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
        assert!(
            close(c1, [2.0, 12.0 - k]) && close(c2, [12.0 - k, 2.0]) && close(end, [12.0, 2.0]),
            "{c1:?} {c2:?} {end:?}"
        );
    }

    #[test]
    fn errors_refuse_the_whole_payload_and_limits_say_so() {
        for bad in [
            &b"fill=nonzero,fg:"[..],
            b"fill=nonzero,fg:L1 1",
            b"fill=winding,fg:M0 0",
            b"fill=nonzero,fg:M1. 2",
            b"stroke=0,fg:M0 0",
            b"stroke=1/round/butt/bevel,fg:M0 0",
            b"clip=2,nonzero:M0 0|fill=nonzero,fg:M0 0",
            b"fill=nonzero,lin(0 0 1 0 / 0 fg):M0 0",
            b"fill=nonzero,fg,m 0 0 0 0 0 0:M0 0",
            b"fill=nonzero,fg:M0 0\t",
        ] {
            assert_eq!(
                layers(bad, VIEW, 24.0).unwrap_err(),
                Refusal::MalformedPayload,
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
        assert_eq!(
            layers(b"fill=nonzero,fg:M0 0L100 100", VIEW, 24.0).unwrap_err(),
            Refusal::OutlineTooLarge
        );
        assert_eq!(
            layers(b"fill=nonzero,fg:M0 0L1e39 0", VIEW, 24.0).unwrap_err(),
            Refusal::OutlineTooLarge
        );
        let long = format!("fill=nonzero,fg:M0 0{}", "h24h-24".repeat(40));
        assert_eq!(
            layers(long.as_bytes(), VIEW, 24.0).unwrap_err(),
            Refusal::OutlineTooLarge,
            "past 64 sizes of path"
        );
        let many = vec!["fill=nonzero,fg:M0 0"; 129].join("|");
        assert_eq!(
            layers(many.as_bytes(), VIEW, 24.0).unwrap_err(),
            Refusal::OutlineTooLarge
        );
        assert!(layers(b"stroke=1/miter4/square,fg:M0 0", VIEW, 24.0).is_ok());
    }
}
