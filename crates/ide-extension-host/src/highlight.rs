//! Colours from the grammars of extensions (E554). The editor hands on each edit and goes on; one thread sends them to
//! the service, asks for what is visible first, and tells what comes back only while the document is still at that
//! revision.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ide_core::{IgnoringPoison, LockIgnoringPoison};
use ide_document::{Change, Revision, Text};
use ide_extension_wire::{Call, Done, Edit, Embedded, Failure, Span, limits};
use ide_extensions::{Language, Package};

use crate::error::{Error, ServiceError};
use crate::extensions::{Extensions, read_code};
use crate::link::Link;

mod queue;

use queue::{Document, Job, Queue, Sent};

/// The largest query file that is read.
const QUERY: u64 = 4 * 1024 * 1024;

/// How often a grammar may bring the service down before it is not used any more.
const STRIKES: u32 = 2;

/// A document whose colours come from an extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocumentNumber(u64);

/// A language's grammar and the query that names its colours. Holding it keeps the package's files in place.
pub struct Grammar {
    number: u64,
    name: String,
    query: String,
    embeds: String,
    file: PathBuf,
    _package: Package,
}

/// Some of a document's colours, complete for their range.
#[derive(Debug, Clone, PartialEq)]
pub struct Colours {
    pub document: DocumentNumber,
    pub revision: Revision,
    /// The bytes they are for; what has no span there has no colour.
    pub range: Range<usize>,
    /// In order and without overlaps, each between whole characters.
    pub spans: Vec<Span>,
    /// Texts in other languages that reach into the range, in order and without overlaps, each between whole characters.
    pub embedded: Vec<Embedded>,
    /// The names of the captures the spans count into, such as `string.escape`.
    pub captures: Arc<[String]>,
}

/// What the editor hears of a document, on the highlighter's thread.
#[derive(Debug)]
pub enum Update {
    Colours(Colours),
    /// It stays without new colours until the next edit, or for good when its grammar failed.
    Unavailable(DocumentNumber, Error),
}

type Listener = Arc<dyn Fn(Update) + Send + Sync>;

/// Colours documents in the background; dropping it ends its thread.
pub struct Highlighter {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Highlighter {
    pub fn new(extensions: &Extensions) -> io::Result<Highlighter> {
        let shared = Arc::new(Shared::default());
        let worker = Worker {
            shared: shared.clone(),
            extensions: extensions.clone(),
            loaded: HashMap::new(),
            strikes: HashMap::new(),
        };
        ide_core::thread::detach("extension colours", move || worker.run()).map_err(|unstarted| unstarted.error)?;
        Ok(Highlighter { shared })
    }

    /// The grammar of `language` in `package`; reads the disk.
    pub fn grammar(&self, package: &Package, language: &Language) -> Result<Arc<Grammar>, Error> {
        let name = language
            .grammar
            .clone()
            .ok_or_else(|| Error::Missing("grammar".into()))?;
        let file = package
            .grammar_file(&name)
            .ok_or_else(|| Error::Missing(format!("built grammar {name}")))?;
        let read = |file: &str| {
            let path = language.folder.join(file);
            if std::fs::metadata(&path)?.len() > QUERY {
                return Err(Error::Extension(Failure::Broken("the query is too large".into())));
            }
            Ok(std::fs::read_to_string(&path)?)
        };
        let query = read("highlights.scm")?;
        let embeds = match read("injections.scm") {
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => String::new(),
            embeds => embeds?,
        };
        Ok(Arc::new(Grammar {
            number: self.queue(Queue::number),
            name,
            query,
            embeds,
            file,
            _package: package.clone(),
        }))
    }

    /// Colours `text`, first the bytes `visible`; `heard` gets the colours as they come.
    pub fn open(
        &self,
        grammar: &Arc<Grammar>,
        text: &Text,
        revision: Revision,
        visible: Range<usize>,
        heard: impl Fn(Update) + Send + Sync + 'static,
    ) -> DocumentNumber {
        let document = Document::new(grammar.clone(), text.clone(), revision, visible, Arc::new(heard));
        DocumentNumber(self.queue(|queue| queue.open(document)))
    }

    /// The document went through `changes` and is `text` now, after all of them.
    pub fn edited(&self, document: DocumentNumber, changes: &[Change], text: &Text) {
        self.queue(|queue| {
            if let Some(document) = queue.documents.get_mut(&document.0) {
                for change in changes {
                    document.edited(change, text);
                }
            }
        });
    }

    /// The bytes that are visible now.
    pub fn visible(&self, document: DocumentNumber, visible: Range<usize>) {
        self.queue(|queue| {
            if let Some(document) = queue.documents.get_mut(&document.0) {
                document.visible = visible;
            }
        });
    }

    pub fn close(&self, document: DocumentNumber) {
        self.queue(|queue| queue.close(document.0));
    }

