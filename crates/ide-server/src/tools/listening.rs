//! The connections of the program: one thread reads what an agent asks, another writes the answers, and each call has
//! its own, as it may wait for the user or for other agents.

use std::collections::HashMap;
use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use ide_agent_core::language::Cancellation;
use ide_core::LockRepairing;
use ide_core::settings::Settings;
use ide_mcp::catalog::{self, Offered};
use ide_mcp::harness::Harness;
use ide_mcp::link::{Answer, Asked, CHANGED, Hello, Outcome, Reason, Told, What, endpoint, read_line, write_line};
use ide_mcp::place::Place;
use ide_mcp::settings::TOOLS;
use ide_server_common::seats::{Seat, Seats};

use super::calls::Call;
use crate::hub::Hub;

/// How long a connection has to say who it is.
const HELLO: Duration = Duration::from_secs(10);
/// How many agents may be connected at once; the own agent takes a connection for each call.
const CONNECTIONS: usize = 128;
/// How many calls of all agents run at once.
const CALLS: usize = 256;
/// How many of them one connection has, so that an agent's waiting calls leave room for the others.
const AT_ONCE: usize = 32;
/// How long to wait where another process still listens, as the app of an earlier version does until it quits.
const AGAIN: Duration = Duration::from_secs(5);

/// How many answers wait for an agent that does not read them, and how long one may take to go out.
const ANSWERS: usize = 64;
const UNREAD: Duration = Duration::from_secs(30);

/// The calls that run, by the id the program gave them.
type Running = Arc<Mutex<HashMap<u64, Cancellation>>>;

/// One agent's connection as its calls need it.
struct Line {
    hub: Weak<Hub>,
    hello: Arc<Hello>,
    /// What tells an agent outside from others, or why the program may not speak for its thread.
    starter: Result<String, Reason>,
    answers: Answers,
    running: Running,
    calls: Arc<Seats>,
    /// Tells the agent that its tools changed, as long as it is connected.
    _changes: crate::tool_book::Change,
}

/// The way of the answers back to the agent.
#[derive(Clone)]
struct Answers {
    sender: SyncSender<Told>,
    stream: Arc<UnixStream>,
}

pub(super) fn start(hub: &Arc<Hub>) {
    let hub = Arc::downgrade(hub);
    let spawned = ide_core::thread::detach("server-tools-accept", move || accept(&hub));
    if spawned.is_err() {
        ide_core::diag::report("listening for agents", "no thread for it");
    }
}

fn accept(hub: &Weak<Hub>) {
    let place = endpoint(&super::folder());
    let listening = loop {
        match place.listen() {
            Ok(listening) => break listening,
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => std::thread::sleep(AGAIN),
            Err(error) => return ide_core::diag::report("listening for agents", error),
        }
        if hub.strong_count() == 0 {
            return;
        }
    };
    let (seats, calls) = (Seats::new(CONNECTIONS), Arc::new(Seats::new(CALLS)));
    let streams = ide_core::accept::connections(
        "taking agents",
        || false,
        || listening.listener.accept().map(|(stream, _)| stream),
    );
    for stream in streams {
        match ide_wire::same_user(&stream) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) => {
                ide_core::diag::report("telling whose agent it is", error);
                continue;
            }
        }
        let Some(seat) = seats.take() else {
            ide_core::diag::report("serving an agent", "too many are connected");
            continue;
        };
        let (hub, calls) = (hub.clone(), Arc::clone(&calls));
        let served = ide_core::thread::detach("server-tools-agent", move || {
            let _seat: Seat = seat;
            if let Err(error) = serve(&hub, stream, calls) {
                ide_core::diag::report("serving an agent", error);
            }
        });
        if served.is_err() {
            ide_core::diag::report("serving an agent", "no thread for it");
        }
    }
}

fn serve(hub: &Weak<Hub>, stream: UnixStream, calls: Arc<Seats>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(HELLO))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let Some(hello) = read_line::<Hello>(&mut reader)? else {
        return Ok(());
    };
    stream.set_read_timeout(None)?;
    let Some(starter) = hub.upgrade().map(|hub| super::identity::prove(&hub, &hello, &stream)) else {
        return Ok(());
    };
    stream.set_write_timeout(Some(UNREAD))?;
    let (sender, answers) = sync_channel::<Told>(ANSWERS);
    let ends = stream.try_clone()?;
    std::thread::Builder::new()
        .name("server-tools-answers".into())
        .spawn(move || {
            let mut stream = stream;
            for told in answers {
                if let Err(error) = write_line(&mut stream, &told) {
                    ide_core::diag::report("answering an agent", error);
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    return;
                }
            }
        })?;
    let changes: crate::tool_book::Change = {
        let sender = sender.clone();
        Arc::new(move || {
            let answer = Answer::Tools(Vec::new());
            // One that reads nothing now or is gone lists the tools when it needs them.
            drop(sender.try_send(Told { id: CHANGED, answer }));
        })
    };
    if let Some(hub) = hub.upgrade() {
        hub.tool_server().hear_changes(&changes);
    }
    let line = Line {
        hub: hub.clone(),
        hello: Arc::new(hello),
        starter,
        answers: Answers {
            sender,
            stream: Arc::new(ends),
        },
        _changes: changes,
        running: Running::default(),
        calls,
    };
    let read = loop {
        match read_line::<Asked>(&mut reader) {
            Ok(Some(asked)) => line.take(asked),
            Ok(None) => break Ok(()),
            Err(error) => break Err(error),
        }
    };
    let left: Vec<Cancellation> = (line.running.lock_or_reset("the agents' calls").drain())
        .map(|(_, cancel)| cancel)
        .collect();
    for cancel in left {
        cancel.cancel();
    }
    read
}

