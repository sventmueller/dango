//! When the Containers panel reads Docker, watches its events and tries again, and what of the answers it holds (E525):
//! the panel hands in what happened and carries out the [`Step`]s it gets back. All it holds of Docker belongs to one
//! [`Origin`], and goes when the user chooses another context or the workspace moves to another server.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_docker::board::{Board, Row};
use ide_ui_common::reading::{Ended, Reading, Ticket};

use crate::model::{Lists, Origin, Reach, Unread};

/// How long changes gather before the panel reads Docker again.
pub(crate) const SETTLE: Duration = Duration::from_millis(400);

/// How often the panel reads its containers again while it shows: Docker words their state with an age, such as
/// "Up 5 minutes", that no event updates.
pub(crate) const AGES: Duration = Duration::from_secs(60);

/// The context `docker` is asked for while neither the user nor `docker context ls` named one.
const DEFAULT: &str = "default";

/// Where the panel reads: a server, `None` for this Mac, and the context there, `None` until one is known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) server: Option<String>,
    pub(crate) context: Option<String>,
}

/// How things stand outside the panel when something happens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Now {
    /// The server of the panel's remote workspace.
    pub(crate) server: Option<String>,
    /// Whether `docker` may run there; always on this Mac.
    pub(crate) allowed: bool,
    /// Whether the window shows the panel.
    pub(crate) shown: bool,
}

/// What a read of everything found.
#[derive(Debug, Clone)]
pub(crate) struct Read {
    /// The contexts there are, the user's current one marked.
    pub(crate) contexts: Vec<ide_docker::Context>,
    pub(crate) unread_contexts: Option<String>,
    /// The context the rest was read from.
    pub(crate) context: String,
    pub(crate) reach: Reach,
    pub(crate) lists: Option<Lists>,
    /// The Compose files of the folder, whatever Docker answered.
    pub(crate) files: Vec<PathBuf>,
}

/// The context to read from: `chosen`, else the user's current one of `contexts`, else Docker's default.
pub(crate) fn context_of(chosen: Option<&str>, contexts: &[ide_docker::Context]) -> String {
    let current = || contexts.iter().find(|c| c.current).or(contexts.first());
    chosen
        .map(str::to_string)
        .or_else(|| current().map(|c| c.name.clone()))
        .unwrap_or_else(|| DEFAULT.into())
}

/// A wait that ended, by the number it was started with; an earlier one of its kind counts for nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Timer {
    /// To try again after Docker did not answer.
    Retry(u64),
    /// For changes to gather.
    Settle(u64),
    /// Until the containers' ages are old.
    Ages(u64),
}

#[derive(Debug, Clone)]
pub(crate) enum Event {
    /// The window shows the panel.
    Shown,
    /// The launch is over, and the hidden panel may read once so that it opens with its list.
    Preload,
    /// The user or something that changed Docker asks for a read.
    Refresh,
    /// The user chose this context.
    Chosen(String),
    /// The read of everything ended, or could not run, with why.
    Read(Ticket<Source>, Result<Read, Explained>),
    /// The read of the containers alone ended with what `docker ps` printed.
    Listed(Ticket<Source>, Result<String, Explained>),
    /// The watch of this number reported a change.
    Changed(u64),
    /// The watch of this number ended or did not start, with why.
    WatchEnded(u64, String),
    Due(Timer),
    /// The window closes.
    Closed,
}

/// What the panel does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// Read everything, ending in [`Event::Read`].
    Read(Ticket<Source>),
    /// Read only the containers of this context, ending in [`Event::Listed`].
    ReadContainers(Ticket<Source>, String),
    /// Watch the events of the context as number `watch`, ending in [`Event::WatchEnded`].
    Watch {
        watch: u64,
        context: String,
    },
    StopWatching,
    /// Hand in the timer once the wait is over.
    After(Duration, Timer),
    /// Show what the flow holds.
    Show,
}

#[derive(Debug, Default)]
pub(crate) struct Flow {
    reading: Reading<Source>,
    contexts: Vec<String>,
    /// Where `board` was read from; the board is empty while there is none.
    origin: Option<Rc<Origin>>,
    board: Board,
    reach: Reach,
    unread: Unread,
    /// The window showed the panel once, so it watches Docker.
    started: bool,
    /// A retry came while the panel was hidden and waits for it to show.
    waiting: bool,
    /// The failures in a row, by which the waits grow.
    failures: u32,
    /// Counts watches and timers.
    serial: u64,
    watch: Option<u64>,
    retry: Option<u64>,
    settle: Option<u64>,
    ages: Option<u64>,
}

impl Flow {
    /// Takes `event` as things stand `now`; what the panel does next, in this order.
    pub(crate) fn on(&mut self, event: Event, now: &Now) -> Vec<Step> {
        let mut steps = Vec::new();
        let moved = self.reading.source().server != now.server;
        if moved {
            self.contexts.clear();
            self.leave(
                Source {
                    server: now.server.clone(),
                    context: None,
                },
                &mut steps,
            );
        }
        self.take(event, now, &mut steps);
        if moved && self.started && !self.reading.is_running() {
            self.read(now, &mut steps);
        }
        steps
    }

