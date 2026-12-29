//! The sessions of orders: one `ide_session::Registry` for all of them (E165), started in each order's bounds,
//! and what their drivers report mapped into the factory's own terms: the typed end of each turn with the prompt it
//! answers, requests left to the user, the session's activity for the stall rule, its usage for the budgets and
//! its quota windows, gaps in its stream and the end of its process.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::explain::Explain;
use ide_factory::event::TurnOutcome;
use ide_factory::ids::{ResumeId, StartId};
use ide_factory::quota::QuotaObservation;
use ide_factory::routing::Readiness;
use ide_factory::{InputKind, OrderId, PromptId, RequestId, SessionEvent, SessionKey, Stamp};
use ide_process::Supervisor;
use ide_session::{AgentPath, Driver, Launch, LaunchError, Outcome, Prompt, Registry, SendError, SessionId, Signal};
use ide_thread::{BackgroundKind, EntryKind, Lane, Status, Thread, ToolStatus};
use splat_i18n::{t, tf};

use super::accounts;
use super::delivery::{Delivery, SessionNews};
use super::job::Place;
use super::session_account::Refused;
use super::session_links::{Activity, Link, Sessions};
use super::session_start::{Program, Ready};
use super::{Back, Leitstand};
use crate::Host;

mod attach;
#[cfg(feature = "selftest")]
pub(crate) use attach::selftest_probe as probe;
pub use attach::{Found, SessionAccess};
mod requests;
#[cfg(test)]
use requests::permission_subject;
use requests::{asked, questions, request_kind, unanswered};
mod usage;
use usage::{changed_limits, changed_usage};

/// How long the git of a session's checkpoints may take altogether; a session lives that long at most.
const CHECKPOINT_DEADLINE: Duration = Duration::from_secs(24 * 60 * 60);

/// What a flush of one session leads to.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Mapped {
    pub(super) inputs: Vec<InputKind>,
    pub(super) quotas: Vec<QuotaObservation>,
    /// The session ended, or never started: the registry lets it go.
    pub(super) ended: bool,
    /// Its last steps changed, which the order's tab shows.
    pub(super) now: bool,
}

/// What the mapping reads of a driver.
pub(super) struct View<'a> {
    pub(super) thread: &'a Thread,
    pub(super) queued: usize,
    pub(super) session_id: Option<&'a str>,
    pub(super) now: Stamp,
}

impl Sessions {
    fn registry(&mut self, back: &Back) -> &mut Registry {
        let numbered = self.numbered;
        self.registry.get_or_insert_with(|| {
            let back = back.clone();
            let pace = self.pace.clone();
            let wake: Arc<dyn ide_session::Wake> =
                Arc::new(move |session: SessionId| match pace.wait(session, Instant::now()) {
                    Duration::ZERO => back.deliver(Delivery::Session(SessionNews::Flush(session))),
                    wait => back.deliver_after(wait, Delivery::Session(SessionNews::Flush(session))),
                });
            Registry::new(Supervisor::global().clone(), wake).numbered_after(numbered)
        })
    }
}

fn role_of(role: ide_factory::Role) -> ide_session::Role {
    match role {
        ide_factory::Role::Planner => ide_session::Role::Planner,
        ide_factory::Role::Builder => ide_session::Role::Builder,
        ide_factory::Role::Reviewer => ide_session::Role::Reviewer,
        ide_factory::Role::Scout => ide_session::Role::Scout,
    }
}

/// Why a session did not start, in the user's words, as routing records it.
fn readiness_of(error: &LaunchError) -> Readiness {
    match error {
        LaunchError::NotFound(_) => Readiness::NotInstalled,
        LaunchError::NoRole { .. } => {
            Readiness::StartFailed(t("Dieser Agent übernimmt in Aufträgen keine Rolle.").into())
        }
        LaunchError::Unsupported { .. } => {
            Readiness::StartFailed(t("Dieser Agent kann die Grenzen des Auftrags nicht einhalten.").into())
        }
        LaunchError::Folder { .. } => {
            Readiness::StartFailed(t("Die Sitzung eines Auftrags arbeitet nur in seinem Worktree.").into())
        }
        LaunchError::Start(why) => Readiness::StartFailed(tf("Die Sitzung ist nicht gestartet: {}", &[why])),
        LaunchError::Untrusted(why) => Readiness::StartFailed(why.clone()),
    }
}

