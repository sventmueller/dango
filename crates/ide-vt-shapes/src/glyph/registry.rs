//! The Glyph Protocol's verbs (E27, F221): `s` names the formats, `q` says what draws a codepoint, `r` registers a
//! glyph for a codepoint of the block and `c` clears one or all. The glossary belongs to the session and goes with a
//! full reset; a new registration applies to text already printed too (§6.3 allows either).

use std::collections::HashMap;
use std::sync::Arc;

use super::{Align, Color, Frame, Glossary, Glyph, IDENTITY, Kind, Layer, Paint, Refusal, Size, registrable};
use super::{container, layers, outline};
use crate::base64;

/// The formats taken, as the `s` reply lists them.
const FORMATS: &str = "vg,glyf,colrv0,colrv1";
/// The most bytes of a payload: decoded for base64, as sent for `vg`.
const MOST_PAYLOAD: usize = 32 << 10;
/// The most base64 that decodes within `MOST_PAYLOAD`.
const MOST_ENCODED: usize = MOST_PAYLOAD.div_ceil(3) * 4;
/// The most bytes the glyphs of a session take together, as `Glyph::bytes` counts them: the 64 MiB of decoded points
/// §9 gives as a session's worst case.
const MOST_GLOSSARY: usize = 64 << 20;

/// The glyphs a session registered, and what they take.
#[derive(Debug, Default)]
pub struct Registry {
    glossary: Glossary,
    /// The number the last registered glyph got.
    serial: u64,
    /// About the bytes the glossary's glyphs take.
    bytes: usize,
}

impl Registry {
    /// The glyphs registered.
    pub fn glossary(&self) -> &Glossary {
        &self.glossary
    }

    /// Takes an APC string after `25a1;` and gives the escape sequence that answers it, if one does; `covers` says
    /// whether the fonts in use have a codepoint, none where that cannot be told.
    pub fn command(&mut self, body: &[u8], covers: &dyn Fn(char) -> Option<bool>) -> Option<String> {
        let fields: Vec<&[u8]> = body.split(|&b| b == b';').collect();
        let (verb, rest) = fields.split_first()?;
        let answer = match verb.trim_ascii() {
            b"s" => Some(format!("s;fmt={FORMATS}")),
            b"q" => Some(self.query(&params(rest), covers)),
            b"r" => {
                let (payload, control) = rest.split_last()?;
                self.register(&params(control), payload)
            }
            b"c" => self.clear(&params(rest)),
            _ => None,
        };
        answer.map(|text| format!("\x1b_25a1;{text}\x1b\\"))
    }

    /// Forgets the glossary, as a full reset does.
    pub fn reset(&mut self) {
        self.glossary = Glossary::default();
        self.bytes = 0;
    }

    fn query(&self, params: &HashMap<&str, &str>, covers: &dyn Fn(char) -> Option<bool>) -> String {
        let malformed = || "q;reason=malformed_query".to_owned();
        match (params.get("cp"), params.get("grapheme")) {
            (Some(cp), None) => {
                let Some(c) = codepoint(cp) else {
                    return malformed();
                };
                let mut system = covers(c);
                if registrable(c) {
                    // No font in use puts a glyph in the block (§4), so there is nothing to look up.
                    system = system.or(Some(false));
                }
                let registered = self.glossary.contains_key(&c);
                let cp = u32::from(c);
                match (system, registered) {
                    (None, false) => format!("q;cp={cp:x};reason=unknown"),
                    (system, _) => {
                        let mut status = Vec::new();
                        if system == Some(true) {
                            status.push("system");
                        }
                        if registered {
                            status.push("glossary");
                        }
                        format!("q;cp={cp:x};status={}", status.join(","))
                    }
                }
            }
            (None, Some(list)) => {
                let cluster: Option<Vec<char>> = list.split(',').map(codepoint).collect();
                match cluster.filter(|cluster| (1..=32).contains(&cluster.len())) {
                    Some(cluster) => {
                        let hex: Vec<String> = cluster.iter().map(|&c| format!("{:x}", u32::from(c))).collect();
                        format!("q;grapheme={};reason=unsupported", hex.join(","))
                    }
                    None => malformed(),
                }
            }
            _ => malformed(),
        }
    }

