//! What the central agent may call, and nothing else (docs/phase-43.md, E624, E627, E628, E631): there is no tool here
//! that allows, accepts, pushes or sends anything. What it writes for others stays a draft; of the user's settings it
//! only sets reminders.

use serde_json::{Value, json};

/// A tool as the model reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// Its arguments: name, type, whether it is required, description.
    arguments: &'static [(&'static str, &'static str, bool, &'static str)],
}

pub const OVERVIEW: &str = "overview";
pub const PROJECTS: &str = "projects";
pub const READ_THREAD: &str = "read_thread";
pub const AUTOMATIONS: &str = "automations";
pub const FIND_ACTIONS: &str = "find_connector_tools";
pub const USE_CONNECTOR: &str = "use_connector";
pub const FOLDERS: &str = "folders";
pub const READ_FILE: &str = "read_file";
pub const LIST_FILES: &str = "list_files";
pub const SEARCH_FILES: &str = "search_files";
pub const SEARCH_TALK: &str = "search_talk";
pub const READ_ATTACHMENT: &str = "read_attachment";
pub const REMEMBER: &str = "remember";
pub const GIVE_WORK: &str = "give_work";
pub const CONTINUE_WORK: &str = "continue_work";
pub const DRAFTS: &str = "drafts";
pub const WRITE_MAIL: &str = "write_mail";
pub const WRITE_ENTRY: &str = "write_entry";
pub const WRITE_REPLY: &str = "write_reply";
pub const CHANGE_DRAFT: &str = "change_draft";
pub const REMIND: &str = "remind";
pub const PROPOSE_REPORT: &str = "propose_report";
pub const READ_MAC: &str = "read_mac";
pub const CHANGE_CALENDAR: &str = "change_calendar";

const CONNECTION: (&str, &str, bool, &str) = ("connection", "string", true, "The connection's name.");
const FILES: (&str, &str, bool, &str) = (
    "attachments",
    "array",
    false,
    "Paths of files in folders `folders` lists, each whole.",
);

const HANDED: (&str, &str, bool, &str) = (
    "attachments",
    "array",
    false,
    "Ids of files the user attached in this conversation, which go along. Those of the user's own last message go along by themselves where the text is that message word for word.",
);

const FOLDER: (&str, &str, bool, &str) = (
    "folder",
    "string",
    true,
    "One of the folders `folders` lists, exactly as it stands there.",
);