    fn take(&mut self, event: Event, now: &Now, steps: &mut Vec<Step>) {
        match event {
            Event::Shown => {
                let first = !std::mem::replace(&mut self.started, true);
                if (first || self.waiting) && !self.reading.is_running() {
                    self.read(now, steps);
                }
            }
            Event::Preload if self.started => {}
            Event::Preload | Event::Refresh => self.read(now, steps),
            Event::Chosen(context) => {
                let source = Source {
                    context: Some(context),
                    ..self.reading.source().clone()
                };
                if *self.reading.source() != source {
                    self.leave(source, steps);
                }
                self.read(now, steps);
            }
            Event::Read(ticket, read) => self.read_ended(&ticket, read, now, steps),
            Event::Listed(ticket, listed) => self.containers_ended(&ticket, listed, now, steps),
            Event::Changed(watch) => {
                if self.watch == Some(watch) && self.settle.is_none() {
                    let serial = self.next();
                    self.settle = Some(serial);
                    steps.push(Step::After(SETTLE, Timer::Settle(serial)));
                }
            }
            Event::WatchEnded(watch, why) => {
                if self.watch == Some(watch) {
                    self.watch = None;
                    self.reach = Reach::NotRunning(why);
                    steps.push(Step::Show);
                    self.retry_later(steps);
                }
            }
            Event::Due(timer) => self.due(timer, now, steps),
            Event::Closed => {
                let source = self.reading.source().clone();
                self.leave(source, steps);
                self.started = false;
            }
        }
    }

    fn due(&mut self, timer: Timer, now: &Now, steps: &mut Vec<Step>) {
        match timer {
            Timer::Retry(serial) if self.retry == Some(serial) => {
                self.retry = None;
                if now.shown {
                    self.read(now, steps);
                } else {
                    self.waiting = true;
                }
            }
            Timer::Settle(serial) if self.settle == Some(serial) => {
                self.settle = None;
                self.read(now, steps);
            }
            Timer::Ages(serial) if self.ages == Some(serial) => {
                self.ages = None;
                self.read_ages(now, steps);
            }
            Timer::Retry(_) | Timer::Settle(_) | Timer::Ages(_) => {}
        }
    }

    /// Reads everything now, or right after the read that runs.
    fn read(&mut self, now: &Now, steps: &mut Vec<Step>) {
        if !now.allowed {
            return self.wait_for_server(steps);
        }
        let Some(ticket) = self.reading.begin() else { return };
        // This read answers what the waits are for.
        self.retry = None;
        self.settle = None;
        self.waiting = false;
        steps.push(Step::Read(ticket));
    }

    /// Reads the containers again while the panel shows and Docker answers, unless a read of everything brings them.
    fn read_ages(&mut self, now: &Now, steps: &mut Vec<Step>) {
        if self.reach != Reach::Ready {
            return;
        }
        if now.shown {
            if !now.allowed {
                return self.wait_for_server(steps);
            }
            if let Some(origin) = self.origin.clone()
                && !self.reading.is_running()
                && let Some(ticket) = self.reading.begin()
            {
                steps.push(Step::ReadContainers(ticket, origin.context.clone()));
            }
        }
        self.keep_ages(steps);
    }

    fn read_ended(&mut self, ticket: &Ticket<Source>, read: Result<Read, Explained>, now: &Now, steps: &mut Vec<Step>) {
        let Ended::Current { again } = self.reading.end(ticket) else {
            return;
        };
        let complete = match read {
            Ok(read) => self.show_read(ticket.source(), read, steps),
            Err(why) => {
                self.unread = Unread::everything(&why.0);
                false
            }
        };
        if self.started && self.reach == Reach::Ready {
            self.keep_watching(steps);
            self.keep_ages(steps);
        }
        let retries = !complete && matches!(self.reach, Reach::Ready | Reach::NotRunning(_) | Reach::Unknown);
        steps.push(Step::Show);
        if again {
            self.read(now, steps);
        } else if retries && self.started {
            self.retry_later(steps);
        }
    }

    /// Takes what was read from `source`; whether Docker answered everything.
    fn show_read(&mut self, source: &Source, read: Read, steps: &mut Vec<Step>) -> bool {
        let origin = Origin {
            server: source.server.clone(),
            context: read.context,
        };
        if !read.contexts.is_empty() {
            self.contexts = read.contexts.into_iter().map(|c| c.name).collect();
            self.reading.point_at(Source {
                server: origin.server.clone(),
                context: Some(origin.context.clone()),
            });
        }
        if self.origin.as_deref() != Some(&origin) {
            self.drop_board(steps);
            self.origin = Some(Rc::new(origin));
        }
        self.reach = read.reach;
        self.board.files = read.files;
        self.unread.contexts = read.unread_contexts;
        if let Some(lists) = read.lists {
            lists.put_on(&mut self.board, &mut self.unread);
        }
        let complete = self.reach == Reach::Ready && self.unread.is_empty();
        if complete {
            self.failures = 0;
        }
        complete
    }

