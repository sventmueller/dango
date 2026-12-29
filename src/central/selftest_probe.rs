//! What the self-test lets the central workspace show, kept out of its production code.

use ide_central::wire::{Said, TalkEntry};

use dispatch2::MainThreadBound;
use ide_ui_settings::model::links::Place;
use ide_ui_settings::model::whereabouts::Contact;
use objc2::MainThreadMarker;

use super::*;

/// What answers some calls in the server's place.
pub(crate) type StandIn = Rc<dyn Fn(&Call) -> Option<Content>>;

/// Has `answers` say what the server has none of here, such as drafts; the server gets no call it answers.
pub(crate) fn stand_in_server(cx: &AppContext, answers: Option<StandIn>) {
    cx.central().stands_in.replace(answers);
}

/// Servers that exist only in the self-test, with how the app stands with each.
pub(crate) type Servers = Vec<(Place, Contact)>;

/// Has the app go by `servers` in place of those it is signed in at, or by its own again.
pub(crate) fn stand_in_central_servers(cx: &AppContext, servers: Option<Servers>) {
    let is_real = servers.is_none();
    cx.central().servers_stand_in.replace(servers);
    whereabouts::settle(cx);
    if is_real {
        whereabouts::joined(cx, None);
    }
}

pub(super) fn has_servers(cx: &AppContext) -> bool {
    cx.central().servers_stand_in.borrow().is_some()
}

pub(super) fn places(cx: &AppContext) -> Option<Vec<Place>> {
    let servers = cx.central().servers_stand_in.borrow();
    Some(servers.as_ref()?.iter().map(|(place, _)| place.clone()).collect())
}

pub(super) fn contact(cx: &AppContext, key: &Option<String>) -> Option<Contact> {
    let servers = cx.central().servers_stand_in.borrow();
    let mut servers = servers.as_ref()?.iter();
    servers
        .find(|(place, _)| place.key == *key)
        .map(|(_, contact)| contact.clone())
}

/// Hands `then` back where the server is to be asked, and else answers `call` in its place, in a turn of its own.
pub(super) fn unanswered<F>(cx: &AppContext, call: &Call, then: F) -> Option<F>
where
    F: FnOnce(&Rc<AppContext>, Result<Content, Failure>) + 'static,
{
    let answers = cx.central().stands_in.borrow().clone();
    let (Some(content), Some(mtm)) = (answers.and_then(|answers| answers(call)), MainThreadMarker::new()) else {
        return Some(then);
    };
    let (back, then) = (cx.back(), MainThreadBound::new(then, mtm));
    crate::util::main_soon(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            let then = then.into_inner(mtm);
            back.with(|cx| then(cx, Ok(content)));
        }
    });
    None
}

/// Shows `overview` as if the server had said so; its own news wait until [`real_overview`].
pub(crate) fn stand_in_overview(cx: &AppContext, overview: CentralOverview) {
    cx.central().overview_read.begins();
    show(cx, Some(overview));
}

/// Shows what stands there while the server is away; its own news wait as with [`stand_in_overview`].
pub(crate) fn stand_in_no_server(cx: &AppContext) {
    cx.central().overview_read.begins();
    cx.central().away.set(true);
    changed(cx);
}

/// Shows what the server says again.
pub(crate) fn real_overview(cx: &AppContext) {
    read_anew(cx);
}

/// Shows `said` after the entries of the conversation as if the server had, until it is read anew.
pub(crate) fn stand_in_entries(cx: &AppContext, said: Vec<Said>) {
    change_talk(cx, |talk| {
        let last = talk.entries.last();
        let (id, at) = last.map_or((0, 0), |last| (last.id, last.at));
        let revision = talk.revision;
        let ids = id + 1..;
        talk.entries
            .extend(ids.zip(said).map(|(id, said)| TalkEntry { id, at, revision, said }));
    });
}
