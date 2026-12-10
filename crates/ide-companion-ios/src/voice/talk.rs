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
use crate::look::guarded;

/// Quiet this long ends the conversation, since every minute costs (R104).
const SILENCE: Duration = Duration::from_secs(120);
/// A command still waiting this long means the Mac is asleep or off (R105).
const MAC_WAIT: Duration = Duration::from_secs(15);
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

/// A running conversation.
pub(crate) struct Talk {
    mtm: MainThreadMarker,
    hub: Weak<Hub>,
    back: Back,
    gate: Arc<Gate>,
    audio: RefCell<Option<Audio>>,
    configured: Cell<bool>,
    responding: Cell<bool>,
    calls: Cell<usize>,
    /// The answer playing and the frame it started at.
    item: RefCell<Option<(String, u64)>>,
    last: Cell<Instant>,
    tell_when_done: Cell<bool>,
    ended: Cell<bool>,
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
            item: RefCell::new(None),
            last: Cell::new(Instant::now()),
            tell_when_done: Cell::new(false),
            ended: Cell::new(false),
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
            Event::Created => self.send(&realtime::configure()),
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
            Event::ResponseStarted => self.responding.set(true),
            Event::Audio { item, samples } => self.speak(item, &samples),
            Event::ResponseDone { calls } => self.done(calls),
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
        if calls.is_empty() {
            if self.tell_when_done.replace(false) {
                self.send(&realtime::bare("response.create"));
            } else if !self.audio.borrow().as_ref().is_some_and(Audio::playing) {
                self.show(Phase::Listening);
            }
            return;
        }
        self.show(Phase::Thinking);
        self.calls.set(self.calls.get() + calls.len());
        for call in calls {
            let back = self.back.clone();
            let id = call.id.clone();
            tools::run(self.mtm, &call, move |outcome| {
                back.run(move |talk| talk.answered(&id, outcome));
            });
        }
    }

    fn answered(&self, call: &str, outcome: Outcome) {
        if self.ended.get() {
            return;
        }
        self.send(&realtime::output(call, &outcome.result));
        if let Some(command) = outcome.command {
            self.watch(command);
        }
        let left = self.calls.get().saturating_sub(1);
        self.calls.set(left);
        if left == 0 {
            self.send(&realtime::bare("response.create"));
        }
    }

    /// Looks after a while whether the Mac took command `id`; it deletes what it carried out (E241).
    fn watch(&self, id: String) {
        self.back.later(MAC_WAIT, move |talk| {
            let back = talk.back.clone();
            with_cloud(talk.mtm, |cloud| {
                cloud.fetch(&format!("cmd-{id}"), &[], move |found| {
                    if matches!(found, Ok(Some(_))) {
                        back.run(|talk| talk.mac_silent());
                    }
                });
            });
        });
    }

    fn mac_silent(&self) {
        if self.ended.get() {
            return;
        }
        self.send(&realtime::note(
            "Der Mac hat den Befehl nach 15 Sekunden noch nicht übernommen. Sag dem Nutzer jetzt kurz, dass sein Mac \
             nicht antwortet, wohl schläft oder aus ist, und der Befehl bis zu zehn Minuten liegen bleibt.",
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
        if let Some(hub) = self.hub.upgrade() {
            hub.finished(phase, reason);
        }
    }
}
