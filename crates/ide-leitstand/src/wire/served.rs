//! The server's side of [`super::Call`]: each call answered by the runtime next to it on the main thread, with the
//! subscribers of the AI tabs of every client, which go when the client does.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ide_factory::{OrderId, SessionEvent};
use ide_session::{
    Command as SessionCommand, HandleCall, HandleReply, PathKind, Reply as SessionReply, SessionId, SubscriberId,
};
use ide_thread::actor::Actor;
use serde_json::{Value, json};

use super::{Call, FoundSession, Ordered, ReviewFiles, StartedSession, TabEvent, Working};
use crate::{Host, Leitstand, SessionAccess, direct};

/// What the server keeps beside the runtime for its clients.
#[derive(Default)]
pub struct Served {
    /// The subscribers each client holds on sessions of the factory's registry.
    followers: RefCell<BTreeMap<u64, BTreeSet<(SessionId, SubscriberId)>>>,
    /// The revision of the user's defaults the runtime holds.
    revision: Cell<u64>,
}

fn to<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).unwrap_or_else(|error| {
        ide_core::diag::report("answering a client of the Leitstand", error);
        Value::Null
    })
}

impl Served {
    /// The answer to `call`, as the call names it; null for one whose answer only [`Served::answer_later`] brings.
    pub fn answer(&self, cx: &dyn Host, call: Call) -> Value {
        let leitstand = cx.leitstand();
        match call {
            Call::Attach(root) => {
                direct::attach(cx, &root);
                Value::Null
            }
            Call::TrustChanged(root) => {
                leitstand.trust_changed(cx, &root);
                Value::Null
            }
            Call::Settings { revision, defaults } => {
                if revision > self.revision.get() {
                    self.revision.set(revision);
                    leitstand.take_defaults(defaults);
                }
                json!(self.revision.get())
            }
            Call::Tab { id, event } => {
                tab_event(cx, id, event);
                Value::Null
            }
            Call::StartUserSession { launch, .. } => {
                let started = launch
                    .into_launch(ide_process::Supervisor::global())
                    .and_then(|launch| SessionAccess(leitstand).start_user_session(launch))
                    .map(SessionId::get);
                to(StartedSession(started))
            }
            call => read_or_command(cx, call),
        }
    }

    /// Hands the answer to `call` to `done`: at once, or once the folder's service answered where the call needs it.
    pub fn answer_later(&self, cx: &dyn Host, call: Call, done: Box<dyn FnOnce(Value) + Send>) {
        let leitstand = cx.leitstand();
        match call {
            Call::AutomationWork {
                root, automation, work, ..
            } => leitstand.outside_orders().automation_work(
                cx,
                &root,
                &automation,
                &work,
                Box::new(|made| done(to(made))),
            ),
            Call::OrderFrom { root, order, .. } => done(to(leitstand.outside_orders().order_from(cx, &root, *order))),
            Call::WaitingIssues { root, all } => {
                leitstand
                    .outside_orders()
                    .waiting_issues(&root, all, Box::new(|issues| done(to(issues))));
            }
            Call::ReleaseIssue { root, url, hash, .. } => {
                leitstand
                    .outside_orders()
                    .release_issue(&root, &url, &hash, Box::new(|outcome| done(to(outcome))));
            }
            call => done(self.answer(cx, call)),
        }
    }

    /// The path of session `id` of the factory's registry.
    pub fn kind(&self, leitstand: &Leitstand, id: u64) -> Option<PathKind> {
        SessionAccess(leitstand).with_session(SessionId::new(id), |driver| driver.kind())
    }

    /// Ends the user's session `id` of the factory's registry.
    pub fn end(&self, leitstand: &Leitstand, id: u64) {
        SessionAccess(leitstand).end_user_session(SessionId::new(id));
    }

    /// Runs `call` on the handle of session `id` of the factory's registry and hands its reply to `done`, at once or
    /// from the thread the agent answers on; `None` where the registry has no such session.
    pub fn handle(
        &self,
        leitstand: &Leitstand,
        id: u64,
        call: HandleCall,
        done: Box<dyn FnOnce(Option<HandleReply>) + Send>,
    ) {
        let mut done = Some(done);
        let ran = SessionAccess(leitstand).with_session(SessionId::new(id), |driver| {
            if let Some(done) = done.take() {
                call.run(driver, done);
            }
        });
        if let (None, Some(done)) = (ran, done) {
            done(None);
        }
    }

    /// The client `client` went away: its subscribers go, the sessions stay with their orders.
    pub fn client_left(&self, leitstand: &Leitstand, client: u64) {
        let followed = self.followers.borrow_mut().remove(&client).unwrap_or_default();
        for (session, subscriber) in followed {
            SessionAccess(leitstand)
                .with_session(session, |driver| driver.apply(SessionCommand::Unsubscribe(subscriber)));
        }
    }

