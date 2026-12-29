//! Whether what the microphone picked up during a conversation is the user speaking, judged from its transcript: a
//! car's noise starts the server's voice detection as well, and must neither cut an answer off nor be answered.

use std::time::{Duration, Instant};

/// What a transcription writes down for a noise or a pause for thought; thanks are the usual invention for mere noise,
/// and real ones need no answer.
const FILLERS: &[&str] = &[
    "äh", "ähm", "öh", "öhm", "hm", "hmm", "hmmm", "mh", "mhm", "mm", "uh", "uhm", "um", "er", "erm", "ah", "oh", "eh",
    "pff", "puh", "danke", "vielen", "dank", "thank", "thanks", "you", "bye",
];

/// Single words that cut into an answer; any other single word over an answer is more likely a misheard noise.
const CUTS: &[&str] = &[
    "stopp",
    "stop",
    "halt",
    "warte",
    "wait",
    "ruhe",
    "quiet",
    "abbrechen",
    "cancel",
    "weiter",
    "next",
    "nochmal",
    "again",
    "oui",
    "non",
    "sí",
    "si",
    "sì",
    "não",
    "sim",
    "arrête",
    "attends",
    "basta",
    "espera",
    "para",
];

/// Whether `transcript` is the user speaking; `over_answer` when it was picked up while an answer played, where the
/// sound has to make a clearer case.
pub(crate) fn spoken(transcript: &str, over_answer: bool) -> bool {
    let lower = transcript.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .filter(|word| word.chars().any(char::is_alphanumeric) && !FILLERS.contains(word))
        .collect();
    match words[..] {
        [] => false,
        // Japanese, Chinese and Thai write whole sentences without spaces.
        [word] if over_answer => CUTS.contains(&word) || crate::consent::answers(word) || long(word),
        _ => true,
    }
}

/// Whether `word` is a sentence of a script that puts no spaces between words.
fn long(word: &str) -> bool {
    word.chars().filter(|c| *c >= '\u{0e00}').count() >= 2
}

/// A sound longer than this is no one speaking to the app and does not keep the conversation open.
const LONGEST_TURN: Duration = Duration::from_secs(60);

/// A sound the server made an item of the conversation, whose transcript has not come.
#[derive(Debug)]
struct Undecided {
    item: String,
    /// The number of the sound.
    order: u64,
    over_answer: bool,
    /// Its transcript takes too long to wait for.
    overdue: bool,
}

/// What the user said, with the number of its sound.
#[derive(Debug)]
struct Said {
    item: String,
    order: u64,
    transcript: String,
}

/// What a transcript showed a sound to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sound {
    Noise,
    /// The user's newest words, which the next answer is for.
    Words,
    /// Words of the user from before those they were last answered for or wait to be.
    Earlier,
}

/// What the microphone picked up in a conversation, in the order it was said; the transcripts come in any order.
#[derive(Debug, Default)]
pub(crate) struct Heard {
    /// The number of the newest sound.
    sound: u64,
    /// Since when it lasts, while it does.
    since: Option<Instant>,
    over_answer: bool,
    undecided: Vec<Undecided>,
    /// The number of the sound with the user's newest words.
    newest: u64,
    /// The user's words the next answer is for.
    next: Option<Said>,
}

impl Heard {
    /// A sound began, `over_answer` when an answer played or was on its way; its number.
    pub(crate) fn began(&mut self, over_answer: bool) -> u64 {
        self.sound += 1;
        self.since = Some(Instant::now());
        self.over_answer = over_answer;
        self.sound
    }

    pub(crate) fn ended(&mut self) {
        self.since = None;
    }

    /// The newest sound became item `item`.
    pub(crate) fn committed(&mut self, item: String) {
        self.undecided.push(Undecided {
            item,
            order: self.sound,
            over_answer: self.over_answer,
            overdue: false,
        });
    }

    /// The transcript of `item` takes too long; whether it was still waited for.
    pub(crate) fn overdue(&mut self, item: &str) -> bool {
        let Some(sound) = self.undecided.iter_mut().find(|sound| sound.item == item) else {
            return false;
        };
        sound.overdue = true;
        true
    }

    /// The transcript of `item` came, or `None` when it failed, which counts as noise; `None` for an item no longer
    /// undecided.
    pub(crate) fn transcribed(&mut self, item: &str, transcript: Option<String>) -> Option<Sound> {
        let at = self.undecided.iter().position(|sound| sound.item == item)?;
        let sound = self.undecided.remove(at);
        let Some(transcript) = transcript.filter(|text| spoken(text, sound.over_answer)) else {
            return Some(Sound::Noise);
        };
        if sound.order < self.newest {
            return Some(Sound::Earlier);
        }
        self.newest = sound.order;
        self.next = Some(Said {
            item: sound.item,
            order: sound.order,
            transcript,
        });
        Some(Sound::Words)
    }

    /// The number of the newest sound.
    pub(crate) fn latest(&self) -> u64 {
        self.sound
    }

