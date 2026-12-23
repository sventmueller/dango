//! What the server asks the user: commands, file changes and permissions to approve, questions, and the input an
//! MCP server wants. Each becomes an entry of the thread and an `Ask` that knows how the answer goes on the wire.

use std::time::SystemTime;

use ide_agent_core::json::read;
use ide_agent_core::unreadable::{self, Unreadable};
use ide_thread::{
    Decision, EntryKind, PermissionOption, PermissionRequest, Question, QuestionItem, QuestionOption, RequestState,
    Status, ToolPatch, ToolStatus, Update,
};
use serde_json::{Value, json};

use crate::mapping::{Mapper, nested, prefix, put};
use crate::protocol::{ItemDelta, method, text};
use params::{Approval, Elicitation, UserInput};

pub(crate) mod form;
mod params;

/// One answer the user can pick, in the order the entry offers them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Pick {
    /// `accept`.
    Accept,
    /// `acceptForSession`.
    AcceptForSession,
    /// `acceptWithExecpolicyAmendment` with the rule the server proposed.
    Amend(Vec<String>),
    /// `decline`: refused, the turn goes on.
    Decline,
    /// The requested permissions, for the turn or the session.
    Grant {
        /// Whether for the rest of the session.
        session: bool,
    },
}

impl Pick {
    fn option(&self, n: usize, rule: &str) -> PermissionOption {
        match self {
            Pick::Accept | Pick::Grant { session: false } => PermissionOption::AllowOnce,
            Pick::AcceptForSession | Pick::Grant { session: true } => PermissionOption::AllowAlways {
                suggestion: n,
                rule: rule.to_string(),
                scope: ide_thread::RuleScope::Session,
            },
            Pick::Amend(words) => PermissionOption::AllowAlways {
                suggestion: n,
                rule: words.join(" "),
                scope: ide_thread::RuleScope::User,
            },
            Pick::Decline => PermissionOption::Deny,
        }
    }

    /// What the thread records for this answer.
    pub(crate) fn decision(&self) -> Decision {
        match self {
            Pick::Accept | Pick::Grant { session: false } => Decision::Allowed {
                always: false,
                edited: false,
            },
            Pick::AcceptForSession | Pick::Amend(_) | Pick::Grant { session: true } => Decision::Allowed {
                always: true,
                edited: false,
            },
            Pick::Decline => Decision::Denied { message: None },
        }
    }
}

/// What a request is about, which decides the shape of its answer.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum AskKind {
    /// `item/commandExecution/requestApproval`.
    Command,
    /// `item/fileChange/requestApproval`.
    FileChange,
    /// `item/permissions/requestApproval`, with the permissions asked for.
    Permissions(Value),
    /// `item/tool/requestUserInput`, with the ids of its questions by their text.
    Questions(Vec<(String, String)>),
    /// `mcpServer/elicitation/request` for a link or a form that needs nothing filled in, with the content
    /// accepting sends.
    Elicitation(Value),
    /// `mcpServer/elicitation/request` for a form with fields to fill in, asked as questions.
    Form(Vec<form::Field>),
}

/// A request waiting for the user.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Offer {
    pub(crate) kind: AskKind,
    pub(crate) picks: Vec<Pick>,
    /// The thread entry of the request.
    pub(crate) key: String,
    /// The tool card it is about.
    pub(crate) item: Option<String>,
}

/// The answer to send for `pick`, or with `None` for a request the user dismissed or the turn ended.
pub(crate) fn response(kind: &AskKind, pick: Option<&Pick>) -> Value {
    match (kind, pick) {
        (AskKind::Command | AskKind::FileChange, Some(Pick::Amend(words))) => {
            json!({"decision": {"acceptWithExecpolicyAmendment": {"execpolicy_amendment": words}}})
        }
        (AskKind::Command | AskKind::FileChange, Some(pick)) => json!({"decision": match pick {
            Pick::AcceptForSession | Pick::Grant { session: true } => "acceptForSession",
            Pick::Decline => "decline",
            _ => "accept",
        }}),
        (AskKind::Command | AskKind::FileChange, None) => json!({"decision": "cancel"}),
        (AskKind::Permissions(asked), Some(Pick::Grant { session })) => {
            json!({"permissions": asked, "scope": if *session { "session" } else { "turn" }})
        }
        (AskKind::Permissions(_), _) => json!({"permissions": {}, "scope": "turn"}),
        // `ToolRequestUserInputResponse` has no refusal of its own: an answer without answers is the decline.
        (AskKind::Questions(_), _) => json!({"answers": {}}),
        (AskKind::Elicitation(content), Some(Pick::Accept)) => json!({"action": "accept", "content": content}),
        (AskKind::Elicitation(_) | AskKind::Form(_), Some(_)) => json!({"action": "decline", "content": null}),
        (AskKind::Elicitation(_) | AskKind::Form(_), None) => json!({"action": "cancel", "content": null}),
    }
}

