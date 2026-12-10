//! The card of a request that waits for the user in the order's tab: what it asks, the field of the answer for a
//! question, "Erlauben" and "Ablehnen" for a permission (E221).

use ide_factory::station::Asked;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSBox, NSLayoutConstraintOrientation, NSStackView, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::WIDTH;
use crate::model::detail::Detail;
use crate::ui;
use ide_ui_common::style::space;
use ide_ui_common::util::ns;

/// The card and the views in it that [`show_request`] fills.
pub(super) struct RequestUi {
    pub(super) card: Retained<NSBox>,
    /// What to do, or where to read the request when the log does not hold its text.
    pub(super) note: Retained<NSTextField>,
    pub(super) question: Retained<NSTextField>,
    /// What the tool would run on, left to right (E3).
    pub(super) command: Retained<NSTextField>,
    pub(super) answer_line: Retained<NSStackView>,
    pub(super) answer: Retained<NSTextField>,
    pub(super) permission: Retained<NSStackView>,
}

pub(super) fn request_card(mtm: MainThreadMarker, me: &AnyObject) -> RequestUi {
    let card = NSBox::new(mtm);
    let column = ui::column(mtm, space::S);
    let question = ui::text(mtm, "", WIDTH);
    let command = ui::code(mtm, "", WIDTH);
    for label in [&question, &command] {
        label.setSelectable(true);
    }
    let note = ui::note(mtm, "", WIDTH);
    let answer = crate::actions::line_field(mtm, "", t("Antwort"));
    answer
        .widthAnchor()
        .constraintGreaterThanOrEqualToConstant(160.0)
        .setActive(true);
    answer.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    let send = ui::button(mtm, t("Antwort senden"), me, sel!(ideFactoryAnswer:), 0);
    let answer_line = ui::row(mtm, space::M);
    answer_line.addArrangedSubview(&answer);
    answer_line.addArrangedSubview(&send);
    let permission = ui::row(mtm, space::M);
    permission.addArrangedSubview(&ui::button(mtm, t("Erlauben"), me, sel!(ideFactoryAllow:), 0));
    permission.addArrangedSubview(&ui::button(mtm, t("Ablehnen"), me, sel!(ideFactoryRefuse:), 0));
    for view in [&*question as &NSView, &command, &note, &answer_line, &permission] {
        column.addArrangedSubview(view);
    }
    card.setContentView(Some(&column));
    card.setHidden(true);
    RequestUi {
        card,
        note,
        question,
        command,
        answer_line,
        answer,
        permission,
    }
}

/// Shows what the request of `detail` asks, or hides the card when none waits.
pub(super) fn show_request(request: &RequestUi, detail: &Detail) {
    let Some(asked) = detail.asked().filter(|_| detail.request().is_some()) else {
        request.card.setHidden(true);
        return;
    };
    request.card.setHidden(false);
    let look = look(asked);
    request.card.setTitle(&ns(&look.title));
    request.note.setStringValue(&ns(look.note));
    request.question.setStringValue(&ns(look.question));
    request.question.setHidden(!look.shows_question);
    request.command.setStringValue(&ns(look.command));
    request.command.setHidden(!look.shows_command);
    request.answer_line.setHidden(!look.shows_answer);
    request.permission.setHidden(!look.shows_permission);
}

/// What the card of a request says and which of its parts show.
#[derive(Debug, PartialEq, Eq)]
struct Look<'a> {
    title: String,
    note: &'static str,
    question: &'a str,
    shows_question: bool,
    command: &'a str,
    shows_command: bool,
    shows_answer: bool,
    shows_permission: bool,
}

/// The card of `asked`; a request whose text the log does not hold offers both the answer and the permission.
fn look(asked: &Asked) -> Look<'_> {
    let known = !asked.text.is_empty();
    let (title, note) = match (&asked.tool, known) {
        (Some(tool), _) => (
            tf("Freigabe: {}", &[tool]),
            t(
                "Der Agent möchte das außerhalb der Grenzen des Auftrags ausführen. „Ablehnen“ sagt ihm, dass er ohne auskommen muss.",
            ),
        ),
        (None, true) => (
            t("Rückfrage des Agenten").to_string(),
            t("Der Auftrag wartet, bis du antwortest."),
        ),
        (None, false) => (
            t("Anfrage des Agenten").to_string(),
            t(
                "Der Auftrag wartet auf deine Antwort oder Freigabe. Frage und Befehl stehen in der Sitzung des Agenten.",
            ),
        ),
    };
    let permission = asked.tool.is_some();
    Look {
        title,
        note,
        question: if permission { "" } else { &asked.text },
        shows_question: !permission && known,
        command: if permission { &asked.text } else { "" },
        shows_command: permission && known,
        shows_answer: !permission,
        shows_permission: permission || !known,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(text: &str, tool: Option<&str>) -> Asked {
        Asked {
            text: text.to_string(),
            tool: tool.map(str::to_string),
        }
    }

    #[test]
    fn a_question_shows_its_text_and_the_answer_field_only() {
        let asked = asked("Which format?", None);
        let look = look(&asked);
        assert_eq!(look.title, t("Rückfrage des Agenten"));
        assert_eq!(look.question, "Which format?");
        assert!(look.shows_question && look.shows_answer);
        assert_eq!(look.command, "");
        assert!(!look.shows_command && !look.shows_permission);
    }

    #[test]
    fn a_permission_names_its_tool_and_shows_the_command_not_the_question() {
        let asked = asked("rm -rf target", Some("Bash"));
        let look = look(&asked);
        assert_eq!(look.title, tf("Freigabe: {}", &["Bash"]));
        assert_eq!(look.command, "rm -rf target");
        assert!(look.shows_command && look.shows_permission);
        assert_eq!(look.question, "");
        assert!(!look.shows_question && !look.shows_answer);
    }

    #[test]
    fn a_permission_without_its_input_hides_the_empty_command() {
        let asked = asked("", Some("WebFetch"));
        let look = look(&asked);
        assert!(!look.shows_command);
        assert!(look.shows_permission);
        assert!(!look.shows_answer);
    }

    #[test]
    fn a_request_the_log_does_not_hold_offers_answer_and_permission() {
        let asked = asked("", None);
        let look = look(&asked);
        assert_eq!(look.title, t("Anfrage des Agenten"));
        assert!(look.shows_answer && look.shows_permission);
        assert!(!look.shows_question && !look.shows_command);
    }

    #[test]
    fn each_kind_of_request_says_something_else_below_its_title() {
        let question = asked("q", None);
        let unknown = asked("", None);
        let permission = asked("c", Some("Bash"));
        let notes = [look(&question).note, look(&unknown).note, look(&permission).note];
        assert_ne!(notes[0], notes[1]);
        assert_ne!(notes[1], notes[2]);
        assert_ne!(notes[0], notes[2]);
    }
}
