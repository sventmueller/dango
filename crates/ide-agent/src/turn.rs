//! One turn of the agent: request, stream the answer into the thread, run the tools it calls with the user's
//! approval where the policy wants it, and go on until the model ends its turn, the user cancels or a failure stops
//! it. Passing failures are retried with the provider's wait or a growing pause; a conversation that no longer fits
//! the context window is compacted first (E42).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_thread::{
    AgentMessage, EntryKind, ErrorKind as ThreadError, Lane, Notice, PermissionOption, PermissionRequest, RequestState,
    RuleScope, Thought, ToolCall, ToolOutput, ToolPatch, ToolStatus, Update,
};
use serde_json::{Value, json};

use crate::chat::{Cancel, Delta, ErrorKind, ProviderError, Reply, Request, Stop};
use crate::conversation::{Block, Message, Role};
use crate::notes::{Note, ToolNote};
use crate::policy::{Action, Grant, Rule, Verdict, Widen};
use crate::state::{Served, Shared, State, Waiting, count, notice, put_notice, usage};
use crate::tools::{self, Context, Outcome};
use base64::Engine;

/// Tries of one request before a passing failure counts.
const ATTEMPTS: u32 = 5;
/// Characters of a tool's result the model gets at most.
const MAX_RESULT: usize = 100_000;

/// A tool call of the model's reply.
struct Call {
    id: String,
    name: String,
    input: Value,
    /// The input as sent, when it was no valid JSON.
    invalid: Option<String>,
}

/// Runs the turn the last user message started, whose beginning and end the session tells.
pub(crate) fn run(shared: &Shared, cancel: &Cancel) {
    loop {
        if crate::compact::due(shared) {
            crate::compact::run(shared, cancel, false, None);
            if cancel.is_cancelled() {
                notice(shared, Notice::Interrupted);
                break;
            }
        }
        let Some(reply) = request(shared, cancel) else {
            break;
        };
        let calls: Vec<Call> = reply
            .message
            .content
            .iter()
            .filter_map(|block| match block {
                Block::ToolUse {
                    id,
                    name,
                    input,
                    invalid,
                    ..
                } => Some(Call {
                    id: id.clone(),
                    name: name.clone(),
                    input: input.clone(),
                    invalid: invalid.clone(),
                }),
                _ => None,
            })
            .collect();
        if !go_on(shared, &reply.stop, calls.is_empty()) {
            shared.save();
            break;
        }
        // The step is saved once with its results, or before a call waits for the user.
        shared.lock().set_step_unsaved(true);
        let results = if reply.stop == Stop::MaxTokens {
            cut_off(shared, &calls)
        } else {
            run_tools(shared, cancel, &calls)
        };
        {
            let mut state = shared.lock();
            state.conversation.push(Message {
                role: Role::User,
                content: results,
            });
            crate::conversation::bound_pictures(&mut state.conversation);
            state.set_step_unsaved(false);
        }
        shared.save();
        if cancel.is_cancelled() {
            notice(shared, Notice::Interrupted);
            break;
        }
    }
}

/// Whether the turn goes on after a reply that stopped for `stop`, telling the user why when it does not.
fn go_on(shared: &Shared, stop: &Stop, no_calls: bool) -> bool {
    match stop {
        // Some servers end a reply that calls tools as any other; a call left unanswered makes the next request invalid.
        Stop::EndTurn | Stop::ToolUse | Stop::MaxTokens | Stop::Other(_) if !no_calls => true,
        Stop::EndTurn | Stop::ToolUse | Stop::Other(_) => false,
        Stop::Cancelled => {
            notice(shared, Notice::Interrupted);
            false
        }
        Stop::MaxTokens => {
            info(shared, &Note::LengthLimit);
            false
        }
        Stop::Refusal(category) => {
            notice(
                shared,
                Notice::Error {
                    kind: ThreadError::Api,
                    message: shared.wording.note(&Note::Refused(category.clone())),
                },
            );
            false
        }
    }
}

fn info(shared: &Shared, note: &Note) {
    notice(
        shared,
        Notice::Info {
            level: ide_thread::InfoLevel::Notice,
            text: shared.wording.note(note),
        },
    );
}