    fn queue<T>(&self, change: impl FnOnce(&mut Queue) -> T) -> T {
        let done = change(&mut self.shared.queue.lock_ignoring_poison());
        self.shared.changed.notify_all();
        done
    }
}

impl Drop for Highlighter {
    fn drop(&mut self) {
        self.queue(|queue| queue.over = true);
    }
}

/// A grammar in the service.
struct Loaded {
    run: u64,
    captures: Arc<[String]>,
}

struct Worker {
    shared: Arc<Shared>,
    extensions: Extensions,
    loaded: HashMap<u64, Loaded>,
    /// How often each grammar brought the service down; as many as [`STRIKES`] also for one that cannot be loaded.
    strikes: HashMap<u64, u32>,
}

impl Worker {
    fn run(mut self) {
        while let Some(job) = self.next() {
            match job {
                Job::Close {
                    document,
                    grammar,
                    last,
                } => self.close(document, grammar, last),
                Job::Colour(work) => {
                    let outcome = self.colour(&work);
                    self.settle(&work, outcome);
                }
            }
        }
    }

    /// The next thing to do, waiting for it; none once the highlighter is gone.
    fn next(&self) -> Option<Job> {
        let mut queue = self.shared.queue.lock_ignoring_poison();
        loop {
            if queue.over {
                return None;
            }
            let now = Instant::now();
            match queue.next(now) {
                Ok(job) => return Some(job),
                Err(None) => queue = self.shared.changed.wait(queue).ignoring_poison(),
                Err(Some(until)) => {
                    let wait = until.saturating_duration_since(now);
                    queue = self.shared.changed.wait_timeout(queue, wait).ignoring_poison().0;
                }
            }
        }
    }

    /// Lets the service forget a document, and its grammar with the last one; no service is started for that.
    fn close(&mut self, document: u64, grammar: u64, last: bool) {
        let loaded = if last { self.loaded.remove(&grammar) } else { None };
        let Some(link) = self.extensions.service().current() else {
            return;
        };
        // A failure means that the run is over, and with it the document.
        let _gone = link.colour(grammar, Call::Close { document }, Vec::new());
        if loaded.is_some_and(|loaded| loaded.run == link.run) {
            let _gone = link.call(Call::UnloadGrammar { grammar }, Vec::new(), &mut |_, _| {
                (ide_extension_wire::HostAnswer::Failed(String::new()), Vec::new())
            });
        }
    }

    /// Brings the service's copy of the document up to date and asks for the colours of the job's range.
    fn colour(&mut self, work: &queue::Work) -> Result<Colours, Error> {
        let grammar = work.grammar.number;
        if self.strikes.get(&grammar).is_some_and(|strikes| *strikes >= STRIKES) {
            return Err(ServiceError::Blocked.into());
        }
        let link = self.extensions.service().link()?;
        let captures = self.load(&link, &work.grammar)?;
        let result = send(&link, work);
        if let Err(Error::Service(_)) = &result {
            self.count_strike(&link, grammar);
        }
        let (body, embedded) = result?;
        Ok(Colours {
            document: DocumentNumber(work.document),
            revision: Revision::new(work.revision),
            spans: spans(&body, work, captures.len())?,
            embedded: checked(embedded, work)?,
            range: work.range.clone(),
            captures,
        })
    }

    /// The names of the grammar's captures, once it is loaded in this run.
    fn load(&mut self, link: &Link, grammar: &Grammar) -> Result<Arc<[String]>, Error> {
        let number = grammar.number;
        if let Some(loaded) = self.loaded.get(&number).filter(|loaded| loaded.run == link.run) {
            return Ok(loaded.captures.clone());
        }
        let call = Call::LoadGrammar {
            grammar: number,
            name: grammar.name.clone(),
            query: grammar.query.clone(),
            embeds: grammar.embeds.clone(),
        };
        match link.colour(number, call, read_code(&grammar.file)?) {
            Ok((Done::Captures(captures), _)) => {
                let captures: Arc<[String]> = captures.into();
                let loaded = Loaded {
                    run: link.run,
                    captures: captures.clone(),
                };
                self.loaded.insert(number, loaded);
                Ok(captures)
            }
            Ok(_) => Err(Error::Extension(Failure::Unknown)),
            Err(error) => {
                match &error {
                    Error::Service(_) => self.count_strike(link, number),
                    // Trying again would fail the same way.
                    Error::Extension(_) => {
                        self.strikes.insert(number, STRIKES);
                    }
                    _ => {}
                }
                Err(error)
            }
        }
    }

    fn count_strike(&mut self, link: &Link, grammar: u64) {
        if link.culprit() == Some(grammar) {
            *self.strikes.entry(grammar).or_default() += 1;
        }
    }

