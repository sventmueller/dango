//! One conversation with the Realtime API: the connection, the sound and the functions; what the microphone picks up
//! is judged in `listen`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use objc2::MainThreadMarker;
use splat_i18n::t;

use super::audio::{self, Audio, Change};
use super::realtime::{self, Call, Event};
use super::socket::Socket;
use super::tools::{self, Outcome};
use super::{Hub, Phase};
use crate::app::with_cloud;
use crate::appearance::guarded;
use crate::consent::{self, Consent, Verdict};
use crate::cost::{self, Usage};
use crate::speech_check::Heard;

/// Quiet this long ends the conversation, since every minute costs (R104).
const SILENCE: Duration = Duration::from_secs(120);
/// A command still waiting this long means the Mac is asleep or off (R105).
const MAC_WAIT: Duration = Duration::from_secs(15);
/// How long a call the user said yes to waits for the transcript of what they said since.
const TRANSCRIPT_WAIT: Duration = Duration::from_secs(5);
/// What the model is told of a call the user's last words could not be understood for.
const UNHEARD: &str = "not confirmed: the user's answer could not be understood; ask again";
/// About fifteen seconds of microphone chunks kept until the session is configured.
const BACKLOG: usize = 300;

/// Where the microphone's samples go: to the socket while open, kept back until the session is configured.
struct Gate {
    open: AtomicBool,
    ready: AtomicBool,
    socket: OnceLock<Arc<Socket>>,
    backlog: Mutex<Vec<String>>,
}

impl Gate {
    fn push(&self, samples: &[i16]) {
        if !self.open.load(Ordering::SeqCst) {
            return;
        }
        let message = realtime::append(samples);
        if self.ready.load(Ordering::SeqCst) {
            if let Some(socket) = self.socket.get() {
                socket.send(&message);
            }
        } else if let Ok(mut backlog) = self.backlog.lock()
            && backlog.len() < BACKLOG
        {
            backlog.push(message);
        }
    }

    fn release_backlog(&self) {
        let waiting = self
            .backlog
            .lock()
            .map(|mut b| std::mem::take(&mut *b))
            .unwrap_or_default();
        if let Some(socket) = self.socket.get() {
            for message in waiting {
                socket.send(&message);
            }
        }
        self.ready.store(true, Ordering::SeqCst);
    }
}

/// The way back to the conversation on the main thread from the socket's and the audio's threads.
#[derive(Clone)]
pub(super) struct Back(Arc<MainThreadBound<Weak<Talk>>>);

impl Back {
    fn run(&self, f: impl FnOnce(&Rc<Talk>) + Send + 'static) {
        let back = self.clone();
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            if let Some(talk) = back.0.get(mtm).upgrade() {
                guarded((), || f(&talk));
            }
        });
    }

    pub(super) fn later(&self, after: Duration, f: impl FnOnce(&Rc<Talk>) + Send + 'static) {
        let back = self.clone();
        let when = DispatchTime::try_from(after).unwrap_or(DispatchTime::NOW);
        let _ = DispatchQueue::main().after(when, move || back.run(f));
    }
}

pub(crate) struct Talk {
    mtm: MainThreadMarker,
    hub: Weak<Hub>,
    pub(super) back: Back,
    gate: Arc<Gate>,
    pub(super) audio: RefCell<Option<Audio>>,
    configured: Cell<bool>,
    /// An answer was asked for or is being written.
    pub(super) responding: Cell<bool>,
    pub(super) calls: Cell<usize>,
    pub(super) heard: RefCell<Heard>,
    /// Whether a function of the running round read something or failed, so the model has to speak about it.
    speak_after: Cell<bool>,
    /// Whether a function of the running round acted, which a tone confirms.
    chime_after: Cell<bool>,
    usage: Cell<Usage>,
    /// The answer playing and the frame it started at.
    item: RefCell<Option<(String, u64)>>,
    /// The user cut off the answer being written, so what still arrives of it is neither played nor carried out.
    pub(super) cut: Cell<bool>,
    pub(super) last: Cell<Instant>,
    /// The model has to answer once nothing else runs.
    pub(super) tell_when_done: Cell<bool>,
    ended: Cell<bool>,
    pub(super) consent: RefCell<Consent>,
    /// Calls the user said yes to, waiting for the transcript of what they said since, which may take it back.
    pub(super) awaiting: RefCell<Vec<Call>>,
}