/// The picks for a command; none that stores a rule for a git command that destroys work (E27), and only one-time
/// ones for a checkpoint that wants a person's fresh decision.
fn command_picks(params: &Value, always_asks: bool) -> Vec<Pick> {
    let params: Approval = read(params);
    if always_asks || params.kind.as_deref() == Some("humanCommand") {
        return vec![Pick::Accept, Pick::Decline];
    }
    let mut picks = vec![Pick::Accept, Pick::AcceptForSession];
    if let Some(words) = params.proposed_execpolicy_amendment.filter(|w| !w.is_empty()) {
        picks.push(Pick::Amend(words));
    }
    picks.push(Pick::Decline);
    picks
}

/// What a command approval is about: the command, else the host and protocol of a network approval, which may name no
/// command; empty where nobody can read either. With it what of the request is unreadable.
fn command_asked(params: &Value) -> (String, Option<Unreadable>) {
    match unreadable::command(params).or_else(|what| network_asked(params).ok_or(what)) {
        Ok(subject) => {
            let whole = unreadable::texts_or_nothing(params, &["kind"]);
            (subject, (!whole).then_some(Unreadable::Request))
        }
        Err(what) => (String::new(), Some(what)),
    }
}

/// The address a network approval is about, such as `https://example.com`.
fn network_asked(params: &Value) -> Option<String> {
    let network = read::<Approval>(params).network_approval_context?;
    let (protocol, host) = (network.protocol.trim(), network.host.trim());
    (!protocol.is_empty() && !host.is_empty()).then(|| format!("{protocol}://{host}"))
}

/// What of the request for a file change is unreadable: the card that shows the change, or the folder it opens.
fn file_change_unreadable(params: &Value) -> Option<Unreadable> {
    let readable = text(params, "itemId").is_some() && unreadable::texts_or_nothing(params, &["grantRoot"]);
    (!readable).then_some(Unreadable::Request)
}

/// The permissions asked for; anything but an object that names some is unreadable.
fn permissions_asked(params: &Value) -> Result<Value, Unreadable> {
    let asked = read::<Approval>(params).permissions;
    (asked.filter(|asked| asked.as_object().is_some_and(|fields| !fields.is_empty()))).ok_or(Unreadable::Request)
}

/// The questions of `item/tool/requestUserInput`, and their ids by their text in the same order; a request whose
/// questions all lack an id still gets one question to answer in the user's own words.
fn questions(params: &Value) -> (Vec<QuestionItem>, Vec<(String, String)>) {
    let mut items = Vec::new();
    let mut ids = Vec::new();
    for q in read::<UserInput>(params).questions.0 {
        let Some(id) = q.id else {
            continue;
        };
        let question = [q.question.as_deref(), q.header.as_deref()]
            .into_iter()
            .flatten()
            .find(|t| !t.trim().is_empty())
            .unwrap_or(&id)
            .to_string();
        let options = (q.options.0.into_iter())
            .filter_map(|o| {
                Some(QuestionOption {
                    label: o.label?,
                    description: o.description,
                })
            })
            .collect();
        items.push(QuestionItem {
            header: q.header,
            question: question.clone(),
            options,
            multi_select: false,
        });
        ids.push((question, id));
    }
    if items.is_empty() {
        items.push(QuestionItem {
            header: None,
            question: splat_i18n::t("Frage").to_string(),
            options: Vec::new(),
            multi_select: false,
        });
    }
    (items, ids)
}

/// What accepting the MCP server's form sends: nothing for a link, else the form's defaults; `None` when a required
/// field has no default.
fn elicitation_content(params: &Value) -> Option<Value> {
    let params: Elicitation = read(params);
    if params.mode.as_deref() == Some("url") {
        return Some(Value::Null);
    }
    let schema = params.requested_schema;
    let mut content = serde_json::Map::new();
    for (name, field) in schema.properties.0 {
        if let Some(default) = field.default {
            content.insert(name, default);
        }
    }
    let complete = schema.required.valid().all(|name| content.contains_key(name));
    complete.then_some(Value::Object(content))
}

