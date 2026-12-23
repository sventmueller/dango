//! The heartbeat of the app's connections to servers (E434): every little while, and at once after the Mac woke up,
//! each connection is asked whether its server still answers; one that does not is let go and built again, the tabs
//! on its sessions showing that meanwhile. A server that stays away is looked for again with a growing pause (E425).
//!
//! The connections are asked from a thread of their own (E472): a server ends a Mac's that stays silent, and a main
//! thread that is busy, or whose timers App Nap stretches, would be that.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use ide_core::LockRepairing;
use ide_server_client::Client;

use crate::Host;

/// How often a connection is asked whether its server answers.
const BEAT: Duration = Duration::from_secs(20);
/// The least time between two questions, whatever a server says.
const SHORTEST: Duration = Duration::from_secs(1);
/// How long the server may take for that.
const WAIT: Duration = Duration::from_secs(5);
/// The first pause before a lost server is looked for again, and the longest.
const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);
/// How long a connection must stay up before its next drop starts the pauses from the shortest.
const STEADY: Duration = Duration::from_secs(60);
/// The same for one that ended while a session on it was still to be joined, as joining it may be what ends it (E471).
const STEADY_JOINING: Duration = Duration::from_secs(600);

/// The pauses between the attempts to reach a server again: doubling from a second up to a minute.
#[derive(Debug, Default)]
pub struct Backoff {
    attempts: u32,
}

impl Backoff {
    /// The pauses after a connection that stayed up for `up` and ended while sessions on it were still `joining` or
    /// not: they grow on while it keeps ending soon (E425).
    pub fn after(self, up: Duration, joining: bool) -> Backoff {
        let steady = if joining { STEADY_JOINING } else { STEADY };
        if up < steady { self } else { Backoff::default() }
    }

    /// Whether nothing failed since the pauses began anew.
    pub(super) fn is_unused(&self) -> bool {
        self.attempts == 0
    }

    /// The pause before the next attempt.
    pub fn next_pause(&mut self) -> Duration {
        let pause = FIRST
            .checked_mul(1 << self.attempts.min(16))
            .map_or(LONGEST, |pause| pause.min(LONGEST));
        self.attempts = self.attempts.saturating_add(1);
        pause
    }
}

/// When the server is looked for again after its connection ended.
#[derive(Default)]
pub struct Reconnects {
    /// When the connection was made.
    since: Cell<Option<Instant>>,
    backoff: RefCell<Backoff>,
    /// The generation whose pause runs.
    pausing: Cell<Option<u64>>,
}

impl Reconnects {
    /// The connection was made now.
    pub fn connected(&self) {
        self.since.set(Some(Instant::now()));
    }

    /// Another look cuts the pause that runs short.
    pub fn cut_short(&self) {
        self.pausing.set(None);
    }

    /// Whether a pause runs.
    pub fn is_pausing(&self) -> bool {
        self.pausing.get().is_some()
    }

    /// The pause after the connection before `generation` ended, while a session on it was still `joining` or not.
    pub fn pause(&self, generation: u64, joining: bool) -> Duration {
        let up = self.since.take().map_or(Duration::ZERO, |since| since.elapsed());
        self.pausing.set(Some(generation));
        let mut backoff = self.backoff.take().after(up, joining);
        let pause = backoff.next_pause();
        self.backoff.replace(backoff);
        pause
    }

    /// Whether the pause of `generation` ended without another look cutting it short.
    pub fn is_due(&self, generation: u64) -> bool {
        let due = self.pausing.get() == Some(generation);
        if due {
            self.pausing.set(None);
        }
        due
    }
}

/// What hears that a connection's server stopped answering.
type Silent = Box<dyn FnOnce(Arc<Client>) + Send>;

/// A connection the heartbeat asks.
struct Followed {
    client: Weak<Client>,
    /// Whether it is being asked, so a slow answer is waited for once.
    asking: Arc<AtomicBool>,
    silent: Arc<Mutex<Option<Silent>>>,
}

impl Followed {
    /// Asks the server on a thread of its own, so one that is slow holds up no other.
    fn ask(&self, client: Arc<Client>) {
        if self.asking.swap(true, Ordering::SeqCst) {
            return;
        }
        let (asking, silent) = (Arc::clone(&self.asking), Arc::clone(&self.silent));
        let asked = ide_core::thread::detach("server-heartbeat-ask", move || {
            let answered = answers(&client);
            asking.store(false, Ordering::SeqCst);
            let tell = (!answered)
                .then(|| silent.lock_repairing("who hears of a silent server", |_| {}).take())
                .flatten();
            if let Some(tell) = tell {
                tell(client);
            }
        });
        if let Err(unstarted) = asked {
            self.asking.store(false, Ordering::SeqCst);
            ide_core::diag::report("server", format!("cannot ask the server: {}", unstarted.error));
        }
    }
}

