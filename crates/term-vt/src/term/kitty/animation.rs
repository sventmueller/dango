//! Animation in kitty's graphics protocol (E27, F23; "Animation" in the text `kitty.rs` follows): frames sent with
//! `a=f`, whole or as a rectangle over a colour or an earlier frame; `a=a` to show a frame, set gaps and run, stop or
//! load; `a=c` to copy a rectangle from one frame onto another. The terminal runs an animation by the gaps, so a
//! program may end once it sent one; the owner asks `next_animation` when to call `animate`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{Command, Failure};
use crate::graphics::{Animation, Image, Pixels, Run};
use crate::term::Terminal;

/// The gap of a frame sent without one, as kitty gives it.
const DEFAULT_GAP: u32 = 40;
/// The most frames an image keeps; their pixels count against the quota as well.
const MOST_FRAMES: usize = 4096;

impl Terminal {
    /// When the next frame of a running animation that shows is due; one that shows nowhere waits where it is.
    pub fn next_animation(&self) -> Option<Instant> {
        let mut running = self
            .graphics
            .images
            .iter()
            .filter_map(|image| Some((image.key, image.animation.as_ref()?.due?)))
            .peekable();
        let shown = if running.peek().is_some() {
            self.shown_images()
        } else {
            Vec::new()
        };
        running
            .filter(|(key, _)| shown.binary_search(key).is_ok())
            .map(|(_, due)| due)
            .chain(self.ratty_next_frame())
            .min()
    }

    /// Moves the animations that show and whose next frame is due by `now` on; whether one of them changed.
    pub fn animate(&mut self, now: Instant) -> bool {
        let objects = self.ratty_animates();
        let due = |image: &Image| {
            image
                .animation
                .as_ref()
                .and_then(|animation| animation.due)
                .is_some_and(|due| due <= now)
        };
        let shown = if self.graphics.images.iter().any(due) {
            self.shown_images()
        } else {
            Vec::new()
        };
        let mut changed = false;
        for image in &mut self.graphics.images {
            if shown.binary_search(&image.key).is_err() {
                continue;
            }
            let Some(animation) = image.animation.as_mut() else {
                continue;
            };
            if animation.due.is_none_or(|due| now < due) {
                continue;
            }
            if animation.step(now) {
                image.pixels = Some(Arc::clone(&animation.frames[animation.current].0));
                changed = true;
            }
        }
        objects || changed
    }

    /// `a=f`: `data` as a frame of the image the command names, or onto the frame it edits.
    pub(super) fn graphics_frame(&mut self, command: &Command, data: &Pixels) -> Result<(), Failure> {
        let room = self.graphics.quota.saturating_sub(self.graphics.bytes());
        let image = self.animated(command)?;
        let animation = image.animation.as_deref_mut().ok_or("ENOENT:no such image")?;
        let (width, height) = {
            let root = &animation.frames[0].0;
            (root.width, root.height)
        };
        let (edit, base) = (command.rows, command.columns);
        if edit == 0 {
            if animation.frames.len() >= MOST_FRAMES {
                return Err("ENOSPC:too many frames");
            }
            // Other images are not dropped for a frame: kitty keeps frames apart from images and refuses them once
            // their storage is full.
            let size = usize::try_from(u64::from(width) * u64::from(height) * 4).unwrap_or(usize::MAX);
            if size > room {
                return Err("ENOSPC:no room for the frame in the quota");
            }
        }
        let at = (command.source[0], command.source[1]);
        if u64::from(at.0) + u64::from(data.width) > u64::from(width)
            || u64::from(at.1) + u64::from(data.height) > u64::from(height)
        {
            return Err("EINVAL:the frame reaches past the image");
        }
        let mut canvas = if edit > 0 {
            frame(animation, edit)?.as_ref().clone()
        } else if base > 0 {
            frame(animation, base)?.as_ref().clone()
        } else {
            let [r, g, b, a] = command.cell_offset.1.to_be_bytes();
            let fill = [r, g, b, a].repeat(usize::try_from(width * height).unwrap_or(0));
            Pixels::new(width, height, fill).ok_or("EINVAL:bad image size")?
        };
        compose(
            &mut canvas,
            data,
            [0, 0, data.width, data.height],
            at,
            command.cell_offset.0 == 1,
        );
        let canvas = Arc::new(canvas);
        if edit > 0 {
            let index = usize::try_from(edit - 1).unwrap_or(usize::MAX);
            animation.frames[index].0 = Arc::clone(&canvas);
            if command.z != 0 {
                animation.frames[index].1 = gap(command.z);
            }
            if animation.current == index {
                image.pixels = Some(canvas);
            }
        } else {
            let gap = if command.z == 0 { DEFAULT_GAP } else { gap(command.z) };
            animation.frames.push((canvas, gap));
            if animation.run == Run::Loading && animation.due.is_none() {
                animation.due = Some(Instant::now());
            }
        }
        Ok(())
    }

