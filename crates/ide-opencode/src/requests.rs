//! What the server asks the user: permissions (`permission.asked`) and forms (`form.created`, which OpenCode's
//! `question` tool and MCP elicitations use). Each becomes an entry of the thread and an `Offer` that knows how the
//! answer goes on the wire. Requests are named by OpenCode's own ids (`per_…`, `frm_…`), so an answer stays valid
//! for a session resumed while one waits.

mod payload;

use std::time::SystemTime;

use ide_thread::{
    Answer, Decision, EntryKind, PermissionOption, PermissionRequest, Question, QuestionItem, QuestionOption,
    RequestState, RuleScope, Status, ToolPatch, ToolStatus, Update,
};
use serde_json::{Map, Value, json};
use splat_i18n::{t, tf};

use crate::mapping::{Mapper, put, text, tool_key};
use ide_agent_core::json::read;
use ide_agent_core::unreadable::{self, Unreadable};
use payload::{Form, FormField, FormOption, PermissionAsked};

/// One answer to a permission, in the order the entry offers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    /// `once`.
    Once,
    /// `always`: OpenCode saves the request's `save` patterns as allowed.
    Always,
    /// `reject`.
    Reject,
}

impl Pick {
    /// The `Permission.Reply` this stands for.
    pub(crate) fn wire(self) -> &'static str {
        match self {
            Pick::Once => "once",
            Pick::Always => "always",
            Pick::Reject => "reject",
        }
    }

    fn option(self, n: usize, rule: &str) -> PermissionOption {
        match self {
            Pick::Once => PermissionOption::AllowOnce,
            Pick::Always => PermissionOption::AllowAlways {
                suggestion: n,
                rule: rule.to_string(),
                scope: RuleScope::Project,
            },
            Pick::Reject => PermissionOption::Deny,
        }
    }

    /// What the thread records for this answer.
    pub(crate) fn decision(self) -> Decision {
        match self {
            Pick::Once => Decision::Allowed {
                always: false,
                edited: false,
            },
            Pick::Always => Decision::Allowed {
                always: true,
                edited: false,
            },
            Pick::Reject => Decision::Denied { message: None },
        }
    }
}

/// How the answer to one field of a form is written.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FieldKind {
    /// Text, picked from options (label to value) when there are any.
    Text(Vec<(String, String)>),
    /// A number; whole when `true`.
    Number(bool),
    /// Yes or no, with the labels the entry offers for them.
    Boolean(String, String),
    /// Several of the options, label to value.
    Multiselect(Vec<(String, String)>),
}

/// A field of a form, by the question the entry shows for it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Field {
    pub(crate) key: String,
    pub(crate) question: String,
    pub(crate) kind: FieldKind,
}

/// What a request is about, which decides the shape of its answer.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum AskKind {
    Permission,
    Form(Vec<Field>),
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
    /// The subagent's session that asks, when not the session itself; the answer goes to its path.
    pub(crate) session: Option<String>,
    /// The answer on its way to the server; the request takes no second one meanwhile.
    pub(crate) sending: Option<Decision>,
}

impl ide_agent_core::Ask for Offer {
    fn key(&self) -> &str {
        &self.key
    }
}

fn options(options: &[FormOption]) -> Vec<(String, String, Option<String>)> {
    options
        .iter()
        .filter_map(|o| {
            let value = o.value.clone()?;
            let label = o.label.clone().unwrap_or_else(|| value.clone());
            Some((label, value, o.description.clone()))
        })
        .collect()
}