impl Mapper {
    fn item_of(params: &Value) -> Option<String> {
        Some(format!("item:{}:{}", text(params, "turnId")?, text(params, "itemId")?))
    }

    pub(crate) fn task_request(
        &mut self,
        ask: &str,
        method: &str,
        params: &Value,
        at: SystemTime,
    ) -> Option<(Offer, Vec<Update>)> {
        let Some(thread) = read::<ItemDelta>(params)
            .thread_id
            .filter(|id| Some(id.as_str()) != self.thread.as_deref())
        else {
            return self.request(ask, method, params, at);
        };
        let thread = thread.as_str();
        let (mut offer, updates) = self.child(thread)?.request(ask, method, params, at)?;
        offer.key = prefix(thread, &offer.key);
        offer.item = offer.item.map(|k| prefix(thread, &k));
        let mut out = nested(thread, updates);
        out.push(Update::Status(Status::RequiresAction));
        Some((offer, out))
    }

    /// The entry and offer for the server's request `method` with `params`; `ask` is the app's id for it, which the
    /// answer names. `None` for a request this crate does not take.
    pub(crate) fn request(
        &mut self,
        ask: &str,
        method: &str,
        params: &Value,
        at: SystemTime,
    ) -> Option<(Offer, Vec<Update>)> {
        let item = Self::item_of(params);
        let mut unreadable = None;
        let (kind, picks, entry) = match method {
            method::COMMAND_APPROVAL => {
                let command;
                (command, unreadable) = command_asked(params);
                let always_asks = unreadable.is_some() || ide_thread::shell::always_asks_input(params).is_some();
                let picks = command_picks(params, always_asks);
                let entry = permission(ask, &item, "Bash", &command, &picks, params, always_asks);
                (AskKind::Command, picks, entry)
            }
            method::FILE_CHANGE_APPROVAL => {
                unreadable = file_change_unreadable(params);
                let picks = match unreadable {
                    Some(_) => vec![Pick::Accept, Pick::Decline],
                    None => vec![Pick::Accept, Pick::AcceptForSession, Pick::Decline],
                };
                let mut entry = permission(ask, &item, "Edit", "", &picks, params, unreadable.is_some());
                entry.blocked_path = text(params, "grantRoot").map(str::to_string);
                (AskKind::FileChange, picks, entry)
            }
            method::PERMISSIONS_APPROVAL => {
                let (once, session) = (Pick::Grant { session: false }, Pick::Grant { session: true });
                let (asked, picks) = match permissions_asked(params) {
                    Ok(asked) => (asked, vec![once, session, Pick::Decline]),
                    Err(what) => {
                        unreadable = Some(what);
                        (json!({}), vec![once, Pick::Decline])
                    }
                };
                let entry = permission(ask, &item, "permissions", "", &picks, params, unreadable.is_some());
                (AskKind::Permissions(asked), picks, entry)
            }
            method::ELICITATION => {
                let Some(content) = elicitation_content(params) else {
                    let (items, fields) = form::form(params);
                    return Some(asked(ask, None, items, AskKind::Form(fields), at));
                };
                let picks = vec![Pick::Accept, Pick::Decline];
                let server = text(params, "serverName").unwrap_or_default();
                let mut entry = permission(ask, &None, server, "", &picks, params, false);
                entry.title = text(params, "message").map(str::to_string);
                entry.description = text(params, "url").map(str::to_string);
                (AskKind::Elicitation(content), picks, entry)
            }
            method::USER_INPUT => {
                let (items, ids) = questions(params);
                return Some(asked(ask, item, items, AskKind::Questions(ids), at));
            }
            _ => return None,
        };
        let key = format!("permission-{ask}");
        let given = text(params, "reason");
        let reason = match unreadable {
            Some(what) => Some(what.reason(given)),
            None => given.map(str::to_string),
        };
        let entry = PermissionRequest { reason, ..entry };
        let mut out = Vec::new();
        if let Some(item) = &item {
            out.push(Update::Tool {
                key: item.clone(),
                patch: ToolPatch {
                    status: Some(ToolStatus::Pending),
                    ..ToolPatch::default()
                },
            });
        }
        out.push(put(key.clone(), at, EntryKind::PermissionRequest(entry)));
        out.push(Update::Status(Status::RequiresAction));
        Some((Offer { kind, picks, key, item }, out))
    }
}

