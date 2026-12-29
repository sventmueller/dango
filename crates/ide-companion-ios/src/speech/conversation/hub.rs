//! What a conversation with the central agent holds besides (docs/phase-43.md, E633): the user's own turns, which alone
//! are passed on, the texts to read aloud one after the other, and the yes the app waits for after one of them. A yes
//! counts only in a stretch of speech that began once the whole wording had been played.

use std::collections::VecDeque;

use serde_json::json;

use super::*;
use crate::speech::hub::{ANSWER, News, QUESTION, TELL};
use crate::speech::reading::{Asks, Decision, Reading, Undone};
use crate::speech::tools::Brought;

/// How many of the user's turns may go to the hub together.
const TURNS: usize = 6;
/// How long the app waits for a decision before it reads on; the card stays on the screen.
const DECIDE: Duration = Duration::from_secs(45);
/// How often the app looks whether the hub answered, and for how long.
const FOLLOW: Duration = Duration::from_secs(1);
const FOLLOW_MOST: Duration = Duration::from_secs(600);

/// What is being read aloud.
#[derive(Debug)]
struct Aloud {
    reading: Reading,
    /// The words that were said for it, as the model wrote them down.
    spoken: String,
    /// Some of it was played.
    sounded: bool,
    /// All of it is there; `None` while it still comes.
    whole: Option<bool>,
}

/// What was read last.
#[derive(Debug)]
struct Last {
    reading: Reading,
    /// The newest sound when it had been heard whole; without it, it takes no answer but can be read again.
    after: Option<u64>,
}

/// What the user decides on now.
#[derive(Debug)]
struct Waiting {
    number: u64,
    asks: Asks,
    /// The sound that was the newest as the reading ended: only a later one is an answer.
    after: u64,
}

/// The answer the hub owes.
#[derive(Debug, Clone, Copy)]
struct Owed {
    since: Instant,
    /// The last entry that was looked at.
    entry: u64,
}

#[derive(Debug, Default)]
pub(super) struct Desk {
    /// What the user said, by the number of its sound, until it is passed on.
    turns: Vec<(u64, String)>,
    queue: VecDeque<Reading>,
    aloud: Option<Aloud>,
    last: Option<Last>,
    waiting: Option<Waiting>,
    /// Counts what the user was asked.
    asked: u64,
    /// Said, but the user may have gone on speaking.
    decided: Option<Decision>,
    owed: Option<Owed>,
}

/// Whether function `name` takes the user's words, so that it waits until all of them are known.
pub(super) fn is_of_words(name: &str) -> bool {
    [TELL, ANSWER].contains(&name)
}

/// What the app does for a call.
enum Filled {
    Run(Call),
    Answered(Outcome),
    Decided(Decision),
}

impl Desk {
    /// Makes `call` one the app can carry out, with the user's own words in it.
    fn fill(&mut self, mut call: Call) -> Filled {
        match call.name.as_str() {
            TELL => {
                let turns = call.arguments["turns"].as_u64().and_then(|n| usize::try_from(n).ok());
                let surplus = self.turns.len().saturating_sub(turns.unwrap_or(1).max(1));
                let said: Vec<String> = self
                    .turns
                    .split_off(surplus)
                    .into_iter()
                    .map(|(_, text)| text)
                    .collect();
                self.turns.clear();
                if said.is_empty() {
                    let why = "the user said nothing new since the last message";
                    return Filled::Answered(Outcome::refused(why));
                }
                call.arguments = json!({"text": said.join(" ")});
                Filled::Run(call)
            }
            QUESTION if call.arguments["again"].as_bool() == Some(true) => Filled::Answered(match &self.last {
                Some(last) => Outcome::reads(last.reading.clone()),
                None => Outcome::refused("nothing was read yet"),
            }),
            ANSWER => match (&self.last, self.turns.last()) {
                (
                    Some(Last {
                        reading:
                            Reading {
                                asks: Some(asks @ Asks::Request { .. }),
                                ..
                            },
                        after: Some(after),
                    }),
                    Some((number, said)),
                ) if number > after => match asks.decided(said) {
                    Some(decision) => Filled::Decided(decision),
                    None => Filled::Answered(Outcome::refused("the user's words name none of the answers; ask again")),
                },
                _ => Filled::Answered(Outcome::refused(
                    "nothing read last takes an answer now; call read_question, after which the user answers",
                )),
            },
            _ => Filled::Run(call),
        }
    }
}

impl Conversation {
    /// Carries `call` out, or answers it at once.
    pub(super) fn run(&mut self, call: Call, speaker: &dyn Speaker) {
        let Some(desk) = &mut self.hub else {
            return self.steps.push(Step::Run(call));
        };
        let id = call.id.clone();
        match desk.fill(call) {
            Filled::Run(call) => self.steps.push(Step::Run(call)),
            Filled::Answered(outcome) => self.answered(&id, outcome, speaker),
            Filled::Decided(decision) => {
                desk.last = None;
                self.decide(decision);
                let quiet = Outcome {
                    quiet: true,
                    ..Outcome::result(json!({"note": "The app gives the answer; say nothing."}))
                };
                self.answered(&id, quiet, speaker);
            }
        }
    }

