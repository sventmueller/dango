//! The requests that wait for the user: which show as a card and which in the question's panel, how a card's buttons
//! lie, and the answer that goes to the Mac (E283, E284).

use ide_companion::{Action, Choice, Request, RequestKind, TEXT_CHOICE};
use splat_i18n::{t, tf};

use crate::feed::Feed;

/// The requests as shown, with the answer sent to each.
#[derive(Debug, Default)]
pub(crate) struct Requests(Vec<(Request, Option<String>)>);

impl Requests {
    /// Takes in what waits in `feed` now; whether that changes the cards.
    pub(crate) fn update(&mut self, feed: &Feed) -> bool {
        let now: Vec<(Request, Option<String>)> = (feed.requests().into_iter())
            .map(|request| {
                let answer = feed.answered(request.entry).map(str::to_owned);
                (request, answer)
            })
            .collect();
        let changed = self.0 != now;
        self.0 = now;
        changed
    }

    /// The requests that show as cards, with the choice already sent.
    pub(crate) fn cards(&self) -> impl Iterator<Item = (&Request, Option<&str>)> {
        (self.0.iter())
            .filter(|(request, _)| !in_panel(request))
            .map(|(request, answer)| (request, answer.as_deref()))
    }

    /// The request the panel shows, and whether its answer is on the way.
    pub(crate) fn panel(&self) -> Option<(&Request, bool)> {
        (self.0.iter())
            .find(|(request, _)| in_panel(request))
            .map(|(request, answer)| (request, answer.is_some()))
    }
}

/// Whether `request` is answered in the panel, which needs a Mac that describes its questions and takes the answers.
fn in_panel(request: &Request) -> bool {
    request.kind == RequestKind::Question && request.takes_text && !request.questions.is_empty()
}

/// An answer on its way.
#[derive(Debug, PartialEq)]
pub(crate) struct Answer {
    pub(crate) action: Action,
    /// What the user typed for it, which comes back into the input when the Mac refuses it.
    pub(crate) typed: Option<String>,
}

/// Answers request `entry` of thread `session` in `feed` with `choice` and its `text` or `answers`, which keeps its card
/// or panel busy; `None` when it no longer waits.
pub(crate) fn answer(
    feed: &mut Feed,
    session: String,
    entry: u64,
    choice: &str,
    (text, answers): (Option<String>, Vec<String>),
) -> Option<Answer> {
    let token = feed.token(entry)?;
    feed.answer(entry, choice);
    Some(Answer {
        typed: text.clone().filter(|_| choice == TEXT_CHOICE),
        action: Action::Answer {
            session,
            entry,
            token,
            choice: choice.to_owned(),
            text,
            answers,
        },
    })
}

/// What the input says while it is empty: what a typed message does with the request that waits, else whom it goes to.
pub(crate) fn hint(feed: &Feed, agent: Option<&str>) -> String {
    let Some(request) = feed.typed_answer() else {
        return agent.map(|agent| tf("Nachricht an {}", &[agent])).unwrap_or_default();
    };
    match request.kind {
        RequestKind::Question if request.questions.len() > 1 => t("Eigene Antwort auf alle Fragen"),
        RequestKind::Question => t("Eigene Antwort auf die Frage"),
        RequestKind::Permission => t("Mit Begründung ablehnen"),
        RequestKind::Plan => t("Kommentar zum ganzen Plan"),
    }
    .to_owned()
}

/// The symbol and name at the head of a card.
pub(crate) fn head(kind: RequestKind) -> (&'static str, &'static str) {
    match kind {
        RequestKind::Permission => ("hand.raised.fill", t("Freigabe")),
        RequestKind::Question => ("questionmark.bubble.fill", t("Frage")),
        RequestKind::Plan => ("list.bullet.clipboard.fill", t("Plan")),
    }
}

/// What the card's close button does, in a word.
pub(crate) fn decline(kind: RequestKind) -> &'static str {
    match kind {
        RequestKind::Question => t("Abbrechen"),
        RequestKind::Permission | RequestKind::Plan => t("Ablehnen"),
    }
}

/// How a card's buttons lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layout {
    Row,
    /// This one over the full width, the others side by side below it.
    Over(usize),
    Column,
}

/// The longest label that fits beside another, in characters, and how many fit one row together.
const SHORT: usize = 14;
const ROW: usize = 30;

/// The button of `choices` that is filled: the first that allows.
pub(crate) fn primary(choices: &[Choice]) -> Option<usize> {
    choices.iter().position(|choice| choice.allows)
}

