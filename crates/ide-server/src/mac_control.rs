//! The settings of how agents use other apps of the user's Mac (docs/phase-45.md, E655, E662): this server asks a small
//! program of its own for it, which has macOS's leave. `tools::mac` has the agents use it.

use std::sync::Arc;

use ide_core::explain::Explain;
use ide_mac_control::Helper;
use ide_mac_control::settings::{Allowed, Call, Event, MacControl as Shown, MacStep, What};
use ide_mac_control::wire::{Answer, Refused, Request};
use ide_wire::capability::MAC_CONTROL;
use ide_wire::{Content, Refusal, refusal};

use crate::hub::Hub;

/// Has agents use other apps through `helper`; only the user's one server does, as the program answers no other.
pub(crate) fn start(hub: &Hub, file: &std::path::Path, helper: Arc<dyn Helper>) {
    if let Some(secrets) = crate::mac_sources::secrets_of_the_one(file) {
        hub.mac_control().keep(helper, secrets);
    }
}

/// What the page of a self-test shows: an app allowed for good and two steps.
pub(crate) fn make_up(book: &crate::mac_control_book::MacControl) {
    let step = |at, what| MacStep {
        at,
        agent: "Claude".into(),
        app: "Notizblock".into(),
        what,
    };
    book.add_step(step(1_798_000_000, What::Looked));
    book.add_step(step(1_798_000_060, What::Clicked));
    let allowed = Allowed {
        project: "/Projekte/shop".into(),
        app: "org.example.notes".into(),
        name: "Notizblock".into(),
    };
    if let Err(why) = book.allow(book.taken_back(), allowed) {
        ide_core::diag::report("making up what is allowed", why);
    }
}

/// Remembers that `agent` did `what` in `app`.
pub(crate) fn note(hub: &Hub, agent: &str, app: &str, what: What) {
    hub.mac_control().add_step(MacStep {
        at: i64::try_from(ide_core::clock::now_ms() / 1000).unwrap_or_default(),
        agent: agent.to_owned(),
        app: app.to_owned(),
        what,
    });
    match Content::of(&Event::MacControlChanged {}) {
        Ok(event) => crate::own_app::tell(hub, MAC_CONTROL, &event),
        Err(error) => ide_core::diag::report("telling of a step on the Mac", error),
    }
}

/// Carries out `call` of a client that `tools::reaches_central` let through.
pub(crate) fn answer(hub: &Hub, call: Call) -> Result<Content, Refusal> {
    let book = hub.mac_control();
    if !book.is_kept() {
        return Err(crate::calls::no_addon(MAC_CONTROL));
    }
    let done = match call {
        Call::MacControl {} => Ok(()),
        Call::UseMac { on } => {
            let done = book.switch(on);
            hub.tool_server().tell_changes();
            done
        }
        Call::AskRight { right } => (book.helper())
            .and_then(|helper| helper.ask(&Request::Access { right }))
            .map(drop),
        Call::ForgetApp { project, app } => book.forget(&project, &app),
    };
    let on = book.is_on();
    let rights = if on {
        match book.helper().and_then(|helper| helper.ask(&Request::State {})) {
            Ok(Answer::State(state)) => Ok(Some(state)),
            Ok(_) => Err(Refused::Unknown),
            Err(refused) => Err(refused),
        }
    } else {
        Ok(None)
    };
    let problem = done.err().or_else(|| rights.as_ref().err().cloned());
    let shown = Shown {
        on,
        rights: rights.ok().flatten(),
        problem: problem.map(|problem| problem.explain()),
        allowed: book.allowed(),
        steps: book.steps(),
    };
    Content::of(&shown).map_err(|error| Refusal::coded(refusal::FAILED, error.to_string()))
}
