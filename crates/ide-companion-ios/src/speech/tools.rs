//! The functions the model calls (E245): what each needs, what the app has to do for it and what the model hears of
//! it. Everything that acts on a Mac becomes the [`Action`] a tap would (E241). Answers by voice need the user's
//! explicit yes (R103).

use ide_companion::deliver::Failure;
use ide_companion::spoken::takes_answer;
use ide_companion::{ANSWERS_CHOICE, Action, Source, Status, ThreadView};
use serde_json::{Value, json};

use super::orders::{self, OrderAnswer};
use super::reading::Reading;
use super::realtime::Call;
use crate::configure::{Wanted, configured};
use crate::digest::{Page, options, short};

/// What the model hears while the app has no way to iCloud.
pub(crate) const NO_ICLOUD: &str = "iCloud is not available";

/// What the model hears of a step that only a hand on the screen may take.
pub(crate) const ON_SCREEN: &str = "not possible by voice; the user does it on the screen";

/// What a call gives back: the result for the model and the id of a command it wrote, which the Mac should take.
#[derive(Debug)]
pub(crate) struct Outcome {
    pub(crate) result: Value,
    pub(crate) command: Option<String>,
    /// Whether the Mac already carried the call out, so a tone confirms it instead of an answer.
    pub(crate) carried: bool,
    /// Whether nothing is said or played about it.
    pub(crate) quiet: bool,
    /// What a conversation with the hub gets besides, of which the model hears nothing.
    pub(crate) brought: Option<Box<Brought>>,
}

impl Outcome {
    pub(crate) fn result(result: Value) -> Outcome {
        Outcome {
            result,
            command: None,
            carried: false,
            quiet: false,
            brought: None,
        }
    }

    /// The app reads `reading` aloud, and the model says nothing.
    pub(crate) fn reads(reading: Reading) -> Outcome {
        Outcome {
            quiet: true,
            brought: Some(Box::new(Brought::Text(reading))),
            ..Outcome::result(json!({"note": "The app reads it aloud now; say nothing."}))
        }
    }

    pub(crate) fn refused(why: &str) -> Outcome {
        Outcome::result(json!({ "error": why }))
    }
}

/// What a function of the hub brought.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Brought {
    /// The app reads it aloud next.
    Text(Reading),
    /// The hub answers this entry later.
    Owed(u64),
}

/// What the app has to do for a call.
#[derive(Debug)]
pub(crate) enum Task {
    /// Nothing more: this is the outcome.
    Done(Outcome),
    /// Read the Macs' snapshots for [`listing`].
    List,
    /// Read the Macs' snapshots for [`orders::overview`].
    Overview,
    Read {
        session: String,
        page: Page,
    },
    Act(Action),
    /// Read the request's thread, then send what [`RequestAnswer::action`] makes of it and wait for the receipt.
    Answer(RequestAnswer),
    /// Read thread `session`, then send what [`configure`] makes of it.
    Configure {
        session: String,
        wanted: Wanted,
    },
    ReadOrder {
        session: String,
    },
    /// Have the Mac tell of the order, then send what [`OrderAnswer::action`] makes of it.
    AnswerOrder(OrderAnswer),
    ReadCi {
        workspace: String,
    },
}

impl Task {
    pub(super) fn refused(why: &str) -> Task {
        Task::Done(Outcome::refused(why))
    }
}

/// The text `args` hold under `key`, unless it is blank.
pub(super) fn text(args: &Value, key: &str) -> Option<String> {
    args[key].as_str().filter(|s| !s.trim().is_empty()).map(str::to_owned)
}

pub(crate) fn plan(call: &Call) -> Task {
    if call.name == "stay_silent" {
        return Task::Done(Outcome {
            quiet: true,
            ..Outcome::result(json!({}))
        });
    }
    let args = &call.arguments;
    if let Some(task) = orders::plan(&call.name, args) {
        return task;
    }
    let text = |key: &str| text(args, key);
    match (call.name.as_str(), text("session")) {
        ("list_workspaces", _) => Task::List,
        ("read_thread", Some(session)) => Task::Read {
            session,
            page: Page {
                earlier: args["earlier"]
                    .as_u64()
                    .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX)),
                message: args["message"].as_u64().and_then(|n| usize::try_from(n).ok()),
            },
        },
        ("send_prompt", Some(session)) => match text("text") {
            Some(text) => Task::Act(Action::Prompt {
                session,
                text,
                images: Vec::new(),
            }),
            None => Task::refused("no text"),
        },
        ("answer_request", Some(session)) => RequestAnswer::asked(session, args),
        ("stop", Some(session)) => Task::Act(Action::Stop { session }),
        ("configure_session", Some(_)) if text("mode").is_some() => Task::refused(ON_SCREEN),
        ("configure_session", Some(session)) => Task::Configure {
            session,
            wanted: Wanted {
                model: text("model"),
                effort: text("effort"),
            },
        },
        ("new_thread", _) => match text("workspace") {
            Some(workspace) => Task::Act(Action::NewThread {
                workspace,
                agent: text("agent").unwrap_or_else(|| "claude".into()),
                prompt: text("prompt"),
                images: Vec::new(),
            }),
            None => Task::refused("no workspace"),
        },
        (_, None) => Task::refused("no session; call list_workspaces and name one"),
        _ => Task::refused("unknown function"),
    }
}

