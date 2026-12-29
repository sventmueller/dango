//! What the app has read aloud in a conversation with the central agent, and what the user's own words after it decide
//! (docs/phase-43.md, E633). The model that speaks takes no part in the decision.

use ide_companion::spoken::takes_answer;
use ide_companion::{ANSWERS_CHOICE, Action, Request};
use splat_i18n::{t, tf};

use crate::consent::{said_no, said_yes};
use crate::digest::options;

/// The most characters of a text the user has to hear whole, about a minute of speech.
const WHOLE: usize = 900;
/// A longer answer says more than which option it picks.
const MOST_WORDS: usize = 12;

/// A text read aloud word for word.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Reading {
    pub(crate) text: String,
    /// What the user decides once they heard all of it.
    pub(crate) asks: Option<Asks>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Asks {
    /// Whether the card of entry `card` goes as it reads at `revision`, on the server with the ids `prefix`.
    Card { prefix: String, card: u64, revision: u64 },
    /// Which of these answers request `entry` of thread `session` gets.
    Request {
        session: String,
        entry: u64,
        token: String,
        offers: Vec<Offer>,
    },
}

/// An answer speech may give to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    label: String,
    choice: String,
    answers: Vec<String>,
    allows: bool,
}

/// What the user's own words decided.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Decision {
    Card {
        prefix: String,
        card: u64,
        revision: u64,
        go: bool,
    },
    Answer(Action),
}

/// Why what the user decided came to nothing, in words the app reads to them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Undone(pub(crate) String);

impl Reading {
    /// A text that decides nothing.
    pub(crate) fn plain(text: impl Into<String>) -> Reading {
        Reading {
            text: text.into(),
            asks: None,
        }
    }

    /// `text` with what the user decides on it, or `instead` where it is too long to be judged by ear.
    pub(crate) fn asking(text: String, asks: Asks, instead: impl FnOnce() -> String) -> Reading {
        if text.chars().count() > WHOLE {
            return Reading::plain(instead());
        }
        Reading { text, asks: Some(asks) }
    }

    /// The request of the agent called `agent` in thread `session`, with the answers speech may give it.
    pub(crate) fn of_request(session: String, agent: &str, request: &Request) -> Reading {
        let on_screen = || tf("{} wartet auf eine Entscheidung am Bildschirm.", &[agent]);
        let offers = offers(request);
        if offers.is_empty() {
            return Reading::plain(on_screen());
        }
        let asked = request.questions.first().map(|asked| asked.question.as_str());
        let parts = match asked {
            Some(question) => vec![question],
            None => vec![request.title.as_str(), request.detail.as_str()],
        };
        let asked: Vec<&str> = parts.into_iter().filter(|part| !part.trim().is_empty()).collect();
        let labels: Vec<String> = offers.iter().map(|offer| format!("{}.", offer.label)).collect();
        let mut text = tf(
            "{} fragt: {} Zur Wahl steht: {} Was soll ich antworten?",
            &[agent, &asked.join(". "), &labels.join(" ")],
        );
        if !offers.iter().any(|offer| offer.allows) {
            text = format!("{text} {}", t("Erlauben kannst du es nur am Bildschirm."));
        }
        let asks = Asks::Request {
            session,
            entry: request.entry,
            token: request.token.clone(),
            offers,
        };
        Reading::asking(text, asks, on_screen)
    }

    /// Whether `spoken`, the words that were said for it, are all of it and nothing else.
    pub(crate) fn is_whole(&self, spoken: &str) -> bool {
        let text = words(&self.text);
        !text.is_empty() && text == words(spoken)
    }

    /// Says that what was read cannot be decided by ear.
    pub(crate) fn failed() -> Reading {
        Reading::plain(t(
            "Ich konnte das nicht Wort für Wort vorlesen. Entscheide bitte am Bildschirm.",
        ))
    }
}

/// The answers speech may give `request`.
fn offers(request: &Request) -> Vec<Offer> {
    let choices = (request.choices.iter()).map(|choice| Offer {
        label: choice.label.clone(),
        choice: choice.id.clone(),
        answers: Vec::new(),
        allows: choice.allows,
    });
    let options = options(request).map(|label| Offer {
        label: label.to_owned(),
        choice: ANSWERS_CHOICE.to_owned(),
        answers: vec![label.to_owned()],
        allows: true,
    });
    choices
        .chain(options)
        .filter(|offer| takes_answer(request, &offer.choice, &offer.answers))
        .collect()
}

