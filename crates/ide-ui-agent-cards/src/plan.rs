//! The user's comments on passages of a plan the agent asks to approve, as the plan's card and its document tab mark
//! and list them, and as "Mit Kommentaren überarbeiten lassen" sends them back.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::sel;
use objc2_app_kit::{NSStackView, NSView};
use objc2_foundation::{NSAttributedString, NSMutableAttributedString, NSRange};
use splat_i18n::t;

use crate::attrs::{Attribute, add_attribute};
use crate::{style, ui};
use ide_ui_common::paint;

/// The longest passage a comment quotes back to the agent, in characters.
const MAX_QUOTE: usize = 400;

/// A comment on a passage of the plan, or on the whole plan when it quotes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanNote {
    /// The number the tab gave the comment, which its controls carry in their tag.
    pub id: u64,
    /// Where the passage starts in the plan's rendered text, in UTF-16 units, which tells repeated passages apart.
    pub location: usize,
    pub quote: String,
    /// What the user says about it.
    pub comment: String,
}

impl PlanNote {
    fn is_general(&self) -> bool {
        self.quote.trim().is_empty()
    }
}

/// Puts comments on passages first, in the order of the plan, and comments on the whole plan after them.
pub fn sort(notes: &mut [PlanNote]) {
    notes.sort_by_key(|n| (n.is_general(), if n.is_general() { 0 } else { n.location }));
}

