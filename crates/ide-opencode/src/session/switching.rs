//! The requests that take effect in the order they were made: switching the session's agent and model, and the
//! messages meant for them. They go out one after another, as each on a connection of its own could overtake another.

use std::io;
use std::sync::{Arc, Mutex};

use ide_core::lane::{Serial, SerialJob, Step, Unqueued};
use serde_json::Value;

use super::{After, SessionError, Shared, lock};

/// How many such requests may wait for the ones before them.
const DEPTH: usize = 64;

/// The switches of one setting that wait for the server, and what the server has until it takes one of them.
#[derive(Debug)]
pub(super) struct Switching<T> {
    waiting: usize,
    held: Option<T>,
}

impl<T> Default for Switching<T> {
    fn default() -> Switching<T> {
        Switching { waiting: 0, held: None }
    }
}

impl<T: Clone + PartialEq> Switching<T> {
    /// Shows `chosen` as the setting `shown` while the server is asked for it.
    pub(super) fn ask(&mut self, shown: &mut Option<T>, chosen: T) {
        let before = shown.replace(chosen);
        if self.waiting == 0 {
            self.held = before;
        }
        self.waiting += 1;
    }

    /// The server's word on the oldest waiting switch, to `chosen`. Whether `shown` went back to what the server has,
    /// as it refused the switch and no later one replaced it.
    pub(super) fn answered(&mut self, shown: &mut Option<T>, chosen: &T, taken: bool) -> bool {
        self.waiting = self.waiting.saturating_sub(1);
        if taken {
            self.held = Some(chosen.clone());
            return false;
        }
        let back = self.waiting == 0 && shown.as_ref() == Some(chosen);
        if back {
            shown.clone_from(&self.held);
        }
        back
    }
}

impl Shared {
    /// Sends a request once those given here before it are answered; `after` sees its answer.
    pub(super) fn call_in_order(self: &Arc<Self>, target: String, body: Value, after: After) {
        let after = Arc::new(Mutex::new(Some(after)));
        let (shared, theirs) = (self.clone(), after.clone());
        let job: SerialJob = Box::new(move || {
            ide_core::lane::contained(|| {
                let result = shared.request_now("POST", &target, Some(&body));
                let after = lock(&theirs).take();
                if let Some(after) = after {
                    after(&result, &shared);
                }
            });
            Step::Done
        });
        if let Err(error) = self.queue(job) {
            let after = lock(&after).take();
            if let Some(after) = after {
                after(&Err(SessionError::NotStarted(ide_agent_core::Cause::new(error))), self);
            }
        }
    }

    fn queue(&self, job: SerialJob) -> io::Result<()> {
        let mut ordered = lock(&self.ordered);
        let lane = match ordered.take() {
            Some(lane) => lane,
            None => Serial::start("opencode-ordered", DEPTH)?,
        };
        let queued = lane.run(job);
        if !matches!(queued, Err(Unqueued::Ended(_))) {
            *ordered = Some(lane);
        }
        queued.map_err(|_| io::Error::from(io::ErrorKind::WouldBlock))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use ide_agent_core::testing::message;

    use super::super::Event;
    use super::super::stub::{heard, idle};
    use super::*;
    use crate::http::Endpoint;

    const WAIT: Duration = Duration::from_secs(10);

    /// A server that tells the operation of each request, such as `agent`, and answers the first one once it is let go.
    fn holding_the_first() -> (Endpoint, Receiver<String>, Sender<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (tell, heard) = channel();
        let (let_go, held) = channel();
        let mut held = Some(held);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut stream, tell, held) = (stream.unwrap(), tell.clone(), held.take());
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut head = String::new();
                    while !head.ends_with("\r\n\r\n") {
                        assert_ne!(reader.read_line(&mut head).unwrap(), 0);
                    }
                    let length = head
                        .lines()
                        .filter_map(|line| line.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .map_or(0, |(_, length)| length.trim().parse().unwrap());
                    reader.read_exact(&mut vec![0; length]).unwrap();
                    let target = head.split(' ').nth(1).unwrap();
                    tell.send(target.rsplit('/').next().unwrap().to_string()).unwrap();
                    if let Some(held) = held {
                        held.recv().unwrap();
                    }
                    stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                        .unwrap();
                });
            }
        });
        (Endpoint::new(&url, "secret").unwrap(), heard, let_go)
    }

    #[test]
    fn a_message_sent_right_after_a_switch_reaches_the_server_after_it() {
        let (session, _supervisor, _dir) = idle("opencode-ordered");
        let (endpoint, heard, let_go) = holding_the_first();
        *lock(&session.shared.endpoint) = Some(endpoint);
        session.set_mode("plan").unwrap();
        session.set_option("model", "openai/gpt-5").unwrap();
        session.send(message("go")).unwrap();
        assert_eq!(heard.recv_timeout(WAIT).as_deref(), Ok("agent"));
        assert!(
            heard.recv_timeout(Duration::from_millis(200)).is_err(),
            "nothing overtakes the switch"
        );
        let_go.send(()).unwrap();
        let after: Vec<String> = (0..2).map(|_| heard.recv_timeout(WAIT).unwrap()).collect();
        assert_eq!(after, ["model", "prompt"]);
    }

    #[test]
    fn switches_the_server_refuses_one_after_another_end_where_it_stands() {
        let (tell, changes) = channel();
        let (session, _supervisor, _dir) = heard("opencode-refused-switches", move |event| {
            if matches!(event, Event::Capabilities) {
                tell.send(()).unwrap();
            }
        });
        session.shared.core.state().caps.agent = Some("build".into());
        session.set_mode("plan").unwrap();
        session.set_mode("review").unwrap();
        let told = (0..4).filter(|_| changes.recv_timeout(WAIT).is_ok()).count();
        assert_eq!(told, 4, "each switch, and each refusal");
        assert_eq!(session.capabilities().agent.as_deref(), Some("build"));
    }

    #[test]
    fn a_refused_switch_leaves_a_later_one_alone() {
        let (mut agent, mut shown) = (Switching::default(), Some("build"));
        agent.ask(&mut shown, "plan");
        agent.ask(&mut shown, "review");
        assert!(!agent.answered(&mut shown, &"plan", false));
        assert_eq!(shown, Some("review"));
        assert!(!agent.answered(&mut shown, &"review", true));
        assert_eq!(shown, Some("review"));
        agent.ask(&mut shown, "plan");
        assert!(agent.answered(&mut shown, &"plan", false));
        assert_eq!(shown, Some("review"));
    }

    #[test]
    fn a_refused_switch_goes_back_to_the_one_the_server_took_before_it() {
        let (mut agent, mut shown) = (Switching::default(), Some("build"));
        agent.ask(&mut shown, "plan");
        agent.ask(&mut shown, "review");
        assert!(!agent.answered(&mut shown, &"plan", true));
        assert!(agent.answered(&mut shown, &"review", false));
        assert_eq!(shown, Some("plan"));
    }
}