/// The entries one attempt has put into the timeline so far.
#[derive(Default)]
struct Streamed {
    message: Option<String>,
    thought: Option<String>,
    tools: Vec<Announced>,
    /// What the request was made to, for its price.
    served: Option<Served>,
}

/// A tool call the model has begun.
struct Announced {
    /// The provider's id for it, which an earlier call may have as well.
    given: String,
    /// Its own id, which is its card's key too.
    id: String,
}

impl Streamed {
    /// Takes the entries out of the timeline again, as the request is made anew.
    fn remove(self, shared: &Shared) {
        let removed = [self.message, self.thought]
            .into_iter()
            .flatten()
            .chain(self.tools.into_iter().map(|call| call.id))
            .map(|key| Update::Remove { key })
            .collect();
        shared.apply(removed);
    }
}

/// Sends the conversation and streams the answer into the thread, retrying passing failures and compacting a
/// conversation the window no longer holds; `None` when the turn ends here.
fn request(shared: &Shared, cancel: &Cancel) -> Option<Reply> {
    let mut attempt = 0;
    let mut compacted = false;
    loop {
        attempt += 1;
        let mut streamed = Streamed::default();
        let error = match stream_once(shared, cancel, &mut streamed) {
            Ok(mut reply) => {
                finish(shared, streamed, &mut reply);
                return Some(reply);
            }
            Err(error) => error,
        };
        if error.kind == ErrorKind::ContextLength && !compacted && !cancel.is_cancelled() {
            compacted = true;
            streamed.remove(shared);
            if crate::compact::run(shared, cancel, false, None) {
                attempt = 0;
                continue;
            }
            if cancel.is_cancelled() {
                notice(shared, Notice::Interrupted);
                return None;
            }
            streamed = Streamed::default();
        }
        if refuses_pictures(&error) && !cancel.is_cancelled() && forget_pictures(shared) {
            streamed.remove(shared);
            attempt = 0;
            continue;
        }
        if error.is_retryable() && attempt < ATTEMPTS && !cancel.is_cancelled() {
            streamed.remove(shared);
            if wait_to_retry(shared, cancel, &error, attempt) {
                notice(shared, Notice::Interrupted);
                return None;
            }
            continue;
        }
        fail(shared, streamed, &error);
        return None;
    }
}

/// Whether `error` may come from a picture a tool returned, which not every model takes.
fn refuses_pictures(error: &ProviderError) -> bool {
    matches!(
        error.kind,
        ErrorKind::BadRequest | ErrorKind::NotFound | ErrorKind::TooLarge
    )
}

/// Takes the pictures tools returned out of the conversation, telling the model; false where there are none.
fn forget_pictures(shared: &Shared) -> bool {
    let why = "\n[The service took no picture; read the page with `browser_read` instead.]";
    crate::conversation::drop_pictures(&mut shared.lock().conversation, 0, why)
}

/// Tells the user that the request is made again and waits for it; whether the user cancelled meanwhile.
fn wait_to_retry(shared: &Shared, cancel: &Cancel, error: &ProviderError, attempt: u32) -> bool {
    let delay = error
        .retry_after
        .unwrap_or_else(|| Duration::from_secs(1 << attempt.min(5)))
        .min(Duration::from_secs(120));
    notice(
        shared,
        Notice::Retrying {
            attempt,
            max_attempts: ATTEMPTS,
            delay,
            error: shared.wording.retry(error),
            http_status: error.status,
        },
    );
    sleep(delay, cancel)
}

/// Ends the streaming of what arrived and tells the user why the turn stops.
fn fail(shared: &Shared, streamed: Streamed, error: &ProviderError) {
    let calls = streamed.tools.into_iter().map(|call| Update::Remove { key: call.id });
    let finished = [streamed.message, streamed.thought]
        .into_iter()
        .flatten()
        .map(|key| Update::Finish {
            key,
            text: None,
            at: SystemTime::now(),
        })
        .chain(calls)
        .collect();
    shared.apply(finished);
    let kind = match error.kind {
        ErrorKind::NoKey | ErrorKind::Auth | ErrorKind::Permission => ThreadError::Auth,
        _ => ThreadError::Api,
    };
    notice(
        shared,
        Notice::Error {
            kind,
            message: shared.wording.note(&Note::Failed(error.clone())),
        },
    );
}