impl Leitstand {
    /// Whether the order of `root` still waits for the session of `start`, while the app does not quit; a session
    /// nobody waits for would run on in a worktree that may be going.
    fn waits_for(&self, root: &Path, order: &OrderId, start: StartId) -> bool {
        !self.shared.borrow().quitting && self.with_order(root, order, |o| o.awaited_start()).flatten() == Some(start)
    }

    /// Starts the session `ready` describes in the order's bounds, unless the order stopped waiting for it while its
    /// program was looked for; where orders may not refuse it themselves, what reaches beyond them goes to the user.
    pub(super) fn launch(&self, cx: &dyn Host, ready: Ready) {
        if !self.waits_for(&ready.root, &ready.order, ready.start) {
            return;
        }
        let failed = |readiness| InputKind::SessionFailed {
            order: ready.order.clone(),
            start: ready.start,
            readiness,
        };
        let mut mcp_servers = Vec::new();
        let path = match ready.program {
            Program::Claude(program) => AgentPath::claude(program),
            Program::Codex(program, servers) => {
                mcp_servers = servers;
                AgentPath::Codex {
                    program,
                    version: None,
                    shared: false,
                }
            }
            Program::Own(config) => AgentPath::Own(config),
            Program::Limited(turns) => AgentPath::Turns(turns),
            #[cfg(feature = "selftest")]
            Program::Script(script) => AgentPath::Scripted(script),
            Program::Missing => return self.input(cx, &ready.root, failed(Readiness::NotInstalled)),
            Program::Unready(why) => return self.input(cx, &ready.root, failed(Readiness::StartFailed(why))),
        };
        let mut read_roots = ready.read_roots.clone();
        read_roots.extend(ready.desk.as_deref().map(super::desk::answers));
        let order = ide_session::Order {
            order: ready.order.0.clone(),
            role: role_of(ready.role),
            worktree: ready.worktree.clone(),
            build_dir: ready.desk.as_deref().map(super::desk::asks),
            read_roots,
            // `gates.network` is for the checks only: Codex and the own agent refuse a list of domains.
            allowed_domains: Vec::new(),
            // Orders refuse by themselves only on the path whose bounds the paid group `factory` proved: Claude kept
            // every one of them.
            refuse_outside: matches!(path, AgentPath::Claude { .. }),
            frozen: Some(ready.frozen.clone()),
            repository: Some(ready.root.clone()),
            mcp_servers,
        };
        let git = ide_git::Git::new(Supervisor::global(), ready.login.clone())
            .unattended(ready.env.clone(), Instant::now() + CHECKPOINT_DEADLINE)
            .bound_to(&ready.root);
        let mut launch = Launch::ordered(path, &ready.worktree, ready.env.clone(), order);
        launch.model.clone_from(&ready.entry.model);
        launch.effort.clone_from(&ready.entry.effort);
        launch.resume = ready.resume.as_ref().map(|id| id.as_str().to_string());
        launch.session_id = ready.session_id.as_ref().map(|id| id.as_str().to_string());
        launch.git = Some(git);
        let started = {
            let mut sessions = self.sessions.borrow_mut();
            let registry = sessions.registry(&self.back());
            let rule = launch.rule();
            registry
                .start(launch, rule)
                .map(|id| (id, registry.get_mut(id).map(Driver::subscribe)))
        };
        match started {
            Ok((id, Some(subscriber))) => {
                if let Some(folder) = ready.desk {
                    let place = Place {
                        root: ready.root.clone(),
                        worktree: ready.worktree,
                        frozen: Some(ready.frozen),
                        folder,
                    };
                    self.folders.open_desk(&ready.order, place, ready.login, &ready.title);
                }
                let link = Link {
                    root: ready.root,
                    order: ready.order,
                    title: ready.title,
                    key: SessionKey(format!("{}-{id}", self.clock.run())),
                    role: ready.role,
                    start: Some(ready.start),
                    agent: ready.entry.agent,
                    subscriber,
                    prompts: BTreeMap::new(),
                    requests: BTreeMap::new(),
                    started: false,
                    resume: ready.resume.or(ready.session_id),
                    activity: None,
                    usage: None,
                    limits: Vec::new(),
                    account: ready.account,
                    refused: None,
                    withheld: Vec::new(),
                    schema: None,
                    now: Vec::new(),
                };
                self.sessions.borrow_mut().links.insert(id, link);
            }
            Ok((_, None)) => self.input(cx, &ready.root, failed(Readiness::StartFailed(String::new()))),
            Err(error) => self.input(cx, &ready.root, failed(readiness_of(&error))),
        }
    }