    /// The number of the sound that became `item`, while its transcript has not come.
    pub(crate) fn number(&self, item: &str) -> Option<u64> {
        let sound = self.undecided.iter().find(|sound| sound.item == item);
        sound.map(|sound| sound.order)
    }

    /// Whether `transcript` of `item` is the user speaking.
    pub(crate) fn is_speech(&self, item: &str, transcript: &str) -> bool {
        let sound = self.undecided.iter().find(|sound| sound.item == item);
        sound.is_some_and(|sound| spoken(transcript, sound.over_answer))
    }

    /// Whether the newest sound still lasts and is number `sound`.
    pub(crate) fn lasts(&self, sound: u64) -> bool {
        self.since.is_some() && self.sound == sound
    }

    pub(crate) fn sounds(&self) -> bool {
        self.since.is_some()
    }

    /// Whether an answer should wait for a sound to end or to be judged.
    pub(crate) fn open(&self) -> bool {
        self.since.is_some() || self.undecided.iter().any(|sound| !sound.overdue)
    }

    /// Whether the user may have said something the app does not know yet.
    pub(crate) fn unsettled(&self) -> bool {
        self.unsettled_after(0)
    }

    fn unsettled_after(&self, order: u64) -> bool {
        self.since.is_some() && self.sound > order || self.undecided.iter().any(|sound| sound.order > order)
    }

    /// Whether the user may be speaking right now.
    pub(crate) fn speaking(&self) -> bool {
        self.undecided.iter().any(|sound| !sound.overdue)
            || self.since.is_some_and(|since| since.elapsed() < LONGEST_TURN)
    }

    /// The item and the transcript of the words the next answer is for, taken; no transcript where the user may have
    /// said more since, which could take a yes back.
    pub(crate) fn take_next(&mut self) -> Option<(String, Option<String>)> {
        let said = self.next.take()?;
        let final_word = !self.unsettled_after(said.order);
        Some((said.item, final_word.then_some(said.transcript)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_noise_is_nobody_speaking() {
        for text in [
            "",
            " ",
            "...",
            "Äh.",
            "Hm, hm.",
            "♪",
            "Uh…",
            "Vielen Dank.",
            "Thank you.",
        ] {
            assert!(!spoken(text, false), "{text}");
            assert!(!spoken(text, true), "{text}");
        }
    }

    #[test]
    fn a_word_counts_in_a_pause_but_over_an_answer_only_one_that_means_to_cut_in() {
        assert!(spoken("Übersicht", false));
        assert!(!spoken("Übersicht", true));
        for text in ["Stopp!", "Ja.", "Nein", "Halt", "Wait", "Ähm, stopp"] {
            assert!(spoken(text, true), "{text}");
        }
        assert!(spoken("Lies den nächsten", true));
        assert!(spoken("次のスレッドを読んで", true));
    }

    /// A conversation that heard sounds as items `items`, none transcribed yet.
    fn heard(items: &[&str]) -> Heard {
        let mut heard = Heard::default();
        for item in items {
            heard.began(false);
            heard.ended();
            heard.committed((*item).into());
        }
        heard
    }

    #[test]
    fn a_no_outlasts_the_yes_before_it_whichever_transcript_comes_first() {
        let mut late = heard(&["yes", "no"]);
        assert_eq!(late.transcribed("no", Some("Nein".into())), Some(Sound::Words));
        assert_eq!(late.transcribed("yes", Some("Ja".into())), Some(Sound::Earlier));
        assert_eq!(late.take_next(), Some(("no".into(), Some("Nein".into()))));

        let mut after = heard(&["yes", "no"]);
        after.transcribed("no", Some("Nein".into()));
        after.take_next();
        assert_eq!(after.transcribed("yes", Some("Ja".into())), Some(Sound::Earlier));
        assert_eq!(after.take_next(), None, "answered already");

        let mut open = heard(&["yes", "no"]);
        open.transcribed("yes", Some("Ja".into()));
        assert!(open.overdue("no"));
        assert!(!open.open() && open.unsettled());
        assert_eq!(
            open.take_next(),
            Some(("yes".into(), None)),
            "it may have been taken back"
        );
    }

    #[test]
    fn a_sound_lasts_until_it_ends_or_the_next_begins() {
        let mut heard = Heard::default();
        let first = heard.began(true);
        assert!(heard.lasts(first) && heard.sounds() && heard.open());
        let second = heard.began(true);
        assert!(!heard.lasts(first) && heard.lasts(second));
        heard.ended();
        assert!(!heard.lasts(second) && !heard.sounds() && !heard.open());
    }

    #[test]
    fn a_missing_transcript_is_no_speech_and_a_late_one_still_counts() {
        let mut heard = heard(&["failed", "slow"]);
        assert_eq!(heard.transcribed("failed", None), Some(Sound::Noise));
        assert!(heard.overdue("slow"));
        assert!(!heard.speaking());
        assert_eq!(heard.take_next(), None);
        assert_eq!(heard.transcribed("slow", Some("Übersicht".into())), Some(Sound::Words));
        assert_eq!(heard.transcribed("slow", None), None, "once only");
    }
}