/// Waits `delay`, or less when the turn is cancelled meanwhile; whether it was.
fn sleep(delay: Duration, cancel: &Cancel) -> bool {
    let end = std::time::Instant::now() + delay;
    while std::time::Instant::now() < end {
        if cancel.is_cancelled() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    cancel.is_cancelled()
}

fn stream_once(shared: &Shared, cancel: &Cancel, streamed: &mut Streamed) -> Result<Reply, ProviderError> {
    let (provider, model, effort, policy, messages) = {
        let state = shared.lock();
        streamed.served = Some(Served::by(&state));
        (
            state.provider.clone(),
            state.model.clone(),
            state.effort.clone(),
            state.policy.clone(),
            state.conversation.clone(),
        )
    };
    let system = crate::prompt::system(shared.workspace.root(), policy.profile, policy.sandbox, &shared.rules);
    let tools = tools::offered(policy.profile, &shared.workspace);
    let effort = effort.filter(|_| crate::takes_effort(provider.endpoint().kind, &model));
    let request = Request {
        model: &model,
        system: &system,
        messages: &messages,
        tools: &tools,
        max_tokens: shared.max_tokens,
        effort: effort.as_deref(),
    };
    provider.stream(&request, cancel, &mut |delta| on_delta(shared, streamed, delta))
}

/// Shows a part of the answer as it arrives.
fn on_delta(shared: &Shared, streamed: &mut Streamed, delta: Delta) {
    let put = |key: &str, entry: EntryKind| Update::Put {
        lane: Lane::Main,
        key: Some(key.to_string()),
        at: SystemTime::now(),
        entry,
    };
    shared.update(|state| {
        let mut updates = Vec::new();
        match delta {
            Delta::Text(text) => {
                let key = streamed.message.get_or_insert_with(|| {
                    let key = state.next_key("m");
                    updates.push(put(
                        &key,
                        EntryKind::AgentMessage(AgentMessage {
                            markdown: ide_thread::Text::new(),
                            streaming: true,
                        }),
                    ));
                    key
                });
                updates.push(Update::Append { key: key.clone(), text });
            }
            Delta::Thinking(text) => {
                let key = streamed.thought.get_or_insert_with(|| {
                    let key = state.next_key("t");
                    updates.push(put(
                        &key,
                        EntryKind::Thought(Thought {
                            text: ide_thread::Text::new(),
                            duration: None,
                            streaming: true,
                        }),
                    ));
                    key
                });
                updates.push(Update::Append { key: key.clone(), text });
            }
            Delta::ToolStarted { id, name } => {
                let (kind, title, view) = tools::card(&name, &json!({}), &shared.workspace);
                let own = state.call_id(&id);
                let mut call = ToolCall::new(own.clone(), name, kind);
                call.title = title;
                call.view = view;
                updates.push(put(&own, EntryKind::ToolCall(call)));
                streamed.tools.push(Announced { given: id, id: own });
            }
            Delta::ToolInput { .. } => {}
            Delta::Fallback { from, to } => {
                updates.extend(streamed.tools.drain(..).map(|call| Update::Remove { key: call.id }));
                streamed.served = Some(Served::fallback(&to));
                updates.push(put(
                    &state.next_key("n"),
                    EntryKind::Notice(Notice::Info {
                        level: ide_thread::InfoLevel::Notice,
                        text: shared.wording.note(&Note::Fallback { from, to }),
                    }),
                ));
            }
        }
        updates
    });
}

/// Ends the streaming of the reply's entries, counts its tokens and puts it into the conversation, its calls with the
/// ids their cards have.
fn finish(shared: &Shared, mut streamed: Streamed, reply: &mut Reply) {
    let now = SystemTime::now();
    let text = reply.message.text();
    let ended = |key, text| Update::Finish { key, text, at: now };
    shared.update(|state| {
        let mut updates = Vec::new();
        updates.extend(streamed.message.map(|key| ended(key, Some(text))));
        updates.extend(streamed.thought.map(|key| ended(key, None)));
        name_calls(state, &mut streamed.tools, &mut reply.message);
        updates.extend(streamed.tools.into_iter().map(|call| Update::Remove { key: call.id }));
        let served = streamed.served.unwrap_or_else(|| Served::by(state));
        count(state, &shared.prices, &served, &reply.usage);
        // Some servers report no tokens, and a cancelled reply may end before its counts.
        let reported = |tokens: u64| (tokens > 0).then_some(tokens);
        state.context_used = reported(reply.usage.prompt() + reply.usage.output);
        let mut patch = usage(state);
        patch.context_used = state.context_used;
        updates.push(Update::Usage(patch));
        if let Some(compacted) = state.compacted.take() {
            updates.push(put_notice(
                compacted.key,
                Notice::Compaction {
                    manual: compacted.manual,
                    tokens_before: compacted.tokens_before,
                    tokens_after: reported(reply.usage.prompt()),
                },
            ));
        }
        if !reply.message.content.is_empty() {
            state.conversation.push(reply.message.clone());
        }
        updates
    });
}

/// Gives each call of `message` the id its card has, taking the call out of `announced`, or a free one when nothing
/// announced it.
fn name_calls(state: &State, announced: &mut Vec<Announced>, message: &mut Message) {
    let mut named: HashSet<String> = HashSet::new();
    for block in &mut message.content {
        let Block::ToolUse { id, .. } = block else { continue };
        let own = match announced.iter().position(|call| call.given == *id) {
            Some(at) => announced.remove(at).id,
            None => {
                crate::conversation::free_id(&state.call_id(id), |id| named.contains(id) || state.call_id(id) != id)
            }
        };
        named.insert(own.clone());
        *id = own;
    }
}

/// Answers calls whose input the length limit cut off, so the model can try again with less.
fn cut_off(shared: &Shared, calls: &[Call]) -> Vec<Block> {
    calls
        .iter()
        .flat_map(|call| {
            fail_card(shared, &call.id, &ToolNote::CutOff);
            result(call, Outcome::failed(ToolNote::CutOff))
        })
        .collect()
}

/// What the model gets of a call: its result, then the pictures it returned.
fn result(call: &Call, outcome: Outcome) -> Vec<Block> {
    let total = outcome.content.chars().count();
    let mut content: String = outcome.content.chars().take(MAX_RESULT).collect();
    if total > MAX_RESULT {
        content.push_str("\n[… cut]");
    }
    let mut blocks = vec![Block::ToolResult {
        tool_use_id: call.id.clone(),
        name: call.name.clone(),
        content,
        is_error: outcome.is_error,
        note: outcome.note,
    }];
    blocks.extend(outcome.pictures.iter().map(|picture| Block::Image {
        media_type: picture.media_type().to_owned(),
        data: base64::engine::general_purpose::STANDARD.encode(picture.data()),
    }));
    blocks
}

fn fail_card(shared: &Shared, id: &str, note: &ToolNote) {
    shared.apply(vec![Update::Tool {
        key: id.to_string(),
        patch: ToolPatch {
            status: Some(ToolStatus::Failed),
            output: Some(ToolOutput::Text(shared.wording.tool(note))),
            ended: Some(SystemTime::now()),
            ..ToolPatch::default()
        },
    }]);
}

/// Read-only calls may overlap within a group; every other call is an ordering barrier.
fn run_tools(shared: &Shared, cancel: &Cancel, calls: &[Call]) -> Vec<Block> {
    let mut results = Vec::new();
    let mut at = 0;
    while at < calls.len() {
        let end = calls[at..]
            .iter()
            .take(4)
            .take_while(
                |Call {
                     name, input, invalid, ..
                 }| {
                    invalid.is_none()
                        && matches!(
                            name.as_str(),
                            "read_file" | "grep" | "glob" | "diagnostics" | "web_fetch"
                        )
                        // A call that cannot be read ends the group and is told on its own.
                        && tools::action(name, input, &shared.workspace).is_ok_and(|action| {
                            shared.lock().policy.verdict(&action, &shared.workspace.places()) == Verdict::Allow
                        })
                },
            )
            .count()
            + at;
        if end > at + 1 && !cancel.is_cancelled() {
            results.extend(read_group(shared, cancel, &calls[at..end]));
            at = end;
        } else {
            let this = &calls[at];
            let Call {
                id,
                name,
                input,
                invalid,
            } = this;
            let outcome = if cancel.is_cancelled() {
                rejected(shared, id, ToolNote::Cancelled)
            } else if let Some(raw) = invalid {
                let mut outcome = rejected(shared, id, ToolNote::InvalidJson);
                outcome.content = json!({"INVALID_JSON": raw}).to_string();
                outcome
            } else {
                call(shared, cancel, id, name, input)
            };
            results.extend(result(this, outcome));
            at += 1;
        }
    }
    results
}

fn rejected(shared: &Shared, id: &str, note: ToolNote) -> Outcome {
    fail_card(shared, id, &note);
    Outcome::failed(note)
}

/// Permissions are settled in order before workers start, so parallel reads never race approval status.
fn read_group(shared: &Shared, cancel: &Cancel, calls: &[Call]) -> Vec<Block> {
    let prepared: Vec<_> = calls
        .iter()
        .map(|Call { id, name, input, .. }| {
            if cancel.is_cancelled() {
                Err(ToolNote::Cancelled)
            } else {
                prepare(shared, id, name, input)
            }
        })
        .collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = calls
            .iter()
            .zip(prepared)
            .map(|(Call { id, name, input, .. }, prepared)| {
                scope.spawn(move || match prepared {
                    Err(note) => rejected(shared, id, note),
                    Ok(_) if cancel.is_cancelled() => rejected(shared, id, ToolNote::Cancelled),
                    Ok(approved) => execute(shared, cancel, id, name, input, &approved),
                })
            })
            .collect();
        workers
            .into_iter()
            .zip(calls)
            .flat_map(|(worker, call)| {
                let outcome = worker.join().unwrap_or_else(|_| {
                    rejected(shared, &call.id, ToolNote::NotStarted("tool worker panicked".into()))
                });
                result(call, outcome)
            })
            .collect()
    })
}