/// An answer to a request of a thread, which the user confirmed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RequestAnswer {
    pub(crate) session: String,
    entry: u64,
    /// The id or the label of the choice.
    choice: String,
}

impl RequestAnswer {
    fn asked(session: String, args: &Value) -> Task {
        if args["confirmed"].as_bool() != Some(true) {
            return Task::refused(
                "not confirmed: read the choice out verbatim, ask for an explicit yes, then call again with confirmed \
                 true",
            );
        }
        match (args["entry"].as_u64(), args["choice"].as_str().map(str::to_owned)) {
            (Some(entry), Some(choice)) => Task::Answer(RequestAnswer { session, entry, choice }),
            _ => Task::refused("entry and choice are needed"),
        }
    }

    /// The answer as an action, once the thread as it is now, `view`, shows that the request still waits and offers
    /// the choice by voice; otherwise the refusal.
    pub(crate) fn action(self, view: Option<ThreadView>) -> Result<Action, Outcome> {
        let request = view.and_then(|view| view.requests.into_iter().find(|request| request.entry == self.entry));
        let request = request.ok_or_else(|| Outcome::refused("this request no longer waits"))?;
        let same = |label: &str| label.eq_ignore_ascii_case(&self.choice);
        let offered = request
            .choices
            .iter()
            .find(|choice| choice.id == self.choice || same(&choice.label));
        let option = options(&request).find(|label| same(label)).map(str::to_owned);
        let (choice, answers) = match (offered, option) {
            (Some(choice), _) => (choice.id.clone(), Vec::new()),
            (None, Some(label)) => (ANSWERS_CHOICE.to_owned(), vec![label]),
            (None, None) => return Err(Outcome::refused("no such choice")),
        };
        if !takes_answer(&request, &choice, &answers) {
            return Err(Outcome::refused(ON_SCREEN));
        }
        Ok(Action::Answer {
            session: self.session,
            entry: self.entry,
            token: request.token.clone(),
            choice,
            text: None,
            answers,
        })
    }
}

/// The action that has thread `session` run with what is `wanted`, once the thread as it is now, `view`, offers it;
/// otherwise what it offers.
pub(crate) fn configure(view: Option<ThreadView>, session: String, wanted: &Wanted) -> Result<Action, Outcome> {
    let view = view.ok_or_else(|| Outcome::refused("no such thread, or iCloud could not be read"))?;
    configured(&view, session, wanted).map_err(Outcome::result)
}

/// What the model hears of a command that was sent under an id, or was not because of its error.
pub(crate) fn sent(sent: Result<String, impl std::fmt::Display>) -> Outcome {
    match sent {
        Ok(id) => Outcome {
            command: Some(id),
            ..Outcome::result(json!({"sent": true, "note": "The Mac carries it out within seconds when it is awake."}))
        },
        Err(why) => Outcome::refused(&format!("not sent: {why}")),
    }
}

/// What the model hears of the receipt of an answer: that it reached the agent, or the Mac's refusal.
pub(crate) fn receipted(receipt: Result<(), Failure>) -> Outcome {
    match receipt {
        Ok(()) => Outcome {
            carried: true,
            ..Outcome::result(json!({"answered": true, "note": "The answer reached the agent."}))
        },
        Err(why) => Outcome::result(json!({
            "error": why.reason(),
            "note": "The answer did not reach the agent and the request still waits; tell the user why.",
        })),
    }
}

