//! The card of a request that waits for the user in the order's tab: what it asks, the field of the answer for a
//! question, "Erlauben" and "Ablehnen" for a permission (E221).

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
    request.card.setTitle(&ns(&title));
    request.note.setStringValue(&ns(note));
    let permission = asked.tool.is_some();
    request
        .question
        .setStringValue(&ns(if permission { "" } else { &asked.text }));
    request.question.setHidden(permission || !known);
    request
        .command
        .setStringValue(&ns(if permission { &asked.text } else { "" }));
    request.command.setHidden(!permission || !known);
    request.answer_line.setHidden(permission);
    request.permission.setHidden(!permission && known);
}