    /// Notes what the user said in `item`, in the order it was said.
    pub(super) fn note_turn(&mut self, item: &str, text: Option<&str>) {
        let (Some(desk), Some(number)) = (&mut self.hub, self.heard.number(item)) else {
            return;
        };
        let Some(text) = text.filter(|text| self.heard.is_speech(item, text)) else {
            return;
        };
        let at = desk.turns.partition_point(|(other, _)| *other < number);
        desk.turns.insert(at, (number, text.trim().to_owned()));
        let surplus = desk.turns.len().saturating_sub(TURNS);
        desk.turns.drain(..surplus);
    }

    /// Whether the user's newest words decide on what was read to them, which is then under way.
    pub(super) fn decides(&mut self) -> bool {
        let Some(desk) = &mut self.hub else { return false };
        desk.decided = None;
        let Some(waiting) = desk.waiting.take() else {
            return false;
        };
        let Some((number, said)) = desk.turns.last() else {
            return false;
        };
        let decision = waiting.asks.decided(said).filter(|_| *number > waiting.after);
        let Some(decision) = decision else { return false };
        desk.turns.clear();
        self.heard.take_next();
        if self.heard.unsettled() {
            desk.waiting = Some(waiting);
            desk.decided = Some(decision);
            self.later(TRANSCRIPT_WAIT, Timer::Awaiting);
        } else {
            desk.last = None;
            self.decide(decision);
        }
        true
    }

    fn decide(&mut self, decision: Decision) {
        self.calls += 1;
        self.steps.push(Step::Decide(decision));
        self.show(Phase::Thinking);
    }

    /// The user said nothing more after they decided.
    pub(super) fn settle(&mut self) {
        let Some(desk) = &mut self.hub else { return };
        if let Some(decision) = desk.decided.take() {
            desk.waiting = None;
            desk.last = None;
            self.decide(decision);
        }
    }

    /// Nobody knows what the user said after they decided, so it is asked anew.
    pub(super) fn undecided(&mut self, speaker: &dyn Speaker) {
        let Some(desk) = &mut self.hub else { return };
        if desk.decided.take().is_none() {
            return;
        }
        desk.waiting = None;
        let again = desk.last.take().map(|last| last.reading);
        let why = t("Ich habe dich nicht sicher verstanden. Ich lese es noch einmal vor.");
        for reading in again.into_iter().chain([Reading::plain(why)]) {
            desk.queue.push_front(reading);
        }
        self.read_next(false, speaker);
    }

    /// What the user decided was carried out, or was not for the reason `done` gives.
    pub(crate) fn carried_out(&mut self, done: Result<(), Undone>, speaker: &dyn Speaker) {
        if self.is_over() {
            return;
        }
        self.calls = self.calls.saturating_sub(1);
        match done {
            Ok(()) => {
                self.send(realtime::note("The app carried out what the user just decided."));
                speaker.play(&chime());
            }
            Err(Undone(why)) => {
                let said = splat_i18n::tf("Das ging nicht: {}", &[&why]);
                self.take_in(Brought::Text(Reading::plain(said)));
            }
        }
        if self.calls == 0 && self.tell_when_done {
            self.create_when_free();
        }
        self.read_next(false, speaker);
    }

    /// Takes in what a function brought.
    pub(super) fn take_in(&mut self, brought: Brought) {
        let Some(desk) = &mut self.hub else { return };
        let entry = match brought {
            Brought::Text(reading) => return desk.queue.push_back(reading),
            Brought::Owed(entry) => entry,
        };
        // One look after the other finds the answers to both.
        let entry = desk.owed.map_or(entry, |owed| owed.entry.min(entry));
        let owed = Owed {
            since: Instant::now(),
            entry,
        };
        if desk.owed.replace(owed).is_none() {
            self.later(FOLLOW, Timer::Follow);
        }
    }

    /// Whether the hub still owes the user an answer.
    pub(super) fn is_owed(&self, now: Instant) -> bool {
        let owed = self.hub.as_ref().and_then(|desk| desk.owed);
        owed.is_some_and(|owed| now.duration_since(owed.since) < FOLLOW_MOST)
    }

    pub(super) fn follow(&mut self, now: Instant) {
        let is_owed = self.is_owed(now);
        let Some(desk) = &mut self.hub else { return };
        match desk.owed {
            Some(owed) if is_owed => self.steps.push(Step::Look(owed.entry)),
            _ => desk.owed = None,
        }
    }

    /// `news` came into the hub, none while its server does not answer.
    pub(crate) fn looked(&mut self, news: Option<News>, speaker: &dyn Speaker) {
        if self.is_over() {
            return;
        }
        let Some(desk) = &mut self.hub else { return };
        let Some(owed) = &mut desk.owed else { return };
        let mut is_done = false;
        if let Some(news) = news {
            owed.entry = news.upto;
            is_done = news.done;
            desk.queue.extend(news.readings);
        }
        if is_done {
            desk.owed = None;
        } else {
            self.later(FOLLOW, Timer::Follow);
        }
        self.read_next(false, speaker);
    }