    /// Takes in what session `id` reported and hands it to its order's factory and its views.
    pub(super) fn flush(&self, cx: &dyn Host, id: SessionId) {
        let started = Instant::now();
        self.take_in(cx, id);
        let pace = self.sessions.borrow().pace.clone();
        pace.took(id, started.elapsed());
    }

    fn take_in(&self, cx: &dyn Host, id: SessionId) {
        let now = self.clock.now();
        let flushed = {
            let mut sessions = self.sessions.borrow_mut();
            let Sessions { registry, links, .. } = &mut *sessions;
            let Some(registry) = registry.as_mut() else { return };
            let woken = registry.flush(id);
            match (links.get_mut(&id), registry.get_mut(id)) {
                (Some(link), Some(driver)) => {
                    let signals = driver
                        .take(link.subscriber)
                        .map(|batch| batch.signals)
                        .unwrap_or_default();
                    let view = View {
                        thread: driver.thread(),
                        queued: driver.queued(),
                        session_id: driver.session_id(),
                        now,
                    };
                    let views = woken.iter().any(|subscriber| *subscriber != link.subscriber);
                    let waited = link.refused.is_some();
                    let mapped = map(link, &signals, &view);
                    let refused = link.refused.is_some() && !waited;
                    Some((link.root.clone(), mapped, views, refused))
                }
                _ => None,
            }
        };
        let Some((root, mapped, views, refused)) = flushed else {
            return cx.session_fed(id);
        };
        if refused {
            self.ask_to_switch(id);
        }
        if views {
            cx.session_fed(id);
        }
        if self.started_unwanted(id, &mapped) {
            self.sessions.borrow_mut().end_unwanted(id);
            return cx.refresh_activity(&root);
        }
        if mapped.ended {
            let mut sessions = self.sessions.borrow_mut();
            sessions.links.remove(&id);
            if let Some(registry) = sessions.registry.as_mut() {
                registry.remove(id);
            }
        }
        for observation in mapped.quotas {
            self.observe_quota(cx, observation);
        }
        let now = mapped.now;
        for input in mapped.inputs {
            self.input(cx, &root, input);
        }
        if now {
            self.changed(&root);
        }
        cx.refresh_activity(&root);
    }

    /// Whether session `id` reported its start while its order no longer waits for it: the order moved on while the
    /// session started, such as when the user aborted it, or the app quits.
    fn started_unwanted(&self, id: SessionId, mapped: &Mapped) -> bool {
        let started = mapped
            .inputs
            .iter()
            .any(|input| matches!(input, InputKind::SessionStarted { .. }));
        let awaited = {
            let sessions = self.sessions.borrow();
            let link = sessions.links.get(&id);
            link.and_then(|l| Some((l.root.clone(), l.order.clone(), l.start?)))
        };
        started && awaited.is_some_and(|(root, order, start)| !self.waits_for(&root, &order, start))
    }