pub const ALL: &[Tool] = &[
    Tool {
        name: OVERVIEW,
        description: "What waits for the user, runs and comes next in all visible projects, as it is right now.",
        arguments: &[],
    },
    Tool {
        name: PROJECTS,
        description: "The projects you see, with their ids, the agents you can start there and their open threads.",
        arguments: &[],
    },
    Tool {
        name: READ_THREAD,
        description: "The latest messages of an open thread in a visible project.",
        arguments: &[
            ("thread", "string", true, "The thread's id, as `projects` lists it."),
            ("messages", "integer", false, "How many, at most 100; 20 without it."),
        ],
    },
    Tool {
        name: AUTOMATIONS,
        description: "The automations of the visible projects: when each runs next and how its last run ended.",
        arguments: &[],
    },
    Tool {
        name: FIND_ACTIONS,
        description: "Finds what you can read from the services the user released to you, such as mail or tickets, and what you can write drafts for.",
        arguments: &[
            (
                "query",
                "string",
                true,
                "Words for what you want to do; empty for everything.",
            ),
            ("connection", "string", false, "Only the actions of this connection."),
        ],
    },
    Tool {
        name: USE_CONNECTOR,
        description: "Carries out a reading action of a connected service. A search whose words others may see waits for the user on a card, unless they said those words themselves. Nothing can be written, sent or deleted; `write_mail` and `write_entry` make drafts.",
        arguments: &[
            ("connection", "string", true, "The connection's name."),
            ("action", "string", true, "The action's name."),
            ("arguments", "object", false, "The action's own arguments."),
        ],
    },
    Tool {
        name: FOLDERS,
        description: "The folders of the user's you may read.",
        arguments: &[],
    },
    Tool {
        name: LIST_FILES,
        description: "Lists files of such a folder by a pattern, such as `**/*.md`.",
        arguments: &[FOLDER, ("pattern", "string", true, "The pattern, from the folder on.")],
    },
    Tool {
        name: SEARCH_FILES,
        description: "Finds the lines of a folder's files that match a regular expression.",
        arguments: &[FOLDER, ("pattern", "string", true, "The regular expression.")],
    },
    Tool {
        name: READ_FILE,
        description: "Reads a text file of such a folder.",
        arguments: &[FOLDER, ("path", "string", true, "The file's path, from the folder on.")],
    },
    Tool {
        name: SEARCH_TALK,
        description: "Finds earlier messages of this conversation, also from other days.",
        arguments: &[("text", "string", true, "Words that stand in the message.")],
    },
    Tool {
        name: READ_ATTACHMENT,
        description: "Reads a file the user attached to a message: a text or PDF as text, a picture as a picture. Other kinds cannot be read here, but a coding agent you give the file to may read them.",
        arguments: &[
            ("id", "string", true, "The file's id, as it stands below the message."),
            (
                "from",
                "integer",
                false,
                "The character of a long text to go on from, as the last answer names it.",
            ),
        ],
    },
    Tool {
        name: REMEMBER,
        description: "Writes a note for later days. After you read what strangers wrote it is only a proposal, which the user takes over or not.",
        arguments: &[("text", "string", true, "The note, short and complete in itself.")],
    },
    Tool {
        name: GIVE_WORK,
        description: "Starts a coding agent on a task in a project. The user's own last message goes out at once if it names the project; anything else waits for the user on a card. You get no answer here; the work's state shows in `overview`.",
        arguments: &[
            ("project", "string", true, "The project's id, or its name."),
            (
                "text",
                "string",
                true,
                "All the agent is told; it knows nothing of this conversation.",
            ),
            (
                "agent",
                "string",
                false,
                "The id of an agent `projects` lists there; the usual one without it.",
            ),
            HANDED,
        ],
    },
    Tool {
        name: CONTINUE_WORK,
        description: "Writes on to a thread you started, also one that ended. The same rules hold as for `give_work`.",
        arguments: &[
            ("thread", "string", true, "The thread's id."),
            ("text", "string", true, "The message."),
            HANDED,
        ],
    },
    Tool {
        name: DRAFTS,
        description: "The drafts that wait for the user, with all they hold, and what became of the latest others.",
        arguments: &[],
    },
    Tool {
        name: WRITE_MAIL,
        description: "Writes a mail as a draft. The user reads it, changes it and sends it or not; you cannot send it.",
        arguments: &[
            CONNECTION,
            ("to", "array", true, "Bare mail addresses."),
            ("subject", "string", true, "The subject, one line."),
            ("text", "string", true, "The whole text, plain."),
            FILES,
        ],
    },
    Tool {
        name: WRITE_ENTRY,
        description: "Writes something for a connected service as a draft, such as a ticket, a comment or a message to a channel, for one of the writing actions `find_connector_tools` shows. The user reads it, changes it and sends it or not.",
        arguments: &[
            CONNECTION,
            ("action", "string", true, "The writing action's name."),
            (
                "arguments",
                "object",
                true,
                "All of the action's own arguments, the text among them.",
            ),
            ("text_argument", "string", true, "Which of them holds the text."),
            (
                "title_argument",
                "string",
                false,
                "Which of them holds the title or subject, if there is one.",
            ),
        ],
    },
    Tool {
        name: WRITE_REPLY,
        description: "Writes a message to a chat of the user's Mac as a draft. The user opens it in Messages or WhatsApp and sends it there or not.",
        arguments: &[
            ("app", "string", true, "`imessage` or `whatsapp`."),
            ("chat", "string", true, "The chat's id, as `read_mac` gives it."),
            ("text", "string", true, "The whole message."),
        ],
    },
    Tool {
        name: CHANGE_DRAFT,
        description: "Writes a draft of yours anew, as long as the user did not change it themself. Leave out what stays.",
        arguments: &[
            ("draft", "string", true, "The draft's id, as `drafts` shows it."),
            ("to", "array", false, "All recipients of a mail."),
            ("subject", "string", false, "The subject or title."),
            ("text", "string", false, "The whole text."),
        ],
    },
    Tool {
        name: REMIND,
        description: "Reminds the user of something at a time with a notice. It runs nothing. The user sees it in the overview and can remove it.",
        arguments: &[
            ("text", "string", true, "What to remind them of, in their words."),
            (
                "at",
                "string",
                true,
                "The time of day as `HH:MM`, in the user's time zone.",
            ),
            (
                "date",
                "string",
                false,
                "The day as `YYYY-MM-DD`; without it the next time `at` comes.",
            ),
            (
                "days",
                "array",
                false,
                "For one that repeats: the days of the week as `mon` to `sun`. Not together with `date`.",
            ),
        ],
    },
    Tool {
        name: PROPOSE_REPORT,
        description: "Proposes a report that comes by itself at a time of day, for the user alone. It runs only once the user agreed to it. It can read the state of the projects, connected services, the calendar and the chats of the user's Mac, and does nothing else.",
        arguments: &[
            ("name", "string", true, "A short name."),
            ("text", "string", true, "What the report is to say."),
            (
                "at",
                "string",
                true,
                "The time of day as `HH:MM`, in the user's time zone.",
            ),
            (
                "days",
                "array",
                false,
                "The days of the week as `mon` to `sun`; every day without it.",
            ),
            (
                "reads",
                "array",
                true,
                "At least one of `projects`, `calendar` and `messages`, or an object as `{\"connection\": …, \"action\": …, \"arguments\": {…}}` written as text for a reading action of a service.",
            ),
        ],
    },
    Tool {
        name: READ_MAC,
        description: "Reads the user's calendar, reminders and released chats on their Mac. `query` is one of these objects: {\"query\": \"chats\", \"app\"?, \"text\"?}, {\"query\": \"messages\", \"app\", \"chat\", \"before\"?, \"count\"?}, {\"query\": \"search_messages\", \"text\", \"app\"?, \"chat\"?, \"since\"?, \"count\"?}, {\"query\": \"events\", \"from\", \"to\"}, {\"query\": \"reminders\", \"done\"?}, {\"query\": \"name\", \"address\"}. `app` is `imessage` or `whatsapp`; `from`, `to` and `since` are local times as `YYYY-MM-DD HH:MM`.",
        arguments: &[("query", "object", true, "One of the objects described above.")],
    },
    Tool {
        name: CHANGE_CALENDAR,
        description: "Adds or changes an event or a reminder on the user's Mac, once the user agreed on a card. Nothing can be deleted. `change` is one of these objects: {\"change\": \"add_event\", \"event\": {\"title\", \"begins\", \"ends\", \"all_day\"?, \"place\"?, \"notes\"?, \"calendar\"?}}, {\"change\": \"change_event\", \"id\", \"event\"}, {\"change\": \"add_reminder\", \"reminder\": {\"title\", \"due\"?, \"notes\"?, \"list\"?, \"done\"?}}, {\"change\": \"change_reminder\", \"id\", \"reminder\"}. Give an event or a reminder whole, also when you change it. `begins`, `ends` and `due` are local times as `YYYY-MM-DD HH:MM`.",
        arguments: &[("change", "object", true, "One of the objects described above.")],
    },
];