    /// Whether a text is being read aloud.
    pub(super) fn reads(&self) -> bool {
        self.hub.as_ref().is_some_and(|desk| desk.aloud.is_some())
    }

    /// Reads the next text once nothing else is said, asked or under way; `anyway` while a sound does not end.
    pub(super) fn read_next(&mut self, anyway: bool, speaker: &dyn Speaker) {
        let is_free = self.connection == Connection::Live
            && !self.busy()
            && !self.tell_when_done
            && self.awaiting.is_empty()
            && !speaker.playing();
        let Some(desk) = &mut self.hub else { return };
        if !is_free || desk.aloud.is_some() || desk.waiting.is_some() || desk.queue.is_empty() {
            return;
        }
        if self.heard.open() && !anyway {
            return self.later(PATIENCE, Timer::Reading);
        }
        let Some(reading) = desk.queue.pop_front() else { return };
        let message = realtime::read_aloud(&reading.text);
        desk.aloud = Some(Aloud {
            reading,
            spoken: String::new(),
            sounded: false,
            whole: None,
        });
        self.answer = Answer::Writing;
        self.send(message);
    }

    pub(super) fn sounded(&mut self) {
        if let Some(aloud) = self.hub.as_mut().and_then(|desk| desk.aloud.as_mut()) {
            aloud.sounded = true;
        }
    }

    /// `text` was said aloud.
    pub(super) fn spoken(&mut self, text: String) {
        if let Some(aloud) = self.hub.as_mut().and_then(|desk| desk.aloud.as_mut()) {
            aloud.spoken = text;
        }
    }

    /// All there is of the text being read is there, and it may still play.
    pub(super) fn read_out(&mut self, whole: bool, speaker: &dyn Speaker, now: Instant) {
        self.answer.ended();
        self.last = now;
        if let Some(aloud) = self.hub.as_mut().and_then(|desk| desk.aloud.as_mut()) {
            aloud.whole = Some(whole);
        }
        if speaker.playing() {
            return;
        }
        self.show(Phase::Listening);
        self.heard_out();
        if self.tell_when_done {
            self.create_when_free();
        }
        self.read_next(false, speaker);
    }

    /// What was read has been heard to its end, so that the user may decide on it from now on.
    pub(super) fn heard_out(&mut self) {
        let Some(desk) = &mut self.hub else { return };
        let Some(aloud) = desk.aloud.take_if(|aloud| aloud.whole.is_some()) else {
            return;
        };
        self.item = None;
        let after = self.heard.latest();
        desk.last = Some(Last {
            reading: aloud.reading.clone(),
            after: Some(after),
        });
        let is_whole = aloud.whole == Some(true) && aloud.sounded && aloud.reading.is_whole(&aloud.spoken);
        let Some(asks) = aloud.reading.asks else {
            return self.send(realtime::note("The app read something of the hub to the user."));
        };
        if !is_whole {
            desk.last = None;
            return desk.queue.push_front(Reading::failed());
        }
        desk.asked += 1;
        let number = desk.asked;
        desk.waiting = Some(Waiting { number, asks, after });
        self.later(DECIDE, Timer::Undecided(number));
        self.send(realtime::note(
            "The app asked the user something and hears their answer itself.",
        ));
    }

    /// The user did not decide on reading `number`, which stays on the screen.
    pub(super) fn let_go(&mut self, number: u64, speaker: &dyn Speaker) {
        let Some(desk) = &mut self.hub else { return };
        // A decision that waits for a transcript is settled by that or by its own time.
        if desk.decided.is_none() && desk.waiting.take_if(|waiting| waiting.number == number).is_some() {
            self.read_next(false, speaker);
        }
    }

    /// The server did not read the text.
    pub(super) fn unread(&mut self) {
        if let Some(desk) = &mut self.hub {
            desk.aloud = None;
        }
    }

    /// The user cut in: nothing that was to be read is read any more. Whether something was.
    pub(super) fn break_off(&mut self) -> bool {
        let Some(desk) = &mut self.hub else { return false };
        desk.queue.clear();
        let aloud = desk.aloud.take();
        let was_read = aloud.is_some();
        if let Some(aloud) = aloud {
            desk.last = Some(Last {
                reading: aloud.reading,
                after: None,
            });
        }
        was_read
    }

    /// The sound went away for a while, as for a call: what the user was asked meanwhile takes no answer any more.
    pub(crate) fn disturbed(&mut self) {
        let Some(desk) = &mut self.hub else { return };
        desk.waiting = None;
        desk.decided = None;
        if let Some(aloud) = &mut desk.aloud {
            aloud.sounded = false;
            aloud.reading.asks = None;
        }
    }
}