/// The questions of a form's fields; hidden fields and links to an outside page are left out.
fn form_fields(fields: &[FormField], title: &str) -> (Vec<QuestionItem>, Vec<Field>) {
    let mut items = Vec::new();
    let mut read = Vec::new();
    for field in fields {
        let Some(key) = field.key.as_deref() else {
            continue;
        };
        if field.hidden {
            continue;
        }
        let mut choices = options(&field.options);
        let pairs = |choices: &[(String, String, Option<String>)]| {
            choices.iter().map(|(l, v, _)| (l.clone(), v.clone())).collect()
        };
        let kind = match field.kind.as_deref() {
            Some("string") => FieldKind::Text(pairs(&choices)),
            Some("number") => FieldKind::Number(false),
            Some("integer") => FieldKind::Number(true),
            Some("boolean") => {
                let (yes, no) = (t("Ja").to_string(), t("Nein").to_string());
                choices = vec![(yes.clone(), "true".into(), None), (no.clone(), "false".into(), None)];
                FieldKind::Boolean(yes, no)
            }
            Some("multiselect") => FieldKind::Multiselect(pairs(&choices)),
            _ => continue,
        };
        let question = (field.title.as_deref())
            .or(field.description.as_deref())
            .unwrap_or(key)
            .to_string();
        items.push(QuestionItem {
            header: items.is_empty().then(|| title.to_string()).filter(|t| !t.is_empty()),
            question: question.clone(),
            options: choices
                .iter()
                .map(|(label, _, description)| QuestionOption {
                    label: label.clone(),
                    description: description.clone(),
                })
                .collect(),
            multi_select: matches!(kind, FieldKind::Multiselect(_)),
        });
        read.push(Field {
            key: key.to_string(),
            question,
            kind,
        });
    }
    (items, read)
}

fn is_shell(action: &str) -> bool {
    matches!(action, "shell" | "bash")
}

/// What of the permission `data` asks for is unreadable: the action, what it is about, or the patterns that always
/// allowing it would save. A shell request names the command as what it is about.
fn unreadable(data: &Value) -> Option<Unreadable> {
    let action = text(data, "action").filter(|action| !action.is_empty());
    let (resources, save) = (
        unreadable::strings(data, "resources"),
        unreadable::strings(data, "save"),
    );
    let blank = |list: &[String]| list.iter().all(|item| item.trim().is_empty());
    match (action, resources, save) {
        (Some(action), Ok(resources), _) if is_shell(action) && blank(&resources) => Some(Unreadable::Command),
        (Some(action), Err(_), _) if is_shell(action) => Some(Unreadable::Command),
        (Some(_), Ok(resources), Ok(save)) if !blank(&resources) || !blank(&save) => None,
        _ => Some(Unreadable::Request),
    }
}

impl Mapper {
    /// The entry and offer for a `permission.asked` event's `data`, with OpenCode's id of the request.
    pub(crate) fn permission(&mut self, data: &Value, at: SystemTime) -> Option<(String, Offer, Vec<Update>)> {
        let unreadable = unreadable(data);
        let data: PermissionAsked = read(data);
        let id = data.id?;
        let action = data.action.as_deref().unwrap_or_default();
        let resources: Vec<String> = data.resources.valid().cloned().collect();
        let save: Vec<String> = data.save.valid().cloned().collect();
        let source = &data.source;
        let item = (source.message_id.as_deref())
            .zip(source.id.as_deref())
            .map(|(message, id)| tool_key(message, id));
        let destroys = is_shell(action) && resources.iter().any(|r| ide_thread::shell::always_asks(r).is_some());
        let always_asks = destroys || unreadable.is_some();
        let picks = if always_asks {
            vec![Pick::Once, Pick::Reject]
        } else {
            vec![Pick::Once, Pick::Always, Pick::Reject]
        };
        let rule = if save.is_empty() {
            resources.join(" ")
        } else {
            save.join(" ")
        };
        let entry = PermissionRequest {
            request_id: id.clone(),
            tool_call: item.clone(),
            tool_name: crate::mapping::claude_name(action),
            title: Some(resources.join(", ")).filter(|t| !t.is_empty()),
            description: None,
            reason: match unreadable {
                Some(what) => Some(what.reason(data.message.as_deref())),
                None => data.message,
            },
            blocked_path: None,
            input: data.metadata.unwrap_or_else(|| json!({})),
            options: picks.iter().enumerate().map(|(n, p)| p.option(n, &rule)).collect(),
            default_to_no: always_asks,
            state: RequestState::Pending,
            answered_by: None,
        };
        let key = format!("permission-{id}");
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
        let offer = Offer {
            kind: AskKind::Permission,
            picks,
            key,
            item,
            session: None,
            sending: None,
        };
        Some((id, offer, out))
    }