/// What `list_workspaces` tells of `found`, the active Macs.
pub(crate) fn listing(found: Option<ide_companion::Snapshots>) -> Value {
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

pub(super) fn function(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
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
             Claude, Codex and OpenCode read it at their next step, other agents after their turn.",
            json!({
                "session": session,
                "text": {"type": "string", "description": "The message, complete and precise in the user's meaning."},
            }),
            &["session", "text"],
        ),
        function(
            "answer_request",
            "Answers a waiting request of an agent thread with one of the choices read_thread names: an option of a \
             question, a refusal, or leave given once to read a file. Everything else the user allows on the screen. \
             Only after reading the choice out verbatim and hearing an explicit yes; otherwise it refuses.",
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
            "Chooses the model or the reasoning effort an agent thread runs with. Called with neither, it lists those \
             the thread offers and what it runs with. The permission mode is only read; the user changes it on the \
             screen.",
            json!({
                "session": session,
                "model": {"type": "string", "description": "The id or label of an offered model."},
                "effort": {"type": "string", "description": "The id or label of an offered effort."},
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
    all.extend(super::orders::schema(function));
    Value::Array(all)
}

#[cfg(test)]
mod tests {
    use ide_companion::{Asked, Choice, Offered, Request, RequestKind, Snapshots};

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
        let outcome = receipted(Err(Failure::Refused("Die Anfrage wartet nicht mehr.".into())));
        assert!(!outcome.carried);
        assert!(outcome.command.is_none());
        assert_eq!(outcome.result["error"], "Die Anfrage wartet nicht mehr.");
        assert!(
            outcome.result["note"]
                .as_str()
                .is_some_and(|n| n.contains("still waits"))
        );
    }

    fn call(name: &str, arguments: Value) -> Call {
        Call {
            id: "call-1".into(),
            name: name.into(),
            arguments,
        }
    }

    /// The error the model gets for `call` without the app doing anything.
    fn refusal(name: &str, arguments: Value) -> String {
        match plan(&call(name, arguments)) {
            Task::Done(outcome) => outcome.result["error"].as_str().unwrap_or_default().to_owned(),
            task => panic!("{task:?}"),
        }
    }

    fn view() -> ThreadView {
        let choice = |id: &str, label: &str| Choice {
            id: id.into(),
            label: label.into(),
            allows: true,
            always: false,
        };
        ThreadView {
            requests: vec![Request {
                entry: 4,
                token: "77".into(),
                choices: vec![
                    choice("p0", "Erlauben"),
                    Choice {
                        always: true,
                        ..choice("p1", "Immer erlauben")
                    },
                ],
                kind: RequestKind::Permission,
                title: String::new(),
                detail: String::new(),
                takes_text: false,
                declinable: false,
                questions: Vec::new(),
                reads: true,
            }],
            ..ThreadView::default()
        }
    }

    fn answer(entry: u64, choice: &str) -> RequestAnswer {
        RequestAnswer {
            session: "m-1".into(),
            entry,
            choice: choice.into(),
        }
    }

    #[test]
    fn every_declared_function_is_known_and_asks_for_what_it_lacks() {
        for function in schema().as_array().unwrap() {
            let name = function["name"].as_str().unwrap();
            let task = plan(&call(name, json!({})));
            let refused = matches!(&task, Task::Done(outcome) if outcome.result["error"].is_string());
            let needs = !function["parameters"]["required"].as_array().unwrap().is_empty();
            assert_eq!(refused, needs, "{name}: {task:?}");
            assert!(
                !matches!(&task, Task::Done(outcome) if outcome.result["error"] == "unknown function"),
                "{name}"
            );
        }
        assert_eq!(refusal("format_disk", json!({"session": "m-1"})), "unknown function");
    }

    #[test]
    fn silence_is_neither_said_nor_played() {
        let Task::Done(outcome) = plan(&call("stay_silent", json!({}))) else {
            panic!("done");
        };
        assert!(outcome.quiet && !outcome.carried && outcome.command.is_none());
    }

    #[test]
    fn what_acts_becomes_the_action_of_a_tap() {
        let action = |name: &str, arguments: Value| match plan(&call(name, arguments)) {
            Task::Act(action) => action,
            task => panic!("{task:?}"),
        };
        assert_eq!(
            action("send_prompt", json!({"session": "m-1", "text": "go on"})),
            Action::Prompt {
                session: "m-1".into(),
                text: "go on".into(),
                images: Vec::new(),
            }
        );
        assert_eq!(
            action("new_thread", json!({"workspace": "m-w", "prompt": "  "})),
            Action::NewThread {
                workspace: "m-w".into(),
                agent: "claude".into(),
                prompt: None,
                images: Vec::new(),
            }
        );
        assert_eq!(
            refusal("send_prompt", json!({"session": "m-1", "text": " "})),
            "no text"
        );
        assert!(refusal("stop", json!({"session": ""})).starts_with("no session"));
    }

    #[test]
    fn a_page_of_a_thread_keeps_to_whole_numbers() {
        let page = |arguments: Value| match plan(&call("read_thread", arguments)) {
            Task::Read { page, .. } => (page.earlier, page.message),
            task => panic!("{task:?}"),
        };
        assert_eq!(page(json!({"session": "m-1"})), (0, None));
        assert_eq!(
            page(json!({"session": "m-1", "earlier": 6, "message": 2})),
            (6, Some(2))
        );
        assert_eq!(
            page(json!({"session": "m-1", "earlier": -3, "message": "2"})),
            (0, None)
        );
    }

    #[test]
    fn an_answer_goes_out_only_confirmed_and_for_a_request_that_still_waits() {
        let arguments =
            |confirmed: Value| json!({"session": "m-1", "entry": 4, "choice": "p0", "confirmed": confirmed});
        assert!(refusal("answer_request", arguments(json!(false))).starts_with("not confirmed"));
        assert!(refusal("answer_request", arguments(json!("true"))).starts_with("not confirmed"));
        let Task::Answer(asked) = plan(&call("answer_request", arguments(json!(true)))) else {
            panic!("an answer");
        };
        assert_eq!(asked, answer(4, "p0"));
        let refused = |answer: RequestAnswer, view| answer.action(view).unwrap_err().result["error"].clone();
        assert_eq!(refused(answer(4, "p0"), None), "this request no longer waits");
        assert_eq!(refused(answer(5, "p0"), Some(view())), "this request no longer waits");
        assert_eq!(refused(answer(4, "p7"), Some(view())), "no such choice");
        assert_eq!(refused(answer(4, "p1"), Some(view())), ON_SCREEN, "for good");
        let mut writes = view();
        writes.requests[0].reads = false;
        assert_eq!(
            refused(answer(4, "p0"), Some(writes)),
            ON_SCREEN,
            "it would change something"
        );
    }

    #[test]
    fn a_question_is_answered_with_an_option_by_its_words() {
        let mut asks = view();
        let offered = |label: &str| Offered {
            label: label.into(),
            description: None,
        };
        asks.requests[0].kind = RequestKind::Question;
        asks.requests[0].choices.clear();
        asks.requests[0].questions = vec![Asked {
            question: "Which database?".into(),
            header: None,
            options: vec![offered("Postgres"), offered("SQLite")],
            multi: false,
        }];
        let Ok(Action::Answer { choice, answers, .. }) = answer(4, "postgres").action(Some(asks.clone())) else {
            panic!("an answer");
        };
        assert_eq!(
            (choice.as_str(), answers),
            (ANSWERS_CHOICE, vec!["Postgres".to_owned()])
        );
        let free = answer(4, "Oracle").action(Some(asks)).unwrap_err();
        assert_eq!(free.result["error"], "no such choice");
    }

    #[test]
    fn a_permission_mode_is_not_switched_by_voice() {
        for mode in ["plan", "bypassPermissions"] {
            assert_eq!(
                refusal("configure_session", json!({"session": "m-1", "mode": mode})),
                ON_SCREEN
            );
        }
    }

    #[test]
    fn an_answer_names_the_choice_by_id_or_label_and_carries_the_requests_token() {
        for choice in ["p0", "erlauben"] {
            let Ok(Action::Answer {
                token, choice, entry, ..
            }) = answer(4, choice).action(Some(view()))
            else {
                panic!("an answer");
            };
            assert_eq!((token.as_str(), choice.as_str(), entry), ("77", "p0", 4));
        }
    }

    #[test]
    fn a_thread_that_cannot_be_read_is_not_configured() {
        let refused = configure(None, "m-1".into(), &Wanted::default()).unwrap_err();
        assert!(refused.result["error"].as_str().unwrap().starts_with("no such thread"));
        let offered = configure(Some(view()), "m-1".into(), &Wanted::default()).unwrap_err();
        assert!(offered.command.is_none());
    }

    #[test]
    fn only_a_command_that_left_is_watched() {
        assert_eq!(sent(Ok::<_, String>("c1".into())).command.as_deref(), Some("c1"));
        let failed = sent(Err("offline"));
        assert!(failed.command.is_none());
        assert_eq!(failed.result["error"], "not sent: offline");
    }

    #[test]
    fn the_listing_says_why_it_is_empty() {
        assert!(listing(None)["error"].is_string());
        assert_eq!(listing(Some(Snapshots::default())), json!({"macs": []}));
    }
}