/// One call: its card, the policy's verdict, the user's answer where needed, and running it.
fn call(shared: &Shared, cancel: &Cancel, id: &str, name: &str, input: &Value) -> Outcome {
    match prepare(shared, id, name, input) {
        Err(note) => rejected(shared, id, note),
        Ok(_) if cancel.is_cancelled() => rejected(shared, id, ToolNote::Cancelled),
        Ok(approved) => execute(shared, cancel, id, name, input, &approved),
    }
}

/// What the policy judged of a call that may run, which it runs with.
struct Approved {
    /// The resolved path of a write, which it must write to.
    path: Option<PathBuf>,
    /// The rights beyond the sandbox the user saw and allowed, which a command gets and nothing else.
    grant: Option<Grant>,
}

/// The call's card and the policy's verdict; `Ok` with what was judged.
fn prepare(shared: &Shared, id: &str, name: &str, input: &Value) -> Result<Approved, ToolNote> {
    let (kind, title, view) = tools::card(name, input, &shared.workspace);
    shared.update(|state| {
        let mut updates = Vec::new();
        if state.thread.entry_by_key(id).is_none() {
            updates.push(Update::Put {
                lane: Lane::Main,
                key: Some(id.to_string()),
                at: SystemTime::now(),
                entry: EntryKind::ToolCall(ToolCall::new(id, name, kind)),
            });
        }
        updates.push(Update::Tool {
            key: id.to_string(),
            patch: ToolPatch {
                input: Some(input.clone()),
                title: Some(title.clone()),
                view: Some(view),
                ..ToolPatch::default()
            },
        });
        updates
    });
    let (action, path) = tools::checked(name, input, &shared.workspace)?;
    let grant = match &action {
        Action::Widened { widen, .. } => Some(widen.grant.clone()),
        _ => None,
    };
    let approved = Approved { path, grant };
    let places = shared.workspace.places();
    let verdict = shared.lock().policy.verdict(&action, &places);
    match verdict {
        Verdict::Allow => Ok(approved),
        Verdict::Deny(refusal) => Err(ToolNote::Refused(refusal)),
        verdict @ Verdict::Ask { .. } => ask(
            shared,
            &Asked {
                id,
                name,
                title: &title,
                input,
            },
            verdict,
        )
        .map(|()| approved),
    }
}