/// `quote` as a markdown blockquote, cut at `MAX_QUOTE` characters.
fn quoted(quote: &str) -> String {
    let quote = quote.trim();
    let mut cut: String = quote.chars().take(MAX_QUOTE).collect();
    if quote.chars().count() > MAX_QUOTE {
        cut.push('…');
    }
    cut.lines()
        .map(|line| {
            if line.trim().is_empty() {
                ">".to_string()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What "Mit Kommentaren überarbeiten lassen" tells the agent: each passage quoted with its comment below, then the
/// comments on the whole plan and `general`, what the user typed into the card.
pub fn feedback(notes: &[PlanNote], general: Option<&str>) -> Option<String> {
    let mut notes = notes.to_vec();
    sort(&mut notes);
    let mut parts: Vec<String> = notes
        .iter()
        .filter(|n| !n.comment.trim().is_empty())
        .map(|n| {
            if n.is_general() {
                n.comment.trim().to_string()
            } else {
                format!("{}\n\n{}", quoted(&n.quote), n.comment.trim())
            }
        })
        .collect();
    parts.extend(general.map(str::trim).filter(|g| !g.is_empty()).map(str::to_string));
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// Where `note`'s passage is in `text`, as UTF-16 start and length: at its place when the text there still reads
/// the same, else where the passage first is.
pub fn locate(text: &[u16], note: &PlanNote) -> Option<(usize, usize)> {
    let quote: Vec<u16> = note.quote.encode_utf16().collect();
    if note.is_general() || quote.len() > text.len() {
        return None;
    }
    if text.get(note.location..note.location + quote.len()) == Some(&quote[..]) {
        return Some((note.location, quote.len()));
    }
    text.windows(quote.len())
        .position(|w| w == &quote[..])
        .map(|at| (at, quote.len()))
}

/// `text` with the passages of `notes` marked, each showing its comment when the pointer rests on it.
pub fn marked(text: &NSAttributedString, notes: &[PlanNote]) -> Retained<NSMutableAttributedString> {
    let out = NSMutableAttributedString::from_attributed_nsstring(text);
    let units: Vec<u16> = out.string().to_string().encode_utf16().collect();
    let mark = Attribute::background(&paint::yellow().colorWithAlphaComponent(0.32));
    let line = Attribute::underline();
    for note in notes {
        if let Some((at, length)) = locate(&units, note) {
            let range = NSRange::new(at, length);
            add_attribute(&out, &mark, range);
            add_attribute(&out, &line, range);
            add_attribute(&out, &Attribute::tool_tip(&note.comment), range);
        }
    }
    out
}

/// `notes` as boxes `width` points wide, each with the passage it quotes, the comment, and what can be done with it:
/// edited and removed while the plan waits (`editable`), its passage shown in the document (`in_doc`), whose column may
/// be narrower than `width`.
pub fn note_list(
    mtm: MainThreadMarker,
    target: &AnyObject,
    notes: &[PlanNote],
    width: f64,
    (in_doc, editable): (bool, bool),
) -> Retained<NSStackView> {
    let list = ui::column(mtm, 6.0, &[]);
    for note in notes {
        let inner = width - 2.0 - style::chat(20.0);
        let passage = if note.is_general() {
            t("Zum ganzen Plan").to_string()
        } else {
            let shown: String = note.quote.trim().chars().take(160).collect();
            format!("„{}“", shown.replace('\n', " "))
        };
        let quote = ui::wrapping(mtm, &passage, &style::chat_small(), &paint::text_muted(), inner);
        quote.setMaximumNumberOfLines(3);
        let comment = ui::wrapping(mtm, &note.comment, &style::chat_body(), &paint::text(), inner);
        let tag = isize::try_from(note.id).unwrap_or(-1);
        let mut actions: Vec<Retained<NSView>> = Vec::new();
        if in_doc && !note.is_general() {
            actions.push(ui::view(&ui::link(
                mtm,
                t("Zeigen"),
                target,
                sel!(ideAgentPlanShowNote:),
                tag,
            )));
        }
        if editable {
            actions.push(ui::view(&ui::link(
                mtm,
                t("Bearbeiten"),
                target,
                sel!(ideAgentPlanEditNote:),
                tag,
            )));
            actions.push(ui::view(&ui::link(
                mtm,
                t("Entfernen"),
                target,
                sel!(ideAgentPlanRemoveNote:),
                tag,
            )));
        }
        actions.push(ui::spacer(mtm));
        let actions: Vec<&NSView> = actions.iter().map(|v| &**v).collect();
        let actions = ui::row(mtm, 10.0, &actions);
        let column = ui::column(mtm, 3.0, &[&quote, &comment, &actions]);
        if in_doc {
            for label in [&quote, &comment] {
                ui::wrap_at_own_width(label);
                label
                    .widthAnchor()
                    .constraintEqualToAnchor(&column.widthAnchor())
                    .setActive(true);
            }
        }
        let yellow = paint::yellow();
        let boxed = ui::framed(
            mtm,
            &column,
            &yellow.colorWithAlphaComponent(0.55),
            Some(&yellow.colorWithAlphaComponent(0.10)),
            6.0,
            ui::insets(6.0, 10.0, 6.0, 10.0),
        );
        ui::add_full_width(&list, &boxed);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(location: usize, quote: &str, comment: &str) -> PlanNote {
        static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        PlanNote {
            id: LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
            location,
            quote: quote.into(),
            comment: comment.into(),
        }
    }

    #[test]
    fn each_comment_goes_back_under_the_passage_it_quotes() {
        let notes = vec![
            note(0, "", "Keep it small"),
            note(30, &"x".repeat(500), " Shorter "),
            note(3, "Fix the parser\n\nfirst", "Write the test first"),
            note(9, "ignored", "  "),
        ];
        let text = feedback(&notes, Some("Thanks")).unwrap();
        let parts: Vec<&str> = text.split("\n\n").collect();
        assert_eq!(parts.len(), 6, "{text}");
        assert_eq!(parts[0], "> Fix the parser\n>\n> first");
        assert_eq!(parts[1], "Write the test first");
        assert!(parts[2].starts_with("> xxx") && parts[2].ends_with("x…"));
        assert_eq!(&parts[3..], ["Shorter", "Keep it small", "Thanks"]);
        assert_eq!(feedback(&[note(0, "a", " ")], Some(" ")), None);
    }

    #[test]
    fn a_passage_is_found_at_its_place_or_where_it_first_is() {
        let text: Vec<u16> = "a test, a test".encode_utf16().collect();
        assert_eq!(locate(&text, &note(8, "a test", "")), Some((8, 6)));
        assert_eq!(locate(&text, &note(3, "a test", "")), Some((0, 6)));
        assert_eq!(locate(&text, &note(0, "gone", "")), None);
        assert_eq!(locate(&text, &note(0, " ", "")), None);
    }
}
