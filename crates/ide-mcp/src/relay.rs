//! The program between an agent and the app: it answers the protocol itself and hands each call on over the socket,
//! which it opens when the agent first needs it and again after the app was restarted.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;
use serde_json::Value;

use crate::catalog;
use crate::link::{Answer, Asked, CHANGED, Hello, Outcome, Told, What, read_line, write_line};
use crate::place::Place;
use crate::protocol::{Heard, Request, changed, hear};

/// The way to the app, which a test replaces.
pub trait App: Send + Sync {
    /// Connects to the running app.
    fn connect(&self) -> io::Result<UnixStream>;
    /// Starts the app and connects once it listens.
    fn start(&self, place: &Place) -> io::Result<UnixStream>;
}

/// The tools that are worth starting the app for; the others only say that it does not run.
const STARTS_APP: [&str; 2] = ["start_thread", "new_order"];

/// A request the app still owes an answer.
struct Owed {
    request: Request,
    /// The link it went out on, whose end alone fails it.
    link: u64,
    wants: Wants,
}

/// What the app's answer to a request is for.
#[derive(Clone)]
enum Wants {
    Tools,
    /// The answer to the agent's greeting with these parameters, which names what is connected for it.
    Greeting(Value),
    Outcome,
}

struct Shared<W> {
    out: Mutex<W>,
    waiting: Mutex<HashMap<u64, Owed>>,
    /// Whether the agent is told that the tools changed.
    hears_changes: AtomicBool,
}

impl<W: Write> Shared<W> {
    fn say(&self, message: &Value) {
        let mut out = self.out.lock_repairing("the answers to the agent", |out| {
            // Ends a line that was cut, so that the next message stands on its own.
            if let Err(error) = out.write_all(b"\n") {
                ide_core::diag::report("answering the agent", error);
            }
        });
        if let Err(error) = write_line(&mut *out, message) {
            ide_core::diag::report("answering the agent", error);
        }
    }

    fn take(&self, id: u64) -> Option<Owed> {
        self.waiting.lock_or_reset("open calls").remove(&id)
    }
}

/// Serves the agent at `input` and `out` until it hangs up; `folder` is where the app left the program.
pub fn run<W: Write + Send + 'static>(
    input: impl BufRead,
    out: W,
    hello: &Hello,
    folder: &std::path::Path,
    app: &dyn App,
) -> io::Result<()> {
    let shared = Arc::new(Shared {
        out: Mutex::new(out),
        waiting: Mutex::default(),
        hears_changes: AtomicBool::new(false),
    });
    let mut relay = Relay {
        shared,
        hello,
        folder: folder.to_path_buf(),
        app,
        link: None,
        links: 0,
        next: 0,
    };
    for line in input.lines() {
        let line = line?;
        if !line.trim().is_empty() {
            relay.take(&line);
        }
    }
    Ok(())
}

struct Relay<'a, W> {
    shared: Arc<Shared<W>>,
    hello: &'a Hello,
    folder: PathBuf,
    app: &'a dyn App,
    link: Option<UnixStream>,
    /// How many links were opened, which numbers the one open now.
    links: u64,
    next: u64,
}

impl<W: Write + Send + 'static> Relay<'_, W> {
    fn take(&mut self, line: &str) {
        match hear(line) {
            Heard::Nothing => {}
            Heard::Reply(reply) => self.shared.say(&reply),
            Heard::Greeting { request, params } => self.greet(request, params),
            Heard::List(request) => self.list(request),
            Heard::Call {
                request,
                name,
                arguments,
            } => self.call(request, name, arguments),
            Heard::Cancel(id) => self.cancel(&id),
        }
    }

    fn place(&self) -> Option<Place> {
        Place::read(&self.folder).filter(|place| place.serves(self.hello.client.as_deref()))
    }

    fn greet(&mut self, request: Request, params: Value) {
        self.shared
            .hears_changes
            .store(request.hears_changes(), Ordering::Relaxed);
        let asked = match self.place() {
            Some(_) => self.ask(request, What::Tools, Wants::Greeting(params.clone()), None),
            None => Err(request),
        };
        if let Err(request) = asked {
            self.shared.say(&request.greeted(&params, None));
        }
    }

    fn list(&mut self, request: Request) {
        let Some(place) = self.place() else {
            return self.shared.say(&request.listed(Vec::new()));
        };
        if let Err(request) = self.ask(request, What::Tools, Wants::Tools, None) {
            let tools = catalog::offered(place.offered).map(catalog::Tool::listed).collect();
            self.shared.say(&request.listed(tools));
        }
    }

