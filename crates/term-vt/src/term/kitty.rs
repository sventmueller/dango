//! kitty's graphics protocol (F23; the text this follows is `~/.cache/tapa-specs/kitty/kitty-graphics.rst`): APC
//! `G` commands to transmit images in chunks, directly or from a file, a temporary file or shared memory, as RGB,
//! RGBA, palette indices or PNG, optionally deflated; to place them at the cursor, relative to another placement or
//! virtually for Unicode placeholders; to delete them; and to query what the terminal supports. Files and decoding are
//! the owner's (`Loader`), so a remote session can be refused them and no file format is decoded in this process; the
//! owner may do them away from the screen (`term/loads.rs`).

mod animation;

use std::sync::Arc;

use super::loads::Then;
use super::{Modes, Terminal};
use crate::graphics::load::{MOST_DATA, Outcome, Source, UNREADABLE, Work};
use crate::graphics::{Anchor, Graphics, Image, Medium, Pixels, Placement, Screen};

/// The deepest chain of relative placements, as the protocol asks for at least 8.
const MOST_DEPTH: usize = 8;

/// A command's control data.
#[derive(Debug, Clone, Default)]
pub(crate) struct Command {
    action: u8,
    quiet: u32,
    format: u32,
    pub(super) medium: u8,
    width: u32,
    height: u32,
    size: u32,
    offset: u32,
    id: u32,
    number: u32,
    placement: u32,
    pub(super) compressed: bool,
    more: bool,
    source: [u32; 4],
    cell_offset: (u32, u32),
    columns: u32,
    rows: u32,
    keep_cursor: bool,
    virtual_placement: bool,
    z: i32,
    parent: u32,
    parent_placement: u32,
    h: i32,
    v: i32,
    delete: u8,
    feature: Option<u8>,
    /// The keys given with a value other than their default, for a feature query.
    given: Vec<(u8, String)>,
}

/// A transmission in chunks: its first command and the bytes so far.
#[derive(Debug)]
pub(crate) struct Loading {
    command: Command,
    data: Vec<u8>,
    /// The chunks so far broke a limit; the rest is read and dropped.
    failed: Option<&'static str>,
}

fn parse(control: &[u8]) -> Option<Command> {
    let mut command = Command {
        action: b't',
        format: 32,
        medium: b'd',
        delete: b'a',
        ..Command::default()
    };
    for pair in control.split(|&b| b == b',').filter(|pair| !pair.is_empty()) {
        let text = std::str::from_utf8(pair).ok()?;
        let (key, value) = text.split_once('=')?;
        let &[key] = key.as_bytes() else { return None };
        let number = || value.parse::<u32>().ok();
        let signed = || value.parse::<i32>().ok();
        let letter = || value.bytes().next();
        match key {
            b'a' => command.action = letter()?,
            b'q' => command.quiet = number()?,
            b'f' => command.format = number()?,
            b't' => command.medium = letter()?,
            b's' => command.width = number()?,
            b'v' => command.height = number()?,
            b'S' => command.size = number()?,
            b'O' => command.offset = number()?,
            b'i' => command.id = number()?,
            b'I' => command.number = number()?,
            b'p' => command.placement = number()?,
            b'o' => command.compressed = value == "z",
            b'm' => command.more = value == "1",
            b'x' => command.source[0] = number()?,
            b'y' => command.source[1] = number()?,
            b'w' => command.source[2] = number()?,
            b'h' => command.source[3] = number()?,
            b'X' => command.cell_offset.0 = number()?,
            b'Y' => command.cell_offset.1 = number()?,
            b'c' => command.columns = number()?,
            b'r' => command.rows = number()?,
            b'C' => command.keep_cursor = value == "1",
            b'U' => command.virtual_placement = value == "1",
            b'z' => command.z = signed()?,
            b'P' => command.parent = number()?,
            b'Q' => command.parent_placement = number()?,
            b'H' => command.h = signed()?,
            b'V' => command.v = signed()?,
            b'd' => command.delete = letter()?,
            b'e' => command.feature = letter(),
            _ => {}
        }
        if !matches!(key, b'a' | b'i' | b'I' | b'm' | b'q') && value != "0" {
            command.given.push((key, value.to_string()));
        }
    }
    Some(command)
}