    /// Notes how the job ended and tells the editor, unless its document has moved on.
    fn settle(&self, work: &queue::Work, outcome: Result<Colours, Error>) {
        let run = self.loaded.get(&work.grammar.number).map(|loaded| loaded.run);
        let mut queue = self.shared.queue.lock_ignoring_poison();
        let mut pause = None;
        let Some(document) = queue.documents.get_mut(&work.document) else {
            return;
        };
        let is_current = document.revision == work.revision;
        let update = match outcome {
            Ok(colours) => {
                document.succeeds(run.map(|run| Sent {
                    run,
                    revision: work.revision,
                }));
                is_current.then(|| {
                    document.coloured(&work.range);
                    Update::Colours(colours)
                })
            }
            Err(error) => {
                pause = pause_after(&error);
                if let Error::Service(ServiceError::Start(_)) = &error {
                    ide_core::diag::report("colouring by an extension's grammar", &error);
                }
                let retries = document.fails(&error, pause.is_some());
                if !retries {
                    document.failed = is_current;
                }
                (!retries && is_current).then_some(Update::Unavailable(DocumentNumber(work.document), error))
            }
        };
        let heard = document.heard.clone();
        if let Some(pause) = pause {
            queue.rests_until = Some(Instant::now() + pause);
        }
        drop(queue);
        if let Some(update) = update {
            heard(update);
        }
    }
}

/// How long to leave the service alone after `error`; none if the failure is the document's.
fn pause_after(error: &Error) -> Option<Duration> {
    match error {
        Error::Service(ServiceError::Resting(time)) => Some(*time),
        // The next try waits for the service's own rest.
        Error::Service(
            ServiceError::Start(_) | ServiceError::Crashed | ServiceError::TooSlow | ServiceError::TooMuchMemory,
        ) => Some(Duration::ZERO),
        _ => None,
    }
}

/// The packed colours of the job's range and the texts in other languages there.
fn send(link: &Link, work: &queue::Work) -> Result<(Vec<u8>, Vec<Embedded>), Error> {
    let grammar = work.grammar.number;
    let (document, revision) = (work.document, work.revision);
    let up_to_date = Sent {
        run: link.run,
        revision,
    };
    if !is_short_enough(&work.text) {
        return Err(Error::Extension(Failure::Invalid));
    }
    let known = work.sent.filter(|sent| sent.run == link.run);
    if known.is_none() {
        let mut text = Vec::with_capacity(work.text.rope().len_bytes());
        for chunk in work.text.rope().chunks() {
            text.extend(chunk.as_bytes());
        }
        let open = Call::Open {
            document,
            grammar,
            revision,
        };
        link.colour(grammar, open, text)?;
    } else if known != Some(up_to_date) {
        let edit = Call::Edit {
            document,
            revision,
            edits: work.edits.clone(),
        };
        link.colour(grammar, edit, Vec::new())?;
    }
    let colour = Call::Colour {
        document,
        revision,
        start: narrow(work.range.start)?,
        end: narrow(work.range.end)?,
    };
    match link.colour(grammar, colour, Vec::new())? {
        (Done::Spans { embedded }, body) => Ok((body, embedded)),
        _ => Err(Error::Extension(Failure::Unknown)),
    }
}

/// The spans in `body`, which the service may have made up: they have to be in order, in the range, name captures there
/// are, and lie between whole characters.
fn spans(body: &[u8], work: &queue::Work, captures: usize) -> Result<Vec<Span>, Error> {
    let whole = |byte: u32| queue::is_boundary(&work.text, byte as usize);
    Span::unpack(body, work.range.end, captures)
        .filter(|spans| spans.first().is_none_or(|span| span.start as usize >= work.range.start))
        .filter(|spans| spans.iter().all(|span| whole(span.start) && whole(span.end)))
        .ok_or(Error::Extension(Failure::Invalid))
}

/// The texts in other languages, held to the same as the spans.
fn checked(embedded: Vec<Embedded>, work: &queue::Work) -> Result<Vec<Embedded>, Error> {
    let whole = |byte: u32| queue::is_boundary(&work.text, byte as usize);
    let mut last = 0;
    let fits = embedded.len() <= limits::EMBEDDED
        && embedded.iter().all(|one| {
            let apart = one.start >= last && one.end > one.start;
            last = one.end;
            apart && whole(one.start) && whole(one.end) && one.language.len() <= limits::LANGUAGE_NAME
        });
    if fits {
        Ok(embedded)
    } else {
        Err(Error::Extension(Failure::Invalid))
    }
}

fn narrow(byte: usize) -> Result<u32, Error> {
    u32::try_from(byte).map_err(|_| Error::Extension(Failure::Invalid))
}

/// The change as the service gets it, whose texts are far shorter than the largest place.
fn wire(change: &Change) -> Edit {
    let place = |byte: usize| u32::try_from(byte).unwrap_or(u32::MAX);
    Edit {
        start: place(change.bytes.start),
        end: place(change.bytes.end),
        text: change.text.clone(),
    }
}

/// Whether the service takes a text of this length.
fn is_short_enough(text: &Text) -> bool {
    text.rope().len_bytes() <= limits::TEXT
}

type Documents = BTreeMap<u64, Document>;
