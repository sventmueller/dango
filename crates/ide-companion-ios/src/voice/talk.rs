//! One conversation with the Realtime API: the connection, the sound and the functions; the server hears when the
//! user's turn ends.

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
use crate::consent::{self, Consent, Verdict};
use crate::cost::{self, Usage};
use crate::look::guarded;

/// Quiet this long ends the conversation, since every minute costs (R104).
const SILENCE: Duration = Duration::from_secs(120);
/// A command still waiting this long means the Mac is asleep or off (R105).
const MAC_WAIT: Duration = Duration::from_secs(15);
/// How long a call that needs the user's yes waits for the transcript of their answer.
const TRANSCRIPT_WAIT: Duration = Duration::from_secs(5);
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
struct Back(Arc<MainThreadBound<Weak<Talk>>>);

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

    fn later(&self, after: Duration, f: impl FnOnce(&Rc<Talk>) + Send + 'static) {
        let back = self.clone();
        let when = DispatchTime::try_from(after).unwrap_or(DispatchTime::NOW);
        let _ = DispatchQueue::main().after(when, move || back.run(f));
    }
}

pub(crate) struct Talk {
    mtm: MainThreadMarker,
    hub: Weak<Hub>,
    back: Back,
    gate: Arc<Gate>,
    audio: RefCell<Option<Audio>>,
    configured: Cell<bool>,
    responding: Cell<bool>,
    calls: Cell<usize>,
    /// Whether a function of the running round read something or failed, so the model has to speak about it.
    speak_after: Cell<bool>,
    usage: Cell<Usage>,
    /// The answer playing and the frame it started at.
    item: RefCell<Option<(String, u64)>>,
    last: Cell<Instant>,
    tell_when_done: Cell<bool>,
    ended: Cell<bool>,
    consent: RefCell<Consent>,
    /// Calls that need the user's yes, waiting for the transcript of their answer.
    awaiting: RefCell<Vec<Call>>,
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
            speak_after: Cell::new(false),
            usage: Cell::new(Usage::default()),
            item: RefCell::new(None),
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

    fn send(&self, message: &str) {
        if let Some(socket) = self.gate.socket.get() {
            socket.send(message);
        }
    }

    fn show(&self, phase: Phase) {
        if let Some(hub) = self.hub.upgrade() {
            hub.show(phase, "");
        }
    }

    fn handle(&self, event: Event) {
        match event {
            Event::Created => self.send(&realtime::configure(&crate::look::language())),
            Event::Updated => self.configured(),
            Event::SpeechStarted => {
                self.last.set(Instant::now());
                self.interrupt();
                self.show(Phase::Listening);
            }
            Event::SpeechStopped => {
                self.last.set(Instant::now());
                self.show(Phase::Thinking);
            }
            Event::Committed(item) => self.consent.borrow_mut().committed(item),
            Event::Transcribed { item, text } => {
                self.consent.borrow_mut().transcribed(&item, text);
                self.judge_awaiting();
            }
            Event::ResponseStarted => self.responding.set(true),
            Event::Audio { item, samples } => self.speak(item, &samples),
            Event::ResponseDone { calls, usage } => {
                let mut total = self.usage.get();
                total.add(usage);
                self.usage.set(total);
                self.done(calls);
            }
            Event::Error { code, message } => {
                eprintln!("companion: realtime error {code}: {message}");
                if !self.configured.get() || code == "invalid_api_key" {
                    self.end(Phase::Failed, &message);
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

    fn audio_playing(&self) -> bool {
        self.audio.borrow().as_ref().is_some_and(Audio::playing)
    }

    fn speak(&self, item: String, samples: &[i16]) {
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
    fn interrupt(&self) {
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

    fn done(&self, calls: Vec<Call>) {
        self.responding.set(false);
        self.last.set(Instant::now());
        let verdicts: Vec<Option<Verdict>> = calls
            .iter()
            .map(|call| consent::needed(&call.name, &call.arguments).then(|| self.consent.borrow_mut().ask()))
            .collect();
        self.consent.borrow_mut().response_done();
        if calls.is_empty() {
            if self.tell_when_done.replace(false) {
                self.send(&realtime::bare("response.create"));
            } else if !self.audio.borrow().as_ref().is_some_and(Audio::playing) {
                self.show(Phase::Listening);
            }
            return;
        }
        self.show(Phase::Thinking);
        self.speak_after.set(false);
        self.calls.set(self.calls.get() + calls.len());
        let mut waits = false;
        for (call, verdict) in calls.into_iter().zip(verdicts) {
            match verdict {
                None | Some(Verdict::Yes) => self.run(&call),
                Some(Verdict::No(why)) => self.answered(&call.id, Outcome::refused(why)),
                Some(Verdict::Pending) => {
                    self.awaiting.borrow_mut().push(call);
                    waits = true;
                }
            }
        }
        if waits {
            self.back.later(TRANSCRIPT_WAIT, |talk| {
                talk.consent.borrow_mut().give_up();
                talk.judge_awaiting();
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

    /// Runs or refuses the calls that waited for the transcript of the user's answer, once it is there.
    fn judge_awaiting(&self) {
        let calls = std::mem::take(&mut *self.awaiting.borrow_mut());
        for call in calls {
            let verdict = self.consent.borrow_mut().decide();
            match verdict {
                Verdict::Yes => self.run(&call),
                Verdict::No(why) => self.answered(&call.id, Outcome::refused(why)),
                Verdict::Pending => self.awaiting.borrow_mut().push(call),
            }
        }
    }

    fn answered(&self, call: &str, outcome: Outcome) {
        if self.ended.get() {
            return;
        }
        self.send(&realtime::output(call, &outcome.result));
        match outcome.command {
            Some(command) => self.watch(command),
            None if outcome.carried => {}
            None => self.speak_after.set(true),
        }
        let left = self.calls.get().saturating_sub(1);
        self.calls.set(left);
        if left > 0 {
            return;
        }
        // A command the Mac took needs no spoken confirmation: the model announced it, and a second answer would
        // re-bill the whole conversation (R104).
        if self.speak_after.get() || self.tell_when_done.replace(false) {
            self.send(&realtime::bare("response.create"));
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
        if self.responding.get() || self.calls.get() > 0 {
            self.tell_when_done.set(true);
        } else {
            self.send(&realtime::bare("response.create"));
        }
    }

    fn mac_silent(&self) {
        if self.ended.get() {
            return;
        }
        self.send(&realtime::note(
            "The Mac has not taken the command after 15 seconds. Tell the user briefly now that their Mac does not \
             answer, is probably asleep or off, and the command waits for up to ten minutes.",
        ));
        if self.responding.get() || self.calls.get() > 0 {
            self.tell_when_done.set(true);
        } else {
            self.send(&realtime::bare("response.create"));
        }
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
            let busy = talk.calls.get() > 0 || talk.audio.borrow().as_ref().is_some_and(Audio::playing);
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
