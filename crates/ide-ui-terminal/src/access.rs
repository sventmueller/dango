//! The visible screen as VoiceOver reads a text area: one string of lines, with offsets counted in UTF-16 code units as
//! AppKit's ranges are; and the word to VoiceOver that it changed.

use std::cell::Cell;
use std::time::{Duration, Instant};

use ide_terminal::{CellFlags, Session, Snapshot};
use objc2::DefinedClass;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSAccessibilityValueChangedNotification;
use objc2_foundation::{NSRange, NSRect};

use super::view::TerminalView;
use ide_ui_terminal_render::constant;

/// VoiceOver hears of new output at most this often.
const ANNOUNCE_GAP: Duration = Duration::from_millis(500);

/// What VoiceOver reads of a terminal view, and when it heard of new output last.
#[derive(Default)]
pub(crate) struct Voice {
    announced: Cell<Option<Instant>>,
}

/// The visible lines joined by line breaks.
pub(crate) struct ScreenText {
    text: String,
    /// The offset at which each line starts.
    starts: Vec<usize>,
    length: usize,
}

impl ScreenText {
    pub(crate) fn new(lines: &[String]) -> ScreenText {
        let text = lines.join("\n");
        let mut starts = Vec::with_capacity(lines.len());
        let mut offset = 0;
        for line in lines {
            starts.push(offset);
            offset += line.encode_utf16().count() + 1;
        }
        let length = text.encode_utf16().count();
        ScreenText { text, starts, length }
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn length(&self) -> usize {
        self.length
    }

    /// The line that holds `offset`; an offset past the end belongs to the last line.
    pub(crate) fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset).saturating_sub(1)
    }

    /// Where `line` starts and how long it is, its line break included.
    pub(crate) fn line_range(&self, line: usize) -> Option<(usize, usize)> {
        let start = *self.starts.get(line)?;
        let end = self.starts.get(line + 1).copied().unwrap_or(self.length);
        Some((start, end - start))
    }

    /// The offset of the `chars`-th character of `line`, at most its end.
    pub(crate) fn offset(&self, line: usize, chars: usize) -> usize {
        let Some(&start) = self.starts.get(line) else {
            return self.length;
        };
        let text = self.text.get(self.byte(start)..).unwrap_or("");
        let within: usize = text
            .chars()
            .take_while(|&c| c != '\n')
            .take(chars)
            .map(char::len_utf16)
            .sum();
        start + within
    }

    /// The text from `location`, `length` code units long, when both ends fall between characters.
    pub(crate) fn substring(&self, location: usize, length: usize) -> Option<String> {
        let end = location.checked_add(length).filter(|&end| end <= self.length)?;
        let units: Vec<u16> = self.text.encode_utf16().skip(location).take(end - location).collect();
        String::from_utf16(&units).ok()
    }

    /// The byte index of the UTF-16 `offset`.
    fn byte(&self, offset: usize) -> usize {
        let mut units = 0;
        for (index, c) in self.text.char_indices() {
            if units >= offset {
                return index;
            }
            units += c.len_utf16();
        }
        self.text.len()
    }
}

/// The cursor of `screen` as an offset into its `text`.
fn cursor_offset(text: &ScreenText, screen: &Snapshot) -> usize {
    let point = screen.cursor.point;
    let chars = screen.rows.get(point.line).map_or(0, |row| {
        row.iter()
            .take(point.column)
            .filter(|cell| !cell.flags.contains(CellFlags::WIDE_SPACER))
            .map(|cell| 1 + cell.zero_width.len())
            .sum()
    });
    text.offset(point.line, chars)
}

impl Voice {
    /// The text of the frame the view shows, which VoiceOver asks for many times a change, so it takes no lock; the
    /// session's screen only while there is no frame yet.
    pub(crate) fn text(view: &TerminalView) -> ScreenText {
        let shown = view.ivars().screen.snapshot().map(|screen| screen.visible_text());
        ScreenText::new(&shown.unwrap_or_else(|| view.with_session(Session::visible_text).unwrap_or_default()))
    }

    /// The cursor as an offset into `text`.
    pub(crate) fn cursor_offset(view: &TerminalView) -> usize {
        let text = Self::text(view);
        let screen = view.ivars().screen.snapshot();
        screen.map_or(0, |screen| cursor_offset(&text, &screen))
    }

    pub(crate) fn cursor_line(view: &TerminalView) -> isize {
        let line = view.ivars().screen.snapshot().map_or(0, |s| s.cursor.point.line);
        isize::try_from(line).unwrap_or(0)
    }

    /// The lines `range` touches, in screen coordinates.
    pub(crate) fn frame_for_range(view: &TerminalView, range: NSRange) -> NSRect {
        let text = Self::text(view);
        let first = text.line_of(range.location);
        let last = text.line_of(range.location + range.length.saturating_sub(1)).max(first);
        let m = view.metrics();
        let width = view.bounds().size.width;
        let mut area = m.line_rect(first, width);
        area.size.height = m.cell_height * (last + 1 - first) as f64;
        let in_window = view.convertRect_toView(area, None);
        view.window()
            .map_or(in_window, |window| window.convertRectToScreen(in_window))
    }

    /// Lets VoiceOver know the text changed.
    pub(crate) fn announce(&self, view: &TerminalView) {
        if !self.due(Instant::now(), view.ivars().presence.focused()) {
            return;
        }
        let element: &AnyObject = view;
        let changed = constant!(NSAccessibilityValueChangedNotification);
        // SAFETY: The element is this view and the name AppKit's value-changed notification.
        unsafe { objc2_app_kit::NSAccessibilityPostNotification(element, changed) };
    }

    /// Whether VoiceOver hears of the output at `now`: while the view is `focused`, at most every `ANNOUNCE_GAP`.
    fn due(&self, now: Instant, focused: bool) -> bool {
        if !focused || self.announced.get().is_some_and(|last| now - last < ANNOUNCE_GAP) {
            return false;
        }
        self.announced.set(Some(now));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voiceover_hears_of_output_only_with_the_focus_and_not_too_often() {
        let voice = Voice::default();
        let now = Instant::now();
        assert!(!voice.due(now, false));
        assert!(voice.due(now, true));
        assert!(!voice.due(now + Duration::from_millis(200), true));
        assert!(voice.due(now + Duration::from_millis(600), true));
    }

    #[test]
    fn lines_offsets_and_ranges_count_utf16_units() {
        let lines = vec!["$ echo 😀".to_string(), "😀".to_string(), String::new()];
        let screen = ScreenText::new(&lines);
        assert_eq!(screen.text(), "$ echo 😀\n😀\n");
        assert_eq!(screen.length(), 13);
        assert_eq!(screen.line_range(0), Some((0, 10)));
        assert_eq!(screen.line_range(1), Some((10, 3)));
        assert_eq!(screen.line_range(2), Some((13, 0)));
        assert_eq!(screen.line_range(3), None);
        assert_eq!(screen.line_of(0), 0);
        assert_eq!(screen.line_of(9), 0);
        assert_eq!(screen.line_of(10), 1);
        assert_eq!(screen.line_of(99), 2);
        assert_eq!(screen.offset(0, 2), 2);
        assert_eq!(screen.offset(1, 1), 12);
        assert_eq!(screen.offset(1, 9), 12, "past the end of the line");
        assert_eq!(screen.substring(7, 2).as_deref(), Some("😀"));
        assert_eq!(screen.substring(7, 1), None, "half a character");
        assert_eq!(screen.substring(12, 5), None);
    }
}
