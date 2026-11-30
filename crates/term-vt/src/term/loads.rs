//! A terminal waiting for a read or decode of the graphics protocols (E27). By itself it does each load while parsing,
//! as kitty and iTerm2 do; an owner that defers them gets each as a `LoadRequest`, and the output after the command
//! waits until the owner finishes or abandons it, so an image still lands where the program put it and its answer
//! comes before those to anything sent after it, which is how a program tells the protocol is supported.

use std::sync::Arc;

use super::Terminal;
use crate::graphics::Loader;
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
    defer: bool,
    last: u64,
    /// Handed out and not taken yet.
    requests: Vec<LoadRequest>,
    /// The load the output waits for.
    waiting: Option<(u64, Then)>,
    /// The output that came after it.
    held: Vec<u8>,
}

impl Loads {
    pub(super) fn waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub(super) fn hold(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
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
        self.graphics_loader.clone()
    }

    /// Completes the command whose load `loaded` answers and parses the output held after it; an answer to a load that
    /// was abandoned is passed over.
    pub fn finish_load(&mut self, loaded: Loaded) {
        if self.loads.waiting.as_ref().is_none_or(|(id, _)| *id != loaded.id) {
            return;
        }
        if let Some((_, then)) = self.loads.waiting.take() {
            self.complete_load(then, loaded.outcome);
        }
        self.resume();
    }

    /// Fails load `id` as one the owner gave up waiting for, `decoding` where the decoder had it then, and parses the
    /// output held after it.
    pub fn abandon_load(&mut self, id: u64, decoding: bool) {
        if self.loads.waiting.as_ref().is_none_or(|(waited, _)| *waited != id) {
            return;
        }
        if let Some((_, then)) = self.loads.waiting.take() {
            let failure = then.abandoned(decoding);
            self.complete_load(then, Err(failure));
        }
        self.resume();
    }

    /// Runs `work` for the command `then` completes: at once, or handed to the owner where it defers loads.
    pub(super) fn start_load(&mut self, work: Work, then: Then) {
        if !self.loads.defer || !work.waits() || self.graphics_loader.is_none() {
            let outcome = work.perform(self.graphics_loader.as_deref());
            return self.complete_load(then, outcome);
        }
        self.loads.last += 1;
        let id = self.loads.last;
        self.loads.requests.push(LoadRequest { id, work });
        self.loads.waiting = Some((id, then));
    }

    fn complete_load(&mut self, then: Then, outcome: Result<Outcome, Failure>) {
        match then {
            Then::Kitty(command) => self.graphics_loaded(*command, outcome),
            Then::Iterm(shown) => self.iterm_loaded(&shown, outcome),
            Then::Model(id) => self.ratty_loaded(id, outcome),
        }
    }

    /// Parses the output held while a load was waited for, until it is all parsed or the next load waits.
    fn resume(&mut self) {
        while !self.loads.waiting() && !self.loads.held.is_empty() {
            let held = std::mem::take(&mut self.loads.held);
            self.advance(&held);
        }
    }
}
