//! The service's main loop: reads the app's messages and hands each to the thread it belongs to.

use std::collections::HashMap;
use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::Builder;

use ide_extension_wire::{Call, Done, Failure, Frame, ToService};

use crate::contain::contained;
use crate::engine::Engines;
use crate::extension::{self, Job, Start};
use crate::grammar::{self, Grammars};
use crate::line::Line;

/// The most extensions that run at once.
const EXTENSIONS: usize = 32;

/// A call with the bytes beside it.
type Task = (u64, Call, Vec<u8>);

struct Service {
    line: Arc<Line>,
    engines: Arc<Engines>,
    extensions: HashMap<u64, Sender<Job>>,
    compiling: Sender<Task>,
    grammars: Sender<Task>,
}

/// Serves the app at the other end of `stream` until it goes or says something that is not understood. Compiled code is
/// kept in `cache`.
pub fn serve(mut stream: UnixStream, cache: Option<&Path>) -> io::Result<()> {
    let line = Line::new(stream.try_clone()?);
    let mut next = || Frame::<ToService>::read(&mut stream).ok().flatten();
    let Some(ToService::Hello { version }) = next().map(|frame| frame.head) else {
        return Ok(());
    };
    line.hello();
    if version != ide_extension_wire::VERSION {
        return Ok(());
    }
    let mut service = Service::new(line.clone(), cache)?;
    while let Some(frame) = next() {
        match frame.head {
            ToService::Hello { .. } => break,
            ToService::Answer { ask, answer } => line.answered(ask, (answer, frame.body)),
            ToService::Call { id, call } => service.call((id, call, frame.body)),
        }
    }
    line.close();
    Ok(())
}

impl Service {
    fn new(line: Arc<Line>, cache: Option<&Path>) -> io::Result<Service> {
        let engines = Arc::new(Engines::new(cache).map_err(io::Error::other)?);
        let (compiling, to_compile) = channel();
        let (grammars, to_colour) = channel();
        Builder::new().name("compiling".into()).spawn({
            let (line, engines) = (line.clone(), engines.clone());
            move || compile(&line, &engines, &to_compile)
        })?;
        Builder::new().name("grammars".into()).spawn({
            let (line, engines) = (line.clone(), engines.clone());
            move || colour(&line, engines, &to_colour)
        })?;
        Ok(Service {
            line,
            engines,
            extensions: HashMap::new(),
            compiling,
            grammars,
        })
    }

    fn call(&mut self, task: Task) {
        let (id, call, body) = task;
        let taken = match call {
            Call::Prepare | Call::PrepareGrammar { .. } => self.compiling.send((id, call, body)).is_ok(),
            Call::Load {
                extension,
                declared,
                work,
            } => {
                self.extensions.retain(|other, _| *other != extension);
                let start = Start {
                    id,
                    code: body,
                    declared,
                    work,
                };
                return self.load(extension, start);
            }
            Call::Unload { extension } => {
                self.extensions.remove(&extension);
                return self.line.done(id, Ok((Done::Nothing, Vec::new())));
            }
            Call::Run {
                extension,
                worktree,
                operation,
            } => self.extensions.get(&extension).is_some_and(|jobs| {
                jobs.send(Job {
                    id,
                    worktree,
                    operation,
                })
                .is_ok()
            }),
            Call::LoadGrammar { .. }
            | Call::UnloadGrammar { .. }
            | Call::Open { .. }
            | Call::Edit { .. }
            | Call::Colour { .. }
            | Call::Close { .. } => self.grammars.send((id, call, body)).is_ok(),
        };
        if !taken {
            self.line.done(id, Err(Failure::Unknown));
        }
    }

    fn load(&mut self, extension: u64, start: Start) {
        let id = start.id;
        if self.extensions.len() >= EXTENSIONS {
            let why = "too many extensions run".to_string();
            return self.line.done(id, Err(Failure::Broken(why)));
        }
        let (jobs, to_do) = channel();
        let (line, engines) = (self.line.clone(), self.engines.clone());
        let thread = Builder::new()
            .name(format!("extension {extension}"))
            .spawn(move || extension::run(&engines, &line, start, &to_do));
        match thread {
            Ok(_) => {
                self.extensions.insert(extension, jobs);
            }
            Err(error) => self.line.done(id, Err(Failure::Broken(error.to_string()))),
        }
    }
}

fn compile(line: &Line, engines: &Engines, tasks: &Receiver<Task>) {
    while let Ok((id, call, body)) = tasks.recv() {
        let outcome = contained(|| match call {
            Call::Prepare => extension::prepare(engines, &body),
            Call::PrepareGrammar { name } => grammar::prepare(engines, &name, &body),
            _ => Err(Failure::Unknown),
        });
        // What compiling took would otherwise count against the memory the service may have.
        ide_core::memory::give_back_now();
        line.done(id, outcome.map(|done| (done, Vec::new())));
    }
}

fn colour(line: &Line, engines: Arc<Engines>, tasks: &Receiver<Task>) {
    let mut grammars = Grammars::new(engines);
    while let Ok((id, call, body)) = tasks.recv() {
        line.done(id, contained(|| step(&mut grammars, call, body)));
    }
}

fn step(grammars: &mut Grammars, call: Call, body: Vec<u8>) -> Result<(Done, Vec<u8>), Failure> {
    let done = match call {
        Call::LoadGrammar {
            grammar,
            name,
            query,
            embeds,
        } => grammars.load(grammar, &name, [&query, &embeds], &body)?,
        Call::UnloadGrammar { grammar } => {
            grammars.unload(grammar);
            Done::Nothing
        }
        Call::Open {
            document,
            grammar,
            revision,
        } => grammars.open(document, grammar, revision, body)?,
        Call::Edit {
            document,
            revision,
            edits,
        } => grammars.edit(document, revision, &edits)?,
        Call::Colour {
            document,
            revision,
            start,
            end,
        } => return grammars.colour(document, revision, start..end),
        Call::Close { document } => {
            grammars.close(document);
            Done::Nothing
        }
        _ => return Err(Failure::Unknown),
    };
    Ok((done, Vec::new()))
}