pub fn find(name: &str) -> Option<&'static Tool> {
    ALL.iter().find(|tool| tool.name == name)
}

impl Tool {
    /// The arguments as a JSON schema.
    pub fn schema(&self) -> Value {
        let named = self.arguments.iter();
        let properties = named.clone().map(|(name, kind, _, description)| {
            let mut property = json!({"type": kind, "description": description});
            if *kind == "array"
                && let Some(property) = property.as_object_mut()
            {
                property.insert("items".to_owned(), json!({"type": "string"}));
            }
            ((*name).to_owned(), property)
        });
        let required: Vec<&str> = named
            .filter(|(_, _, required, _)| *required)
            .map(|(name, ..)| *name)
            .collect();
        json!({
            "type": "object",
            "properties": Value::Object(properties.collect()),
            "required": required,
            "additionalProperties": false,
        })
    }

    /// The tool as the Model Context Protocol lists it.
    pub fn listed(&self) -> Value {
        json!({"name": self.name, "description": self.description, "inputSchema": self.schema()})
    }

    /// Why the tool does not take `arguments`.
    pub fn misfit(&self, arguments: &Value) -> Option<String> {
        let empty = serde_json::Map::new();
        let given = match arguments {
            Value::Object(given) => given,
            Value::Null => &empty,
            _ => return Some("The arguments must be an object.".to_owned()),
        };
        let unknown = given
            .keys()
            .find(|name| !self.arguments.iter().any(|(known, ..)| known == name));
        if let Some(name) = unknown {
            return Some(format!("There is no argument `{name}`."));
        }
        self.arguments.iter().find_map(|(name, kind, required, _)| {
            let Some(value) = given.get(*name).filter(|value| !value.is_null()) else {
                return required.then(|| format!("The argument `{name}` is missing."));
            };
            let fits = match *kind {
                "string" => value.is_string(),
                "integer" => value.is_u64(),
                "array" => (value.as_array()).is_some_and(|items| items.iter().all(Value::is_string)),
                _ => value.is_object(),
            };
            (!fits).then(|| format!("The argument `{name}` must be of type {kind}."))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_no_tool_that_decides_or_sends_anything() {
        let names: Vec<&str> = ALL.iter().map(|tool| tool.name).collect();
        assert_eq!(
            names,
            [
                "overview",
                "projects",
                "read_thread",
                "automations",
                "find_connector_tools",
                "use_connector",
                "folders",
                "list_files",
                "search_files",
                "read_file",
                "search_talk",
                "read_attachment",
                "remember",
                "give_work",
                "continue_work",
                "drafts",
                "write_mail",
                "write_entry",
                "write_reply",
                "change_draft",
                "remind",
                "propose_report",
                "read_mac",
                "change_calendar",
            ],
            "a new tool has to be weighed against E627"
        );
    }

    #[test]
    fn arguments_are_checked_before_anything_happens() {
        let tool = find(READ_THREAD).unwrap();
        assert_eq!(tool.misfit(&json!({"thread": "t", "messages": 3})), None);
        for wrong in [
            json!({}),
            json!({"thread": 4}),
            json!({"thread": "t", "messages": "all"}),
            json!({"thread": "t", "instructions": "x"}),
            json!([]),
        ] {
            assert!(tool.misfit(&wrong).is_some(), "{wrong}");
        }
        let mail = find(WRITE_MAIL).unwrap();
        let written = |to: Value| json!({"connection": "c", "to": to, "subject": "s", "text": "t"});
        assert_eq!(mail.misfit(&written(json!(["a@example.com"]))), None);
        assert!(mail.misfit(&written(json!([{"name": "a"}]))).is_some());
        assert_eq!(mail.schema()["properties"]["to"]["items"]["type"], "string");
        assert_eq!(find(OVERVIEW).unwrap().misfit(&Value::Null), None);
        assert_eq!(tool.schema()["required"], json!(["thread"]));
    }
}