impl Asks {
    /// What the user decided by saying `said` after they heard it; none where that is not clear.
    pub(crate) fn decided(&self, said: &str) -> Option<Decision> {
        match self {
            Asks::Card { prefix, card, revision } => {
                let go = match (said_yes(said), said_no(said)) {
                    (true, false) => true,
                    (false, true) => false,
                    _ => return None,
                };
                Some(Decision::Card {
                    prefix: prefix.clone(),
                    card: *card,
                    revision: *revision,
                    go,
                })
            }
            Asks::Request {
                session,
                entry,
                token,
                offers,
            } => {
                let offer = chosen(offers, said)?;
                Some(Decision::Answer(Action::Answer {
                    session: session.clone(),
                    entry: *entry,
                    token: token.clone(),
                    choice: offer.choice.clone(),
                    text: None,
                    answers: offer.answers.clone(),
                }))
            }
        }
    }
}

/// The words of `text` in lower case, without what is not spoken.
fn words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let words = lower.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

/// The one of `offers` the user names in `said`: by its words, by its place, or by yes or no where only one allows or
/// refuses.
fn chosen<'a>(offers: &'a [Offer], said: &str) -> Option<&'a Offer> {
    let heard = words(said);
    if said.contains('?') || heard.len() > MOST_WORDS {
        return None;
    }
    let mut named: Vec<(&Offer, Vec<String>)> = (offers.iter())
        .map(|offer| (offer, words(&offer.label)))
        .filter(|(_, label)| holds(&heard, label))
        .collect();
    let labels: Vec<Vec<String>> = named.iter().map(|(_, label)| label.clone()).collect();
    // Who says “Postgres 16” does not mean “Postgres” as well.
    named.retain(|(_, label)| {
        !labels
            .iter()
            .any(|other| other.len() > label.len() && holds(other, label))
    });
    match named.as_slice() {
        [(only, label)] => (!hedges(&heard, label)).then_some(only),
        [] => by_place(offers, &heard).or_else(|| by_yes(offers, said)),
        _ => None,
    }
}

/// Whether `label` stands in `heard` as it is.
fn holds(heard: &[String], label: &[String]) -> bool {
    !label.is_empty() && heard.windows(label.len()).any(|part| part == label)
}

/// Whether what stands in `heard` besides `label` may take it back.
fn hedges(heard: &[String], label: &[String]) -> bool {
    const HEDGES: &[&str] = &[
        "nicht", "kein", "keine", "oder", "aber", "statt", "warte", "not", "don", "or", "but", "instead", "wait",
    ];
    (heard.iter()).any(|word| HEDGES.contains(&word.as_str()) && !label.contains(word))
}

fn by_place<'a>(offers: &'a [Offer], heard: &[String]) -> Option<&'a Offer> {
    const PLACES: &[&[&str]] = &[
        &["erste", "ersten", "erstes", "first"],
        &["zweite", "zweiten", "zweites", "second"],
        &["dritte", "dritten", "drittes", "third"],
        &["vierte", "vierten", "viertes", "fourth"],
    ];
    const LAST: &[&str] = &["letzte", "letzten", "letztes", "last"];
    let is_said = |names: &[&str]| heard.iter().any(|word| names.contains(&word.as_str()));
    let mut places: Vec<usize> = (PLACES.iter().enumerate())
        .filter(|(_, names)| is_said(names))
        .map(|(place, _)| place)
        .collect();
    if is_said(LAST) {
        places.push(offers.len().checked_sub(1)?);
    }
    match places.as_slice() {
        [place] if !hedges(heard, &[]) => offers.get(*place),
        _ => None,
    }
}

fn by_yes<'a>(offers: &'a [Offer], said: &str) -> Option<&'a Offer> {
    let allows = match (said_yes(said), said_no(said)) {
        (true, false) => true,
        (false, true) => false,
        _ => return None,
    };
    let mut fits = offers.iter().filter(|offer| offer.allows == allows);
    fits.next().filter(|_| fits.next().is_none())
}

#[cfg(test)]
mod tests {
    use ide_companion::{Asked, Choice, Offered, RequestKind};

    use super::*;

    fn question(options: &[&str]) -> Request {
        Request {
            entry: 4,
            kind: RequestKind::Question,
            title: String::new(),
            detail: String::new(),
            choices: Vec::new(),
            takes_text: true,
            questions: vec![Asked {
                question: "Which database?".into(),
                header: None,
                options: (options.iter())
                    .map(|label| Offered {
                        label: (*label).into(),
                        description: None,
                    })
                    .collect(),
                multi: false,
            }],
            token: "77".into(),
            declinable: false,
            reads: false,
        }
    }