/// Why a command failed, as the protocol names it.
pub(super) type Failure = crate::graphics::load::Failure;

impl Terminal {
    /// An APC string that starts with `G`: a command of kitty's graphics protocol.
    pub(crate) fn graphics_command(&mut self, body: &[u8]) {
        let (control, payload) = match body.iter().position(|&b| b == b';') {
            Some(split) => (&body[..split], &body[split + 1..]),
            None => (body, &[][..]),
        };
        let Some(command) = parse(control) else {
            return self.graphics_reply(&Command::default(), Err("EINVAL:malformed control data"));
        };
        if command.id != 0 && command.number != 0 {
            return self.graphics_reply(&command, Err("EINVAL:i and I given together"));
        }
        if let Some(loading) = self.graphics.loading.as_mut()
            && command.action != b'd'
        {
            let chunk = super::perform::base64(payload);
            match chunk {
                Some(bytes) if loading.data.len() + bytes.len() <= MOST_DATA => loading.data.extend(bytes),
                Some(_) => loading.failed = Some("EFBIG:the image is too large"),
                None => loading.failed = Some("EINVAL:bad base64"),
            }
            if command.quiet != 0 {
                loading.command.quiet = command.quiet;
            }
            if !command.more
                && let Some(loading) = self.graphics.loading.take()
            {
                self.graphics_complete(loading);
            }
            return;
        }
        self.graphics.loading = None;
        match command.action {
            b't' | b'T' | b'q' | b'f' => {
                let data = super::perform::base64(payload);
                let loading = Loading {
                    failed: data.is_none().then_some("EINVAL:bad base64"),
                    data: data.unwrap_or_default(),
                    command,
                };
                if loading.command.more && loading.command.action != b'q' {
                    self.graphics.loading = Some(loading);
                } else {
                    self.graphics_complete(loading);
                }
            }
            b'p' => {
                let result = self.graphics_put(&command);
                self.graphics_reply(&command, result);
            }
            b'd' => self.graphics_delete(&command),
            // As in kitty, controlling and composing answer only when they fail.
            b'a' | b'c' => {
                let result = if command.action == b'a' {
                    self.graphics_animate(&command)
                } else {
                    self.graphics_compose(&command)
                };
                if result.is_err() {
                    self.graphics_reply(&command, result);
                }
            }
            _ => self.graphics_reply(&command, Err("EINVAL:unsupported action")),
        }
    }

    /// A transmission whose last chunk arrived, or a query: its data read where it names a file, inflated and decoded,
    /// at once or by the owner (`start_load`).
    fn graphics_complete(&mut self, loading: Loading) {
        let command = loading.command;
        if command.action == b'q' && command.feature.is_some() {
            return self.graphics_feature_reply(&command);
        }
        if let Some(failure) = loading.failed {
            return self.graphics_reply(&command, Err(failure));
        }
        let medium = match command.medium {
            b'd' => None,
            b'f' => Some(Medium::File),
            b't' => Some(Medium::TemporaryFile),
            b's' => Some(Medium::SharedMemory),
            _ => return self.graphics_reply(&command, Err("EINVAL:unknown transmission medium")),
        };
        let source = match medium {
            None => Source::Sent(loading.data),
            Some(medium) => match String::from_utf8(loading.data) {
                Ok(name) => Source::Named {
                    medium,
                    name,
                    offset: command.offset.into(),
                    size: command.size.into(),
                },
                Err(_) => return self.graphics_reply(&command, Err(UNREADABLE)),
            },
        };
        let work = Work::Image {
            source,
            inflate: command.compressed,
            decode: command.format == 100,
        };
        self.start_load(work, Then::Kitty(Box::new(command)));
    }

    /// The rest of a transmission once its data was read and decoded: the image stored and placed, a frame added, or
    /// the query answered.
    pub(super) fn graphics_loaded(&mut self, command: Command, outcome: Result<Outcome, Failure>) {
        let pixels = match outcome.and_then(|outcome| self.graphics_pixels(&command, outcome)) {
            Ok(pixels) => pixels,
            Err(failure) => return self.graphics_reply(&command, Err(failure)),
        };
        if command.action == b'q' {
            return self.graphics_reply(&command, Ok(()));
        }
        if command.action == b'f' {
            let result = self.graphics_frame(&command, &pixels);
            return self.graphics_reply(&command, result);
        }
        let key = self.graphics.next_key();
        let mut command = command;
        if command.id == 0 && command.number != 0 {
            command.id = self.graphics.fresh_id();
        }
        self.graphics.add(Image {
            key,
            id: command.id,
            number: command.number,
            pixels: Some(Arc::new(pixels)),
            animation: None,
        });
        let result = if command.action == b'T' {
            self.graphics_place(&command, key)
        } else {
            Ok(())
        };
        self.graphics_reply(&command, result);
    }

