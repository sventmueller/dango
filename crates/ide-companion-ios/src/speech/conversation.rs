//! The state of one conversation: what each event, transcript and timer means, given the sound that plays, as
//! [`Step`]s for `voice` to carry out. The server only marks where a sound begins and ends; the app waits for its
//! transcript and answers it, and cuts a playing answer off, only for words of the user, so a car's noise does neither.
//! Meanwhile the answer plays more quietly, and pauses under a sound that lasts.

use std::time::{Duration, Instant};

use splat_i18n::t;

use super::reading::Decision;
use super::realtime::{self, Call, Event, Room};
use super::state::Phase;
use super::tools::Outcome;
use crate::consent::{self, Consent, Verdict};
use crate::cost::Usage;
use crate::speech_check::{Heard, Sound};

mod hub;

use self::hub::Desk;

/// Quiet this long ends the conversation, since every minute costs.
const SILENCE: Duration = Duration::from_secs(120);
/// How often a quiet conversation is looked at.
const LOOK: Duration = Duration::from_secs(10);
/// How long a call the user said yes to waits for the transcript of what they said since.
const TRANSCRIPT_WAIT: Duration = Duration::from_secs(5);
/// What the model is told of a call the user's last words could not be understood for.
const UNHEARD: &str = "not confirmed: the user's answer could not be understood; ask again";
/// A sound that lasts this long pauses the answer. The server reports a sound's end only after [`realtime::PAUSE_MS`]
/// of quiet, so a short noise is over by then.
const HOLD_AFTER: Duration = Duration::from_millis(realtime::PAUSE_MS + 700);
/// How long the answer stays paused under a sound that does not end, such as a radio.
const HOLD_MOST: Duration = Duration::from_secs(10);
/// How long the conversation stands still for a transcript, and an answer waits for a sound to end.
const PATIENCE: Duration = Duration::from_secs(3);

/// The loudspeaker the answers play on; one that is not open yet plays nothing.
pub(crate) trait Speaker {
    fn playing(&self) -> bool;
    /// The frames played since the player last started.
    fn played(&self) -> u64;
    /// Plays `samples` after what is already scheduled; the frame they start at, `None` when nothing plays them.
    fn play(&self, samples: &[i16]) -> Option<u64>;
    /// Drops what is scheduled.
    fn flush(&self);
    /// Plays on more quietly.
    fn duck(&self);
    /// Pauses the answer where it is.
    fn hold(&self);
    /// Plays on as before [`Speaker::duck`] and [`Speaker::hold`].
    fn release(&self);
}

/// What the app has to do for the conversation.
#[derive(Debug)]
pub(crate) enum Step {
    Send(String),
    /// Sends the server what the microphone picked up until now, and from now on at once.
    OpenMicrophone,
    /// Shows this on the buttons.
    Show(Phase),
    /// Carries the call out and hands its outcome to [`Conversation::answered`].
    Run(Call),
    /// Has what the user decided carried out and hands back with [`Conversation::carried_out`] what became of it.
    Decide(Decision),
    /// Hands [`Conversation::looked`] what came into the hub after entry `0`.
    Look(u64),
    /// Looks after a while whether the Mac took the command of this id.
    Watch(String),
    /// Comes back with [`Conversation::due`] after this time.
    Later(Duration, Timer),
    /// Closes the conversation, showing this phase with this reason.
    End(Phase, String),
}

/// What a [`Step::Later`] is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Timer {
    /// Sound number `0` may have lasted long enough to pause the answer.
    Hold(u64),
    /// Sound number `0` may have lasted too long to keep the answer paused.
    LetGo(u64),
    /// The transcript of item `0` takes too long.
    Transcript(String),
    /// The calls the user said yes to waited long enough for the transcript of what they said since.
    Awaiting,
    /// An answer waited long enough for a sound to end.
    Answer,
    /// The conversation may have been quiet for too long.
    Quiet,
    /// Something to read waited long enough for a sound to end.
    Reading,
    /// The user had long enough to decide on reading number `0`.
    Undecided(u64),
    /// The hub may have an answer.
    Follow,
}

/// How far the connection came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Connection {
    /// The server has not taken the configuration yet.
    Connecting,
    Live,
    Ended,
}

/// The answer the server owes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    None,
    /// It was asked for or is being written.
    Writing,
    /// The user cut it off, so what still arrives of it is neither played nor carried out.
    CutOff,
}