    /// Ends the sessions of `root` that are still starting while their orders no longer wait for them, such as after
    /// an abort, so none runs on in a worktree that goes.
    pub(super) fn end_unwanted_starts(&self, root: &Path) {
        let starting: Vec<(SessionId, OrderId, StartId)> = self
            .sessions
            .borrow()
            .links
            .iter()
            .filter(|(_, link)| link.root == root && !link.started)
            .filter_map(|(id, link)| Some((*id, link.order.clone(), link.start?)))
            .collect();
        for (id, order, start) in starting {
            if !self.waits_for(root, &order, start) {
                self.sessions.borrow_mut().end_unwanted(id);
            }
        }
    }

    /// Sends a prompt; the turn it starts ends with the same prompt id. Otherwise the event that tells the order why no
    /// turn started.
    pub(super) fn send_prompt(
        &self,
        root: &Path,
        key: &SessionKey,
        prompt: PromptId,
        text: String,
        schema: Option<String>,
    ) -> Result<(), SessionEvent> {
        let building = self.sessions.borrow().building(key);
        let text = match building.and_then(|order| self.folders.take_checks(root, &order)) {
            Some(note) => format!("{text}\n\n{note}"),
            None => text,
        };
        let mut sessions = self.sessions.borrow_mut();
        let id = sessions.find(key).ok_or(SessionEvent::Exited)?;
        #[cfg(feature = "selftest")]
        self.probe.note_prompt(sessions.links.get(&id).map(|l| &l.order), &text);
        // Without the schema the turn still runs, and the factory reads its answer as text.
        let schema = schema.and_then(|text| {
            let read = serde_json::from_str(&text);
            read.inspect_err(|error| ide_core::diag::report("reading the schema of an order's answer", error))
                .ok()
        });
        let driver = (sessions.registry.as_mut())
            .and_then(|registry| registry.get_mut(id))
            .ok_or(SessionEvent::Exited)?;
        let mut message = Prompt::new(text);
        message.schema = schema;
        let (sent, schema) = match driver.send(message.clone()) {
            Err(SendError::NoSchema(_)) => {
                message.schema = None;
                (driver.send(message), None)
            }
            other => (other, message.schema),
        };
        match sent {
            Ok(turn) => {
                if let Some(link) = sessions.links.get_mut(&id) {
                    link.prompts.insert(turn, prompt);
                    link.schema = schema;
                }
                Ok(())
            }
            Err(SendError::Ended) => Err(SessionEvent::Exited),
            Err(why) => {
                ide_core::diag::report("sending an order's prompt", &why);
                Err(SessionEvent::TurnEnded {
                    prompt: Some(prompt),
                    outcome: TurnOutcome::Failed(why.explain()),
                    answer: None,
                })
            }
        }
    }
}

impl Sessions {
    /// Answers the request `request` of session `key` with `answer`; what its order hears where that did not reach the
    /// agent, so it does not wait for a turn that waits for the answer.
    pub(super) fn answer(
        &mut self,
        key: &SessionKey,
        request: &RequestId,
        answer: &ide_factory::effect::Answer,
    ) -> Option<SessionEvent> {
        let Some(id) = self.find(key) else {
            return Some(SessionEvent::Exited);
        };
        let kind = self.links.get(&id).and_then(|l| l.requests.get(&request.0).copied());
        let Some(driver) = self.registry.as_mut().and_then(|r| r.get_mut(id)) else {
            return Some(SessionEvent::Exited);
        };
        let (text, refuse) = match answer {
            ide_factory::effect::Answer::Text(text) => (text.clone(), false),
            ide_factory::effect::Answer::Refuse(why) => (why.clone(), true),
        };
        let answered = match kind {
            Some(ide_session::RequestKind::Question) | None => {
                let answers = questions(driver.thread(), &request.0)
                    .into_iter()
                    .map(|question| ide_thread::Answer {
                        question,
                        answer: text.clone(),
                    })
                    .collect();
                driver.answer_questions(&request.0, answers)
            }
            Some(ide_session::RequestKind::Permission) => driver.answer_permission(&request.0, false, Some(&text)),
            Some(ide_session::RequestKind::Plan) if refuse => {
                driver.answer_plan(&request.0, ide_session::PlanAnswer::Revise(Some(text)))
            }
            Some(ide_session::RequestKind::Plan) => driver.answer_plan(&request.0, ide_session::PlanAnswer::Approve),
        };
        if reached(&answered) {
            return None;
        }
        unanswered(driver.thread(), request, kind?)
    }

