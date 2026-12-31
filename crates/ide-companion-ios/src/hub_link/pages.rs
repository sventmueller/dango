//! What the pages beside the conversation ask of the server, or of the sample where there is none.

use ide_central::wire::{Call, TalkEntry};
use ide_companion::deliver::Failure;
use objc2::MainThreadMarker;
use serde::de::DeserializeOwned;
use splat_i18n::t;

use super::{DEMO_DELAY, OVERVIEW_EVERY, at_server, elsewhere, refresh, with, with_hub};
use crate::context::launched_with;
use crate::direct::{self, Server};
use crate::hub_model::demo::pages::Sample;
use crate::{clock, later};

/// Who answers a page.
pub(crate) enum Asker<'a> {
    Server(&'a Server),
    Sample(&'a mut Sample, Vec<TalkEntry>),
}

impl Asker<'_> {
    /// The answer to `call`, which only reads.
    pub(crate) fn read<T: DeserializeOwned>(&mut self, call: &Call) -> Result<T, Failure> {
        match self {
            Asker::Server(server) => direct::hub::read(server, ide_product::VERSION, call),
            Asker::Sample(sample, entries) => sampled(sample, entries, call),
        }
    }

    /// Has `call` carried out once.
    pub(crate) fn change<T: DeserializeOwned>(&mut self, call: &Call) -> Result<T, Failure> {
        match self {
            Asker::Server(server) => direct::hub::change(server, ide_product::VERSION, call),
            Asker::Sample(sample, entries) => sampled(sample, entries, call),
        }
    }
}

fn sampled<T: DeserializeOwned>(sample: &mut Sample, entries: &[TalkEntry], call: &Call) -> Result<T, Failure> {
    let answer = sample.answer(call, entries);
    let read = answer.and_then(|answer| serde_json::from_value(answer).ok());
    read.ok_or_else(|| Failure::Refused(t("In den Beispieldaten geht das nicht.").to_owned()))
}

/// Runs `ask` with the server of `prefix` away from the main thread and `then` with what it brought there.
pub(crate) fn ask<T: Send + 'static>(
    mtm: MainThreadMarker,
    prefix: &str,
    ask: impl FnOnce(&mut Asker<'_>) -> Result<T, Failure> + Send + 'static,
    then: impl FnOnce(MainThreadMarker, Result<T, Failure>) + 'static,
) {
    if !launched_with("-demo") {
        return at_server(
            mtm,
            prefix.to_owned(),
            move |server| ask(&mut Asker::Server(server)),
            then,
        );
    }
    later::after(mtm, DEMO_DELAY, move |mtm| {
        let entries = with_hub(mtm, |hub| hub.held().map(|held| held.entries.clone())).flatten();
        let answered = with(mtm, |run| {
            let now = std::time::Duration::from_secs_f64(clock::now().max(0.0) / 1000.0).as_secs();
            let mut sample = run.sample.borrow_mut();
            let sample = sample.get_or_insert_with(|| Sample::new(now));
            ask(&mut Asker::Sample(sample, entries.unwrap_or_default()))
        });
        if let Some(answered) = answered {
            then(mtm, answered);
        }
    });
}

/// As [`ask`] for what changes something, which goes only to the server whose hub shows and never waits for one that
/// is away.
pub(crate) fn alter<T: Send + 'static>(
    mtm: MainThreadMarker,
    prefix: &str,
    alter: impl FnOnce(&mut Asker<'_>) -> Result<T, Failure> + Send + 'static,
    then: impl FnOnce(MainThreadMarker, Result<T, Failure>) + 'static,
) {
    if with_hub(mtm, |hub| hub.shows(prefix)) != Some(true) {
        return then(mtm, Err(elsewhere()));
    }
    ask(mtm, prefix, alter, move |mtm, done| {
        // What waits and what the conversation says follow from it.
        with(mtm, |run| run.looks.set(OVERVIEW_EVERY));
        then(mtm, done);
        refresh(mtm, false);
    });
}
