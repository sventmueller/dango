//! The colours of the command at the shell's prompt without the input field (F92): the parts the field colours,
//! handed to the renderer, which draws them over the shell's own text where the shell left it in the text's colour.

use ide_suggest::Part;
use ide_terminal::Point;
use ide_ui_terminal_render::tint::{Kind, Span, Tint};
use objc2::DefinedClass;

use crate::TerminalView;

/// How long a spec or a `PATH` folder the colours need has to be read before they are looked for again.
const SPEC_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

/// The colour of `part`, where it has one.
fn kind_of(part: Part) -> Option<Kind> {
    match part {
        Part::Command => Some(Kind::Command),
        Part::Subcommand => Some(Kind::Subcommand),
        Part::Option => Some(Kind::Option),
        Part::Variable => Some(Kind::Variable),
        Part::Operator => Some(Kind::Operator),
        Part::Unknown | Part::Argument => None,
    }
}

/// The character `byte` of `text` falls on.
fn char_at(text: &str, byte: usize) -> usize {
    text.get(..byte).map_or(0, |head| head.chars().count())
}

/// The colours of the line typed at `view`'s prompt as the settings ask, while the shell waits there without the field.
pub(super) fn find(view: &TerminalView) -> Option<Tint> {
    let input = crate::host::settings_host().config().input.clone();
    if !input.highlighting && !input.underline_errors || !super::raw::at_prompt(view) {
        return None;
    }
    let (typed, cursor) = view.with_session(|session| session.typed_line()).flatten()?;
    let text = typed.text;
    // An empty line keeps a tint without parts too, so the render thread holds the echo of its first character
    // until the colours made for it arrive.
    if text.contains('\n') {
        return None;
    }
    let start = Point {
        line: cursor.line.checked_sub(typed.rows_up)?,
        column: typed.start_column,
    };
    let (highlight, waiting) = view.ivars().completer.command_parts(view, &text);
    if highlight.missing_spec.is_some() || waiting {
        if let Some(missing) = &highlight.missing_spec {
            ide_suggest::warm_spec(missing);
        }
        let id = view.id();
        ide_ui_common::util::main_after(SPEC_WAIT, move || {
            if let Some(view) = crate::find(id) {
                view.ivars().raw.suggest(&view);
            }
        });
    }
    let spans = highlight
        .spans
        .into_iter()
        .map(|span| Span {
            chars: char_at(&text, span.range.start)..char_at(&text, span.range.end),
            kind: kind_of(span.part).filter(|_| input.highlighting),
            unknown: input.underline_errors && span.part == Part::Unknown,
        })
        .filter(|span| span.kind.is_some() || span.unknown)
        .collect();
    Some(Tint { start, cursor, spans })
}

impl TerminalView {
    /// The words of the command typed at the prompt with the colours drawn over them, as `word:Kind`, `!` after a
    /// word the shell cannot run, for the self-test.
    #[cfg(feature = "selftest")]
    pub fn raw_tint_parts(&self) -> Vec<String> {
        let Some(tint) = self.ivars().raw.tint().clone() else {
            return Vec::new();
        };
        let text = self
            .with_session(|session| session.typed_line())
            .flatten()
            .map(|(typed, _)| typed.text)
            .unwrap_or_default();
        let chars: Vec<char> = text.chars().collect();
        tint.spans
            .iter()
            .map(|span| {
                let word: String = chars.get(span.chars.clone()).unwrap_or_default().iter().collect();
                let kind = span.kind.map_or_else(|| "-".to_string(), |kind| format!("{kind:?}"));
                format!("{word}:{kind}{}", if span.unknown { "!" } else { "" })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_offsets_become_character_offsets() {
        assert_eq!(char_at("ls ä 😀 x", 0), 0);
        assert_eq!(char_at("ls ä 😀 x", "ls ä".len()), 4);
        assert_eq!(char_at("ls ä 😀 x", "ls ä 😀".len()), 6);
    }

    #[test]
    fn only_coloured_parts_have_a_kind() {
        assert_eq!(kind_of(Part::Command), Some(Kind::Command));
        assert_eq!(kind_of(Part::Argument), None);
        assert_eq!(kind_of(Part::Unknown), None);
    }
}
