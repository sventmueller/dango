//! The thread that asks the app's connections whether their servers still answer (E472): a server ends a Mac's that
//! stays silent, and a main thread that is busy, or whose timers App Nap stretches, would be that.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use ide_core::LockRepairing;
use ide_server_client::Client;

/// The least time between two questions, whatever a server says.
const SHORTEST: Duration = Duration::from_secs(1);
/// How long the server may take for that.
const WAIT: Duration = Duration::from_secs(5);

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
pub(super) struct Pulse(Arc<Mutex<Vec<Followed>>>);

impl Pulse {
    pub(super) fn follow(&self, client: &Arc<Client>, silent: Silent) {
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
    pub(super) fn start(&self, beat: Duration) -> std::io::Result<Sender<()>> {
        let (at_once, asked) = channel();
        let pulse = self.clone();
        super::hop::spawn("server-heartbeat", move || {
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
    pub(super) pulse: Pulse,
    pub(super) at_once: std::cell::OnceCell<Sender<()>>,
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