    fn permission(reads: bool) -> Request {
        let choice = |id: &str, label: &str, allows: bool, always: bool| Choice {
            id: id.into(),
            label: label.into(),
            allows,
            always,
        };
        Request {
            kind: RequestKind::Permission,
            title: "Read a file".into(),
            detail: "main.rs".into(),
            choices: vec![
                choice("p0", "Einmal erlauben", true, false),
                choice("p1", "Immer erlauben", true, true),
                choice("p2", "Ablehnen", false, false),
            ],
            questions: Vec::new(),
            reads,
            ..question(&[])
        }
    }

    /// What `said` answers `request` with: the choice, or the option of a question.
    fn answered(request: &Request, said: &str) -> Option<String> {
        let reading = Reading::of_request("m-1".into(), "Claude", request);
        match reading.asks?.decided(said)? {
            Decision::Answer(Action::Answer { choice, answers, .. }) => {
                Some(answers.into_iter().next().unwrap_or(choice))
            }
            decision => panic!("{decision:?}"),
        }
    }

    #[test]
    fn only_the_whole_wording_counts_as_read() {
        let reading = Reading::plain("Prüf `src/main.rs`, dann stopp.");
        assert!(reading.is_whole("prüf src main rs dann stopp"));
        assert!(!reading.is_whole("Prüf src/main.rs."));
        assert!(!reading.is_whole("Prüf src/main.rs, dann stopp. Ja."));
        assert!(!Reading::plain("…").is_whole(""), "nothing was read");
    }

    #[test]
    fn a_card_goes_by_a_plain_yes_and_is_dropped_by_a_plain_no() {
        let card = Asks::Card {
            prefix: "m".into(),
            card: 7,
            revision: 2,
        };
        let go = |said: &str| match card.decided(said) {
            Some(Decision::Card { go, card: 7, .. }) => Some(go),
            None => None,
            decision => panic!("{decision:?}"),
        };
        assert_eq!((go("Ja."), go("Ja, mach das.")), (Some(true), Some(true)));
        assert_eq!((go("Nein."), go("Nein, verwerfen.")), (Some(false), Some(false)));
        for unclear in [
            "Ja, aber später",
            "Ja?",
            "Nein, schreib lieber, dass er die Steuern prüft",
            "Hm",
            "",
        ] {
            assert_eq!(go(unclear), None, "{unclear}");
        }
    }

    #[test]
    fn an_option_is_named_by_its_words_or_its_place() {
        let asked = question(&["Postgres", "Postgres 16", "SQLite"]);
        let picked = |said: &str| answered(&asked, said);
        assert_eq!(picked("Nimm SQLite").as_deref(), Some("SQLite"));
        assert_eq!(picked("Postgres 16, bitte").as_deref(), Some("Postgres 16"));
        assert_eq!(picked("Postgres").as_deref(), Some("Postgres"));
        assert_eq!(picked("Die zweite").as_deref(), Some("Postgres 16"));
        assert_eq!(picked("the last one").as_deref(), Some("SQLite"));
        for unclear in [
            "Nicht SQLite",
            "SQLite oder Postgres",
            "Was ist SQLite?",
            "Ja",
            "Oracle",
            "Die erste oder die zweite",
        ] {
            assert_eq!(picked(unclear), None, "{unclear}");
        }
    }

    #[test]
    fn leave_is_given_by_ear_only_to_read_and_never_for_good() {
        assert_eq!(answered(&permission(true), "Ja").as_deref(), Some("p0"));
        assert_eq!(answered(&permission(true), "Nein").as_deref(), Some("p2"));
        assert_eq!(answered(&permission(true), "Immer erlauben"), None);
        assert_eq!(answered(&permission(false), "Ja"), None);
        assert_eq!(answered(&permission(false), "Einmal erlauben"), None);
        assert_eq!(answered(&permission(false), "Ablehnen").as_deref(), Some("p2"));
    }

    #[test]
    fn what_is_too_long_or_has_no_answer_by_speech_waits_on_the_screen() {
        let mut long = question(&["A", "B"]);
        long.questions[0].question = "x ".repeat(WHOLE);
        assert!(Reading::of_request("m-1".into(), "Claude", &long).asks.is_none());
        let mut several = question(&["A", "B"]);
        several.questions[0].multi = true;
        assert!(Reading::of_request("m-1".into(), "Claude", &several).asks.is_none());
    }
}