impl Talk {
    /// Connects with key `key` and starts the sound.
    pub(crate) fn start(mtm: MainThreadMarker, hub: &Rc<Hub>, key: &str) -> Result<Rc<Talk>, String> {
        audio::activate()?;
        let talk = Rc::new_cyclic(|me: &Weak<Talk>| Talk {
            mtm,
            hub: Rc::downgrade(hub),
            back: Back(Arc::new(MainThreadBound::new(me.clone(), mtm))),
            gate: Arc::new(Gate {
                open: AtomicBool::new(true),
                ready: AtomicBool::new(false),
                socket: OnceLock::new(),
                backlog: Mutex::new(Vec::new()),
            }),
            audio: RefCell::new(None),
            configured: Cell::new(false),
            responding: Cell::new(false),
            calls: Cell::new(0),
            heard: RefCell::new(Heard::default()),
            speak_after: Cell::new(false),
            chime_after: Cell::new(false),
            usage: Cell::new(Usage::default()),
            item: RefCell::new(None),
            cut: Cell::new(false),
            last: Cell::new(Instant::now()),
            tell_when_done: Cell::new(false),
            ended: Cell::new(false),
            consent: RefCell::new(Consent::default()),
            awaiting: RefCell::new(Vec::new()),
        });
        if let Err(why) = talk.connect(key).and_then(|()| talk.listen()) {
            talk.close();
            return Err(why);
        }
        talk.tick();
        Ok(talk)
    }

    fn connect(&self, key: &str) -> Result<(), String> {
        let on_message = self.back.clone();
        let on_end = self.back.clone();
        let socket = Socket::open(
            key,
            move |text| {
                let event = realtime::parse(&text);
                if !matches!(event, Event::Other) {
                    on_message.run(move |talk| talk.handle(event));
                }
            },
            move |why| on_end.run(move |talk| talk.lost(&why)),
        )
        .ok_or_else(|| t("Keine Verbindung zu OpenAI").to_string())?;
        let _ = self.gate.socket.set(Arc::new(socket));
        Ok(())
    }

    fn listen(self: &Rc<Self>) -> Result<(), String> {
        let gate = Arc::clone(&self.gate);
        let drained = self.back.clone();
        let audio = Audio::start(
            Arc::new(move |samples| gate.push(&samples)),
            Arc::new(move || drained.run(|talk| talk.drained())),
            true,
        )?;
        let me = Rc::downgrade(self);
        audio.observe(move |change| {
            if let Some(talk) = me.upgrade() {
                talk.changed(change);
            }
        });
        *self.audio.borrow_mut() = Some(audio);
        Ok(())
    }

    pub(super) fn send(&self, message: &str) {
        if let Some(socket) = self.gate.socket.get() {
            socket.send(message);
        }
    }

    pub(super) fn show(&self, phase: Phase) {
        if let Some(hub) = self.hub.upgrade() {
            hub.show(phase, "");
        }
    }

    fn handle(&self, event: Event) {
        match event {
            Event::Created => self.send(&realtime::configure(&crate::appearance::language())),
            Event::Updated => self.configured(),
            Event::SpeechStarted => self.sound_began(),
            Event::SpeechStopped => self.sound_ended(),
            Event::Committed(item) => self.committed(item),
            Event::Transcribed { item, text } => self.transcribed(&item, text),
            Event::ResponseStarted => self.responding.set(true),
            Event::Audio { item, samples } => self.speak(item, &samples),
            Event::ResponseDone {
                calls,
                usage,
                cancelled,
            } => {
                let mut total = self.usage.get();
                total.add(usage);
                self.usage.set(total);
                self.done(calls, cancelled);
            }
            Event::Error { answer, code, message } => {
                eprintln!("companion: realtime error {code}: {message}");
                if !self.configured.get() || code == "invalid_api_key" {
                    self.end(Phase::Failed, &message);
                } else if code == "conversation_already_has_active_response" {
                    self.tell_when_done.set(true);
                } else if answer {
                    self.responding.set(false);
                    self.cut.set(false);
                    self.show(Phase::Listening);
                } else if !self.responding.get() && self.calls.get() == 0 && !self.audio_playing() {
                    self.show(Phase::Listening);
                }
            }
            Event::Other => {}
        }
    }