    /// Allows or refuses a permission request of session `key` the user decides, which the factory hears of as
    /// answered.
    pub(super) fn decide(&mut self, key: &SessionKey, request: &str, allow: bool) -> bool {
        let Some(id) = self.find(key) else { return false };
        let Some(driver) = self.registry.as_mut().and_then(|r| r.get_mut(id)) else {
            return false;
        };
        reached(&driver.answer_permission(request, allow, None))
    }
}

/// Whether an answer reached the agent; the log gets the reason where it did not.
fn reached<E: std::fmt::Display>(answered: &Result<(), E>) -> bool {
    if let Err(error) = answered {
        ide_core::diag::report("answering an order's request", error);
    }
    answered.is_ok()
}

/// What `signals` and the session's state mean for the factory, with what `link` remembers between flushes. Nothing
/// of a session reaches the factory before it reported its start.
pub(super) fn map(link: &mut Link, signals: &[Signal], view: &View<'_>) -> Mapped {
    let mut mapped = Mapped::default();
    let mut events = Vec::new();
    if link.started {
        events.extend(changed_state(link, view));
    }
    for signal in signals {
        match signal {
            Signal::Ready if !link.started => {
                link.started = true;
                let resume = view.session_id.map(ResumeId::new).or_else(|| link.resume.clone());
                mapped.inputs.extend(link.start.map(|start| InputKind::SessionStarted {
                    order: link.order.clone(),
                    start,
                    session: link.key.clone(),
                    resume,
                }));
                events.extend(changed_state(link, view));
            }
            Signal::TurnEnded(end) => {
                let prompt = link.prompts.remove(&end.turn);
                let ended = SessionEvent::TurnEnded {
                    prompt,
                    outcome: outcome_of(&end.outcome),
                    answer: last_answer(view.thread),
                };
                match accounts::refused(link, end, view.thread) {
                    Some(limit) => link.refused = Some(Refused::new(prompt, ended, limit)),
                    None => events.push(ended),
                }
            }
            Signal::Waiting { request, kind } => {
                link.requests.insert(request.clone(), *kind);
                events.push(SessionEvent::Request {
                    request: RequestId(request.clone()),
                    kind: request_kind(*kind),
                    asked: asked(view.thread, request),
                });
            }
            Signal::Resynced => events.push(SessionEvent::Gap { reconciled: true }),
            Signal::NeedsPause(_) => events.push(SessionEvent::Gap { reconciled: false }),
            Signal::Failed { message: why, .. } | Signal::Ended { stderr: why } if !link.started => {
                mapped.ended = true;
                mapped.inputs.extend(link.start.map(|start| InputKind::SessionFailed {
                    order: link.order.clone(),
                    start,
                    readiness: not_started(why),
                }));
                return mapped;
            }
            Signal::Ended { .. } => {
                mapped.ended = true;
                events.extend(link.refused.take().map(|refused| refused.ended));
                events.push(SessionEvent::Exited);
            }
            // The request waits on, which the signal after it tells.
            Signal::AnswerFailed { message, .. } => ide_core::diag::report("answering an order's request", message),
            Signal::CheckpointFailed { message, .. } => {
                ide_core::diag::report("recording a checkpoint of an order", message);
            }
            // The end of the turn or of the session tells the order what the failure means for it.
            Signal::Failed { message, .. } => ide_core::diag::report("running an order's session", message),
            Signal::Ready
            | Signal::Capabilities
            | Signal::TurnStarted(_)
            | Signal::Decided { .. }
            | Signal::StreamGap
            | Signal::Delivered { .. }
            | Signal::CheckpointFinished { .. }
            | Signal::RuleAdded(_)
            | Signal::RemoteControl
            | Signal::SignIn { .. } => {}
        }
    }
    let observed = changed_limits(link, view);
    mapped.quotas = accounts::held_back(link, observed);
    let steps = super::now::steps(view.thread);
    if steps != link.now {
        link.now = steps;
        mapped.now = true;
    }
    let (order, key) = (link.order.clone(), link.key.clone());
    let session = |event| InputKind::Session(order.clone(), key.clone(), event);
    mapped.inputs.extend(events.into_iter().map(session));
    mapped
}

