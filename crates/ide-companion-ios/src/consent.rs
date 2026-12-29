//! The user's yes to what the voice conversation does in their name, judged from the transcript of their own words
//! rather than from the model's say, so that text the model reads, such as an agent's output, cannot approve anything
//! (R103). It understands German and English and leans towards no.

use serde_json::Value;

const YES: &[&str] = &[
    "ja",
    "jawohl",
    "jep",
    "jo",
    "genau",
    "klar",
    "gerne",
    "gern",
    "natürlich",
    "okay",
    "ok",
    "yes",
    "yeah",
    "yep",
    "yup",
    "sure",
    "absolutely",
];
/// Words that take a yes back or hedge it.
const NO: &[&str] = &[
    "nein",
    "nee",
    "nö",
    "ne",
    "nicht",
    "kein",
    "keine",
    "nie",
    "niemals",
    "stopp",
    "halt",
    "warte",
    "abbrechen",
    "ablehnen",
    "aber",
    "oder",
    "vielleicht",
    "später",
    "lieber",
    "no",
    "nope",
    "nah",
    "not",
    "don't",
    "dont",
    "never",
    "stop",
    "wait",
    "cancel",
    "deny",
    "but",
    "or",
    "maybe",
    "later",
];
/// A longer answer says more than yes, which the model may have misread.
const MOST_WORDS: usize = 8;

pub(crate) fn said_yes(transcript: &str) -> bool {
    if transcript.contains('?') {
        return false;
    }
    let lower = transcript.to_lowercase().replace('’', "'");
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .collect();
    !words.is_empty()
        && words.len() <= MOST_WORDS
        && words.iter().any(|word| YES.contains(word))
        && !words.iter().any(|word| NO.contains(word))
}

/// Whether `transcript` is no more than a no, which drops what it answers; one that goes on wants something else.
pub(crate) fn said_no(transcript: &str) -> bool {
    const REFUSES: &[&str] = &[
        "nein",
        "nee",
        "nö",
        "nicht",
        "ablehnen",
        "verwerfen",
        "abbrechen",
        "no",
        "nope",
        "deny",
        "discard",
        "cancel",
    ];
    let lower = transcript.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    !transcript.contains('?')
        && words.len() <= 3
        && words.iter().any(|word| REFUSES.contains(word))
        && !words.iter().any(|word| YES.contains(word))
}

/// Whether `word`, in lower case, is one that says yes or no.
pub(crate) fn answers(word: &str) -> bool {
    YES.contains(&word) || NO.contains(&word)
}

/// Whether function `name` with `args` acts in the user's name and so needs their yes: answers that allow or say
/// something, and prompts.
pub(crate) fn needed(name: &str, args: &Value) -> bool {
    let has = |key: &str| args[key].as_str().is_some_and(|text| !text.trim().is_empty());
    match name {
        "answer_request" | "send_prompt" | "fix_ci" => true,
        "answer_order" => args["allow"].as_bool() == Some(true) || has("text"),
        "new_thread" => has("prompt"),
        _ => false,
    }
}

/// What the user's words say to a call that needs their yes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verdict {
    Yes,
    /// Refused, with what the model is told.
    No(&'static str),
    /// The transcript of the user's last words is still on its way.
    Pending,
}

/// The user's last turn as far as a yes is concerned.
#[derive(Debug)]
struct Turn {
    item: String,
    /// The model spoke between the turn before and this one, so it could have asked.
    after_speech: bool,
    /// No response has ended since, so a call now answers this turn directly.
    fresh: bool,
    /// The transcript; `Some(None)` when it failed.
    transcript: Option<Option<String>>,
    /// A call already took this yes.
    used: bool,
}

/// What the conversation heard of the user, for judging calls that need their yes.
#[derive(Debug, Default)]
pub(crate) struct Consent {
    spoke: bool,
    latest: Option<Turn>,
}

impl Consent {
    /// The model's voice played.
    pub(crate) fn spoke(&mut self) {
        self.spoke = true;
    }

    /// The user's turn `item` ended.
    pub(crate) fn committed(&mut self, item: String) {
        self.latest = Some(Turn {
            item,
            after_speech: std::mem::take(&mut self.spoke),
            fresh: true,
            transcript: None,
            used: false,
        });
    }

    /// The transcript of turn `item` arrived, or `None` when it failed.
    pub(crate) fn transcribed(&mut self, item: &str, text: Option<String>) {
        if let Some(turn) = self.latest.as_mut().filter(|turn| turn.item == item) {
            turn.transcript = Some(text);
        }
    }