    fn configured(&self) {
        if self.configured.replace(true) {
            return;
        }
        self.gate.release_backlog();
        self.show(Phase::Listening);
    }

    pub(super) fn ended(&self) -> bool {
        self.ended.get()
    }

    pub(super) fn audio_playing(&self) -> bool {
        self.audio.borrow().as_ref().is_some_and(Audio::playing)
    }

    fn speak(&self, item: String, samples: &[i16]) {
        if self.cut.get() {
            return;
        }
        self.last.set(Instant::now());
        self.consent.borrow_mut().spoke();
        let audio = self.audio.borrow();
        let Some(audio) = audio.as_ref() else { return };
        let start = audio.play(samples);
        let mut current = self.item.borrow_mut();
        if current.as_ref().is_none_or(|(id, _)| *id != item) {
            *current = Some((item, start));
        }
        self.show(Phase::Speaking);
    }

    /// Stops the answer where the user cut in, and tells the server how much of it was heard.
    pub(super) fn interrupt(&self) {
        let audio = self.audio.borrow();
        let Some(audio) = audio.as_ref() else { return };
        if !audio.playing() {
            return;
        }
        if let Some((item, start)) = self.item.borrow_mut().take() {
            let heard = audio.played().saturating_sub(start) * 1000 / realtime::RATE_HZ;
            self.send(&realtime::truncate(&item, heard));
        }
        audio.flush();
    }

    fn done(&self, calls: Vec<Call>, cancelled: bool) {
        self.responding.set(false);
        let cancelled = self.cut.replace(false) || cancelled;
        self.last.set(Instant::now());
        let verdicts: Vec<Option<Verdict>> = calls
            .iter()
            .map(|call| {
                if cancelled {
                    return Some(Verdict::No("not carried out: the user cut in"));
                }
                consent::needed(&call.name, &call.arguments).then(|| self.consent.borrow_mut().ask())
            })
            .collect();
        self.consent.borrow_mut().response_done();
        let unsettled = self.heard.borrow().unsettled();
        if calls.is_empty() {
            if self.tell_when_done.get() {
                self.create_when_free();
            } else if !self.audio.borrow().as_ref().is_some_and(Audio::playing) {
                self.show(Phase::Listening);
            }
            return;
        }
        self.show(Phase::Thinking);
        self.speak_after.set(false);
        self.chime_after.set(false);
        self.calls.set(self.calls.get() + calls.len());
        let mut waits = false;
        for (call, verdict) in calls.into_iter().zip(verdicts) {
            match verdict {
                Some(Verdict::Pending | Verdict::Yes) if unsettled => {
                    self.awaiting.borrow_mut().push(call);
                    waits = true;
                }
                None | Some(Verdict::Yes) => self.run(&call),
                Some(Verdict::No(why)) => self.answered(&call.id, Outcome::refused(why)),
                Some(Verdict::Pending) => self.answered(&call.id, Outcome::refused(UNHEARD)),
            }
        }
        if waits {
            self.back.later(TRANSCRIPT_WAIT, |talk| {
                talk.refuse_awaiting(UNHEARD);
            });
        }
    }

    fn run(&self, call: &Call) {
        let back = self.back.clone();
        let id = call.id.clone();
        tools::run(self.mtm, call, move |outcome| {
            back.run(move |talk| talk.answered(&id, outcome));
        });
    }

    /// Runs the calls the user said yes to once it is known that they said nothing since.
    pub(super) fn judge_awaiting(&self) {
        if self.heard.borrow().unsettled() {
            return;
        }
        let calls = std::mem::take(&mut *self.awaiting.borrow_mut());
        for call in calls {
            self.run(&call);
        }
    }

    /// Refuses the calls that wait, telling the model `why`.
    pub(super) fn refuse_awaiting(&self, why: &str) {
        let calls = std::mem::take(&mut *self.awaiting.borrow_mut());
        for call in calls {
            self.answered(&call.id, Outcome::refused(why));
        }
    }