impl Answer {
    /// The server began to write; it still does so with an answer that was cut off.
    fn started(&mut self) {
        match self {
            Answer::None => *self = Answer::Writing,
            Answer::Writing | Answer::CutOff => {}
        }
    }

    /// The user spoke; whether an answer has to be cancelled for that.
    fn cut(&mut self) -> bool {
        match self {
            Answer::None => false,
            Answer::Writing | Answer::CutOff => {
                *self = Answer::CutOff;
                true
            }
        }
    }

    /// The answer ended or does not come; whether the user cut it off before.
    fn ended(&mut self) -> bool {
        std::mem::replace(self, Answer::None) == Answer::CutOff
    }
}

/// What follows a round of function calls; of several calls the one that asks for most decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum After {
    Nothing,
    /// A function acted, which a tone confirms.
    Chime,
    /// A function read something or failed, so the model has to speak about it.
    Speak,
}

pub(crate) struct Conversation {
    connection: Connection,
    answer: Answer,
    /// The id of the response being written.
    response: Option<String>,
    /// The user cut in on a reading the server has not begun, which can only be stopped by its id.
    cut_reading: bool,
    /// The functions still running.
    calls: usize,
    /// What follows once they ended.
    after: After,
    heard: Heard,
    usage: Usage,
    /// The answer playing and the frame it started at.
    item: Option<(String, u64)>,
    /// When something was last said or heard.
    last: Instant,
    /// The model has to answer once nothing else runs.
    tell_when_done: bool,
    consent: Consent,
    /// Calls the user said yes to, waiting for the transcript of what they said since, which may take it back.
    awaiting: Vec<Call>,
    /// What a conversation with the hub holds besides.
    hub: Option<Desk>,
    steps: Vec<Step>,
}

impl Conversation {
    pub(crate) fn new(now: Instant, room: Room) -> Conversation {
        Conversation {
            hub: (room == Room::Hub).then(Desk::default),
            connection: Connection::Connecting,
            answer: Answer::None,
            response: None,
            cut_reading: false,
            calls: 0,
            after: After::Nothing,
            heard: Heard::default(),
            usage: Usage::default(),
            item: None,
            last: now,
            tell_when_done: false,
            consent: Consent::default(),
            awaiting: Vec::new(),
            steps: vec![Step::Later(LOOK, Timer::Quiet)],
        }
    }

    /// What there is to do since the last call, in order.
    pub(crate) fn take_steps(&mut self) -> Vec<Step> {
        std::mem::take(&mut self.steps)
    }

    /// What the conversation was billed so far.
    pub(crate) fn usage(&self) -> Usage {
        self.usage
    }

    /// The server said `event`; `language` is the app's.
    pub(crate) fn event(&mut self, event: Event, language: &str, speaker: &dyn Speaker, now: Instant) {
        if self.is_over() {
            return;
        }
        match event {
            Event::Created => {
                let room = if self.hub.is_some() { Room::Hub } else { Room::App };
                self.send(realtime::configure(language, room));
            }
            Event::Updated => self.configured(),
            Event::SpeechStarted => self.sound_began(speaker),
            Event::SpeechStopped => self.sound_ended(speaker),
            Event::Committed(item) => {
                self.heard.committed(item.clone());
                self.later(PATIENCE, Timer::Transcript(item));
            }
            Event::Transcribed { item, text } => self.transcribed(&item, text, speaker, now),
            Event::ResponseStarted(id) => {
                self.answer.started();
                let was_read = std::mem::take(&mut self.cut_reading);
                if was_read && self.answer == Answer::CutOff {
                    self.send(realtime::cancel(Some(&id)));
                }
                self.response = Some(id);
            }
            Event::Audio { item, samples } => self.speak(item, &samples, speaker, now),
            Event::Spoken(text) => self.spoken(text),
            Event::ResponseDone {
                calls,
                usage,
                cancelled,
                whole,
            } => {
                self.usage.add(usage);
                self.response = None;
                self.cut_reading = false;
                if self.reads() {
                    self.read_out(whole, speaker, now);
                } else {
                    self.done(calls, cancelled, speaker, now);
                }
            }
            Event::Error { answer, code, message } => self.refused(answer, &code, message, speaker),
            Event::Other => {}
        }
    }

