//! The functions the model calls, carried out by the app itself (E245): reads go to the Macs' records, everything
//! that acts on a Mac becomes a `Command` as a tap would (E241). Answers by voice need the user's explicit yes (R103).

use dispatch2::DispatchQueue;
use ide_cloud::Cloud;
use ide_companion::{Action, Source, Status};
use objc2::MainThreadMarker;
use serde_json::{Value, json};

use super::realtime::Call;
use crate::app::with_cloud;
use crate::configure::{Wanted, configured};
use crate::digest::{Page, digest, short, speakable};
use crate::{link, remote};

/// What a call gives back: the result for the model and the id of a command it wrote, which the Mac should take.
pub(crate) struct Outcome {
    pub(crate) result: Value,
    pub(crate) command: Option<String>,
    /// Whether the Mac already carried the call out, so a tone confirms it instead of an answer.
    pub(crate) carried: bool,
    /// Whether nothing is said or played about it.
    pub(crate) quiet: bool,
}

impl Outcome {
    pub(super) fn result(result: Value) -> Outcome {
        Outcome {
            result,
            command: None,
            carried: false,
            quiet: false,
        }
    }

    pub(super) fn refused(why: &str) -> Outcome {
        Outcome::result(json!({ "error": why }))
    }
}

fn function(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "name": name,
        "description": description,
        "parameters": {"type": "object", "properties": properties, "required": required, "additionalProperties": false},
    })
}

/// The functions as the session declares them.
pub(crate) fn schema() -> Value {
    let session = json!({
        "type": "string",
        "description": "The session id from list_workspaces.",
    });
    let mut all = vec![
        function(
            "stay_silent",
            "Says nothing and keeps listening, when the last audio was not meant for you: noise, music, a navigation \
             voice or people talking to each other.",
            json!({}),
            &[],
        ),
        function(
            "list_workspaces",
            "Lists the user's Macs, their workspaces and the sessions in each (terminals, agent threads, orders) \
             with their status.",
            json!({}),
            &[],
        ),
        function(
            "read_thread",
            "Reads an agent thread as a conversation: the user's prompts and the agent's answers, newest last, the \
             newest answer nearly whole and older ones shortened, how many tool steps ran since the last prompt and \
             which one is current, and the requests that wait for the user with their choices. Read further back \
             with `earlier` only when the question needs it, and one message whole with `message`.",
            json!({
                "session": session,
                "earlier": {
                    "type": "integer",
                    "description": "Skips this many of the newest messages, to page back; `earlier_messages` of the \
                                    last read says how many there are.",
                },
                "message": {
                    "type": "integer",
                    "description": "The index of one message to read whole instead of a page.",
                },
            }),
            &["session"],
        ),
        function(
            "send_prompt",
            "Sends a message to an agent thread as the user's prompt, also while it works: \
             Claude and Codex read it at their next step, other agents after their turn.",
            json!({
                "session": session,
                "text": {"type": "string", "description": "The message, in the user's words."},
            }),
            &["session", "text"],
        ),
        function(
            "answer_request",
            "Answers a waiting request of an agent thread. Only after reading the choice out verbatim and hearing \
             an explicit yes; otherwise it refuses.",
            json!({
                "session": session,
                "entry": {"type": "integer", "description": "The request's entry from read_thread."},
                "choice": {"type": "string", "description": "The id of the choice from read_thread."},
                "confirmed": {
                    "type": "boolean",
                    "description": "True only when the user said yes to exactly this choice just now.",
                },
            }),
            &["session", "entry", "choice", "confirmed"],
        ),
        function(
            "stop",
            "Stops the turn an agent thread is running.",
            json!({ "session": session }),
            &["session"],
        ),
        function(
            "configure_session",
            "Chooses the model, the reasoning effort or the permission mode an agent thread runs with. Called with \
             none of them, it lists those the thread offers and the ones it runs with. A mode only after naming it \
             and the thread and hearing an explicit yes; otherwise it refuses.",
            json!({
                "session": session,
                "model": {"type": "string", "description": "The id or label of an offered model."},
                "effort": {"type": "string", "description": "The id or label of an offered effort."},
                "mode": {"type": "string", "description": "The id or label of an offered, enabled permission mode."},
            }),
            &["session"],
        ),
        function(
            "new_thread",
            "Opens a new agent thread in a workspace, optionally with a first prompt.",
            json!({
                "workspace": {"type": "string", "description": "The workspace id from list_workspaces."},
                "agent": {
                    "type": "string",
                    "description": "An agent id from the workspace's agents in list_workspaces; claude when the user names none.",
                },
                "prompt": {"type": "string", "description": "The first message, if the user gave one."},
            }),
            &["workspace"],
        ),
    ];
    all.extend(super::work::schema(function));
    Value::Array(all)
}