    fn answered(&self, call: &str, outcome: Outcome) {
        if self.ended.get() {
            return;
        }
        self.send(&realtime::output(call, &outcome.result));
        match outcome.command {
            Some(command) => {
                self.chime_after.set(true);
                self.watch(command);
            }
            None if outcome.quiet => {}
            None if outcome.carried => self.chime_after.set(true),
            None => self.speak_after.set(true),
        }
        let left = self.calls.get().saturating_sub(1);
        self.calls.set(left);
        if left > 0 {
            return;
        }
        // A command the Mac took needs no spoken confirmation: the model announced it, and a second answer would
        // re-bill the whole conversation (R104).
        if self.speak_after.get() || self.tell_when_done.get() {
            self.create_when_free();
        } else if !self.chime_after.get() {
            self.show(Phase::Listening);
        } else if let Some(audio) = self.audio.borrow().as_ref() {
            audio.play(&chime());
        }
    }

    /// Looks after a while whether the Mac took command `id`, which it deletes once carried out (E241), and whether
    /// its receipt refused it (E408).
    fn watch(&self, id: String) {
        self.back.later(MAC_WAIT, move |talk| {
            let back = talk.back.clone();
            with_cloud(talk.mtm, |cloud| {
                let receipts = cloud.clone();
                cloud.fetch(&format!("cmd-{id}"), &[], move |found| {
                    if matches!(found, Ok(Some(_))) {
                        return back.run(|talk| talk.mac_silent());
                    }
                    crate::remote::answer(&receipts, &id, false, move |read| {
                        if let Ok(Some((ide_companion::Outcome::Refused(why), _))) = read {
                            back.run(move |talk| talk.mac_refused(&why));
                        }
                    });
                });
            });
        });
    }

    fn mac_refused(&self, why: &str) {
        if self.ended.get() {
            return;
        }
        self.send(&realtime::note(&format!(
            "The Mac refused the last command: {why} Tell the user briefly that it was not carried out and why."
        )));
        self.create_when_free();
    }

    fn mac_silent(&self) {
        if self.ended.get() {
            return;
        }
        self.send(&realtime::note(
            "The Mac has not taken the command after 15 seconds. Tell the user briefly now that their Mac does not \
             answer, is probably asleep or off, and the command waits for up to ten minutes.",
        ));
        self.create_when_free();
    }

    fn drained(&self) {
        self.last.set(Instant::now());
        if !self.responding.get() && self.calls.get() == 0 && !self.ended.get() {
            self.show(Phase::Listening);
        }
    }

    /// Ends a quiet conversation; checks again every ten seconds.
    fn tick(&self) {
        self.back.later(Duration::from_secs(10), |talk| {
            if talk.ended.get() {
                return;
            }
            let busy = talk.calls.get() > 0
                || talk.heard.borrow().speaking()
                || talk.audio.borrow().as_ref().is_some_and(Audio::playing);
            if !busy && talk.last.get().elapsed() >= SILENCE {
                talk.end(Phase::Ended, "");
            } else {
                talk.tick();
            }
        });
    }

    fn changed(&self, change: Change) {
        let failed = {
            let audio = self.audio.borrow();
            let Some(audio) = audio.as_ref() else { return };
            let restart = match change {
                Change::Interrupted => false,
                Change::Resumed => true,
                Change::Rerouted => !audio.running(),
            };
            if restart { audio.restart().err() } else { None }
        };
        if let Some(why) = failed {
            self.end(Phase::Failed, &why);
        }
    }

    fn lost(&self, why: &str) {
        let reason = if why == "HTTP 401" {
            t("OpenAI hat den Schlüssel abgelehnt.").to_string()
        } else {
            format!("{} {why}", t("Die Verbindung zu OpenAI brach ab."))
        };
        self.end(Phase::Failed, &reason);
    }

    fn close(&self) {
        self.ended.set(true);
        self.gate.open.store(false, Ordering::SeqCst);
        if let Some(socket) = self.gate.socket.get() {
            socket.close();
        }
        if let Some(audio) = self.audio.borrow_mut().take() {
            audio.stop();
        }
        audio::deactivate();
    }

    /// Ends the conversation, showing `phase` with `reason`.
    pub(crate) fn end(&self, phase: Phase, reason: &str) {
        if self.ended.get() {
            return;
        }
        self.close();
        let usage = self.usage.get();
        if usage.responses > 0 {
            eprintln!(
                "companion: conversation cost {:.2} US cents over {} responses, {}% of input cached: {usage:?}",
                usage.cents(),
                usage.responses,
                usage.cached_percent()
            );
            cost::remember(&usage);
        }
        if let Some(hub) = self.hub.upgrade() {
            hub.finished(phase, reason);
        }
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
