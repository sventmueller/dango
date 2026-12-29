//! One conversation with the Realtime API: the connection, the sound and the functions. What an event means is decided
//! in `speech::conversation`; this carries its steps out.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use objc2::MainThreadMarker;
use splat_i18n::t;

use super::Hub;
use super::audio::{self, Audio, Change};
use super::socket::Socket;
use super::{hub_tools, tools};
use crate::appearance::guarded;
use crate::context::with_cloud;
use crate::cost;
use crate::remote_model::Found;
use crate::speech::conversation::{Conversation, Speaker, Step};
use crate::speech::realtime::{self, Event, Room};
use crate::speech::state::Phase;

/// A command still waiting this long means the Mac is asleep or off.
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

/// The sound of a conversation, once it is there and until it ends.
#[derive(Default)]
struct Sound(RefCell<Option<Audio>>);

impl Sound {
    fn with<T>(&self, f: impl FnOnce(&Audio) -> T) -> Option<T> {
        self.0.borrow().as_ref().map(f)
    }
}

impl Speaker for Sound {
    fn playing(&self) -> bool {
        self.with(Audio::playing) == Some(true)
    }

    fn played(&self) -> u64 {
        self.with(Audio::played).unwrap_or(0)
    }

    fn play(&self, samples: &[i16]) -> Option<u64> {
        self.with(|audio| audio.play(samples))
    }

    fn flush(&self) {
        self.with(Audio::flush);
    }

    fn duck(&self) {
        self.with(Audio::duck);
    }

    fn hold(&self) {
        self.with(Audio::hold);
    }

    fn release(&self) {
        self.with(Audio::release);
    }
}

pub(crate) struct Talk {
    mtm: MainThreadMarker,
    hub: Weak<Hub>,
    room: Room,
    back: Back,
    gate: Arc<Gate>,
    sound: Sound,
    conversation: RefCell<Conversation>,
}

impl Talk {
    /// Connects with key `key` for a conversation in `room` and starts the sound.
    pub(crate) fn start(mtm: MainThreadMarker, hub: &Rc<Hub>, key: &str, room: Room) -> Result<Rc<Talk>, String> {
        audio::activate()?;
        let talk = Rc::new_cyclic(|me: &Weak<Talk>| Talk {
            mtm,
            hub: Rc::downgrade(hub),
            room,
            back: Back(Arc::new(MainThreadBound::new(me.clone(), mtm))),
            gate: Arc::new(Gate {
                open: AtomicBool::new(true),
                ready: AtomicBool::new(false),
                socket: OnceLock::new(),
                backlog: Mutex::new(Vec::new()),
            }),
            sound: Sound::default(),
            conversation: RefCell::new(Conversation::new(Instant::now(), room)),
        });
        if let Err(why) = talk.connect(key).and_then(|()| talk.listen()) {
            talk.close();
            return Err(why);
        }
        talk.after(|_, _| {});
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
                    on_message.run(move |talk| {
                        let language = crate::appearance::language();
                        talk.after(|conversation, sound| conversation.event(event, &language, sound, Instant::now()));
                    });
                }
            },
            move |why| on_end.run(move |talk| talk.after(|conversation, _| conversation.lost(&why))),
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
            Arc::new(move || {
                drained.run(|talk| talk.after(|conversation, sound| conversation.drained(sound, Instant::now())));
            }),
            true,
        )?;
        let me = Rc::downgrade(self);
        audio.observe(move |change| {
            if let Some(talk) = me.upgrade() {
                talk.changed(change);
            }
        });
        *self.sound.0.borrow_mut() = Some(audio);
        Ok(())
    }

    /// Tells the conversation something with `f` and does what it asks for then.
    fn after(&self, f: impl FnOnce(&mut Conversation, &dyn Speaker)) {
        let steps = {
            let mut conversation = self.conversation.borrow_mut();
            f(&mut conversation, &self.sound);
            conversation.take_steps()
        };
        for step in steps {
            self.carry_out(step);
        }
    }

    fn carry_out(&self, step: Step) {
        match step {
            Step::Send(message) => {
                if let Some(socket) = self.gate.socket.get() {
                    socket.send(&message);
                }
            }
            Step::OpenMicrophone => self.gate.release_backlog(),
            Step::Show(phase) => {
                if let Some(hub) = self.hub.upgrade() {
                    hub.show(phase, "");
                }
            }
            Step::Run(call) => {
                let back = self.back.clone();
                let id = call.id.clone();
                let done = move |outcome| {
                    back.run(move |talk: &Rc<Talk>| {
                        talk.after(|conversation, sound| conversation.answered(&id, outcome, sound));
                    });
                };
                match self.room {
                    Room::App => tools::run(self.mtm, &call, done),
                    Room::Hub => hub_tools::run(self.mtm, &call, done),
                }
            }
            Step::Decide(decision) => {
                let back = self.back.clone();
                hub_tools::decide(self.mtm, decision, move |done| {
                    back.run(move |talk| {
                        talk.after(|conversation, sound| conversation.carried_out(done, sound));
                    });
                });
            }
            Step::Look(after) => {
                let news = hub_tools::look(self.mtm, after);
                self.after(|conversation, sound| conversation.looked(news, sound));
            }
            Step::Watch(command) => self.watch(command),
            Step::Later(after, timer) => self.back.later(after, move |talk| {
                talk.after(|conversation, sound| conversation.due(timer, sound, Instant::now()));
            }),
            Step::End(phase, reason) => self.finish(phase, &reason),
        }
    }

    /// Looks after a while whether the Mac took command `id`, which it deletes once carried out, and whether its
    /// receipt refused it.
    fn watch(&self, id: String) {
        self.back.later(MAC_WAIT, move |talk| {
            let back = talk.back.clone();
            with_cloud(talk.mtm, |cloud| {
                let receipts = cloud.clone();
                cloud.fetch(&format!("cmd-{id}"), &[], move |found| {
                    if matches!(found, Ok(Some(_))) {
                        return back.run(|talk| talk.after(|conversation, _| conversation.mac_silent()));
                    }
                    crate::remote::answer(&receipts, &id, move |read| match read {
                        Ok(Found::Answered(answered)) => {
                            if let ide_companion::Outcome::Refused(why) = answered.outcome {
                                back.run(move |talk| talk.after(|conversation, _| conversation.mac_refused(&why)));
                            }
                        }
                        Ok(Found::Nothing) => {}
                        Ok(Found::Unreadable) | Err(_) => {
                            back.run(|talk| talk.after(|conversation, _| conversation.mac_unheard()))
                        }
                    });
                });
            });
        });
    }

    fn changed(&self, change: Change) {
        self.after(|conversation, _| conversation.disturbed());
        let restarted = self.sound.with(|audio| {
            let restart = match change {
                Change::Interrupted => false,
                Change::Resumed => true,
                Change::Rerouted => !audio.running(),
            };
            if restart { audio.restart() } else { Ok(()) }
        });
        if let Some(Err(why)) = restarted {
            self.end(Phase::Failed, &why);
        }
    }

    pub(crate) fn room(&self) -> Room {
        self.room
    }

    fn close(&self) {
        self.gate.open.store(false, Ordering::SeqCst);
        if let Some(socket) = self.gate.socket.get() {
            socket.close();
        }
        if let Some(audio) = self.sound.0.borrow_mut().take() {
            audio.stop();
        }
        audio::deactivate();
    }

    pub(crate) fn end(&self, phase: Phase, reason: &str) {
        self.after(|conversation, _| conversation.end(phase, reason));
    }

    fn finish(&self, phase: Phase, reason: &str) {
        self.close();
        let usage = self.conversation.borrow().usage();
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