/// The connections the heartbeat asks, shared with its thread.
#[derive(Clone, Default)]
struct Pulse(Arc<Mutex<Vec<Followed>>>);

impl Pulse {
    fn follow(&self, client: &Arc<Client>, silent: Silent) {
        self.0
            .lock_or_reset("the connections the heartbeat asks")
            .push(Followed {
                client: Arc::downgrade(client),
                asking: Arc::default(),
                silent: Arc::new(Mutex::new(Some(silent))),
            });
    }

    /// Asks every connection that is still open and forgets the others.
    fn beat(&self) {
        let mut followed = self.0.lock_or_reset("the connections the heartbeat asks");
        followed.retain(|followed| match followed.client.upgrade() {
            Some(client) if client.is_open() => {
                followed.ask(client);
                true
            }
            _ => false,
        });
    }

    /// How long until the next question: `beat`, or less where a server allows less than three times that of silence.
    fn pace(&self, beat: Duration) -> Duration {
        let followed = self.0.lock_or_reset("the connections the heartbeat asks");
        let allowed = followed.iter().filter_map(|followed| {
            let silence = followed.client.upgrade()?.welcome().limits.silence_ms?;
            Some((Duration::from_millis(silence) / 3).max(SHORTEST))
        });
        allowed.fold(beat, Duration::min)
    }

    /// Asks every `beat` and at once when the returned sender says so, until that is dropped.
    fn start(&self, beat: Duration) -> std::io::Result<Sender<()>> {
        let (at_once, asked) = channel();
        let pulse = self.clone();
        crate::spawn("server-heartbeat", move || {
            while asked.recv_timeout(pulse.pace(beat)) != Err(RecvTimeoutError::Disconnected) {
                pulse.beat();
            }
        })?;
        Ok(at_once)
    }
}

/// The heartbeat, which the app keeps for as long as it runs.
#[derive(Default)]
pub(super) struct Watch {
    pulse: Pulse,
    at_once: std::cell::OnceCell<Sender<()>>,
}

/// Has the heartbeat ask `client`'s server from now on; `silent` hears on the main thread that it stopped answering.
pub fn follow(cx: &dyn Host, client: &Arc<Client>, silent: impl FnOnce(&dyn Host, Arc<Client>) + 'static) {
    let back = cx.back();
    let silent = super::on_main(move |client| {
        back.with(|cx| silent(cx, client));
    });
    let health = &cx.server_agents().health;
    health.pulse.follow(client, silent);
    if let Some(at_once) = health.at_once.get() {
        let _ = at_once.send(());
    }
}

/// Starts the heartbeat, once, as the app launches.
pub fn watch(cx: &dyn Host) {
    let watch = &cx.server_agents().health;
    match watch.pulse.start(BEAT) {
        Ok(at_once) => {
            let _ = watch.at_once.set(at_once);
        }
        Err(error) => ide_core::diag::report("server", format!("no thread for the heartbeat: {error}")),
    }
    beat(cx);
}

/// Looks after what waits for a server now and again after the next beat.
fn beat(cx: &dyn Host) {
    tend(cx);
    let back = cx.back();
    ide_core::main_thread::main_after(BEAT, move || {
        back.with(|cx| beat(cx));
    });
}

/// Asks every connection at once, as after the Mac woke up, and looks after what waits for a server.
pub fn check(cx: &dyn Host) {
    if let Some(at_once) = cx.server_agents().health.at_once.get() {
        let _ = at_once.send(());
    }
    tend(cx);
}

/// Looks for the app's server again where tabs wait for it, and asks after the prompts and the handles' changes whose
/// outcome stayed unclear (E424).
fn tend(cx: &dyn Host) {
    if cx.client().is_none() && super::waits_for_server(cx) {
        cx.look_for_server_after_pause();
    }
    cx.retry_unclear();
    super::Served::new(cx).ask_after_unclear();
}