    fn containers_ended(
        &mut self,
        ticket: &Ticket<Source>,
        listed: Result<String, Explained>,
        now: &Now,
        steps: &mut Vec<Step>,
    ) {
        let Ended::Current { again } = self.reading.end(ticket) else {
            return;
        };
        self.unread.containers = crate::model::take(listed, ide_docker::containers, &mut self.board.containers);
        steps.push(Step::Show);
        if again {
            self.read(now, steps);
        }
    }

    fn keep_watching(&mut self, steps: &mut Vec<Step>) {
        if self.watch.is_some() {
            return;
        }
        let Some(origin) = self.origin.clone() else { return };
        let watch = self.next();
        self.watch = Some(watch);
        steps.push(Step::Watch {
            watch,
            context: origin.context.clone(),
        });
    }

    fn keep_ages(&mut self, steps: &mut Vec<Step>) {
        if self.ages.is_none() {
            let serial = self.next();
            self.ages = Some(serial);
            steps.push(Step::After(AGES, Timer::Ages(serial)));
        }
    }

    /// Reads Docker again after a wait that grows with each failure in a row, unless a read runs, whose end decides.
    fn retry_later(&mut self, steps: &mut Vec<Step>) {
        if self.reading.is_running() {
            return;
        }
        let serial = self.next();
        self.retry = Some(serial);
        steps.push(Step::After(ide_docker::backoff(self.failures), Timer::Retry(serial)));
        self.failures += 1;
    }

    /// Shows that `docker` waits for the user's yes to running programs on the server.
    fn wait_for_server(&mut self, steps: &mut Vec<Step>) {
        let source = self.reading.source().clone();
        self.leave(source, steps);
        self.reach = Reach::WaitsForServer;
        steps.push(Step::Show);
    }

    /// Reads from `source` from now on, with nothing kept of what was read before.
    fn leave(&mut self, source: Source, steps: &mut Vec<Step>) {
        self.reading.abandon();
        self.reading.point_at(source);
        self.drop_board(steps);
        self.reach = Reach::Unknown;
        self.failures = 0;
        self.waiting = false;
        self.retry = None;
        self.settle = None;
        self.ages = None;
        steps.push(Step::Show);
    }

    /// Lets go of what was read from the board's origin, and of the watch on it.
    fn drop_board(&mut self, steps: &mut Vec<Step>) {
        if self.watch.take().is_some() {
            steps.push(Step::StopWatching);
        }
        self.settle = None;
        self.origin = None;
        self.board = Board::default();
        self.unread = Unread::default();
    }

    fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// Whether what was read from `origin` still holds: the panel reads from there and may run `docker` there.
    pub(crate) fn is_from(&self, origin: &Origin, now: &Now) -> bool {
        self.origin.as_deref() == Some(origin) && origin.server == now.server && now.allowed
    }

    pub(crate) fn origin(&self) -> Option<&Rc<Origin>> {
        self.origin.as_ref()
    }

    /// The rows to show, with where they were read from.
    pub(crate) fn rows(&self) -> Option<(&Rc<Origin>, Vec<Row>)> {
        let shows = matches!(self.reach, Reach::Ready | Reach::NotRunning(_));
        self.origin
            .as_ref()
            .filter(|_| shows)
            .map(|origin| (origin, self.board.rows()))
    }

    pub(crate) fn board(&self) -> &Board {
        &self.board
    }

    pub(crate) fn reach(&self) -> &Reach {
        &self.reach
    }

    /// What the note above the list says.
    pub(crate) fn note(&self) -> String {
        crate::model::note(&self.reach, &self.unread)
    }

    pub(crate) fn contexts(&self) -> &[String] {
        &self.contexts
    }

    /// The context the panel reads or is about to read, once it is known.
    pub(crate) fn context(&self) -> Option<&str> {
        let read = || self.origin.as_deref().map(|origin| origin.context.as_str());
        self.reading.source().context.as_deref().or_else(read)
    }
}

#[cfg(feature = "selftest")]
impl Flow {
    /// Shows the panel's Docker as if it had never been read, as when the self-test puts another `docker` in place.
    pub(crate) fn begin_anew(&mut self, now: &Now) -> Vec<Step> {
        let mut steps = Vec::new();
        let source = self.reading.source().clone();
        self.leave(source, &mut steps);
        self.started = true;
        self.read(now, &mut steps);
        steps
    }

    pub(crate) fn is_waiting(&self) -> bool {
        self.waiting
    }

    pub(crate) fn is_started(&self) -> bool {
        self.started
    }

    pub(crate) fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    /// The wait for the containers' ages that is under way.
    pub(crate) fn ages_timer(&self) -> Option<Timer> {
        self.ages.map(Timer::Ages)
    }
}

#[cfg(test)]
mod tests;
