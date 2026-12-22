//! The server's side of [`super::Call`]: each call answered by the runtime next to it on the main thread, with the
//! subscribers of the AI tabs of every client, which go when the client does.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ide_factory::{OrderId, RequestId, SessionEvent};
use ide_session::{
    Command as SessionCommand, HandleCall, HandleReply, PathKind, Reply as SessionReply, SessionId, SubscriberId,
};
use ide_thread::actor::Actor;
use serde_json::{Value, json};

use super::{Call, FoundSession, Notices, Ordered, ReviewFiles, StartedSession, TabEvent, Working, not_now};
use crate::api::Command;
use crate::{Host, Leitstand, SessionAccess};

/// What the server keeps beside the runtime for its clients.
#[derive(Default)]
pub struct Served {
    /// The subscribers each client holds on sessions of the factory's registry.
    followers: RefCell<BTreeMap<u64, BTreeSet<(SessionId, SubscriberId)>>>,
    /// The revision of the user's defaults the runtime holds.
    revision: Cell<u64>,
}

fn to<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

impl Served {
    /// The answer to `call`, as the call names it.
    pub fn answer(&self, cx: &dyn Host, call: Call) -> Value {
        let leitstand = cx.leitstand();
        match call {
            Call::Attach(root) => {
                if leitstand.bridge.services().is_trusted(&root) {
                    leitstand.attached(cx, &root);
                }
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
                tab_event(cx, SessionId::new(id), event);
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
        TabEvent::Answered(request) => SessionEvent::Answered {
            request: RequestId(request),
        },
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
        Call::Notices(root) => to(Notices {
            errors: leitstand.errors(&root),
            loosenings: leitstand.pending_loosenings(&root),
            problems: leitstand.restore_problems(&root),
        }),
        Call::New { root, order, .. } => to(Ordered(
            leitstand.command(cx, &root, Command::New(*order)).ok_or_else(not_now),
        )),
        Call::Command { root, command, .. } => {
            let command = leitstand.confirming_gates(&root, command);
            leitstand.command(cx, &root, command);
            to(leitstand.refusals(&root))
        }
        Call::CheckIssue { root, order } => {
            leitstand.check_issue(&root, &order);
            Value::Null
        }
        Call::Spec { root, order } => to(leitstand
            .with_order(&root, &order, |o| o.review().spec().map(str::to_string))
            .flatten()),
        Call::Worktree { root, order } => to(leitstand.worktree(&root, &order)),
        Call::OrderSession { root, order } => to(found(leitstand, &root, &order)),
        Call::Activity(root) => to(Working(SessionAccess(leitstand).activity(&root))),
        Call::StopTurn { key, .. } => {
            SessionAccess(leitstand).stop_turn(&key);
            Value::Null
        }
        Call::WorkingIn(folder) => json!(SessionAccess(leitstand).working_in(&folder)),
        Call::Running => to(leitstand.running()),
        call => drafts_and_setup(leitstand, call),
    }
}

fn found(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Option<FoundSession> {
    let found = leitstand.order_session(root, order)?;
    Some(FoundSession {
        id: found.id.get(),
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
