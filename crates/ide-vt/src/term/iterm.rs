//! iTerm2's inline images (E27, F24): `OSC 1337 ; File=` with the file in base64, or in parts with
//! `MultipartFile=`, `FilePart=` and `FileEnd`. Only files shown inline are taken, decoded by the owner's loader, and
//! written into cells at the cursor; iTerm2 would save any other file to Downloads, which a terminal here never does.

use std::collections::HashMap;

use super::Terminal;
use super::loads::Then;
use crate::graphics::load::{Failure, Outcome, Work};

/// The most bytes of base64 a file sent in parts may take, as many as one string may.
const MOST_ENCODED: usize = 16 << 20;

/// A file sent in parts: the arguments of its `MultipartFile=` and the base64 of the parts so far.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    arguments: String,
    data: Vec<u8>,
}

/// How a file asked to be shown: its `width`, `height` and `preserveAspectRatio`.
#[derive(Debug)]
pub(super) struct Shown {
    width: Option<String>,
    height: Option<String>,
    keep: bool,
}

impl Terminal {
    /// Handles `OSC 1337` with `params` after the number.
    pub(super) fn iterm(&mut self, params: &[&[u8]]) {
        let joined = params.join(&b';');
        if let Some(rest) = joined.strip_prefix(b"File=") {
            let (arguments, data) = match rest.iter().position(|&b| b == b':') {
                Some(at) => (&rest[..at], &rest[at + 1..]),
                None => (rest, &[][..]),
            };
            self.iterm_file(&String::from_utf8_lossy(arguments), data);
        } else if let Some(arguments) = joined.strip_prefix(b"MultipartFile=") {
            self.graphics.iterm = Some(Parts {
                arguments: String::from_utf8_lossy(arguments).into_owned(),
                data: Vec::new(),
            });
        } else if let Some(data) = joined.strip_prefix(b"FilePart=") {
            if let Some(parts) = &mut self.graphics.iterm {
                if parts.data.len() + data.len() <= MOST_ENCODED {
                    parts.data.extend_from_slice(data);
                } else {
                    self.graphics.iterm = None;
                }
            }
        } else if joined == b"FileEnd"
            && let Some(parts) = self.graphics.iterm.take()
        {
            self.iterm_file(&parts.arguments, &parts.data);
        }
    }

    /// Shows the file `data` in base64 with `arguments` where they ask for it inline and the loader decodes it.
    fn iterm_file(&mut self, arguments: &str, data: &[u8]) {
        let arguments: HashMap<&str, &str> = arguments.split(';').filter_map(|pair| pair.split_once('=')).collect();
        if arguments.get("inline").copied() != Some("1") {
            return;
        }
        let Some(bytes) = super::perform::base64(data) else {
            return;
        };
        let shown = Shown {
            width: arguments.get("width").map(ToString::to_string),
            height: arguments.get("height").map(ToString::to_string),
            keep: arguments.get("preserveAspectRatio").copied() != Some("0"),
        };
        let Ok(held) = self.graphics.hold(bytes.len()) else {
            return;
        };
        self.start_load(Work::Picture(bytes), Then::Iterm(shown), held);
    }

    /// Writes the decoded file into cells at the cursor, sized as `shown` asks.
    pub(super) fn iterm_loaded(&mut self, shown: &Shown, outcome: Result<Outcome, Failure>) {
        let Ok(Outcome::Pixels(pixels)) = outcome else {
            return;
        };
        let cell = (
            f64::from(self.graphics.cell.0.max(1)),
            f64::from(self.graphics.cell.1.max(1)),
        );
        let width = length(shown.width.as_deref(), self.size.columns, cell.0);
        let height = length(shown.height.as_deref(), self.size.lines, cell.1);
        let keep = shown.keep;
        let natural = (f64::from(pixels.width), f64::from(pixels.height));
        let room = self.size.columns as f64 * cell.0;
        let (shown, cells) = match (width, height) {
            (None, None) => {
                let shrink = (room / natural.0).min(1.0);
                let shown = (natural.0 * shrink, natural.1 * shrink);
                (shown, shown)
            }
            (Some(w), None) => {
                let shown = (w, if keep { natural.1 * w / natural.0 } else { natural.1 });
                (shown, shown)
            }
            (None, Some(h)) => {
                let shown = (if keep { natural.0 * h / natural.1 } else { natural.0 }, h);
                (shown, shown)
            }
            (Some(w), Some(h)) if keep => {
                let scale = (w / natural.0).min(h / natural.1);
                ((natural.0 * scale, natural.1 * scale), (w, h))
            }
            (Some(w), Some(h)) => ((w, h), (w, h)),
        };
        let count = |pixels: f64, cell: f64| {
            let cells = (pixels / cell).ceil().clamp(1.0, f64::from(u32::MAX));
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to u32's range above"
            )]
            let cells = cells as u32;
            cells
        };
        self.image_into_cells(
            pixels,
            (count(cells.0, cell.0), count(cells.1, cell.1)),
            [shown.0, shown.1],
        );
    }
}

/// A width or height as iTerm2 gives it, in pixels: `N` cells, `Npx` pixels, `N%` of the `cells` of the screen,
/// none for `auto` or anything it cannot read.
fn length(spec: Option<&str>, cells: usize, cell: f64) -> Option<f64> {
    let spec = spec?.trim();
    let number = |text: &str| text.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0);
    if let Some(pixels) = spec.strip_suffix("px") {
        number(pixels)
    } else if let Some(percent) = spec.strip_suffix('%') {
        number(percent).map(|percent| percent / 100.0 * cells as f64 * cell)
    } else {
        number(spec).map(|n| n * cell)
    }
}