fn execute(shared: &Shared, cancel: &Cancel, id: &str, name: &str, input: &Value, approved: &Approved) -> Outcome {
    let sandbox = shared.change(|state| {
        let runs = Update::Tool {
            key: id.to_string(),
            patch: ToolPatch {
                status: Some(ToolStatus::InProgress),
                started: Some(SystemTime::now()),
                ..ToolPatch::default()
            },
        };
        (vec![runs], state.policy.sandbox)
    });
    let context = Context {
        workspace: &shared.workspace,
        sandbox,
        cancel,
        checked: approved.path.as_deref(),
        grant: approved.grant.as_ref(),
        reads: &shared.reads,
    };
    let outcome = tools::run(name, input, &context);
    let mut updates = vec![Update::Tool {
        key: id.to_string(),
        patch: ToolPatch {
            status: Some(if outcome.is_error {
                ToolStatus::Failed
            } else {
                ToolStatus::Completed
            }),
            output: outcome.output.clone().or_else(|| {
                outcome
                    .note
                    .as_ref()
                    .map(|note| ToolOutput::Text(shared.wording.tool(note)))
            }),
            ended: Some(SystemTime::now()),
            results: outcome.results,
            pictures: (!outcome.pictures.is_empty()).then(|| outcome.pictures.clone()),
            ..ToolPatch::default()
        },
    }];
    if let Some(todos) = &outcome.todos {
        updates.push(Update::Todos(todos.clone()));
    }
    shared.apply(updates);
    outcome
}