/// The question entry for the request `ask` with `items`, and its offer to answer as `kind` says.
fn asked(
    ask: &str,
    item: Option<String>,
    items: Vec<QuestionItem>,
    kind: AskKind,
    at: SystemTime,
) -> (Offer, Vec<Update>) {
    let key = format!("question-{ask}");
    let entry = Question {
        request_id: Some(ask.to_string()),
        tool_call: item.clone().unwrap_or_default(),
        items,
        state: RequestState::Pending,
        answered_by: None,
    };
    let out = vec![
        put(key.clone(), at, EntryKind::Question(entry)),
        Update::Ask {
            key: key.clone(),
            request_id: ask.to_string(),
        },
        Update::Status(Status::RequiresAction),
    ];
    let offer = Offer {
        kind,
        picks: Vec::new(),
        key,
        item,
    };
    (offer, out)
}

fn permission(
    ask: &str,
    item: &Option<String>,
    tool: &str,
    command: &str,
    picks: &[Pick],
    params: &Value,
    always_asks: bool,
) -> PermissionRequest {
    let rule = if command.is_empty() { tool } else { command };
    PermissionRequest {
        request_id: ask.to_string(),
        tool_call: item.clone(),
        tool_name: tool.to_string(),
        title: Some(command.to_string()).filter(|c| !c.is_empty()),
        description: None,
        reason: None,
        blocked_path: None,
        input: params.clone(),
        options: picks.iter().enumerate().map(|(n, p)| p.option(n, rule)).collect(),
        default_to_no: always_asks,
        state: RequestState::Pending,
        answered_by: None,
    }
}

/// The updates once the user answered the request behind `offer` with `decision`; `still_asking` says whether
/// other requests wait.
pub(crate) fn decided(offer: &Offer, decision: Decision, still_asking: bool) -> Vec<Update> {
    let allowed = matches!(decision, Decision::Allowed { .. } | Decision::Answered(_));
    let mut out = Vec::new();
    if let Some(item) = offer
        .item
        .as_ref()
        .filter(|_| !matches!(offer.kind, AskKind::Elicitation(_)))
    {
        out.push(Update::Tool {
            key: item.clone(),
            patch: ToolPatch {
                status: Some(if allowed {
                    ToolStatus::InProgress
                } else {
                    ToolStatus::Failed
                }),
                ..ToolPatch::default()
            },
        });
    }
    out.push(Update::Resolve {
        key: offer.key.clone(),
        state: RequestState::Decided(decision),
    });
    if !still_asking {
        out.push(Update::Status(Status::Running));
    }
    out
}

/// The answer `given` to each of `questions`. An answer goes to the question at its own place when the texts agree,
/// else to the first one of its text not yet answered, so questions with the same text keep apart.
fn matched<'a>(questions: &[&str], given: &'a [ide_thread::Answer]) -> Vec<Option<&'a ide_thread::Answer>> {
    let mut found = vec![None; questions.len()];
    for (n, answer) in given.iter().enumerate() {
        let at_place = questions.get(n).is_some_and(|q| *q == answer.question) && found[n].is_none();
        let place = if at_place {
            Some(n)
        } else {
            (questions.iter().zip(&found)).position(|(q, taken)| taken.is_none() && *q == answer.question)
        };
        if let Some(i) = place {
            found[i] = Some(answer);
        }
    }
    found
}