    /// `a=a`: shows a frame, sets a frame's gap, the number of loops, and runs, stops or loads the animation.
    pub(super) fn graphics_animate(&mut self, command: &Command) -> Result<(), Failure> {
        let image = self.animated(command)?;
        let animation = image.animation.as_deref_mut().ok_or("ENOENT:no such image")?;
        if command.rows > 0 && command.z != 0 {
            let index = usize::try_from(command.rows - 1).unwrap_or(usize::MAX);
            animation.frames.get_mut(index).ok_or("ENOENT:no such frame")?.1 = gap(command.z);
        }
        if command.height > 0 {
            animation.loops = (command.height > 1).then(|| command.height - 1);
        }
        match command.width {
            1 => {
                animation.run = Run::Stopped;
                animation.looped = 0;
                animation.due = None;
            }
            2 | 3 => {
                animation.run = if command.width == 2 { Run::Loading } else { Run::Looping };
                let shown = animation.frames[animation.current].1;
                animation.due = Some(Instant::now() + Duration::from_millis(u64::from(shown)));
            }
            _ => {}
        }
        if command.columns > 0 {
            let index = usize::try_from(command.columns - 1).unwrap_or(usize::MAX);
            if let Some((pixels, _)) = animation.frames.get(index) {
                animation.current = index;
                image.pixels = Some(Arc::clone(pixels));
            }
        }
        Ok(())
    }

    /// `a=c`: a rectangle of one frame composed onto another.
    pub(super) fn graphics_compose(&mut self, command: &Command) -> Result<(), Failure> {
        let image = self.animated(command)?;
        let animation = image.animation.as_deref_mut().ok_or("ENOENT:no such image")?;
        let source = frame(animation, command.rows)?;
        let (width, height) = (source.width, source.height);
        let target_index = usize::try_from(command.columns.max(1) - 1).unwrap_or(usize::MAX);
        let mut target = frame(animation, command.columns)?.as_ref().clone();
        let size = (
            if command.source[2] == 0 {
                width
            } else {
                command.source[2]
            },
            if command.source[3] == 0 {
                height
            } else {
                command.source[3]
            },
        );
        let from = command.cell_offset;
        let to = (command.source[0], command.source[1]);
        let fits = |at: (u32, u32)| {
            u64::from(at.0) + u64::from(size.0) <= u64::from(width)
                && u64::from(at.1) + u64::from(size.1) <= u64::from(height)
        };
        if !fits(from) || !fits(to) {
            return Err("EINVAL:the rectangle reaches past the image");
        }
        let overlap =
            from.0 < to.0 + size.0 && to.0 < from.0 + size.0 && from.1 < to.1 + size.1 && to.1 < from.1 + size.1;
        if command.rows.max(1) == command.columns.max(1) && overlap {
            return Err("EINVAL:the rectangles overlap in one frame");
        }
        compose(
            &mut target,
            source,
            [from.0, from.1, size.0, size.1],
            to,
            command.keep_cursor,
        );
        let target = Arc::new(target);
        animation.frames[target_index].0 = Arc::clone(&target);
        if animation.current == target_index {
            image.pixels = Some(target);
        }
        Ok(())
    }

    /// The image the command names, given frames if it had none.
    fn animated(&mut self, command: &Command) -> Result<&mut Image, Failure> {
        let key = if command.id != 0 {
            self.graphics.by_id(command.id)
        } else {
            self.graphics.by_number(command.number)
        }
        .ok_or("ENOENT:no such image")?
        .key;
        let image = self
            .graphics
            .images
            .iter_mut()
            .find(|image| image.key == key)
            .ok_or("ENOENT:no such image")?;
        if image.animation.is_none() {
            let root = image.pixels.clone().ok_or("ENOENT:no such image")?;
            image.animation = Some(Box::new(Animation {
                frames: vec![(root, 0)],
                current: 0,
                run: Run::Stopped,
                loops: None,
                looped: 0,
                due: None,
            }));
        }
        Ok(image)
    }
}

impl Animation {
    /// Moves on to the next frame that shows, as the animation runs; whether the frame shown changed.
    fn step(&mut self, now: Instant) -> bool {
        let count = self.frames.len();
        let mut index = self.current;
        for _ in 0..count {
            if index + 1 < count {
                index += 1;
            } else if self.run == Run::Looping && self.loops.is_none_or(|loops| self.looped < loops) {
                self.looped += 1;
                index = 0;
            } else {
                if self.run == Run::Looping {
                    self.run = Run::Stopped;
                    self.looped = 0;
                }
                self.due = None;
                return self.show(index);
            }
            if self.frames[index].1 > 0 {
                self.due = Some(now + Duration::from_millis(u64::from(self.frames[index].1)));
                return self.show(index);
            }
        }
        self.due = None;
        false
    }