    fn call(&mut self, request: Request, name: String, arguments: Value) {
        let place = self.place();
        let start = place.as_ref().filter(|_| STARTS_APP.contains(&name.as_str()));
        let asked = match &place {
            Some(_) => self.ask(request, What::Call { name, arguments }, Wants::Outcome, start),
            None => Err(request),
        };
        if let Err(request) = asked {
            let why = match place {
                Some(_) => format!("{} is not running; ask the user to open it.", ide_product::NAME),
                None => format!("{} is no longer available to you.", ide_product::NAME),
            };
            self.shared.say(&request.called(Outcome::failed(why)));
        }
    }

    fn cancel(&mut self, id: &Value) {
        let found = {
            let mut waiting = self.shared.waiting.lock_or_reset("open calls");
            let found = waiting
                .iter()
                .find(|(_, owed)| owed.request.id() == id)
                .map(|(id, _)| *id);
            found.inspect(|id| {
                waiting.remove(id);
            })
        };
        if let (Some(id), Some(link)) = (found, &mut self.link)
            && let Err(error) = write_line(link, &Asked { id, what: What::Cancel })
        {
            ide_core::diag::report("cancelling a call", error);
            self.link = None;
        }
    }

    /// Hands `what` to the app, whose answer goes to the agent as `request`'s; the request back when the app cannot be
    /// reached, `start` naming it when it may be started for this.
    fn ask(&mut self, request: Request, what: What, wants: Wants, start: Option<&Place>) -> Result<(), Request> {
        let asked = Asked { id: self.next, what };
        self.next += 1;
        // A link may have ended with the app since the last call, which shows only on writing.
        for _ in 0..2 {
            if self.link.is_none() {
                self.link = self.open(start);
            }
            let Some(link) = &mut self.link else { break };
            let owed = Owed {
                request: request.clone(),
                link: self.links,
                wants: wants.clone(),
            };
            self.shared.waiting.lock_or_reset("open calls").insert(asked.id, owed);
            match write_line(link, &asked) {
                Ok(()) => return Ok(()),
                Err(error) => ide_core::diag::report("asking the app again", error),
            }
            self.link = None;
            if self.shared.take(asked.id).is_none() {
                // The reader of the ended link answered it already.
                return Ok(());
            }
        }
        Err(request)
    }

    fn open(&mut self, start: Option<&Place>) -> Option<UnixStream> {
        let mut link = match (self.app.connect(), start) {
            (Ok(link), _) => link,
            (Err(_), Some(place)) => (self.app.start(place))
                .inspect_err(|error| ide_core::diag::report("starting the app", error))
                .ok()?,
            (Err(_), None) => return None,
        };
        let opened = write_line(&mut link, self.hello).and_then(|()| link.try_clone());
        let read = opened
            .inspect_err(|error| ide_core::diag::report("reaching the app", error))
            .ok()?;
        self.links += 1;
        let (shared, number) = (Arc::clone(&self.shared), self.links);
        let reader = std::thread::Builder::new()
            .name("mcp-app".into())
            .spawn(move || listen(&shared, read, number));
        reader
            .inspect_err(|error| ide_core::diag::report("reaching the app", error))
            .ok()?;
        Some(link)
    }
}

/// Passes the app's answers on until its `link`, the one of `number`, ends, then fails what is still owed on it.
fn listen<W: Write>(shared: &Shared<W>, link: UnixStream, number: u64) {
    let mut link = BufReader::new(link);
    loop {
        let Told { id, answer } = match read_line(&mut link) {
            Ok(Some(told)) => told,
            Ok(None) => break,
            Err(error) => {
                ide_core::diag::report("reading the app's answers", error);
                break;
            }
        };
        if id == CHANGED {
            if shared.hears_changes.load(Ordering::Relaxed) {
                shared.say(&changed());
            }
            continue;
        }
        let Some(Owed { request, wants, .. }) = shared.take(id) else {
            continue;
        };
        shared.say(&match (answer, wants) {
            (Answer::Tools(tools), Wants::Greeting(params)) => request.greeted(&params, catalog::known(&tools)),
            (Answer::Tools(tools), _) => request.listed(tools),
            (Answer::Called(outcome), _) => request.called(outcome),
        });
    }
    // Shut first, so that a call written from now on fails and is asked again rather than lost.
    let _ = link.get_ref().shutdown(std::net::Shutdown::Both);
    let ended: Vec<Owed> = {
        let mut waiting = shared.waiting.lock_or_reset("open calls");
        (waiting.extract_if(|_, owed| owed.link == number))
            .map(|(_, owed)| owed)
            .collect()
    };
    for Owed { request, wants, .. } in ended {
        match wants {
            Wants::Tools => {
                shared.say(&request.refused(&format!("{} ended before it answered.", ide_product::NAME)));
                continue;
            }
            Wants::Greeting(params) => {
                shared.say(&request.greeted(&params, None));
                continue;
            }
            Wants::Outcome => {}
        }
        let why = format!(
            "{} ended before it answered; it may have acted already.",
            ide_product::NAME
        );
        shared.say(&request.called(Outcome::failed(why)));
    }
}

#[cfg(test)]
mod tests;