/// The answers to questions in the protocol's shape: each question's id with the user's answer.
pub(crate) fn answers(ids: &[(String, String)], given: &[ide_thread::Answer]) -> Value {
    let questions: Vec<&str> = ids.iter().map(|(q, _)| q.as_str()).collect();
    let map: serde_json::Map<String, Value> = (ids.iter().zip(matched(&questions, given)))
        .filter_map(|((_, id), answer)| Some((id.clone(), json!({"answers": [answer?.answer]}))))
        .collect();
    json!({"answers": map})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pick_answers_with_the_decision_the_protocol_names() {
        let answer = |kind: &AskKind, pick: Option<Pick>| response(kind, pick.as_ref());
        assert_eq!(
            answer(&AskKind::Command, Some(Pick::Accept)),
            json!({"decision": "accept"})
        );
        assert_eq!(
            answer(&AskKind::FileChange, Some(Pick::AcceptForSession)),
            json!({"decision": "acceptForSession"})
        );
        assert_eq!(
            answer(&AskKind::Command, Some(Pick::Decline)),
            json!({"decision": "decline"})
        );
        assert_eq!(answer(&AskKind::Command, None), json!({"decision": "cancel"}));
        assert_eq!(
            answer(
                &AskKind::Command,
                Some(Pick::Amend(vec!["cargo".into(), "test".into()]))
            ),
            json!({"decision": {"acceptWithExecpolicyAmendment": {"execpolicy_amendment": ["cargo", "test"]}}})
        );
        let asked = json!({"network": {"enabled": true}});
        let kind = AskKind::Permissions(asked.clone());
        assert_eq!(
            answer(&kind, Some(Pick::Grant { session: true })),
            json!({"permissions": asked, "scope": "session"})
        );
        assert_eq!(
            answer(&kind, Some(Pick::Decline)),
            json!({"permissions": {}, "scope": "turn"})
        );
        assert_eq!(
            answer(&AskKind::Elicitation(Value::Null), None),
            json!({"action": "cancel", "content": null})
        );
    }

    #[test]
    fn a_destructive_git_command_offers_no_rule_and_defaults_to_no() {
        let mut mapper = Mapper::new(1);
        let params = json!({"threadId": "t", "turnId": "u", "itemId": "c", "command": "git reset --hard HEAD~1",
            "proposedExecpolicyAmendment": ["git", "reset"], "startedAtMs": 1});
        let (offer, updates) = mapper
            .request("p1", method::COMMAND_APPROVAL, &params, SystemTime::UNIX_EPOCH)
            .unwrap();
        assert_eq!(offer.picks, [Pick::Accept, Pick::Decline]);
        let entry = updates.iter().find_map(|u| match u {
            Update::Put {
                entry: EntryKind::PermissionRequest(p),
                ..
            } => Some(p.clone()),
            _ => None,
        });
        let entry = entry.unwrap();
        assert!(entry.default_to_no);
        assert_eq!(entry.options, [PermissionOption::AllowOnce, PermissionOption::Deny]);
        assert_eq!(entry.tool_call.as_deref(), Some("item:u:c"));
        let params = json!({"turnId": "u", "itemId": "c", "command": "cargo test",
            "proposedExecpolicyAmendment": ["cargo", "test"]});
        let (offer, _) = mapper
            .request("p2", method::COMMAND_APPROVAL, &params, SystemTime::UNIX_EPOCH)
            .unwrap();
        assert_eq!(offer.picks.len(), 4);
    }

    fn requested(method: &str, params: &Value) -> (Vec<Pick>, PermissionRequest) {
        let (offer, updates) = Mapper::new(1)
            .request("p1", method, params, SystemTime::UNIX_EPOCH)
            .unwrap();
        let entry = updates.into_iter().find_map(|u| match u {
            Update::Put {
                entry: EntryKind::PermissionRequest(p),
                ..
            } => Some(p),
            _ => None,
        });
        (offer.picks, entry.unwrap())
    }

    #[test]
    fn a_request_that_cannot_be_read_offers_nothing_lasting_and_says_so() {
        let of = |command: Value| {
            json!({"turnId": "u", "itemId": "c", "command": command, "reason": "why",
                "proposedExecpolicyAmendment": ["cargo", "test"]})
        };
        for command in [Value::Null, json!(7), json!(""), json!(["cargo", 7])] {
            let (picks, entry) = requested(method::COMMAND_APPROVAL, &of(command));
            assert_eq!(picks, [Pick::Accept, Pick::Decline]);
            assert_eq!(entry.options, [PermissionOption::AllowOnce, PermissionOption::Deny]);
            assert!(entry.default_to_no);
            assert_eq!(entry.reason, Some(Unreadable::Command.reason(Some("why"))));
        }
        let (picks, entry) = requested(method::COMMAND_APPROVAL, &of(json!("cargo test")));
        assert_eq!((picks.len(), entry.reason.as_deref()), (4, Some("why")));
        let odd = json!({"turnId": "u", "itemId": "c", "command": "ls", "kind": {"human": true}});
        assert_eq!(
            requested(method::COMMAND_APPROVAL, &odd).0,
            [Pick::Accept, Pick::Decline]
        );
    }

    #[test]
    fn a_readable_command_keeps_its_lasting_options_and_stays_the_title() {
        let params = json!({"turnId": "u", "itemId": "c", "command": "curl example.com",
            "networkApprovalContext": {"host": "example.com", "protocol": "https"}});
        let (picks, entry) = requested(method::COMMAND_APPROVAL, &params);
        assert_eq!(picks, [Pick::Accept, Pick::AcceptForSession, Pick::Decline]);
        assert_eq!(entry.title.as_deref(), Some("curl example.com"));
        assert_eq!((entry.default_to_no, entry.reason), (false, None));
    }

    #[test]
    fn a_network_approval_without_a_command_keeps_its_lasting_options_and_names_the_host() {
        let params = json!({"turnId": "u", "itemId": "c", "command": null, "reason": "why",
            "networkApprovalContext": {"host": "example.com", "protocol": "https"}});
        let (picks, entry) = requested(method::COMMAND_APPROVAL, &params);
        assert_eq!(picks, [Pick::Accept, Pick::AcceptForSession, Pick::Decline]);
        assert_eq!(entry.title.as_deref(), Some("https://example.com"));
        assert_eq!((entry.default_to_no, entry.reason.as_deref()), (false, Some("why")));
    }

    #[test]
    fn neither_a_readable_command_nor_a_readable_network_context_is_unreadable() {
        for network in [
            Value::Null,
            json!("example.com"),
            json!({"host": "example.com"}),
            json!({"host": 7, "protocol": "https"}),
            json!({"host": " ", "protocol": "https"}),
        ] {
            let params = json!({"turnId": "u", "itemId": "c", "networkApprovalContext": network});
            let (picks, entry) = requested(method::COMMAND_APPROVAL, &params);
            assert_eq!(picks, [Pick::Accept, Pick::Decline], "{network}");
            assert!(entry.default_to_no && entry.title.is_none());
            assert_eq!(entry.reason, Some(Unreadable::Command.reason(None)));
        }
    }

    #[test]
    fn unreadable_permissions_and_file_changes_are_granted_once_at_most() {
        let said = Some(Unreadable::Request.reason(None));
        for permissions in [json!(null), json!("network"), json!({}), json!(["network"])] {
            let params = json!({"turnId": "u", "itemId": "c", "permissions": permissions});
            let (picks, entry) = requested(method::PERMISSIONS_APPROVAL, &params);
            assert_eq!(picks, [Pick::Grant { session: false }, Pick::Decline]);
            assert_eq!(entry.reason, said);
        }
        let params = json!({"turnId": "u", "itemId": "c", "permissions": {"network": {"enabled": true}}});
        assert_eq!(requested(method::PERMISSIONS_APPROVAL, &params).0.len(), 3);
        for params in [
            json!({"turnId": "u"}),
            json!({"turnId": "u", "itemId": "c", "grantRoot": 7}),
        ] {
            let (picks, entry) = requested(method::FILE_CHANGE_APPROVAL, &params);
            assert_eq!(picks, [Pick::Accept, Pick::Decline]);
            assert_eq!(entry.reason, said);
        }
        let params = json!({"turnId": "u", "itemId": "c", "grantRoot": "/w"});
        assert_eq!(requested(method::FILE_CHANGE_APPROVAL, &params).0.len(), 3);
    }

    #[test]
    fn answers_go_out_by_question_id() {
        let ids = vec![("Which?".to_string(), "q1".to_string())];
        let given = [ide_thread::Answer {
            question: "Which?".into(),
            answer: "Red".into(),
        }];
        assert_eq!(answers(&ids, &given), json!({"answers": {"q1": {"answers": ["Red"]}}}));
    }

    #[test]
    fn questions_with_the_same_text_get_an_answer_each() {
        let ids = vec![
            ("Which?".to_string(), "a".to_string()),
            ("Which?".to_string(), "b".to_string()),
        ];
        let given = [
            ide_thread::Answer {
                question: "Which?".into(),
                answer: "Red".into(),
            },
            ide_thread::Answer {
                question: "Which?".into(),
                answer: "Blue".into(),
            },
        ];
        assert_eq!(
            answers(&ids, &given),
            json!({"answers": {"a": {"answers": ["Red"]}, "b": {"answers": ["Blue"]}}})
        );
        let ids = vec![
            ("One?".to_string(), "a".to_string()),
            ("Two?".to_string(), "b".to_string()),
        ];
        let named = |q: &str, a: &str| ide_thread::Answer {
            question: q.into(),
            answer: a.into(),
        };
        assert_eq!(
            answers(&ids, &[named("Two?", "2"), named("One?", "1")]),
            json!({"answers": {"a": {"answers": ["1"]}, "b": {"answers": ["2"]}}})
        );
    }

    fn asked(params: &Value) -> (Offer, Question) {
        let mut mapper = Mapper::new(1);
        let (offer, updates) = mapper
            .request("p1", method::USER_INPUT, params, SystemTime::UNIX_EPOCH)
            .unwrap();
        let question = updates.iter().find_map(|u| match u {
            Update::Put {
                entry: EntryKind::Question(q),
                ..
            } => Some(q.clone()),
            _ => None,
        });
        (offer, question.unwrap())
    }

    #[test]
    fn a_question_without_usable_items_still_takes_an_answer_in_words() {
        let (offer, question) = asked(&json!({"threadId": "t", "turnId": "u", "itemId": "i",
            "questions": [{"header": "No id"}]}));
        assert_eq!(question.request_id.as_deref(), Some("p1"));
        assert_eq!(question.items.len(), 1);
        assert!(question.items[0].options.is_empty());
        assert_eq!(offer.kind, AskKind::Questions(Vec::new()));
        assert_eq!(response(&offer.kind, None), json!({"answers": {}}));
        let (_, question) = asked(&json!({"turnId": "u", "itemId": "i", "questions": []}));
        assert_eq!(question.items.len(), 1);
    }

    #[test]
    fn a_question_without_text_is_asked_by_its_header() {
        let (offer, question) = asked(&json!({"turnId": "u", "itemId": "i",
            "questions": [{"id": "q1", "header": "Colour", "question": ""}]}));
        assert_eq!(question.items[0].question, "Colour");
        assert_eq!(offer.kind, AskKind::Questions(vec![("Colour".into(), "q1".into())]));
    }

    fn elicited(params: &Value) -> Offer {
        Mapper::new(1)
            .request("p1", method::ELICITATION, params, SystemTime::UNIX_EPOCH)
            .unwrap()
            .0
    }

    #[test]
    fn accepting_a_form_sends_its_content_and_a_form_to_fill_in_is_asked_as_questions() {
        let link = elicited(
            &json!({"serverName": "s", "threadId": "t", "mode": "url", "message": "Sign in",
            "url": "https://example.com", "elicitationId": "e"}),
        );
        assert_eq!(link.picks, [Pick::Accept, Pick::Decline]);
        assert_eq!(
            response(&link.kind, Some(&Pick::Accept)),
            json!({"action": "accept", "content": null})
        );
        let defaults = elicited(
            &json!({"serverName": "s", "threadId": "t", "mode": "form", "message": "Go?",
            "requestedSchema": {"type": "object", "required": ["n"], "properties": {
                "n": {"type": "number", "default": 3}, "b": {"type": "boolean"}}}}),
        );
        assert_eq!(
            response(&defaults.kind, Some(&Pick::Accept)),
            json!({"action": "accept", "content": {"n": 3}})
        );
        let empty = elicited(
            &json!({"serverName": "s", "threadId": "t", "mode": "form", "message": "Go?",
            "requestedSchema": {"type": "object", "properties": {}}}),
        );
        assert_eq!(
            response(&empty.kind, Some(&Pick::Accept)),
            json!({"action": "accept", "content": {}})
        );
        let fill = elicited(
            &json!({"serverName": "s", "threadId": "t", "mode": "form", "message": "Name?",
            "requestedSchema": {"type": "object", "required": ["name"], "properties": {
                "name": {"type": "string"}}}}),
        );
        assert!(fill.picks.is_empty());
        assert!(matches!(&fill.kind, AskKind::Form(fields) if fields.len() == 1));
        assert_eq!(fill.key, "question-p1");
        assert_eq!(response(&fill.kind, None), json!({"action": "cancel", "content": null}));
        assert_eq!(
            response(&fill.kind, Some(&Pick::Decline)),
            json!({"action": "decline", "content": null})
        );
    }
}
