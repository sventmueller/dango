//! What the code screen shows of a detail, line by line, and where the reader stays when a new text comes, without
//! UIKit.

use ide_companion::{Detail, DiffKind, DiffLine};
use splat_i18n::t;

/// The text the screen sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Body {
    Lines(Vec<String>),
    Diff(Vec<DiffLine>),
    Markdown(String),
}

/// A detail ready to be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) body: Body,
    /// What was left out.
    pub(crate) note: Option<&'static str>,
    /// It is the end of a longer text: the note goes above it and the screen opens on its last line.
    pub(crate) tail: bool,
}

/// What of `detail` the screen shows, or why it shows nothing.
pub(crate) fn shown(detail: Detail) -> Result<Shown, String> {
    match detail {
        Detail::Diff(diff) => {
            if let Some(reason) = diff.reason {
                return Err(reason);
            }
            if diff.lines.is_empty() {
                return Err(t("Keine Änderungen in dieser Datei.").to_owned());
            }
            Ok(Shown {
                note: diff.truncated.then(|| t("Der Diff ist gekürzt.")),
                tail: false,
                body: Body::Diff(diff.lines),
            })
        }
        Detail::Text(tail) => {
            if let Some(reason) = tail.reason {
                return Err(reason);
            }
            if tail.lines.is_empty() {
                return Err(t("Noch keine Ausgabe.").to_owned());
            }
            Ok(Shown {
                note: tail.truncated.then(|| t("Ein Teil der Zeilen ist ausgelassen.")),
                tail: true,
                body: Body::Lines(tail.lines),
            })
        }
        Detail::File(file) => {
            if let Some(reason) = file.reason {
                return Err(reason);
            }
            if file.text.is_empty() {
                return Err(t("Die Datei ist leer.").to_owned());
            }
            let note = file.truncated.then(|| t("Der Rest der Datei ist ausgelassen."));
            let markdown = file.path.to_ascii_lowercase().ends_with(".md");
            Ok(Shown {
                note,
                tail: false,
                body: if markdown {
                    Body::Markdown(file.text)
                } else {
                    Body::Lines(file.text.lines().map(str::to_owned).collect())
                },
            })
        }
        Detail::Changes(_)
        | Detail::Git(_)
        | Detail::Ci(_)
        | Detail::Folder(_)
        | Detail::Folders(_)
        | Detail::Busy(_)
        | Detail::Order(_)
        | Detail::Picture(_)
        | Detail::Preview(_) => Err(t("Nichts zu zeigen.").to_owned()),
    }
}

/// Which text the screen shows or is setting off the main thread.
#[derive(Debug, Default)]
pub(crate) struct Setting {
    last: Option<Shown>,
    build: u64,
}

impl Setting {
    /// `shown` is to be set while the screen has a text or not (`there`): the number of the build that sets it, `None`
    /// when it is the text the screen has.
    pub(crate) fn start(&mut self, shown: &Shown, there: bool) -> Option<u64> {
        if there && self.last.as_ref() == Some(shown) {
            return None;
        }
        self.last = Some(shown.clone());
        self.build += 1;
        Some(self.build)
    }

    /// Whether build `build` is still wanted: no newer text came and none was taken away since.
    pub(crate) fn wanted(&self, build: u64) -> bool {
        self.build == build
    }

    /// The text was taken away for a waiting state, an error or a reason.
    pub(crate) fn taken_away(&mut self) {
        self.last = None;
        self.build += 1;
    }
}

/// The band behind a diff line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tint {
    Hunk,
    Added,
    Removed,
}

/// A line to set: its text, whether it is dimmed, and the band behind it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) dim: bool,
    pub(crate) tint: Option<Tint>,
}

/// The lines of `body`, a diff's with the sign git gives them.
pub(crate) fn lines(body: &Body) -> Vec<Line> {
    let line = |text: String, dim: bool, tint: Option<Tint>| Line {
        text: text.replace('\t', "    "),
        dim,
        tint,
    };
    match body {
        Body::Lines(lines) => lines.iter().map(|l| line(l.clone(), false, None)).collect(),
        Body::Markdown(text) => text.lines().map(|l| line(l.to_owned(), false, None)).collect(),
        Body::Diff(lines) => lines
            .iter()
            .map(|diff| {
                let text = &diff.text;
                match diff.kind {
                    DiffKind::Hunk => line(text.clone(), true, Some(Tint::Hunk)),
                    DiffKind::Context => line(format!(" {text}"), false, None),
                    DiffKind::Added => line(format!("+{text}"), false, Some(Tint::Added)),
                    DiffKind::Removed => line(format!("-{text}"), false, Some(Tint::Removed)),
                }
            })
            .collect(),
    }
}

/// The runs of lines with the same band: the first line's number, how many lines, and the band.
pub(crate) fn bands(lines: &[Line]) -> Vec<(usize, usize, Tint)> {
    let mut bands: Vec<(usize, usize, Tint)> = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let Some(tint) = line.tint else { continue };
        match bands.last_mut() {
            Some((from, count, last)) if *last == tint && *from + *count == n => *count += 1,
            _ => bands.push((n, 1, tint)),
        }
    }
    bands
}