/// Carries out `call`; `done` runs on some thread.
pub(crate) fn run(mtm: MainThreadMarker, call: &Call, done: impl FnOnce(Outcome) + Send + 'static) {
    if call.name == "stay_silent" {
        return done(Outcome {
            quiet: true,
            ..Outcome::result(json!({}))
        });
    }
    let Err(done) = super::work::run(mtm, call, done) else {
        return;
    };
    let args = &call.arguments;
    let text = |key: &str| args[key].as_str().map(str::to_string).filter(|s| !s.trim().is_empty());
    let session = text("session");
    let mut done = Some(done);
    with_cloud(mtm, |cloud| {
        let Some(finish) = done.take() else { return };
        match (call.name.as_str(), session) {
            ("list_workspaces", _) => link::snapshots(cloud, move |s| finish(Outcome::result(listing(s)))),
            ("read_thread", Some(session)) => {
                let page = Page {
                    earlier: args["earlier"]
                        .as_u64()
                        .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX)),
                    message: args["message"].as_u64().and_then(|n| usize::try_from(n).ok()),
                };
                link::thread(cloud, &session, move |view| finish(Outcome::result(digest(view, page))));
            }
            ("send_prompt", Some(session)) => match text("text") {
                Some(text) => command(
                    cloud,
                    Action::Prompt {
                        session,
                        text,
                        images: Vec::new(),
                    },
                    finish,
                ),
                None => finish(Outcome::refused("no text")),
            },
            ("answer_request", Some(session)) => answer(cloud, session, args, finish),
            ("stop", Some(session)) => command(cloud, Action::Stop { session }, finish),
            ("configure_session", Some(session)) => {
                let wanted = Wanted {
                    model: text("model"),
                    effort: text("effort"),
                    mode: text("mode"),
                };
                configure(cloud, session, wanted, finish);
            }
            ("new_thread", _) => match text("workspace") {
                Some(workspace) => {
                    let agent = text("agent").unwrap_or_else(|| "claude".into());
                    let prompt = text("prompt");
                    let built = link::command(Action::NewThread {
                        workspace,
                        agent,
                        prompt,
                        images: Vec::new(),
                    });
                    crate::diag::note(&built.id, "new-thread");
                    dispatch(cloud, built, finish);
                }
                None => finish(Outcome::refused("no workspace")),
            },
            (_, None) => finish(Outcome::refused("no session; call list_workspaces and name one")),
            _ => finish(Outcome::refused("unknown function")),
        }
    });
    if let Some(done) = done {
        done(Outcome::refused("iCloud is not available"));
    }
}

pub(super) fn command(cloud: &Cloud, action: Action, finish: impl FnOnce(Outcome) + Send + 'static) {
    dispatch(cloud, link::command(action), finish);
}

/// [`command`] of a command already built, whose id the outcome carries.
fn dispatch(cloud: &Cloud, built: ide_companion::Command, finish: impl FnOnce(Outcome) + Send + 'static) {
    let here = MainThreadMarker::new().map(crate::app::sender).unwrap_or_default();
    link::dispatch(cloud, here, built, Vec::new(), move |sent| {
        finish(match sent {
            Ok(id) => Outcome {
                result: json!({"sent": true, "note": "The Mac carries it out within seconds when it is awake."}),
                command: Some(id),
                carried: false,
                quiet: false,
            },
            Err(why) => Outcome::refused(&format!("not sent: {why}")),
        });
    });
}

/// Answers a request after checking, against the thread as it is now, that it still waits and that the user
/// confirmed a permission explicitly with a yes (R103).
fn answer(cloud: &Cloud, session: String, args: &Value, finish: impl FnOnce(Outcome) + Send + 'static) {
    if args["confirmed"].as_bool() != Some(true) {
        finish(Outcome::refused(
            "not confirmed: read the choice out verbatim, ask for an explicit yes, then call again with confirmed true",
        ));
        return;
    }
    let (Some(entry), Some(wanted)) = (args["entry"].as_u64(), args["choice"].as_str().map(str::to_string)) else {
        finish(Outcome::refused("entry and choice are needed"));
        return;
    };
    link::thread(cloud, &session.clone(), move |view| {
        let request = view.and_then(|v| v.requests.into_iter().find(|r| r.entry == entry));
        let Some(request) = request else {
            finish(Outcome::refused("this request no longer waits"));
            return;
        };
        let choice = request
            .choices
            .iter()
            .find(|c| c.id == wanted || c.label.eq_ignore_ascii_case(&wanted));
        match choice {
            Some(choice) if speakable(choice) => {
                let action = Action::Answer {
                    session,
                    entry,
                    token: request.token.clone(),
                    choice: choice.id.clone(),
                    text: None,
                    answers: Vec::new(),
                };
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    deliver(mtm, action, finish);
                });
            }
            Some(_) => finish(Outcome::refused(
                "allowing always is not possible by voice; the user does it on the screen",
            )),
            None => finish(Outcome::refused("no such choice")),
        }
    });
}