/// The call a permission request is about.
struct Asked<'a> {
    id: &'a str,
    name: &'a str,
    title: &'a str,
    input: &'a Value,
}

/// The answers a question offers: once, the stored rule for the project or the grant for the thread, and no.
fn offered(shared: &Shared, rule: Option<&Rule>, widen: Option<&Widen>) -> Vec<PermissionOption> {
    let mut options = vec![PermissionOption::AllowOnce];
    if let Some(rule) = rule {
        options.push(PermissionOption::AllowAlways {
            suggestion: 0,
            rule: shared.wording.rule(rule),
            scope: RuleScope::Project,
        });
    }
    if let Some(widen) = widen {
        options.push(PermissionOption::AllowAlways {
            suggestion: 0,
            rule: shared.wording.grant(&widen.grant),
            scope: RuleScope::Session,
        });
    }
    options.push(PermissionOption::Deny);
    options
}

/// Asks the user about a call and waits for the answer; `Err` with why it may not run.
fn ask(shared: &Shared, call: &Asked<'_>, verdict: Verdict) -> Result<(), ToolNote> {
    let Verdict::Ask {
        rule,
        reason,
        blocked_path,
        risky,
        widen,
    } = verdict
    else {
        return Ok(());
    };
    // The keys of a resumed thread are numbered anew, and an answer to a request of before must find none.
    let asked = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let prefix = format!("p{:x}-", asked.as_nanos());
    // A widening that asks for a reason of its own as well is allowed once at most.
    let grantable = reason.is_none();
    let options = offered(shared, rule.as_ref(), widen.as_ref().filter(|_| grantable));
    let reason = match (reason, &widen) {
        (Some(reason), Some(widen)) => Some(format!(
            "{}\n{}",
            shared.wording.reason(&reason),
            shared.wording.widening(widen)
        )),
        (None, Some(widen)) => Some(shared.wording.widening(widen)),
        (reason, None) => reason.map(|r| shared.wording.reason(&r)),
    };
    let unsaved = shared.lock().take_step_unsaved();
    if unsaved {
        shared.save();
    }
    let (sender, receiver) = channel();
    let waiting = Waiting {
        sender,
        options: options.clone(),
        rule,
        widen: widen.filter(|_| grantable),
    };
    shared.request(&prefix, waiting, |request_id| PermissionRequest {
        request_id,
        tool_call: Some(call.id.to_string()),
        tool_name: call.name.to_string(),
        title: None,
        description: Some(call.title.to_string()).filter(|t| t != call.name),
        reason,
        blocked_path,
        input: call.input.clone(),
        options,
        default_to_no: risky,
        state: RequestState::Pending,
        answered_by: None,
    });
    // Stopping the turn drops the sender.
    receiver.recv().unwrap_or(Err(ToolNote::Withdrawn))
}