    fn register(&mut self, params: &HashMap<&str, &str>, payload: &[u8]) -> Option<String> {
        let c = params.get("cp").and_then(|cp| codepoint(cp))?;
        let reply = params.get("reply").copied().unwrap_or("1");
        let result = self.glyph_of(params, payload, c).and_then(|glyph| {
            let replaced = self.glossary.get(&c).map_or(0, |old| old.bytes());
            let bytes = self.bytes - replaced + glyph.bytes();
            if bytes > MOST_GLOSSARY {
                return Err(Refusal::NoSpace);
            }
            self.bytes = bytes;
            Arc::make_mut(&mut self.glossary).insert(c, Arc::new(glyph));
            Ok(())
        });
        let cp = u32::from(c);
        match result {
            Ok(()) if !matches!(reply, "0" | "2") => Some(format!("r;cp={cp:x};status=0")),
            Err(refusal) if reply != "0" => Some(format!("r;cp={cp:x};status=1;reason={}", refusal.name())),
            _ => None,
        }
    }

    /// The glyph a registration describes, checked in the order §6.2 gives the reasons.
    fn glyph_of(&mut self, params: &HashMap<&str, &str>, payload: &[u8], c: char) -> Result<Glyph, Refusal> {
        if !registrable(c) {
            return Err(Refusal::OutOfNamespace);
        }
        let format = params.get("fmt").copied().unwrap_or("glyf");
        if !FORMATS.split(',').any(|known| known == format) {
            return Err(Refusal::UnsupportedFormat);
        }
        let width = match params.get("width").copied() {
            None | Some("1") => 1,
            Some("2") => 2,
            Some(_) => return Err(Refusal::MalformedPayload),
        };
        let (frame, layers) = if format == "vg" {
            let frame = view_keys(params)?;
            if payload.len() > MOST_PAYLOAD {
                return Err(Refusal::PayloadTooLarge);
            }
            let Frame::View { view, size, .. } = frame else {
                return Err(Refusal::MalformedPayload);
            };
            let side = match size {
                Size::Contain => view[2].max(view[3]),
                _ => view[2].min(view[3]),
            };
            (frame, layers(payload, view, side)?)
        } else {
            let keys = font_keys(params)?;
            if payload.len() > MOST_ENCODED {
                return Err(Refusal::PayloadTooLarge);
            }
            let bytes = base64(payload).ok_or(Refusal::MalformedPayload)?;
            if bytes.len() > MOST_PAYLOAD {
                return Err(Refusal::PayloadTooLarge);
            }
            let (layers, bounds) = match format {
                "glyf" => {
                    let (path, bounds, _) = outline(&bytes, 0)?;
                    let layer = Layer {
                        kind: Kind::Fill { even_odd: false },
                        path: Arc::from(path),
                        matrix: IDENTITY,
                        paint: Paint::Solid(Color::Foreground(1.0)),
                    };
                    (vec![layer], bounds)
                }
                _ => container(&bytes, format == "colrv1")?,
            };
            (keys.frame(bounds), layers)
        };
        self.serial += 1;
        Ok(Glyph {
            id: self.serial,
            width,
            foreground: Glyph::foreground_of(&layers),
            frame,
            layers,
        })
    }

    fn clear(&mut self, params: &HashMap<&str, &str>) -> Option<String> {
        let reply = params.get("reply").copied().unwrap_or("1");
        let done = !matches!(reply, "0" | "2");
        let Some(cp) = params.get("cp") else {
            if !self.glossary.is_empty() {
                self.glossary = Glossary::default();
            }
            self.bytes = 0;
            return done.then(|| "c;status=0".to_owned());
        };
        let c = codepoint(cp)?;
        let cp = u32::from(c);
        if !registrable(c) {
            return (reply != "0").then(|| format!("c;cp={cp:x};status=1;reason=out_of_namespace"));
        }
        if let Some(old) = self.glossary.get(&c) {
            self.bytes -= old.bytes();
            Arc::make_mut(&mut self.glossary).remove(&c);
        }
        done.then(|| format!("c;cp={cp:x};status=0"))
    }
}