/// Sends answer `action` and waits for the Mac's receipt as a card's answer does (E283).
fn deliver(mtm: MainThreadMarker, action: Action, finish: impl FnOnce(Outcome) + Send + 'static) {
    let mut cloud = false;
    with_cloud(mtm, |_| cloud = true);
    if !cloud {
        return finish(Outcome::refused("iCloud is not available"));
    }
    remote::act(mtm, action, false, move |_, receipt| finish(receipted(receipt)));
}

/// What the model hears of the receipt of an answer: that it reached the agent, or the Mac's refusal.
fn receipted(receipt: Result<(), String>) -> Outcome {
    match receipt {
        Ok(()) => Outcome {
            carried: true,
            ..Outcome::result(json!({"answered": true, "note": "The answer reached the agent."}))
        },
        Err(why) => Outcome::result(json!({
            "error": why,
            "note": "The answer did not reach the agent and the request still waits; tell the user why.",
        })),
    }
}

/// Has thread `session` run with what `wanted` names, once the thread offers it.
fn configure(cloud: &Cloud, session: String, wanted: Wanted, finish: impl FnOnce(Outcome) + Send + 'static) {
    link::thread(cloud, &session.clone(), move |view| {
        let Some(view) = view else {
            finish(Outcome::refused("no such thread, or iCloud could not be read"));
            return;
        };
        let actions = match configured(&view, session, &wanted) {
            Ok(actions) => actions,
            Err(offered) => return finish(Outcome::result(offered)),
        };
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            with_cloud(mtm, |cloud| send_all(cloud, actions, finish));
        });
    });
}

/// Sends `actions` one after another, stopping at the first that fails; the outcome is the last one's.
fn send_all(cloud: &Cloud, mut actions: Vec<Action>, finish: impl FnOnce(Outcome) + Send + 'static) {
    if actions.len() <= 1 {
        return match actions.pop() {
            Some(action) => command(cloud, action, finish),
            None => finish(Outcome::refused("nothing to change")),
        };
    }
    let first = actions.remove(0);
    let next = cloud.clone();
    command(cloud, first, move |outcome| {
        if outcome.command.is_none() {
            return finish(outcome);
        }
        send_all(&next, actions, finish);
    });
}

fn listing(found: Option<ide_companion::Snapshots>) -> Value {
    let Some(found) = found else {
        return json!({"error": "iCloud could not be read"});
    };
    let macs: Vec<Value> = found
        .groups()
        .into_iter()
        .map(|(mac, workspaces)| {
            let workspaces: Vec<Value> = workspaces
                .iter()
                .map(|w| {
                    let sessions: Vec<Value> = found
                        .sessions(&w.id)
                        .iter()
                        .map(|s| {
                            let mut session = json!({
                                "id": s.id,
                                "kind": format!("{:?}", s.kind),
                                "title": s.title,
                                "status": format!("{:?}", s.status),
                            });
                            if matches!(s.status, Status::Waiting | Status::Failed) && !s.detail.is_empty() {
                                session["detail"] = json!(short(&s.detail, 120));
                            }
                            if let Some(agent) = &s.agent {
                                session["agent"] = json!(agent);
                            }
                            session
                        })
                        .collect();
                    let agents: Vec<Value> = w.agents.iter().map(|a| json!({"id": a.id, "name": a.name})).collect();
                    json!({"id": w.id, "name": w.name, "agents": agents, "sessions": sessions})
                })
                .collect();
            json!({"mac": mac, "workspaces": workspaces})
        })
        .collect();
    json!({ "macs": macs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_that_the_agent_took_the_answer_is_confirmed_by_a_tone() {
        let outcome = receipted(Ok(()));
        assert!(outcome.carried);
        assert!(outcome.command.is_none());
        assert_eq!(outcome.result["answered"], true);
        assert!(outcome.result.get("error").is_none());
    }

    #[test]
    fn a_refusal_or_timeout_hands_the_macs_reason_to_the_model() {
        let outcome = receipted(Err("Die Anfrage wartet nicht mehr.".into()));
        assert!(!outcome.carried);
        assert!(outcome.command.is_none());
        assert_eq!(outcome.result["error"], "Die Anfrage wartet nicht mehr.");
        assert!(
            outcome.result["note"]
                .as_str()
                .is_some_and(|n| n.contains("still waits"))
        );
    }
}