    /// The entry and offer for the `form` of a `form.created` event, with OpenCode's id of the form.
    pub(crate) fn form(&mut self, form: &Value, at: SystemTime) -> Option<(String, Offer, Vec<Update>)> {
        let form: Form = read(form);
        let id = form.id?;
        let title = form.title.as_deref().unwrap_or_default();
        let (mut items, read) = form_fields(&form.fields, title);
        if items.is_empty() {
            items.push(bare_form(&form.fields, title));
        }
        let item = (form.metadata.tool.id.as_deref()).and_then(|call| self.tool_entry(call));
        let key = format!("question-{id}");
        let entry = Question {
            request_id: Some(id.clone()),
            tool_call: item.clone().unwrap_or_default(),
            items,
            state: RequestState::Pending,
            answered_by: None,
        };
        let out = vec![
            put(key.clone(), at, EntryKind::Question(entry)),
            Update::Ask {
                key: key.clone(),
                request_id: id.clone(),
            },
            Update::Status(Status::RequiresAction),
        ];
        let offer = Offer {
            kind: AskKind::Form(read),
            picks: Vec::new(),
            key,
            item,
            session: None,
            sending: None,
        };
        Some((id, offer, out))
    }
}

/// The question a form shows when none of its fields can be answered here, such as one that only links to a page:
/// answering it submits the form as it is, dismissing it cancels the form, so the agent never waits for nothing.
fn bare_form(fields: &[FormField], title: &str) -> QuestionItem {
    let mut lines: Vec<String> = Some(title.to_string()).filter(|t| !t.is_empty()).into_iter().collect();
    for field in fields {
        let said = field.title.as_deref().or(field.description.as_deref());
        lines.extend(said.into_iter().chain(field.url.as_deref()).map(str::to_string));
    }
    if lines.is_empty() {
        lines.push(t("Rückfrage").to_string());
    }
    QuestionItem {
        header: None,
        question: lines.join("\n"),
        options: Vec::new(),
        multi_select: false,
    }
}

/// Labels the request `made` of the subagent session `session`, called `name`, which the main timeline shows; its
/// tool card is in the subagent's session, which the thread does not show.
pub(crate) fn from_child(made: &mut (String, Offer, Vec<Update>), session: &str, name: &str) {
    let label = tf("Subagent „{}“", &[name]);
    let (_, offer, updates) = made;
    offer.session = Some(session.to_string());
    offer.item = None;
    updates.retain(|u| !matches!(u, Update::Tool { .. }));
    for update in updates.iter_mut() {
        let Update::Put { entry, .. } = update else {
            continue;
        };
        match entry {
            EntryKind::PermissionRequest(permission) => {
                permission.tool_call = None;
                permission.description = Some(label.clone());
            }
            EntryKind::Question(question) => {
                question.tool_call = String::new();
                if let Some(first) = question.items.first_mut() {
                    first.header = Some(match first.header.take() {
                        Some(header) => format!("{label}: {header}"),
                        None => label.clone(),
                    });
                }
            }
            _ => {}
        }
    }
}

/// The updates once the answer `decision` to the request behind `offer` reached the server; `resume` says whether
/// the turn goes on, as no other request waits.
pub(crate) fn decided(offer: &Offer, decision: Decision, resume: bool) -> Vec<Update> {
    let allowed = matches!(decision, Decision::Allowed { .. } | Decision::Answered(_));
    let mut out = Vec::new();
    if let Some(item) = offer.item.as_ref().filter(|_| offer.kind == AskKind::Permission) {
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
    if resume {
        out.push(Update::Status(Status::Running));
    }
    out
}

/// The value an answer `given` to a field of `kind` takes; `None` when it does not fit.
fn value(kind: &FieldKind, given: &str) -> Option<Value> {
    let pick = |options: &[(String, String)], part: &str| {
        options
            .iter()
            .find(|(label, value)| label == part || value == part)
            .map_or_else(|| part.to_string(), |(_, value)| value.clone())
    };
    let given = given.trim();
    match kind {
        FieldKind::Text(options) => Some(json!(pick(options, given))),
        FieldKind::Number(true) => given.parse::<i64>().ok().map(Value::from),
        FieldKind::Number(false) => decimal(given).map(Value::from),
        FieldKind::Boolean(yes, no) => match given.to_lowercase().as_str() {
            "true" | "yes" | "y" | "1" | "ja" => Some(json!(true)),
            "false" | "no" | "n" | "0" | "nein" => Some(json!(false)),
            word if word == yes.to_lowercase() => Some(json!(true)),
            word if word == no.to_lowercase() => Some(json!(false)),
            _ => None,
        },
        FieldKind::Multiselect(options) => Some(json!(
            parts(options, given)
                .into_iter()
                .map(|p| pick(options, p))
                .collect::<Vec<_>>()
        )),
    }
}

/// The number in `given`, also with a decimal comma.
fn decimal(given: &str) -> Option<f64> {
    given.parse().ok().or_else(|| given.replacen(',', ".", 1).parse().ok())
}

/// The choices in `given`, which the card joins with ", ", as are some options' own commas; what names no option goes
/// up to the next ", ".
fn parts<'a>(options: &[(String, String)], given: &'a str) -> Vec<&'a str> {
    let mut rest = given;
    let mut parts = Vec::new();
    while !rest.is_empty() {
        let whole = options
            .iter()
            .flat_map(|(label, value)| [label, value])
            .filter(|said| {
                rest.strip_prefix(said.as_str())
                    .is_some_and(|after| after.is_empty() || after.starts_with(", "))
            })
            .map(String::len)
            .max();
        let end = whole
            .filter(|end| *end > 0)
            .or_else(|| rest.find(", "))
            .unwrap_or(rest.len());
        parts.push(&rest[..end]);
        rest = rest[end..].strip_prefix(", ").unwrap_or_default();
    }
    parts.retain(|part| !part.is_empty());
    parts
}

