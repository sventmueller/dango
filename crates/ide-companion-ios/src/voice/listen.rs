//! What the conversation does with what the microphone picks up. The server only marks where a sound begins and ends;
//! the app waits for its transcript and answers it, and cuts a playing answer off, only for words of the user, so a
//! car's noise does neither. Meanwhile the answer plays more quietly, and pauses under a sound that lasts.

use std::time::{Duration, Instant};

use super::Phase;
use super::audio::Audio;
use super::realtime;
use super::talk::Talk;
use crate::speech_check::Sound;

/// A sound that lasts this long pauses the answer. The server reports a sound's end only after [`realtime::PAUSE_MS`]
/// of quiet, so a short noise is over by then.
const HOLD_AFTER: Duration = Duration::from_millis(realtime::PAUSE_MS + 700);
/// How long the answer stays paused under a sound that does not end, such as a radio.
const HOLD_MOST: Duration = Duration::from_secs(10);
/// How long the conversation stands still for a transcript, and an answer waits for a sound to end.
const PATIENCE: Duration = Duration::from_secs(3);
impl Talk {
    pub(super) fn sound_began(&self) {
        let playing = self.audio_playing();
        let over = playing || self.busy();
        let sound = self.heard.borrow_mut().began(over);
        if !playing {
            return self.show(Phase::Listening);
        }
        self.on_audio(Audio::duck);
        self.back.later(HOLD_AFTER, move |talk| {
            if talk.heard.borrow().lasts(sound) && talk.audio_playing() {
                talk.on_audio(Audio::hold);
            }
        });
        self.back.later(HOLD_AFTER + HOLD_MOST, move |talk| {
            if talk.heard.borrow().lasts(sound) {
                talk.on_audio(Audio::release);
                talk.on_audio(Audio::duck);
            }
        });
    }

    pub(super) fn sound_ended(&self) {
        self.heard.borrow_mut().ended();
        if !self.audio_playing() {
            self.show(Phase::Thinking);
        }
    }

    /// The sound became item `item` of the conversation, whose transcript follows.
    pub(super) fn committed(&self, item: String) {
        self.heard.borrow_mut().committed(item.clone());
        self.back.later(PATIENCE, move |talk| {
            let waited = talk.heard.borrow_mut().overdue(&item);
            if waited && !talk.ended() {
                talk.carry_on();
            }
        });
    }

    pub(super) fn transcribed(&self, item: &str, text: Option<String>) {
        let sound = self.heard.borrow_mut().transcribed(item, text);
        match sound {
            Some(Sound::Noise) => {
                self.send(&realtime::delete(item));
                self.carry_on();
            }
            Some(Sound::Earlier) => self.carry_on(),
            Some(Sound::Words) => self.take_turn(),
            None => {}
        }
        self.judge_awaiting();
    }

    /// Nobody said anything new: the answer plays on, or comes where one is due.
    fn carry_on(&self) {
        if self.heard.borrow().open() {
            return;
        }
        self.on_audio(Audio::release);
        if self.audio_playing() {
            return;
        }
        if self.busy() {
            self.show(Phase::Thinking);
        } else if self.tell_when_done.get() {
            self.create();
        } else {
            self.show(Phase::Listening);
        }
    }

    /// The user spoke: what still plays or is being written stops, and they get an answer.
    fn take_turn(&self) {
        self.last.set(Instant::now());
        self.interrupt();
        if !self.heard.borrow().sounds() {
            self.show(Phase::Thinking);
        }
        if self.responding.get() {
            self.cut.set(true);
            self.send(&realtime::bare("response.cancel"));
        }
        if self.awaiting.borrow().is_empty() {
            self.create_when_free();
        } else {
            // The refusals have the model answer.
            self.refuse_awaiting("not carried out: the user spoke again; heed what they said");
        }
    }

    /// Has the model answer as soon as nothing else runs and the user is not speaking.
    pub(super) fn create_when_free(&self) {
        if self.busy() {
            self.tell_when_done.set(true);
        } else if self.heard.borrow().open() {
            self.tell_when_done.set(true);
            self.back.later(PATIENCE, |talk| {
                if talk.tell_when_done.get() && !talk.busy() && !talk.ended() {
                    talk.create();
                }
            });
        } else {
            self.create();
        }
    }

    /// Has the model answer now. Only here the user's last turn counts for a yes, as a call of the answer it cut off
    /// must not take it.
    fn create(&self) {
        self.tell_when_done.set(false);
        let next = self.heard.borrow_mut().take_next();
        if let Some((item, transcript)) = next {
            let mut consent = self.consent.borrow_mut();
            consent.committed(item.clone());
            consent.transcribed(&item, transcript);
        }
        self.responding.set(true);
        self.send(&realtime::create());
    }

    fn busy(&self) -> bool {
        self.responding.get() || self.calls.get() > 0
    }

    fn on_audio(&self, act: impl FnOnce(&Audio)) {
        if let Some(audio) = self.audio.borrow().as_ref() {
            act(audio);
        }
    }
}