/// The answers side by side when they fit one row; of three longer ones the first that allows fills the top row; more
/// go one above the other.
pub(crate) fn layout(choices: &[Choice]) -> Layout {
    let lengths = choices.iter().map(|choice| choice.label.chars().count());
    if lengths.clone().any(|length| length > SHORT) {
        return Layout::Column;
    }
    match choices.len() {
        0..=2 => Layout::Row,
        3 if lengths.sum::<usize>() <= ROW => Layout::Row,
        3 => Layout::Over(primary(choices).unwrap_or(0)),
        _ => Layout::Column,
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::{ANSWERS_CHOICE, Asked, Status};

    use super::super::samples::{feed, request, view};
    use super::*;

    fn question(entry: u64, questions: usize) -> Request {
        let asked = Asked {
            question: "Which?".into(),
            header: None,
            options: Vec::new(),
            multi: false,
        };
        Request {
            questions: vec![asked; questions],
            ..request(entry, RequestKind::Question)
        }
    }

    fn choices(labels: &[(&str, bool)]) -> Vec<Choice> {
        (labels.iter())
            .map(|(label, allows)| Choice {
                id: (*label).into(),
                label: (*label).into(),
                allows: *allows,
                always: false,
            })
            .collect()
    }

    #[test]
    fn a_described_question_goes_to_the_panel_and_the_rest_to_cards() {
        let undescribed = question(3, 0);
        let older = Request {
            takes_text: false,
            ..question(4, 1)
        };
        let plan = request(1, RequestKind::Plan);
        let mut feed = feed(view(
            Status::Waiting,
            vec![plan, question(2, 1), undescribed, older, question(5, 1)],
        ));
        let mut requests = Requests::default();
        assert!(requests.update(&feed));
        assert!(!requests.update(&feed), "nothing new to build");
        let cards: Vec<u64> = requests.cards().map(|(request, _)| request.entry).collect();
        assert_eq!(cards, [1, 3, 4]);
        assert_eq!(
            requests.panel().map(|(request, sent)| (request.entry, sent)),
            Some((2, false))
        );
        feed.answer(2, ANSWERS_CHOICE);
        assert!(requests.update(&feed));
        assert_eq!(
            requests.panel().map(|(request, sent)| (request.entry, sent)),
            Some((2, true)),
            "the panel stays until the Mac took the answer"
        );
    }

    #[test]
    fn an_answer_names_the_request_s_token_and_keeps_what_was_typed() {
        let mut feed = feed(view(Status::Waiting, vec![request(1, RequestKind::Permission)]));
        let sent = answer(&mut feed, "s".into(), 1, TEXT_CHOICE, (Some("No".into()), Vec::new()));
        let sent = sent.expect("it waits");
        assert_eq!(sent.typed.as_deref(), Some("No"));
        assert!(matches!(&sent.action, Action::Answer { token, entry: 1, .. } if token == "token-1"));
        assert_eq!(feed.answered(1), Some(TEXT_CHOICE));
        feed.unanswer(1);
        let sent = answer(&mut feed, "s".into(), 1, "allow", (None, Vec::new())).expect("it waits again");
        assert_eq!(sent.typed, None);
    }

    #[test]
    fn a_request_that_no_longer_waits_takes_no_answer() {
        let mut feed = feed(view(Status::Idle, Vec::new()));
        assert_eq!(answer(&mut feed, "s".into(), 1, "allow", (None, Vec::new())), None);
        assert_eq!(feed.answered(1), None);
    }

    #[test]
    fn the_input_says_what_a_typed_message_does() {
        let says = |requests| hint(&feed(view(Status::Waiting, requests)), Some("Claude"));
        assert_eq!(says(Vec::new()), "Nachricht an Claude");
        assert_eq!(
            says(vec![request(1, RequestKind::Permission)]),
            "Mit Begründung ablehnen"
        );
        assert_eq!(says(vec![request(1, RequestKind::Plan)]), "Kommentar zum ganzen Plan");
        assert_eq!(says(vec![question(1, 1)]), "Eigene Antwort auf die Frage");
        assert_eq!(says(vec![question(1, 2)]), "Eigene Antwort auf alle Fragen");
        assert_eq!(
            says(vec![question(1, 1), question(2, 1)]),
            "Nachricht an Claude",
            "with two open it answers neither"
        );
        assert_eq!(hint(&Feed::default(), None), "");
    }

    #[test]
    fn a_card_s_buttons_lie_as_their_labels_fit() {
        let of = |labels: &[(&str, bool)]| layout(&choices(labels));
        assert_eq!(of(&[]), Layout::Row);
        assert_eq!(of(&[("Ablehnen", false), ("Erlauben", true)]), Layout::Row);
        assert_eq!(of(&[("Nein", false), ("Ja", true), ("Immer", true)]), Layout::Row);
        assert_eq!(
            of(&[("Ablehnen", false), ("Einmal erlaub", true), ("Immer erlaube", true)]),
            Layout::Over(1)
        );
        assert_eq!(
            of(&[("Ablehnen jetzt", false), ("Ablehnen immer", false), ("Zurück", false)]),
            Layout::Over(0),
            "none allows"
        );
        assert_eq!(of(&[("Für diese Sitzung erlauben", true)]), Layout::Column);
        assert_eq!(
            of(&[("a", true), ("b", true), ("c", true), ("d", true)]),
            Layout::Column
        );
    }
}