    /// The time of a [`Step::Later`] for `timer` came.
    pub(crate) fn due(&mut self, timer: Timer, speaker: &dyn Speaker, now: Instant) {
        if self.is_over() {
            return;
        }
        match timer {
            Timer::Hold(sound) => {
                if self.heard.lasts(sound) && speaker.playing() {
                    speaker.hold();
                }
            }
            Timer::LetGo(sound) => {
                if self.heard.lasts(sound) {
                    speaker.release();
                    speaker.duck();
                }
            }
            Timer::Transcript(item) => {
                if self.heard.overdue(&item) {
                    self.carry_on(speaker);
                }
            }
            Timer::Awaiting => {
                self.refuse_awaiting(UNHEARD, speaker);
                self.undecided(speaker);
            }
            Timer::Answer => {
                if self.tell_when_done && !self.busy() {
                    self.create();
                }
            }
            Timer::Reading => self.read_next(true, speaker),
            Timer::Undecided(reading) => self.let_go(reading, speaker),
            Timer::Follow => self.follow(now),
            Timer::Quiet => {
                let busy = self.is_owed(now) || self.calls > 0 || self.heard.speaking() || speaker.playing();
                if !busy && now.duration_since(self.last) >= SILENCE {
                    self.end(Phase::Ended, "");
                } else {
                    self.later(LOOK, Timer::Quiet);
                }
            }
        }
    }

    pub(crate) fn answered(&mut self, call: &str, outcome: Outcome, speaker: &dyn Speaker) {
        if self.is_over() {
            return;
        }
        self.send(realtime::output(call, &outcome.result));
        if let Some(brought) = outcome.brought {
            self.take_in(*brought);
        }
        let after = match outcome.command {
            Some(command) => {
                self.steps.push(Step::Watch(command));
                After::Chime
            }
            None if outcome.quiet => After::Nothing,
            None if outcome.carried => After::Chime,
            None => After::Speak,
        };
        self.after = self.after.max(after);
        self.calls = self.calls.saturating_sub(1);
        if self.calls > 0 {
            return;
        }
        // A command the Mac took needs no spoken confirmation: the model announced it, and a second answer would
        // re-bill the whole conversation.
        let after = if self.tell_when_done { After::Speak } else { self.after };
        match after {
            After::Speak => self.create_when_free(),
            After::Chime => {
                speaker.play(&chime());
            }
            After::Nothing => self.show(Phase::Listening),
        }
        self.read_next(false, speaker);
    }

    pub(crate) fn mac_refused(&mut self, why: &str) {
        self.tell(&format!(
            "The Mac refused the last command: {why} Tell the user briefly that it was not carried out and why."
        ));
    }

    /// What the Mac said of a command it was sent cannot be read.
    pub(crate) fn mac_unheard(&mut self) {
        self.tell(
            "The Mac's answer to the last command could not be read. Tell the user briefly that it is unclear whether \
             the command was carried out, and to look in the app before asking for it again.",
        );
    }

    /// The Mac has not taken a command it was sent.
    pub(crate) fn mac_silent(&mut self) {
        self.tell(
            "The Mac has not taken the command after 15 seconds. Tell the user briefly now that their Mac does not \
             answer, is probably asleep or off, and the command waits for up to ten minutes.",
        );
    }

    /// The last of the answer finished playing.
    pub(crate) fn drained(&mut self, speaker: &dyn Speaker, now: Instant) {
        self.last = now;
        if !self.busy() && !self.is_over() {
            self.show(Phase::Listening);
            self.heard_out();
            self.read_next(false, speaker);
        }
    }

    pub(crate) fn lost(&mut self, why: &str) {
        let reason = if why == "HTTP 401" {
            t("OpenAI hat den Schlüssel abgelehnt.").to_string()
        } else {
            format!("{} {why}", t("Die Verbindung zu OpenAI brach ab."))
        };
        self.end(Phase::Failed, &reason);
    }

    /// Ends the conversation, showing `phase` with `reason`; only the first end counts.
    pub(crate) fn end(&mut self, phase: Phase, reason: &str) {
        if std::mem::replace(&mut self.connection, Connection::Ended) != Connection::Ended {
            self.steps.push(Step::End(phase, reason.to_owned()));
        }
    }

    fn send(&mut self, message: String) {
        self.steps.push(Step::Send(message));
    }