    fn show(&mut self, index: usize) -> bool {
        let changed = index != self.current;
        self.current = index;
        changed
    }
}

/// Frame `number`, counted from 1 for the root.
fn frame(animation: &Animation, number: u32) -> Result<&Arc<Pixels>, Failure> {
    let index = usize::try_from(number.max(1) - 1).unwrap_or(usize::MAX);
    animation
        .frames
        .get(index)
        .map(|(pixels, _)| pixels)
        .ok_or("ENOENT:no such frame")
}

/// A gap as `z` gives it: milliseconds, or none for a negative one, whose frame is passed over.
fn gap(z: i32) -> u32 {
    u32::try_from(z).unwrap_or(0)
}

/// Lays the rectangle `from` (x, y, width, height) of `source` onto `target` at `at`, replacing its pixels or blending
/// over them by their alpha; both rectangles lie within their images.
fn compose(target: &mut Pixels, source: &Pixels, from: [u32; 4], at: (u32, u32), replace: bool) {
    let [x, y, width, height] = from.map(|v| usize::try_from(v).unwrap_or(0));
    let (to_x, to_y) = (usize::try_from(at.0).unwrap_or(0), usize::try_from(at.1).unwrap_or(0));
    let (source_width, target_width) = (
        usize::try_from(source.width).unwrap_or(0),
        usize::try_from(target.width).unwrap_or(0),
    );
    for row in 0..height {
        let from = ((y + row) * source_width + x) * 4;
        let to = ((to_y + row) * target_width + to_x) * 4;
        let (above, below) = (
            &source.rgba[from..from + width * 4],
            &mut target.rgba[to..to + width * 4],
        );
        if replace {
            below.copy_from_slice(above);
            continue;
        }
        for (top, under) in above.as_chunks::<4>().0.iter().zip(below.as_chunks_mut::<4>().0) {
            *under = blend(*top, *under);
        }
    }
}

/// `top` over `under`, both with straight alpha.
fn blend(top: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let (a, b) = (u32::from(top[3]), u32::from(under[3]));
    let out = a * 255 + b * (255 - a);
    if out == 0 {
        return [0; 4];
    }
    let channel = |i: usize| {
        let value = (u32::from(top[i]) * a * 255 + u32::from(under[i]) * b * (255 - a) + out / 2) / out;
        u8::try_from(value).unwrap_or(u8::MAX)
    };
    [
        channel(0),
        channel(1),
        channel(2),
        u8::try_from((out + 127) / 255).unwrap_or(u8::MAX),
    ]
}

#[cfg(test)]
mod tests {
    use crate::{Event, Size, Terminal};

    #[test]
    fn half_covering_red_over_opaque_blue_mixes_and_stays_opaque() {
        assert_eq!(super::blend([255, 0, 0, 128], [0, 0, 255, 255]), [128, 0, 127, 255]);
        assert_eq!(super::blend([9, 9, 9, 0], [0; 4]), [0; 4]);
    }

    fn replies(terminal: &mut Terminal) -> Vec<String> {
        terminal
            .take_events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Reply(bytes) => String::from_utf8(bytes).ok(),
                _ => None,
            })
            .collect()
    }

    fn frames(terminal: &Terminal) -> usize {
        terminal.graphics.images[0]
            .animation
            .as_ref()
            .map_or(1, |animation| animation.frames.len())
    }

    #[test]
    fn a_frame_past_the_quota_is_refused_and_editing_one_still_works() {
        let mut terminal = Terminal::new(Size { columns: 20, lines: 5 }, 10);
        // Room for the 2 × 2 root and two more frames of its size, 16 bytes each.
        terminal.graphics.quota = 48;
        let one = "AAAAAA==";
        terminal.advance(b"\x1b_Ga=t,f=32,s=2,v=2,i=1,q=1;AAAAAAAAAAAAAAAAAAAAAA==\x1b\\");
        for base in ["", ",c=1"] {
            terminal.advance(format!("\x1b_Ga=f,i=1,s=1,v=1,q=1{base};{one}\x1b\\").as_bytes());
        }
        assert_eq!(frames(&terminal), 3);
        assert!(replies(&mut terminal).is_empty(), "both frames fit");
        for base in ["", ",c=1", ",c=2"] {
            terminal.advance(format!("\x1b_Ga=f,i=1,s=1,v=1{base};{one}\x1b\\").as_bytes());
            assert_eq!(
                replies(&mut terminal),
                ["\x1b_Gi=1;ENOSPC:no room for the frame in the quota\x1b\\"]
            );
        }
        assert_eq!(frames(&terminal), 3, "no frame was added past the quota");
        terminal.advance(format!("\x1b_Ga=f,i=1,r=2,s=1,v=1;{one}\x1b\\").as_bytes());
        assert_eq!(replies(&mut terminal), ["\x1b_Gi=1;OK\x1b\\"], "an edit adds nothing");
    }
}