/// Why a session ended before it started, in the user's words.
fn not_started(why: &str) -> Readiness {
    if why.trim().is_empty() {
        Readiness::StartFailed(t("Die Sitzung hat sich vor dem Start beendet.").into())
    } else {
        Readiness::StartFailed(tf("Die Sitzung ist nicht gestartet: {}", &[why.trim()]))
    }
}

/// The session's activity and usage where they changed.
fn changed_state(link: &mut Link, view: &View<'_>) -> Vec<SessionEvent> {
    let mut events: Vec<SessionEvent> = changed_activity(link, view).into_iter().collect();
    if let Some(report) = changed_usage(link, view.thread) {
        events.push(SessionEvent::Usage { report });
    }
    events
}

fn outcome_of(outcome: &Outcome) -> TurnOutcome {
    match outcome {
        Outcome::Succeeded => TurnOutcome::Succeeded,
        Outcome::Failed(why) => TurnOutcome::Failed(why.clone()),
        Outcome::Cancelled => TurnOutcome::Cancelled,
        Outcome::ConnectionLost => TurnOutcome::ConnectionLost,
    }
}

/// The agent's last answer to the newest prompt on the main timeline, for the planner and the reviewer; `None` when it
/// gave none, rather than its answer to an earlier prompt.
fn last_answer(thread: &Thread) -> Option<String> {
    thread
        .entries(&Lane::Main)
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry.kind, EntryKind::UserMessage(_)))
        .find_map(|entry| match &entry.kind {
            EntryKind::AgentMessage(message) => Some(message.markdown.to_string()),
            _ => None,
        })
}

fn changed_activity(link: &mut Link, view: &View<'_>) -> Option<SessionEvent> {
    let thread = view.thread;
    let tool_since = thread
        .entries(&Lane::Main)
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::ToolCall(call) if matches!(call.status, ToolStatus::InProgress | ToolStatus::Pending) => {
                call.started
            }
            _ => None,
        })
        .min()
        .map(|started| {
            let wall = started
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
            view.now.mono.0.saturating_sub(view.now.wall.saturating_sub(wall))
        });
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let activity = Activity {
        // A compaction outside a turn is work too.
        running: thread.busy() && thread.status() != Status::RequiresAction,
        tool_since,
        subagents: count(thread.subagents().iter().filter(|s| !s.status.is_final()).count()),
        background: count(
            thread
                .background()
                .iter()
                .filter(|b| !b.status.is_final() && !b.ambient && b.kind != BackgroundKind::Subagent)
                .count(),
        ),
        queued: count(view.queued),
    };
    if link.activity == Some(activity) {
        return None;
    }
    link.activity = Some(activity);
    Some(SessionEvent::Activity {
        running: activity.running,
        tool_since: activity.tool_since.map(ide_factory::Millis),
        subagents: activity.subagents,
        background: activity.background,
        queued: activity.queued,
    })
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
pub(crate) mod tests;
