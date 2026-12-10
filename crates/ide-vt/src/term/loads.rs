//! A terminal waiting for a read or decode of the graphics protocols (E27). By itself it does each load while parsing,
//! as kitty and iTerm2 do; an owner that defers them gets each as a `LoadRequest`, and the output after the command
//! waits until the owner finishes or abandons it, so an image still lands where the program put it and its answer
//! comes before those to anything sent after it, which is how a program tells the protocol is supported.

use std::sync::Arc;

use super::Terminal;
use crate::graphics::Loader;
use crate::graphics::budget::Held;
use crate::graphics::load::{Failure, LoadRequest, Loaded, NOT_DECODED, NOT_INFLATED, Outcome, UNREADABLE, Work};

/// What completes a load once it is done.
#[derive(Debug)]
pub(super) enum Then {
    Kitty(Box<super::kitty::Command>),
    Iterm(super::iterm::Shown),
    /// A Ratty model registered under this id.
    Model(u32),
}

impl Then {
    /// The answer to a load the owner gave up waiting for, while the decoder had it where `decoding`.
    fn abandoned(&self, decoding: bool) -> Failure {
        match self {
            Then::Kitty(command) if !decoding && command.medium != b'd' => UNREADABLE,
            Then::Kitty(command) if !decoding && command.compressed => NOT_INFLATED,
            _ => NOT_DECODED,
        }
    }
}

/// The loads of a terminal whose owner defers them.
#[derive(Debug, Default)]
pub(super) struct Loads {
    /// What reads files and decodes image formats for the graphics protocols; none refuses both.
    loader: GraphicsLoader,
    defer: bool,
    last: u64,
    /// Handed out and not taken yet.
    requests: Vec<LoadRequest>,
    /// The load the output waits for.
    waiting: Option<(u64, Then)>,
    /// The output that came after it.
    held: Vec<u8>,
}

/// The owner's loader, which `Debug` shows only as there or not.
#[derive(Default)]
struct GraphicsLoader(Option<Arc<dyn Loader>>);

impl std::fmt::Debug for GraphicsLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Some(loader)" } else { "None" })
    }
}

impl Loads {
    pub(super) fn waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub(super) fn hold(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
    }

    pub(super) fn loader(&self) -> Option<&Arc<dyn Loader>> {
        self.loader.0.as_ref()
    }

    pub(super) fn set_loader(&mut self, loader: Arc<dyn Loader>) {
        self.loader = GraphicsLoader(Some(loader));
    }

    /// Hands `work` out for the command `then` completes, which the output then waits for, where the owner defers
    /// loads and the work may take a while; else does it at once and gives back what `then` completes with.
    fn start(&mut self, work: Work, then: Then, held: Option<Held>) -> Option<(Then, Result<Outcome, Failure>)> {
        if !self.defer || !work.waits() || self.loader.0.is_none() {
            return Some((then, work.perform(self.loader.0.as_deref())));
        }
        self.last += 1;
        self.requests.push(LoadRequest {
            id: self.last,
            work,
            _held: held,
        });
        self.waiting = Some((self.last, then));
        None
    }

    /// What load `id` completes, where the output waits for it.
    fn answered(&mut self, id: u64) -> Option<Then> {
        if self.waiting.as_ref().is_none_or(|(waited, _)| *waited != id) {
            return None;
        }
        self.waiting.take().map(|(_, then)| then)
    }

    /// The output held while a load was waited for, once none is.
    fn resume(&mut self) -> Option<Vec<u8>> {
        (!self.waiting() && !self.held.is_empty()).then(|| std::mem::take(&mut self.held))
    }
}

impl Terminal {
    /// Hands reads and decodes out through `take_loads` instead of doing them while parsing; the output after each then
    /// waits for `finish_load` or `abandon_load`, so the owner should stop feeding it while `waits_for_load`.
    pub fn defer_loads(&mut self, defer: bool) {
        self.loads.defer = defer;
    }

    /// The loads handed out since this was asked last.
    pub fn take_loads(&mut self) -> Vec<LoadRequest> {
        std::mem::take(&mut self.loads.requests)
    }

    /// Whether the output waits for a load.
    pub fn waits_for_load(&self) -> bool {
        self.loads.waiting()
    }

    /// What reads and decodes for the graphics protocols, as `set_graphics_loader` gave it.
    pub fn graphics_loader(&self) -> Option<Arc<dyn Loader>> {
        self.loads.loader().cloned()
    }

    /// Completes the command whose load `loaded` answers and parses the output held after it; an answer to a load that
    /// was abandoned is passed over.
    pub fn finish_load(&mut self, loaded: Loaded) {
        if let Some(then) = self.loads.answered(loaded.id) {
            self.complete_load(then, loaded.outcome);
            self.resume();
        }
    }

    /// Fails load `id` as one the owner gave up waiting for, `decoding` where the decoder had it then, and parses the
    /// output held after it.
    pub fn abandon_load(&mut self, id: u64, decoding: bool) {
        if let Some(then) = self.loads.answered(id) {
            let failure = then.abandoned(decoding);
            self.complete_load(then, Err(failure));
            self.resume();
        }
    }

    /// Runs `work` for the command `then` completes: at once, or handed to the owner where it defers loads, with
    /// `held` counting its bytes against the shared budget until it is done.
    pub(super) fn start_load(&mut self, work: Work, then: Then, held: Option<Held>) {
        if let Some((then, outcome)) = self.loads.start(work, then, held) {
            self.complete_load(then, outcome);
        }
    }

    fn complete_load(&mut self, then: Then, outcome: Result<Outcome, Failure>) {
        match then {
            Then::Kitty(command) => self.graphics_loaded(*command, outcome),
            Then::Iterm(shown) => self.iterm_loaded(&shown, outcome),
            Then::Model(id) => self.ratty.loaded(id, outcome),
        }
        self.graphics.keep_budget();
    }

    /// Parses the output held while a load was waited for, until it is all parsed or the next load waits.
    fn resume(&mut self) {
        while let Some(held) = self.loads.resume() {
            self.advance(&held);
        }
    }
}
