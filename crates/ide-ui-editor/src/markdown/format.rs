//! The format commands of splat's toolbar as source edits: a style toggles on the selection or the word at the caret,
//! a block kind toggles on the selected lines; each is one undo step.

use std::ops::Range;

use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::scale;
use ide_ui_common::ui_size::scaled;
use objc2::MainThreadOnly;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSTextField};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::t;
use splat_markdown::commands::{self, Edit, InlineStyle, ListStyle};
use splat_markdown::doc::AlertKind;
use splat_markdown::text::{Byte, TextAt};

use super::{Command, apply, insert, text_and_selection};
use crate::util::{constant, ns};
use crate::view::EditorTextView;

/// A command that takes one of several kinds, which a menu of the format bar offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    /// A code block in the language at this place of [`languages`].
    CodeBlock(usize),
    Alert(AlertKind),
    Diagram(insert::Diagram),
}

/// Where the tags of each kind of choice begin, past those of [`Command`].
const ALERT_TAGS: isize = 100;
const DIAGRAM_TAGS: isize = 120;
const LANGUAGE_TAGS: isize = 200;

impl Choice {
    pub(crate) fn tag(self) -> isize {
        match self {
            Choice::CodeBlock(n) => LANGUAGE_TAGS + n.cast_signed(),
            Choice::Alert(kind) => ALERT_TAGS + index_of(&AlertKind::ALL, kind),
            Choice::Diagram(diagram) => DIAGRAM_TAGS + index_of(&insert::Diagram::ALL, diagram),
        }
    }

    pub(crate) fn of_tag(tag: isize) -> Option<Choice> {
        let at = |base: isize| usize::try_from(tag - base).ok();
        if tag >= LANGUAGE_TAGS {
            at(LANGUAGE_TAGS)
                .filter(|n| *n < languages().count())
                .map(Choice::CodeBlock)
        } else if tag >= DIAGRAM_TAGS {
            insert::Diagram::ALL
                .get(at(DIAGRAM_TAGS)?)
                .copied()
                .map(Choice::Diagram)
        } else if tag >= ALERT_TAGS {
            AlertKind::ALL.get(at(ALERT_TAGS)?).copied().map(Choice::Alert)
        } else {
            None
        }
    }
}

fn index_of<T: PartialEq>(all: &[T], one: T) -> isize {
    all.iter().position(|x| *x == one).unwrap_or_default().cast_signed()
}

/// The languages a code block can be in, by info string and name; the first is none.
pub(crate) fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    std::iter::once(("", t("Ohne Sprache"))).chain(splat_markdown::code::MENU.iter().copied())
}

pub(crate) fn run(view: &EditorTextView, command: Command) {
    match command {
        Command::Link => {
            if let Some(url) = ask_link(view) {
                link_with(view, &url);
            }
            return;
        }
        Command::Table => return insert::table(view),
        Command::Image => return insert::image(view),
        _ => {}
    }
    let (text, sel) = text_and_selection(view);
    if let Some(edit) = edit_of(command, &text, sel) {
        apply(view, &edit, command.title().trim_end_matches(" …"));
    }
}

/// What `command` changes in `text` with `sel` selected; `None` for a command that changes nothing there or asks first.
fn edit_of(command: Command, text: &str, sel: Range<Byte>) -> Option<Edit> {
    let doc = splat_markdown::reader::parse(text);
    let inline = |style| commands::toggle_inline(&doc, sel.clone(), style);
    let heading = |level: u8| {
        let current = commands::active_at(&doc, sel.start).heading;
        commands::set_heading(&doc, sel.clone(), if current == level { 0 } else { level })
    };
    Some(match command {
        Command::Bold => inline(InlineStyle::Bold),
        Command::Italic => inline(InlineStyle::Italic),
        Command::Strikethrough => inline(InlineStyle::Strikethrough),
        Command::Code => inline(InlineStyle::Code),
        Command::Underline => inline(InlineStyle::Underline),
        Command::Highlight => inline(InlineStyle::Highlight),
        Command::Superscript => inline(InlineStyle::Superscript),
        Command::Subscript => inline(InlineStyle::Subscript),
        Command::RemoveFormatting => commands::remove_formatting(&doc, sel),
        Command::Paragraph => commands::set_heading(&doc, sel, 0),
        Command::Heading1 => heading(1),
        Command::Heading2 => heading(2),
        Command::Heading3 => heading(3),
        Command::Heading4 => heading(4),
        Command::Heading5 => heading(5),
        Command::Heading6 => heading(6),
        Command::BulletList => commands::toggle_list(text, sel, ListStyle::Bullet),
        Command::NumberedList => commands::toggle_list(text, sel, ListStyle::Numbered),
        Command::TaskList => commands::toggle_list(text, sel, ListStyle::Task),
        Command::Quote => commands::toggle_quote(text, sel),
        Command::CodeBlock => commands::code_block_language(&doc, sel, ""),
        Command::Formula => commands::insert_formula(text, sel),
        Command::Footnote => commands::insert_footnote(text, sel),
        Command::Rule => commands::insert_rule(text, sel),
        Command::Toc => commands::insert_toc(&doc, sel)?,
        _ => return None,
    })
}

/// Runs the command `choice` on the selection of `view`.
pub(crate) fn choose(view: &EditorTextView, choice: Choice) {
    let (text, sel) = text_and_selection(view);
    let doc = splat_markdown::reader::parse(&text);
    let (edit, name) = match choice {
        Choice::CodeBlock(n) => {
            let language = languages().nth(n).map_or("", |(info, _)| info);
            (commands::code_block_language(&doc, sel, language), t("Codeblock"))
        }
        Choice::Alert(kind) => (commands::insert_alert(&doc, sel, kind), t("Hinweisbox")),
        Choice::Diagram(diagram) => (commands::insert_diagram(&text, sel, &diagram.template()), t("Diagramm")),
    };
    apply(view, &edit, name);
}