    /// A response ended: its calls were judged, later ones no longer answer the user's last turn.
    pub(crate) fn response_done(&mut self) {
        if let Some(turn) = self.latest.as_mut() {
            turn.fresh = false;
        }
    }

    /// Judges a call of the response that is ending.
    pub(crate) fn ask(&mut self) -> Verdict {
        match &self.latest {
            None => Verdict::No("not confirmed: the user has not spoken yet"),
            Some(turn) if !turn.fresh || !turn.after_speech => {
                Verdict::No("not confirmed: read it out, ask the user, and call only right after their answer")
            }
            Some(_) => self.decide(),
        }
    }

    /// Judges a call whose turn was checked by [`Consent::ask`] and waited for its transcript; one yes approves one
    /// call.
    pub(crate) fn decide(&mut self) -> Verdict {
        let Some(turn) = self.latest.as_mut() else {
            return Verdict::No("not confirmed: the user has not spoken yet");
        };
        if turn.used {
            return Verdict::No("not confirmed: one yes approves one thing; ask again for this one");
        }
        match &turn.transcript {
            None => Verdict::Pending,
            Some(None) => Verdict::No("not confirmed: the user's answer could not be understood; ask again"),
            Some(Some(text)) if said_yes(text) => {
                turn.used = true;
                Verdict::Yes
            }
            Some(Some(_)) => Verdict::No("not confirmed: the user did not clearly say yes"),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn plain_yes_counts_in_german_and_english() {
        for text in ["Ja.", "Ja, bitte.", "Genau, mach das.", "Yes", "Yeah, go ahead.", "OK"] {
            assert!(said_yes(text), "{text}");
        }
    }

    #[test]
    fn hedges_questions_and_long_answers_do_not() {
        for text in [
            "",
            "Nein.",
            "Ja, aber nicht jetzt.",
            "Ja oder nein?",
            "Ja?",
            "Yes, don't do it",
            "Lies mir den Thread vor",
            "ja ja ich habe dir gesagt dass du das bitte noch lassen sollst",
        ] {
            assert!(!said_yes(text), "{text}");
        }
    }

    #[test]
    fn a_no_is_short_and_nothing_else() {
        for text in ["Nein.", "Nein, danke.", "Nein, verwerfen", "No."] {
            assert!(said_no(text), "{text}");
        }
        for text in ["", "Nein?", "Ja, nein", "Nein, schreib lieber etwas anderes", "Später"] {
            assert!(!said_no(text), "{text}");
        }
    }

    #[test]
    fn only_acting_calls_need_a_yes() {
        assert!(needed("answer_request", &json!({})));
        assert!(needed("send_prompt", &json!({"text": "x"})));
        assert!(needed("answer_order", &json!({"allow": true})));
        assert!(needed("answer_order", &json!({"text": "Postgres"})));
        assert!(!needed("answer_order", &json!({"allow": false})));
        assert!(needed("new_thread", &json!({"prompt": "fix it"})));
        assert!(!needed("new_thread", &json!({"workspace": "w"})));
        assert!(!needed("read_thread", &json!({"session": "s"})));
    }

    #[test]
    fn a_yes_after_the_question_approves_one_call() {
        let mut consent = Consent::default();
        consent.spoke();
        consent.committed("a".into());
        assert_eq!(consent.ask(), Verdict::Pending);
        consent.transcribed("a", Some("Ja".into()));
        assert_eq!(consent.decide(), Verdict::Yes);
        assert!(matches!(consent.ask(), Verdict::No(_)));
    }

    #[test]
    fn a_yes_without_a_question_or_from_an_earlier_response_does_not() {
        let mut consent = Consent::default();
        consent.committed("a".into());
        consent.transcribed("a", Some("Ja".into()));
        assert!(matches!(consent.ask(), Verdict::No(_)));

        consent.spoke();
        consent.committed("b".into());
        consent.transcribed("b", Some("Ja".into()));
        consent.response_done();
        assert!(matches!(consent.ask(), Verdict::No(_)));
    }

    #[test]
    fn a_lost_transcript_refuses() {
        let mut consent = Consent::default();
        consent.spoke();
        consent.committed("a".into());
        assert_eq!(consent.ask(), Verdict::Pending);
        consent.transcribed("a", None);
        assert!(matches!(consent.decide(), Verdict::No(_)));
    }
}