    fn show(&mut self, phase: Phase) {
        self.steps.push(Step::Show(phase));
    }

    fn later(&mut self, after: Duration, timer: Timer) {
        self.steps.push(Step::Later(after, timer));
    }

    fn is_over(&self) -> bool {
        self.connection == Connection::Ended
    }

    fn busy(&self) -> bool {
        self.answer != Answer::None || self.calls > 0
    }

    /// Has the model tell the user `note`.
    fn tell(&mut self, note: &str) {
        if self.is_over() {
            return;
        }
        self.send(realtime::note(note));
        self.create_when_free();
    }

    fn configured(&mut self) {
        match self.connection {
            Connection::Connecting => {
                self.connection = Connection::Live;
                self.steps.push(Step::OpenMicrophone);
                self.show(Phase::Listening);
            }
            Connection::Live | Connection::Ended => {}
        }
    }

    /// The server refused something, the request for an answer when `answer`.
    fn refused(&mut self, answer: bool, code: &str, message: String, speaker: &dyn Speaker) {
        eprintln!("companion: realtime error {code}: {message}");
        if self.connection == Connection::Connecting || code == "invalid_api_key" {
            self.end(Phase::Failed, &message);
        } else if code == "conversation_already_has_active_response" {
            self.tell_when_done = true;
        } else if answer {
            self.answer.ended();
            self.unread();
            self.show(Phase::Listening);
        } else if !self.busy() && !speaker.playing() {
            self.show(Phase::Listening);
        }
    }

    fn sound_began(&mut self, speaker: &dyn Speaker) {
        let playing = speaker.playing();
        let sound = self.heard.began(playing || self.busy());
        if !playing {
            return self.show(Phase::Listening);
        }
        speaker.duck();
        self.later(HOLD_AFTER, Timer::Hold(sound));
        self.later(HOLD_AFTER + HOLD_MOST, Timer::LetGo(sound));
    }

    fn sound_ended(&mut self, speaker: &dyn Speaker) {
        self.heard.ended();
        if !speaker.playing() {
            self.show(Phase::Thinking);
        }
    }

    fn transcribed(&mut self, item: &str, text: Option<String>, speaker: &dyn Speaker, now: Instant) {
        self.note_turn(item, text.as_deref());
        if text.is_none() {
            // It may have taken back what the user just decided.
            self.undecided(speaker);
        }
        match self.heard.transcribed(item, text) {
            Some(Sound::Noise) => {
                self.send(realtime::delete(item));
                self.carry_on(speaker);
            }
            Some(Sound::Earlier) => self.carry_on(speaker),
            Some(Sound::Words) => self.take_turn(speaker, now),
            None => {}
        }
        self.judge_awaiting(speaker);
    }

    /// Nobody said anything new: the answer plays on, or comes where one is due.
    fn carry_on(&mut self, speaker: &dyn Speaker) {
        if self.heard.open() {
            return;
        }
        speaker.release();
        if speaker.playing() {
            return;
        }
        if self.busy() {
            self.show(Phase::Thinking);
        } else if self.tell_when_done {
            self.create();
        } else {
            self.show(Phase::Listening);
            self.read_next(false, speaker);
        }
    }

    /// The user spoke: what still plays or is being written stops, and they get an answer.
    fn take_turn(&mut self, speaker: &dyn Speaker, now: Instant) {
        self.last = now;
        if self.decides() {
            return;
        }
        self.interrupt(speaker);
        if !self.heard.sounds() {
            self.show(Phase::Thinking);
        }
        if self.answer.cut() {
            self.send(realtime::cancel(self.response.as_deref()));
        }
        if self.awaiting.is_empty() {
            self.create_when_free();
        } else {
            // The refusals have the model answer.
            self.refuse_awaiting("not carried out: the user spoke again; heed what they said", speaker);
        }
    }

    /// Stops the answer where the user cut in, and tells the server how much of it was heard.
    fn interrupt(&mut self, speaker: &dyn Speaker) {
        // The server keeps nothing of what was only read aloud.
        let was_read = self.break_off();
        self.cut_reading |= was_read && self.response.is_none() && self.answer != Answer::None;
        if !speaker.playing() {
            return;
        }
        if let Some((item, start)) = self.item.take().filter(|_| !was_read) {
            let heard = speaker.played().saturating_sub(start) * 1000 / realtime::RATE_HZ;
            self.send(realtime::truncate(&item, heard));
        }
        speaker.flush();
    }