/// The `Form.Reply` for `answers`, matched to the fields by their question.
pub(crate) fn form_reply(fields: &[Field], answers: &[Answer]) -> Value {
    let mut answer = Map::new();
    for given in answers {
        if let Some(field) = fields.iter().find(|f| f.question == given.question)
            && let Some(value) = value(&field.kind, &given.answer)
        {
            answer.insert(field.key.clone(), value);
        }
    }
    json!({"answer": answer})
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    fn entry(updates: &[Update]) -> PermissionRequest {
        updates
            .iter()
            .find_map(|u| match u {
                Update::Put {
                    entry: EntryKind::PermissionRequest(p),
                    ..
                } => Some(p.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn a_permission_offers_once_always_and_reject_and_names_its_tool_card() {
        let mut mapper = Mapper::new(1);
        let data = json!({"id": "per_1", "sessionID": "ses_1", "action": "shell", "resources": ["cargo test"],
            "save": ["cargo *"], "source": {"type": "tool", "messageID": "msg_1", "id": "call_1"},
            "message": "Run the tests"});
        let (id, offer, updates) = mapper.permission(&data, UNIX_EPOCH).unwrap();
        assert_eq!(id, "per_1");
        assert_eq!(offer.picks, [Pick::Once, Pick::Always, Pick::Reject]);
        assert_eq!(offer.item.as_deref(), Some("tool:msg_1:call_1"));
        let asked = entry(&updates);
        assert_eq!(asked.tool_name, "Bash");
        assert_eq!(asked.title.as_deref(), Some("cargo test"));
        assert_eq!(asked.reason.as_deref(), Some("Run the tests"));
        assert!(matches!(&asked.options[1], PermissionOption::AllowAlways { rule, .. } if rule == "cargo *"));
        let git = json!({"id": "per_2", "sessionID": "ses_1", "action": "shell",
            "resources": ["git reset --hard HEAD~1"], "save": ["git reset *"]});
        let (_, offer, updates) = mapper.permission(&git, UNIX_EPOCH).unwrap();
        assert_eq!(offer.picks, [Pick::Once, Pick::Reject]);
        assert!(entry(&updates).default_to_no);
        assert_eq!(Pick::Always.wire(), "always");
    }

    #[test]
    fn a_permission_that_cannot_be_read_offers_nothing_lasting_and_says_so() {
        let asked = |fields: Value| {
            let mut data = json!({"id": "per_1", "sessionID": "ses_1", "message": "why"});
            data.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            let (_, offer, updates) = Mapper::new(1).permission(&data, UNIX_EPOCH).unwrap();
            (offer.picks, entry(&updates))
        };
        let shell = Unreadable::Command;
        let other = Unreadable::Request;
        for (fields, what) in [
            (json!({"action": "shell", "save": ["*"]}), shell),
            (json!({"action": "shell", "resources": "ls", "save": ["*"]}), shell),
            (json!({"action": "bash", "resources": ["ls", 7]}), shell),
            (json!({"action": "bash", "resources": [""]}), shell),
            (json!({"action": "shell", "resources": ["ls"], "save": [7]}), other),
            (json!({"action": "edit", "resources": [{"path": "a"}]}), other),
            (json!({"action": "edit"}), other),
            (json!({"action": 7, "resources": ["ls"]}), other),
        ] {
            let (picks, entry) = asked(fields.clone());
            assert_eq!(picks, [Pick::Once, Pick::Reject], "{fields}");
            assert!(entry.default_to_no);
            assert_eq!(entry.reason, Some(what.reason(Some("why"))), "{fields}");
        }
        let (picks, entry) = asked(json!({"action": "edit", "resources": ["a.rs"], "save": ["*"]}));
        assert_eq!((picks.len(), entry.reason.as_deref()), (3, Some("why")));
    }

    #[test]
    fn a_form_asks_its_fields_and_answers_by_key_with_option_values() {
        let mut mapper = Mapper::new(1);
        let form = json!({"id": "frm_1", "sessionID": "ses_1", "title": "Colour", "fields": [
            {"key": "color", "type": "string", "title": "Which colour?",
             "options": [{"value": "red", "label": "Red", "description": "warm"}, {"value": "blue", "label": "Blue"}]},
            {"key": "tags", "type": "multiselect", "title": "Tags",
             "options": [{"value": "a", "label": "Alpha"}, {"value": "b", "label": "Beta"}], "custom": true},
            {"key": "count", "type": "integer", "description": "How many?"},
            {"key": "sure", "type": "boolean"},
            {"key": "secret", "type": "string", "hidden": true},
            {"key": "page", "type": "external", "url": "https://example.test"}]});
        let (id, offer, updates) = mapper.form(&form, UNIX_EPOCH).unwrap();
        assert_eq!(id, "frm_1");
        let Some(Update::Put {
            entry: EntryKind::Question(question),
            ..
        }) = updates.first()
        else {
            panic!("{updates:?}")
        };
        let asked: Vec<&str> = question.items.iter().map(|i| i.question.as_str()).collect();
        assert_eq!(asked, ["Which colour?", "Tags", "How many?", "sure"]);
        assert_eq!(question.items[0].header.as_deref(), Some("Colour"));
        assert!(question.items[1].multi_select);
        let AskKind::Form(fields) = &offer.kind else { panic!() };
        let answer = |question: &str, answer: &str| Answer {
            question: question.into(),
            answer: answer.into(),
        };
        let reply = form_reply(
            fields,
            &[
                answer("Which colour?", "Red"),
                answer("Tags", "Beta, Gamma"),
                answer("How many?", "3"),
                answer("sure", "yes"),
                answer("Unknown", "x"),
            ],
        );
        assert_eq!(
            reply,
            json!({"answer": {"color": "red", "tags": ["b", "Gamma"], "count": 3, "sure": true}})
        );
        assert_eq!(
            form_reply(fields, &[answer("How many?", "many")]),
            json!({"answer": {}})
        );
    }

    fn question(updates: &[Update]) -> Question {
        updates
            .iter()
            .find_map(|u| match u {
                Update::Put {
                    entry: EntryKind::Question(q),
                    ..
                } => Some(q.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn a_yes_or_no_field_offers_the_labels_it_takes_back_in_any_language() {
        let mut mapper = Mapper::new(1);
        let form = json!({"id": "frm_1", "sessionID": "ses_1", "title": "",
            "fields": [{"key": "sure", "type": "boolean", "title": "Sure?"}]});
        let (_, offer, updates) = mapper.form(&form, UNIX_EPOCH).unwrap();
        let labels: Vec<String> = question(&updates).items[0]
            .options
            .iter()
            .map(|o| o.label.clone())
            .collect();
        assert_eq!(labels, [t("Ja").to_string(), t("Nein").to_string()]);
        let AskKind::Form(fields) = &offer.kind else { panic!() };
        let reply = |given: &str| {
            form_reply(
                fields,
                &[Answer {
                    question: "Sure?".into(),
                    answer: given.into(),
                }],
            )
        };
        assert_eq!(reply(&labels[0]), json!({"answer": {"sure": true}}));
        assert_eq!(reply(&labels[1].to_uppercase()), json!({"answer": {"sure": false}}));
        assert_eq!(reply("Yes"), json!({"answer": {"sure": true}}));
        assert_eq!(reply("vielleicht"), json!({"answer": {}}));
        let french = FieldKind::Boolean("Oui".into(), "Non".into());
        assert_eq!(value(&french, "oui"), Some(json!(true)));
        assert_eq!(value(&french, "Non"), Some(json!(false)));
    }

    #[test]
    fn a_form_without_a_field_to_answer_here_still_asks_and_is_submitted_as_it_is() {
        let mut mapper = Mapper::new(1);
        let linked = json!({"id": "frm_1", "sessionID": "ses_1", "title": "Sign in",
            "fields": [{"key": "page", "type": "external", "url": "https://example.test/login"}]});
        let (id, offer, updates) = mapper.form(&linked, UNIX_EPOCH).unwrap();
        assert_eq!(id, "frm_1");
        let asked = question(&updates);
        assert_eq!(asked.request_id.as_deref(), Some("frm_1"), "it waits for an answer");
        assert_eq!(asked.items.len(), 1);
        assert_eq!(asked.items[0].question, "Sign in\nhttps://example.test/login");
        let AskKind::Form(fields) = &offer.kind else { panic!() };
        let answer = Answer {
            question: asked.items[0].question.clone(),
            answer: "done".into(),
        };
        assert_eq!(form_reply(fields, &[answer]), json!({"answer": {}}));
        let bare = json!({"id": "frm_2", "sessionID": "ses_1", "title": ""});
        let (_, _, updates) = mapper.form(&bare, UNIX_EPOCH).expect("a form without fields is shown");
        assert_eq!(question(&updates).items[0].question, t("Rückfrage"));
    }

    #[test]
    fn a_subagent_s_request_names_the_subagent_and_no_card_of_the_session() {
        let mut mapper = Mapper::new(1);
        let data = json!({"id": "per_1", "sessionID": "ses_child", "action": "shell", "resources": ["ls"],
            "source": {"type": "tool", "messageID": "msg_c", "id": "call_c"}});
        let mut made = mapper.permission(&data, UNIX_EPOCH).unwrap();
        from_child(&mut made, "ses_child", "explore");
        let (_, offer, updates) = made;
        assert_eq!(offer.session.as_deref(), Some("ses_child"));
        assert_eq!(offer.item, None);
        assert!(!updates.iter().any(|u| matches!(u, Update::Tool { .. })));
        let asked = entry(&updates);
        assert_eq!(asked.tool_call, None);
        assert_eq!(asked.description, Some(tf("Subagent „{}“", &["explore"])));
        let form = json!({"id": "frm_1", "sessionID": "ses_child", "title": "Colour",
            "fields": [{"key": "c", "type": "string", "title": "Which?"}]});
        let mut made = mapper.form(&form, UNIX_EPOCH).unwrap();
        from_child(&mut made, "ses_child", "explore");
        let header = question(&made.2).items[0].header.clone().unwrap();
        assert!(header.contains("explore") && header.ends_with("Colour"), "{header}");
    }

    #[test]
    fn a_decision_goes_on_with_the_turn_only_when_asked_to() {
        let offer = Offer {
            kind: AskKind::Permission,
            picks: vec![Pick::Once],
            key: "permission-per_1".into(),
            item: None,
            session: None,
            sending: None,
        };
        let decision = Pick::Reject.decision();
        assert!(!decided(&offer, decision.clone(), false).contains(&Update::Status(Status::Running)));
        assert!(decided(&offer, decision, true).contains(&Update::Status(Status::Running)));
    }

    #[test]
    fn a_multiple_choice_answer_keeps_labels_with_a_comma_and_a_number_its_decimal_comma() {
        let fields = [
            Field {
                key: "k".into(),
                question: "Which?".into(),
                kind: FieldKind::Multiselect(vec![("Red, green".into(), "rg".into()), ("Blue".into(), "b".into())]),
            },
            Field {
                key: "n".into(),
                question: "How much?".into(),
                kind: FieldKind::Number(false),
            },
        ];
        let given = |question: &str, answer: &str| Answer {
            question: question.into(),
            answer: answer.into(),
        };
        assert_eq!(
            form_reply(
                &fields,
                &[given("Which?", "Red, green, Blue"), given("How much?", "1,5")]
            ),
            json!({"answer": {"k": ["rg", "b"], "n": 1.5}})
        );
    }
}