/// Where the reader stands in the text: the scroll offset, and whether the end of the text is in view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) at_end: bool,
}

/// How close to the end, in points, still counts as at the end.
const END_SLACK: f64 = 24.0;

/// Where the reader stands at offset `(x, y)`, with the text seen down to `seen_to` of `height`.
pub(crate) fn place((x, y): (f64, f64), seen_to: f64, height: f64) -> Place {
    Place {
        x,
        y,
        at_end: seen_to >= height - END_SLACK,
    }
}

/// The offset a new text opens at, from `top` to `end` down: a reload keeps the reader's place `before`, and a tail
/// carries along only who stood at its end.
pub(crate) fn offset(before: Option<Place>, tail: bool, (left, top): (f64, f64), end: f64) -> (f64, f64) {
    match before {
        Some(place) if tail && place.at_end => (place.x, end),
        Some(place) => (place.x, place.y.min(end)),
        None if tail => (left, end),
        None => (left, top),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::{FileDiff, FileText, TextTail};

    fn text(lines: &[&str]) -> Shown {
        Shown {
            body: Body::Lines(lines.iter().map(|l| (*l).to_owned()).collect()),
            note: None,
            tail: false,
        }
    }

    #[test]
    fn a_reason_shows_instead_of_an_empty_text() {
        let diff = FileDiff {
            reason: Some("binary".into()),
            ..FileDiff::default()
        };
        assert_eq!(shown(Detail::Diff(diff)), Err("binary".into()));
        let nothing = [
            Detail::Diff(FileDiff::default()),
            Detail::Text(TextTail::default()),
            Detail::File(FileText::default()),
            Detail::Busy(Vec::new()),
        ];
        for detail in nothing {
            assert!(shown(detail).is_err_and(|why| !why.is_empty()));
        }
    }

    #[test]
    fn a_log_opens_at_its_end_and_says_what_is_left_out() {
        let log = TextTail::of("test", vec!["a".into(), "b".into()], 1);
        let shown = shown(Detail::Text(log)).expect("it has a line");
        assert!(shown.tail && shown.note.is_some());
        assert_eq!(shown.body, Body::Lines(vec!["b".into()]));
    }

    #[test]
    fn a_markdown_file_is_set_as_text() {
        let file = |path: &str| FileText {
            path: path.into(),
            text: "# A\nb".into(),
            ..FileText::default()
        };
        let body = |path: &str| shown(Detail::File(file(path))).map(|s| s.body);
        assert_eq!(body("docs/README.MD"), Ok(Body::Markdown("# A\nb".into())));
        assert_eq!(body("a.rs"), Ok(Body::Lines(vec!["# A".into(), "b".into()])));
        assert_eq!(lines(&Body::Markdown("# A\nb".into())).len(), 2);
    }

    #[test]
    fn the_same_text_stays_and_an_older_build_does_not_replace_a_newer_one() {
        let mut setting = Setting::default();
        let first = setting.start(&text(&["a"]), false).expect("nothing is there yet");
        let second = setting.start(&text(&["b"]), false).expect("it is another text");
        assert!(!setting.wanted(first) && setting.wanted(second));
        assert_eq!(setting.start(&text(&["b"]), true), None);
        setting.taken_away();
        assert!(!setting.wanted(second), "an error covers the screen by now");
        assert!(setting.start(&text(&["b"]), false).is_some());
    }

    #[test]
    fn neighbouring_lines_of_a_kind_share_a_band() {
        let diff = FileDiff::parse("a.rs", "@@ -1 +1 @@\n-a\n+b\n+\tc\n d");
        let lines = lines(&Body::Diff(diff.lines));
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["@@ -1 +1 @@", "-a", "+b", "+    c", " d"]);
        assert!(lines[0].dim && !lines[1].dim);
        assert_eq!(
            bands(&lines),
            [(0, 1, Tint::Hunk), (1, 1, Tint::Removed), (2, 2, Tint::Added)]
        );
    }

    #[test]
    fn a_reload_keeps_the_readers_place_and_follows_only_from_the_end() {
        let start = (0.0, -10.0);
        assert_eq!(offset(None, false, start, 500.0), start);
        assert_eq!(offset(None, true, start, 500.0), (0.0, 500.0));
        let middle = place((3.0, 100.0), 400.0, 900.0);
        assert_eq!(offset(Some(middle), true, start, 500.0), (3.0, 100.0));
        assert_eq!(offset(Some(middle), false, start, 50.0), (3.0, 50.0));
        let end = place((3.0, 480.0), 880.0, 900.0);
        assert!(end.at_end);
        assert_eq!(offset(Some(end), true, start, 700.0), (3.0, 700.0));
        assert_eq!(offset(Some(end), false, start, 700.0), (3.0, 480.0));
    }
}