    fn speak(&mut self, item: String, samples: &[i16], speaker: &dyn Speaker, now: Instant) {
        if self.answer == Answer::CutOff {
            return;
        }
        self.last = now;
        self.consent.spoke();
        let Some(start) = speaker.play(samples) else { return };
        self.sounded();
        if self.item.as_ref().is_none_or(|(id, _)| *id != item) {
            self.item = Some((item, start));
        }
        self.show(Phase::Speaking);
    }

    /// The model's response ended with the functions it calls.
    fn done(&mut self, calls: Vec<Call>, cancelled: bool, speaker: &dyn Speaker, now: Instant) {
        let cancelled = self.answer.ended() || cancelled;
        self.last = now;
        let verdicts: Vec<Option<Verdict>> = calls
            .iter()
            .map(|call| {
                if cancelled {
                    return Some(Verdict::No("not carried out: the user cut in"));
                }
                if self.hub.is_some() {
                    return hub::is_of_words(&call.name).then_some(Verdict::Yes);
                }
                consent::needed(&call.name, &call.arguments).then(|| self.consent.ask())
            })
            .collect();
        self.consent.response_done();
        if calls.is_empty() {
            if self.tell_when_done {
                self.create_when_free();
            } else if !speaker.playing() {
                self.show(Phase::Listening);
                self.read_next(false, speaker);
            }
            return;
        }
        self.show(Phase::Thinking);
        self.after = After::Nothing;
        self.calls += calls.len();
        let unsettled = self.heard.unsettled();
        let waiting = self.awaiting.len();
        for (call, verdict) in calls.into_iter().zip(verdicts) {
            match verdict {
                Some(Verdict::Pending | Verdict::Yes) if unsettled => self.awaiting.push(call),
                None | Some(Verdict::Yes) => self.run(call, speaker),
                Some(Verdict::No(why)) => self.answered(&call.id, Outcome::refused(why), speaker),
                Some(Verdict::Pending) => self.answered(&call.id, Outcome::refused(UNHEARD), speaker),
            }
        }
        if self.awaiting.len() > waiting {
            self.later(TRANSCRIPT_WAIT, Timer::Awaiting);
        }
    }

    /// Runs the calls the user said yes to once it is known that they said nothing since.
    fn judge_awaiting(&mut self, speaker: &dyn Speaker) {
        if !self.heard.unsettled() {
            for call in std::mem::take(&mut self.awaiting) {
                self.run(call, speaker);
            }
            self.settle();
        }
    }

    /// Refuses the calls that wait, telling the model `why`.
    fn refuse_awaiting(&mut self, why: &str, speaker: &dyn Speaker) {
        for call in std::mem::take(&mut self.awaiting) {
            self.answered(&call.id, Outcome::refused(why), speaker);
        }
    }

    /// Has the model answer as soon as nothing else runs and the user is not speaking.
    fn create_when_free(&mut self) {
        if self.busy() {
            self.tell_when_done = true;
        } else if self.heard.open() {
            self.tell_when_done = true;
            self.later(PATIENCE, Timer::Answer);
        } else {
            self.create();
        }
    }

    /// Has the model answer now. Only here the user's last turn counts for a yes, as a call of the answer it cut off
    /// must not take it.
    fn create(&mut self) {
        self.tell_when_done = false;
        if let Some((item, transcript)) = self.heard.take_next() {
            self.consent.committed(item.clone());
            self.consent.transcribed(&item, transcript);
        }
        self.answer = Answer::Writing;
        self.send(realtime::create());
    }
}

/// Two short rising tones that say a command went to the Mac.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a few thousand samples within ±6,000"
)]
fn chime() -> Vec<i16> {
    let rate = realtime::RATE;
    let tone = |hz: f64, ms: f64| {
        let count = (rate * ms / 1000.0) as usize;
        (0..count).map(move |n| {
            let at = n as f64 / rate;
            let fade = (n.min(count - n) as f64 / (rate * 0.01)).min(1.0);
            (f64::sin(at * hz * std::f64::consts::TAU) * fade * 6_000.0) as i16
        })
    };
    tone(880.0, 90.0).chain(tone(1_320.0, 120.0)).collect()
}

#[cfg(test)]
mod tests;