    /// The pixels of a transmission's data, as its format says.
    fn graphics_pixels(&self, command: &Command, outcome: Outcome) -> Result<Pixels, Failure> {
        let mut data = match outcome {
            Outcome::Pixels(pixels) => return Ok(pixels),
            Outcome::Bytes(data) => data,
            Outcome::Model(_) => return Err("EINVAL:unknown format"),
        };
        let (width, height) = (command.width, command.height);
        let depth = match command.format {
            32 => 4,
            24 => 3,
            16 => 2,
            _ => 1,
        };
        // More data than the pixels need is cut, less fails below, as in kitty.
        let needed = usize::try_from(u64::from(width) * u64::from(height) * depth).unwrap_or(usize::MAX);
        data.truncate(needed);
        let indexed = |index: u8| {
            let (r, g, b) = self.color_rgb(index);
            [r, g, b]
        };
        let rgba = match command.format {
            32 => data,
            24 => data
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[r, g, b]| [r, g, b, 255])
                .collect(),
            8 => data
                .iter()
                .flat_map(|&index| {
                    let [r, g, b] = indexed(index);
                    [r, g, b, 255]
                })
                .collect(),
            16 => data
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|&[index, alpha]| {
                    let [r, g, b] = indexed(index);
                    [r, g, b, alpha]
                })
                .collect(),
            _ => return Err("EINVAL:unknown format"),
        };
        Pixels::new(width, height, rgba).ok_or("ENODATA:the data does not match the size")
    }

    /// Places an image transmitted before (`a=p`).
    fn graphics_put(&mut self, command: &Command) -> Result<(), Failure> {
        let image = if command.id != 0 {
            self.graphics.by_id(command.id)
        } else {
            self.graphics.by_number(command.number)
        };
        let key = image.ok_or("ENOENT:no such image")?.key;
        self.graphics_place(command, key)
    }

    /// Places image `key` as `command` says: at the cursor, relative to another placement, or virtually.
    fn graphics_place(&mut self, command: &Command, key: u64) -> Result<(), Failure> {
        let pixels = self.graphics.image(key).and_then(|image| image.pixels.clone());
        let source = Graphics::source(pixels.as_deref(), command.source);
        let (columns, rows) = self
            .graphics
            .extent(source, command.columns, command.rows, command.cell_offset);
        let anchor = if command.virtual_placement {
            if command.parent != 0 {
                return Err("EINVAL:a virtual placement cannot be relative");
            }
            Anchor::Virtual
        } else if command.parent != 0 {
            self.relative_anchor(command, key)?
        } else {
            Anchor::Cell {
                screen: self.screen(),
                serial: self.grid.rows[self.cursor.line].serial,
                column: self.cursor.column,
            }
        };
        let id = if self.graphics.image(key).is_some_and(|image| image.id != 0) {
            command.placement
        } else {
            0
        };
        self.graphics.place(Placement {
            image: key,
            id,
            anchor,
            source,
            columns,
            rows,
            scaled: command.columns != 0 || command.rows != 0,
            offset: command.cell_offset,
            z: command.z,
            cut: (0, 0),
        });
        if matches!(anchor, Anchor::Cell { .. }) && !command.keep_cursor {
            self.move_after_image(columns, rows);
        }
        Ok(())
    }

    /// The anchor of a placement relative to `P` and `Q`, refused where the parent is missing, the chain too deep or
    /// it would close a cycle.
    fn relative_anchor(&self, command: &Command, key: u64) -> Result<Anchor, Failure> {
        let parent = self
            .graphics
            .by_id(command.parent)
            .ok_or("ENOPARENT:no such parent image")?
            .key;
        let mut at = (parent, command.parent_placement);
        for _ in 0..=MOST_DEPTH {
            if at == (key, command.placement) {
                return Err("ECYCLE:the placement would be relative to itself");
            }
            let found = self
                .graphics
                .placements
                .iter()
                .find(|placement| placement.image == at.0 && (at.1 == 0 || placement.id == at.1))
                .ok_or("ENOPARENT:no such parent placement")?;
            match found.anchor {
                Anchor::Relative { image, placement, .. } => at = (image, placement),
                _ => {
                    return Ok(Anchor::Relative {
                        image: parent,
                        placement: command.parent_placement,
                        h: command.h,
                        v: command.v,
                    });
                }
            }
        }
        Err("ETOODEEP:the chain of relative placements is too long")
    }

    /// Moves the cursor past an image of `columns` × `rows` cells: to the column after it, on its last row.
    fn move_after_image(&mut self, columns: u32, rows: u32) {
        // Past the screen and the whole history, more line feeds change nothing but the time they take.
        let most = self.size.lines + self.grid.max_history;
        let down = usize::try_from(rows.saturating_sub(1)).unwrap_or(usize::MAX).min(most);
        for _ in 0..down {
            self.linefeed();
        }
        let column = self.cursor.column + usize::try_from(columns).unwrap_or(0);
        self.cursor.column = column.min(self.size.columns - 1);
        self.cursor.wrap_pending = false;
    }

    fn graphics_delete(&mut self, command: &Command) {
        let free = command.delete.is_ascii_uppercase();
        let screen = self.screen();
        let visible: Vec<u64> = (0..self.size.lines).map(|line| self.grid.rows[line].serial).collect();
        let cursor = (self.cursor.line, self.cursor.column);
        let lines: Vec<u64> = visible.clone();
        // The cells a placement covers on the screen, as lines and columns from 0.
        let covers = |placement: &Placement, line: usize, column: usize| match placement.anchor {
            Anchor::Cell {
                screen: on,
                serial,
                column: first,
            } if on == screen => {
                let Some(top) = lines.iter().position(|known| *known == serial) else {
                    return false;
                };
                let rows = usize::try_from(placement.rows).unwrap_or(0);
                let columns = usize::try_from(placement.columns).unwrap_or(0);
                (top..top + rows).contains(&line) && (first..first + columns).contains(&column)
            }
            _ => false,
        };
        let on_screen = |placement: &Placement| match placement.anchor {
            Anchor::Cell { screen: on, serial, .. } => on == screen && visible.contains(&serial),
            _ => false,
        };
        let x = usize::try_from(command.source[0].saturating_sub(1)).unwrap_or(0);
        let y = usize::try_from(command.source[1].saturating_sub(1)).unwrap_or(0);
        let by_id = self.graphics.by_id(command.id).map(|image| image.key);
        let by_number = self.graphics.by_number(command.number).map(|image| image.key);
        let placement_id = command.placement;
        let (first, last) = (command.source[0], command.source[1]);
        let ids: Vec<(u64, u32)> = self.graphics.images.iter().map(|image| (image.key, image.id)).collect();
        let z = command.z;
        match command.delete.to_ascii_lowercase() {
            b'a' => self.graphics.remove_placements(on_screen, free),
            b'i' | b'n' => {
                let Some(key) = (if command.delete.eq_ignore_ascii_case(&b'i') {
                    by_id
                } else {
                    by_number
                }) else {
                    return;
                };
                self.graphics.remove_placements(
                    |placement| placement.image == key && (placement_id == 0 || placement.id == placement_id),
                    free,
                );
                if free && placement_id == 0 {
                    self.graphics.remove_image(key);
                }
            }
            b'c' => self.graphics.remove_placements(|p| covers(p, cursor.0, cursor.1), free),
            b'p' => self.graphics.remove_placements(|p| covers(p, y, x), free),
            b'q' => self.graphics.remove_placements(|p| covers(p, y, x) && p.z == z, free),
            b'x' => self
                .graphics
                .remove_placements(|p| (0..self.size.lines).any(|line| covers(p, line, x)), free),
            b'y' => self
                .graphics
                .remove_placements(|p| (0..self.size.columns).any(|column| covers(p, y, column)), free),
            b'z' => self.graphics.remove_placements(|p| on_screen(p) && p.z == z, free),
            b'r' => {
                let doomed: Vec<u64> = ids
                    .iter()
                    .filter(|(_, id)| (first..=last).contains(id))
                    .map(|(key, _)| *key)
                    .collect();
                self.graphics.remove_placements(|p| doomed.contains(&p.image), free);
                if free {
                    doomed.into_iter().for_each(|key| self.graphics.remove_image(key));
                }
            }
            _ => {}
        }
    }

    /// The answer to a feature query (`e`): the keys among those asked that this terminal supports.
    fn graphics_feature_reply(&mut self, command: &Command) {
        let supported = |action: u8, key: u8, value: &str| match (action, key) {
            (b't' | b'T' | b'q', b'f') => matches!(value, "8" | "16" | "24" | "32" | "100"),
            (b't' | b'T' | b'q', b't') => matches!(value, "d" | "f" | "t" | "s"),
            (b't' | b'T' | b'q', b'o') => value == "z",
            (b't' | b'T' | b'q', b's' | b'v' | b'S' | b'O') => true,
            (b'T' | b'p', b'x' | b'y' | b'w' | b'h' | b'X' | b'Y' | b'c' | b'r' | b'z') => true,
            (b'T' | b'p', b'C' | b'U') => value == "1",
            (b'T' | b'p', b'P' | b'Q' | b'H' | b'V') => true,
            (b'd', b'd') => "aAiInNcCpPqQrRxXyYzZ".contains(value),
            (b'd', b'x' | b'y' | b'z') => true,
            (b'f', b'f') => matches!(value, "8" | "16" | "24" | "32" | "100"),
            (b'f', b't') => matches!(value, "d" | "f" | "t" | "s"),
            (b'f', b'o') => value == "z",
            (b'f', b's' | b'v' | b'S' | b'O' | b'x' | b'y' | b'c' | b'r' | b'z' | b'X' | b'Y') => true,
            (b'a', b's') => matches!(value, "1" | "2" | "3"),
            (b'a', b'v' | b'c' | b'r' | b'z') => true,
            (b'c', b'r' | b'c' | b'w' | b'h' | b'x' | b'y' | b'X' | b'Y') => true,
            (b'c', b'C') => value == "1",
            _ => false,
        };
        let Some(action) = command.feature.filter(|action| b"tTqpdfac".contains(action)) else {
            return self.graphics_reply(command, Ok(()));
        };
        let mut keys = vec![format!("e={}", char::from(action))];
        keys.extend(
            command
                .given
                .iter()
                .filter(|(key, value)| *key != b'e' && supported(action, *key, value))
                .map(|(key, value)| format!("{}={value}", char::from(*key))),
        );
        if command.id != 0 && command.quiet < 1 {
            self.reply(format!("\x1b_Gi={},{};OK\x1b\\", command.id, keys.join(",")));
        }
    }

    /// Answers `command` where it named an image and did not ask for quiet.
    fn graphics_reply(&mut self, command: &Command, result: Result<(), Failure>) {
        if command.id == 0 && command.number == 0 {
            return;
        }
        let silent = match result {
            Ok(()) => command.quiet >= 1,
            Err(_) => command.quiet >= 2,
        };
        if silent {
            return;
        }
        let mut keys = format!("i={}", command.id);
        if command.number != 0 {
            keys.push_str(&format!(",I={}", command.number));
        }
        if command.placement != 0 {
            keys.push_str(&format!(",p={}", command.placement));
        }
        let message = result.err().unwrap_or("OK");
        self.reply(format!("\x1b_G{keys};{message}\x1b\\"));
    }

    /// The colour of palette index `index` as kitty's indexed images read it: the 256 colours up to 247, then the
    /// default background and the default foreground for the rest.
    fn color_rgb(&self, index: u8) -> (u8, u8, u8) {
        let slot = match index {
            0..=247 => usize::from(index),
            248 => super::colors::BACKGROUND,
            _ => super::colors::FOREGROUND,
        };
        self.colors[slot].unwrap_or(self.base_colors[slot])
    }

    /// The screen in use.
    pub(crate) fn screen(&self) -> Screen {
        if self.modes.contains(Modes::ALT_SCREEN) {
            Screen::Alternate
        } else {
            Screen::Main
        }
    }
}