/// Inserts a link to `url` at the selection of `view`.
fn link_with(view: &EditorTextView, url: &str) {
    let (text, sel) = text_and_selection(view);
    apply(view, &link_edit(&text, sel, url), t("Link einfügen"));
}

/// The link to `url` at `sel`, which becomes its text; without a selection the address is the text.
fn link_edit(text: &str, sel: Range<Byte>, url: &str) -> Edit {
    let selected = text.at(sel.clone()).to_string();
    let label = if selected.trim().is_empty() {
        url
    } else {
        selected.as_str()
    };
    commands::insert_link(text, sel, url, label)
}

/// Asks for the address of a link, offering one on the pasteboard; `None` when the user cancels.
fn ask_link(view: &EditorTextView) -> Option<String> {
    let mtm = view.mtm();
    let offered = NSPasteboard::generalPasteboard()
        .stringForType(constant!(NSPasteboardTypeString))
        .map(|s| s.to_string().trim().to_string())
        .filter(|s| s.contains("://") && !s.contains(char::is_whitespace))
        .unwrap_or_default();
    let field = NSTextField::textFieldWithString(&ns(&offered), mtm);
    scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(300.0), scaled(24.0)),
    ));
    let answer = Alert::new(mtm, t("Link einfügen"))
        .informative(t("Adresse des Links:"))
        .button(t("Einfügen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field)
        .run_modal();
    if !first(answer) {
        return None;
    }
    let url = field.stringValue().to_string().trim().to_string();
    (!url.is_empty()).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# Notiz\n\nEin Wort hier.\n\nZweite Zeile\n";

    fn part(text: &str, part: &str) -> Range<Byte> {
        let start = text.find(part).unwrap();
        Byte::new(start)..Byte::new(start + part.len())
    }

    /// `text` after the menu item of `command` with `selected` selected.
    fn after(command: Command, text: &str, selected: &str) -> String {
        let command = Command::of_tag(command as isize).unwrap();
        edit_of(command, text, part(text, selected)).unwrap().applied_to(text)
    }

    #[test]
    fn each_style_and_block_command_marks_the_source_as_its_name_says_and_takes_the_marks_off_again() {
        for (command, selected, marked) in [
            (Command::Bold, "Wort", "**Wort**"),
            (Command::Italic, "Wort", "*Wort*"),
            (Command::Strikethrough, "Wort", "~~Wort~~"),
            (Command::Code, "Wort", "`Wort`"),
            (Command::Heading1, "Zweite", "\n# Zweite Zeile"),
            (Command::Heading2, "Zweite", "\n## Zweite Zeile"),
            (Command::Heading3, "Zweite", "\n### Zweite Zeile"),
            (Command::BulletList, "Zweite", "\n- Zweite Zeile"),
            (Command::NumberedList, "Zweite", "\n1. Zweite Zeile"),
            (Command::TaskList, "Zweite", "\n- [ ] Zweite Zeile"),
            (Command::Quote, "Zweite", "\n> Zweite Zeile"),
        ] {
            let on = after(command, NOTE, selected);
            assert!(on.contains(marked), "{command:?}: {on:?}");
            assert_eq!(after(command, &on, selected), NOTE, "{command:?} again");
        }
    }

    #[test]
    fn a_heading_command_of_another_level_changes_the_level() {
        assert_eq!(after(Command::Heading3, "# Wort\n", "Wort"), "### Wort\n");
    }

    #[test]
    fn a_code_block_goes_around_the_selected_line() {
        let block = after(Command::CodeBlock, NOTE, "Zweite Zeile");
        assert!(block.contains("```\nZweite Zeile\n```"), "{block:?}");
    }

    #[test]
    fn a_link_takes_the_selection_as_its_text_and_without_one_the_address() {
        let url = "https://example.org";
        let linked = link_edit(NOTE, part(NOTE, "Wort"), url).applied_to(NOTE);
        assert!(linked.contains("Ein [Wort](https://example.org) hier."), "{linked:?}");
        let caret = Byte::new(0)..Byte::new(0);
        assert_eq!(link_edit("", caret, url).applied_to(""), format!("[{url}]({url})"));
    }

    #[test]
    fn every_choice_comes_back_from_its_tag_and_no_tag_of_a_command_is_one() {
        let choices = (0..languages().count())
            .map(Choice::CodeBlock)
            .chain(AlertKind::ALL.map(Choice::Alert))
            .chain(insert::Diagram::ALL.map(Choice::Diagram));
        for choice in choices {
            assert_eq!(Choice::of_tag(choice.tag()), Some(choice));
        }
        for command in super::super::ALL {
            assert_eq!(Choice::of_tag(command as isize), None, "{command:?}");
        }
        assert_eq!(Choice::of_tag(LANGUAGE_TAGS + 999), None);
    }

    #[test]
    fn tags_between_the_kinds_name_no_choice() {
        let past_alerts = ALERT_TAGS + isize::try_from(AlertKind::ALL.len()).unwrap();
        assert_eq!(Choice::of_tag(past_alerts), None);
        assert_eq!(Choice::of_tag(DIAGRAM_TAGS - 1), None);
        let past_diagrams = DIAGRAM_TAGS + isize::try_from(insert::Diagram::ALL.len()).unwrap();
        assert_eq!(Choice::of_tag(past_diagrams), None);
        assert_eq!(Choice::of_tag(LANGUAGE_TAGS - 1), None);
        assert_eq!(Choice::of_tag(LANGUAGE_TAGS), Some(Choice::CodeBlock(0)));
        assert_eq!(Choice::of_tag(-1), None);
    }
}