    /// Runs `command` of `client`, who is `by`, on session `id` of the factory's registry; `None` where it has no such session.
    pub fn command(
        &self,
        leitstand: &Leitstand,
        (client, by): (u64, &Actor),
        id: u64,
        command: SessionCommand,
    ) -> Option<SessionReply> {
        let session = SessionId::new(id);
        let closed = match &command {
            SessionCommand::Close { subscriber, .. } => Some(*subscriber),
            _ => None,
        };
        let reply = SessionAccess(leitstand).with_session(session, |driver| driver.apply_by(command, by));
        let mut followers = self.followers.borrow_mut();
        if let Some(SessionReply::Opened(Some(opened))) = &reply {
            let feed = (session, opened.subscriber);
            // A client that came back opens its feed again under the same key, and its lost connection may not end it.
            for (_, followed) in followers.iter_mut().filter(|(other, _)| **other != client) {
                followed.remove(&feed);
            }
            followers.entry(client).or_default().insert(feed);
        }
        if let (Some(subscriber), Some(followed)) = (closed, followers.get_mut(&client)) {
            followed.remove(&(session, subscriber));
        }
        reply
    }
}

fn tab_event(cx: &dyn Host, session: SessionId, event: TabEvent) {
    let event = match event {
        TabEvent::Intervened => SessionEvent::Intervened,
        TabEvent::ModelSwitched(model) => SessionEvent::ModelSwitched { model },
        TabEvent::Answered(request) => SessionEvent::Answered { request },
    };
    let back = cx.leitstand().back();
    // The factory hears of it on the next turn, as from an AI tab in the app, so no step runs inside the call.
    ide_core::main_thread::main_soon(move || {
        back.with(|cx| cx.leitstand().session_event(cx, session, event));
    });
}

fn read_or_command(cx: &dyn Host, call: Call) -> Value {
    let leitstand = cx.leitstand();
    match call {
        Call::Panel(root) => to(leitstand.panel(&root)),
        Call::Board(root) => to(leitstand.board(&root)),
        Call::Fleet(root) => to(leitstand.fleet(&root)),
        Call::Metrics(root) => to(leitstand.metrics(&root)),
        Call::Detail { root, order } => to(leitstand.detail(&root, &order)),
        Call::ReviewFiles { root, order } => to(ReviewFiles(crate::review_files(leitstand, &root, &order))),
        Call::Has(root) => json!(leitstand.has(&root)),
        Call::Notices(root) => to(direct::notices(cx, &root)),
        Call::New { root, order, .. } => to(Ordered(direct::new_order(cx, &root, *order))),
        Call::Command { root, command, .. } => to(direct::command(cx, &root, command)),
        Call::CheckIssue { root, order } => {
            leitstand.check_issue(&root, &order);
            Value::Null
        }
        Call::Spec { root, order } => to(direct::spec(cx, &root, &order)),
        Call::Worktree { root, order } => to(leitstand.worktree(&root, &order)),
        Call::OrderSession { root, order } => to(found(leitstand, &root, &order)),
        Call::Activity(root) => to(Working(SessionAccess(leitstand).activity(&root))),
        Call::StopTurn { key, .. } => {
            SessionAccess(leitstand).stop_turn(&key);
            Value::Null
        }
        Call::WorkingIn(folder) => json!(SessionAccess(leitstand).working_in(&folder)),
        Call::Running => to(leitstand.running()),
        Call::OrderStates { root, orders } => to(leitstand.outside_orders().order_states(&root, &orders)),
        Call::Recurring(root) => to(leitstand.outside_orders().recurring_lines(&root)),
        call => drafts_and_setup(leitstand, call),
    }
}

fn found(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Option<FoundSession> {
    let found = leitstand.order_session(root, order)?;
    Some(FoundSession {
        id: found.id,
        badge: found.badge,
        title: found.title,
    })
}

fn drafts_and_setup(leitstand: &Leitstand, call: Call) -> Value {
    match call {
        Call::DraftContext(root) => to(crate::draft_context(leitstand, &root)),
        Call::Drafts(root) => to(crate::drafts(leitstand, &root)),
        Call::DraftId(root) => json!(crate::draft_id(leitstand, &root)),
        Call::SaveDraft { root, draft } => {
            crate::save_draft(leitstand, &root, draft);
            Value::Null
        }
        Call::KeepFile { root, draft, file } => to(crate::keep_file(leitstand, &root, &draft, &file)),
        Call::DiscardDraft { root, draft } => {
            crate::discard_draft(leitstand, &root, &draft);
            Value::Null
        }
        Call::StartDraft { root, draft, .. } => {
            crate::start_draft(leitstand, &root, draft);
            Value::Null
        }
        Call::Setup(root) => to(crate::setup(leitstand, &root)),
        Call::ChooseSetup {
            root,
            runs,
            copied,
            sandbox,
        } => {
            crate::choose_setup(leitstand, &root, &runs, &copied, sandbox);
            Value::Null
        }
        Call::TrySetup(root) => {
            crate::try_setup(leitstand, &root);
            Value::Null
        }
        Call::ConfirmSetup(root) => {
            crate::confirm_setup(leitstand, &root);
            Value::Null
        }
        Call::ReloadRules(root) => {
            leitstand.reload_rules(&root);
            Value::Null
        }
        _ => Value::Null,
    }
}