impl Line {
    fn take(&self, asked: Asked) {
        let id = asked.id;
        match asked.what {
            What::Tools => {
                let settings = Settings::load_user();
                let on = self.is_on(&settings);
                let tools = catalog::offered(self.offered(&settings)).filter(|_| on);
                let known = self.known().filter(|_| on);
                let answer = Answer::Tools(tools.map(|tool| tool.listed_knowing(known.as_deref())).collect());
                self.answers.send(Told { id, answer });
            }
            What::Cancel => {
                let found = self.running.lock_or_reset("the agents' calls").remove(&id);
                if let Some(cancel) = found {
                    cancel.cancel();
                }
            }
            What::Call { name, arguments } => {
                if let Err(why) = self.call(id, &name, arguments) {
                    self.answers.called(id, Outcome::failed(why));
                }
            }
        }
    }

    fn offered(&self, settings: &Settings) -> Offered {
        Offered {
            mac: self.hub.upgrade().is_some_and(|hub| hub.mac_control().is_on()),
            ..super::offered(settings)
        }
    }

    /// What the agent is told of the services connected for it.
    fn known(&self) -> Option<String> {
        let starter = self.starter.as_deref().ok()?;
        super::connectors::known(&*self.hub.upgrade()?, &self.hello, starter)
    }

    /// Whether the user left the tools on for this agent. The program looks too, but anyone can speak to the socket.
    fn is_on(&self, settings: &Settings) -> bool {
        if self.hello.thread.is_some() {
            return settings.get(&TOOLS);
        }
        let known =
            (self.hello.client.as_deref()).filter(|client| Harness::ALL.iter().any(|harness| harness.id() == *client));
        known.is_some() && Place::read(&super::folder()).is_some_and(|place| place.serves(known))
    }

    fn call(&self, id: u64, name: &str, arguments: serde_json::Value) -> Result<(), Reason> {
        let starter = self.starter.clone()?;
        let settings = Settings::load_user();
        if !self.is_on(&settings) {
            return Err("The user switched these tools off for you.".into());
        }
        let mut tools = catalog::offered(self.offered(&settings));
        let tool = (tools.find(|tool| tool.name == name))
            .ok_or_else(|| format!("There is no tool `{name}`, or the user switched it off."))?;
        if let Some(why) = tool.misfit(&arguments) {
            return Err(why.into());
        }
        let hub = self.hub.upgrade().ok_or("The server ends.")?;
        if self.running.lock_or_reset("the agents' calls").len() >= AT_ONCE {
            return Err("Too many of your calls run at once; wait for one of them.".into());
        }
        let seat = (self.calls.take()).ok_or("Too many calls run at once; try again later.")?;
        let cancel = Cancellation::new();
        self.running
            .lock_or_reset("the agents' calls")
            .insert(id, cancel.clone());
        let call = Call {
            hello: Arc::clone(&self.hello),
            starter,
            tool,
            arguments,
            cancel,
        };
        let (answers, running) = (self.answers.clone(), Arc::clone(&self.running));
        let started = std::thread::Builder::new()
            .name("server-tools-call".into())
            .spawn(move || {
                let _seat = seat;
                let told = ide_core::panic::contained(|| super::calls::carry_out(&hub, &call));
                running.lock_or_reset("the agents' calls").remove(&id);
                let told = told.unwrap_or_else(|| Outcome::failed("The server could not finish this."));
                answers.called(id, told);
            });
        started.map(drop).map_err(|error| {
            self.running.lock_or_reset("the agents' calls").remove(&id);
            format!("The server could not begin this: {error}").into()
        })
    }
}

impl Answers {
    fn called(&self, id: u64, outcome: Outcome) {
        let answer = Answer::Called(outcome);
        self.send(Told { id, answer });
    }

    /// Queues `told`, or ends the connection of an agent that reads none of its answers.
    fn send(&self, told: Told) {
        if let Err(TrySendError::Full(_)) = self.sender.try_send(told) {
            ide_core::diag::report("answering an agent", "it does not read its answers");
            // An agent that is gone already leaves nothing to end.
            let _ = self.stream.shutdown(std::net::Shutdown::Both);
        }
    }
}