/// The `key=value` fields of a message; a field without `=` is passed over.
fn params<'a>(fields: &[&'a [u8]]) -> HashMap<&'a str, &'a str> {
    fields
        .iter()
        .filter_map(|field| std::str::from_utf8(field).ok()?.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
        .collect()
}

/// A Unicode scalar value from hex.
fn codepoint(hex: &str) -> Option<char> {
    if hex.is_empty() || hex.len() > 6 {
        return None;
    }
    char::from_u32(u32::from_str_radix(hex, 16).ok()?)
}

/// The placement keys of the font formats (§6.1, §8.5).
struct FontKeys {
    upm: f64,
    /// `aw`, `lh` and `ymin` where any was given.
    declared: Option<(f64, f64, f64)>,
    size: Size,
    align: (Align, Align),
    pad: [f64; 4],
}

impl FontKeys {
    /// The frame for an outline whose points have `bounds` (x0, y0, x1, y1).
    fn frame(&self, bounds: Option<[f64; 4]>) -> Frame {
        let extent = match (self.declared, bounds) {
            (Some((aw, lh, ymin)), _) => [0.0, ymin, aw, lh],
            (None, Some([x0, y0, x1, y1])) if x1 > x0 && y1 > y0 => [x0, y0, x1 - x0, y1 - y0],
            _ => [0.0, 0.0, self.upm, self.upm],
        };
        Frame::Font {
            upm: self.upm,
            extent,
            declared: self.declared.is_some(),
            size: self.size,
            align: self.align,
            pad: self.pad,
        }
    }
}

fn font_keys(params: &HashMap<&str, &str>) -> Result<FontKeys, Refusal> {
    let integer = |key: &str| -> Result<Option<f64>, Refusal> {
        params
            .get(key)
            .map(|value| {
                value
                    .parse::<i32>()
                    .map(f64::from)
                    .map_err(|_| Refusal::MalformedPayload)
            })
            .transpose()
    };
    let positive = |value: Option<f64>| {
        value
            .filter(|v| *v <= 0.0)
            .map_or(Ok(()), |_| Err(Refusal::MalformedPayload))
    };
    let upm = integer("upm")?;
    positive(upm)?;
    let upm = upm.unwrap_or(1000.0);
    let (aw, lh, ymin) = (integer("aw")?, integer("lh")?, integer("ymin")?);
    positive(aw)?;
    positive(lh)?;
    let declared = (aw.is_some() || lh.is_some() || ymin.is_some())
        .then(|| (aw.unwrap_or(upm), lh.unwrap_or(upm), ymin.unwrap_or(0.0)));
    let size = match params.get("size").copied() {
        None | Some("contain") => Size::Contain,
        Some("height") => Size::Height,
        Some("advance") => Size::Advance,
        Some("cover") => Size::Cover,
        Some("stretch") => Size::Stretch,
        Some(_) => return Err(Refusal::MalformedPayload),
    };
    let align = alignment(params.get("align").copied(), true)?;
    let pad = match params.get("pad") {
        None => [0.0; 4],
        Some(value) => {
            let parts: Vec<f64> = value
                .split(',')
                .map(|part| part.trim().parse::<f64>().ok().filter(|v| (0.0..=1.0).contains(v)))
                .collect::<Option<_>>()
                .ok_or(Refusal::MalformedPayload)?;
            let [t, r, b, l] = parts[..] else {
                return Err(Refusal::MalformedPayload);
            };
            // A degenerate span is taken as no padding (§8.5.2).
            if l + r >= 1.0 || t + b >= 1.0 {
                [0.0; 4]
            } else {
                [t, r, b, l]
            }
        }
    };
    Ok(FontKeys {
        upm,
        declared,
        size,
        align,
        pad,
    })
}

/// The placement keys of `vg` (§8.9.3): viewBox, fit and alignment.
fn view_keys(params: &HashMap<&str, &str>) -> Result<Frame, Refusal> {
    let view: Vec<f64> = params
        .get("vb")
        .ok_or(Refusal::MalformedPayload)?
        .split([',', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() <= 1e6))
        .collect::<Option<_>>()
        .ok_or(Refusal::MalformedPayload)?;
    let [x, y, w, h] = view[..] else {
        return Err(Refusal::MalformedPayload);
    };
    if w <= 0.0 || h <= 0.0 || w > h * 4096.0 || h > w * 4096.0 {
        return Err(Refusal::MalformedPayload);
    }
    let size = match params.get("fit").copied() {
        None | Some("contain") => Size::Contain,
        Some("cover") => Size::Cover,
        Some("stretch") => Size::Stretch,
        Some(_) => return Err(Refusal::MalformedPayload),
    };
    Ok(Frame::View {
        view: [x, y, w, h],
        size,
        align: alignment(params.get("align").copied(), false)?,
    })
}

/// `align=<h>,<v>`, `baseline` only where the format has one.
fn alignment(value: Option<&str>, baseline: bool) -> Result<(Align, Align), Refusal> {
    let Some(value) = value else {
        return Ok((Align::Center, Align::Center));
    };
    let (h, v) = value.split_once(',').ok_or(Refusal::MalformedPayload)?;
    let one = |word: &str, vertical: bool| match word.trim() {
        "start" => Ok(Align::Start),
        "center" => Ok(Align::Center),
        "end" => Ok(Align::End),
        "baseline" if vertical && baseline => Ok(Align::Baseline),
        _ => Err(Refusal::MalformedPayload),
    };
    Ok((one(h, false)?, one(v, true)?))
}