/// Whether `client`'s server answers in time; a refusal is an answer too.
fn answers(client: &Client) -> bool {
    use ide_server_client::AskError;
    !matches!(
        client.ping(WAIT),
        Err(AskError::Expired | AskError::Closed | AskError::NotSent)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pause_doubles_from_a_second_up_to_a_minute() {
        let mut backoff = Backoff::default();
        let pauses: Vec<u64> = (0..9).map(|_| backoff.next_pause().as_secs()).collect();
        assert_eq!(pauses, vec![1, 2, 4, 8, 16, 32, 60, 60, 60]);
        for _ in 0..100 {
            backoff.next_pause();
        }
        assert_eq!(backoff.next_pause(), LONGEST, "no overflow after many attempts");
    }

    #[test]
    fn the_pauses_grow_on_while_the_connection_keeps_dropping_soon() {
        let mut backoff = Backoff::default();
        backoff.next_pause();
        backoff.next_pause();
        let mut soon = backoff.after(Duration::from_secs(5), false);
        assert_eq!(soon.next_pause(), Duration::from_secs(4), "grown on");
        let mut joining = soon.after(STEADY, true);
        assert_eq!(
            joining.next_pause(),
            Duration::from_secs(8),
            "a thread that takes a minute may be what ends it (E471)"
        );
        let mut steady = joining.after(STEADY, false);
        assert_eq!(
            steady.next_pause(),
            Duration::from_secs(1),
            "from the shortest after a while up"
        );
        steady.next_pause();
        assert_eq!(steady.after(STEADY_JOINING, true).next_pause(), Duration::from_secs(1));
    }

    #[test]
    fn the_server_is_looked_for_further_apart_while_its_connections_keep_ending_soon() {
        let reconnects = Reconnects::default();
        let pauses: Vec<u64> = (0..3)
            .map(|generation| {
                reconnects.connected();
                let pause = reconnects.pause(generation, false).as_secs();
                assert!(reconnects.is_due(generation));
                pause
            })
            .collect();
        assert_eq!(pauses, [1, 2, 4], "a new connection alone does not start them anew");
        reconnects.pause(4, false);
        reconnects.cut_short();
        assert!(!reconnects.is_due(4), "a look the user asked for cut it short");
        reconnects.pause(5, false);
        assert!(!reconnects.is_due(4) && reconnects.is_due(5));
    }

    #[test]
    fn a_server_that_answers_is_alive() {
        let (_dir, _hub, client) = crate::testing::served("health-alive");
        assert!(answers(&client));
    }

    /// A client of a server that welcomes it and then tells of each call, answering it or hanging up.
    fn heard(answers: bool) -> (Arc<Client>, std::sync::mpsc::Receiver<ide_wire::Call>) {
        use ide_wire::{Call, Incoming, Message, Reply, Welcome};
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        let (tell, calls) = channel();
        std::thread::spawn(move || {
            let mut output = theirs.try_clone().unwrap();
            let mut input = std::io::BufReader::new(theirs);
            while let Ok(Some(body)) = ide_process::framing::read(&mut input) {
                let Incoming::Call { id, call: Ok(call) } = Incoming::read(&body) else {
                    return;
                };
                let core = ide_wire::Capabilities::core();
                let reply = match &call {
                    Call::Hello(_) => Reply::Welcome(Welcome::new("i", "1", ide_wire::PROTOCOL, core)),
                    _ if !answers => return,
                    _ => Reply::Pong { instance: "i".into() },
                };
                if !matches!(call, Call::Hello(_)) && tell.send(call).is_err() {
                    return;
                }
                let sent = std::io::Write::write_all(&mut output, &Message::Reply { id, reply }.to_frame().unwrap());
                if sent.is_err() {
                    return;
                }
            }
        });
        let client = Client::over(ours, ide_wire::ClientKind::Mac, "1").unwrap();
        (Arc::new(client), calls)
    }

    #[test]
    fn the_heartbeat_goes_on_while_the_main_thread_does_nothing() {
        let pulse = Pulse::default();
        let (client, calls) = heard(true);
        pulse.follow(&client, Box::new(|_| panic!("it answers")));
        let at_once = pulse.start(Duration::from_millis(1)).unwrap();
        for _ in 0..3 {
            let call = calls.recv_timeout(Duration::from_secs(10)).expect("a sign of life");
            assert!(matches!(call, ide_wire::Call::Ping));
        }
        drop(at_once);
    }

    #[test]
    fn a_silent_server_is_told_of_once_and_a_connection_let_go_is_asked_no_more() {
        let pulse = Pulse::default();
        let (client, _calls) = heard(false);
        let (tell, told) = channel();
        pulse.follow(
            &client,
            Box::new(move |silent| {
                let _ = tell.send(silent);
            }),
        );
        pulse.beat();
        let silent = told.recv_timeout(Duration::from_secs(10)).expect("it is told");
        assert!(Arc::ptr_eq(&silent, &client));
        pulse.beat();
        assert!(pulse.0.lock().unwrap().is_empty(), "closed, so it is asked no more");
        assert!(told.recv().is_err(), "once");
    }
}
