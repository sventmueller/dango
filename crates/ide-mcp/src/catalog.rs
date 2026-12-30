//! The tools the app offers an agent. Names, descriptions and errors are English, as the agents' own tools are.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod agents;
mod browser;
mod code;
mod connectors;
mod effects;
mod mac;
mod reading;
mod running;
mod servers;

/// What a tool does, which decides whether the user is asked ([`crate::policy`]) and which switch turns it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Reads what the app shows.
    Read,
    /// Brings something in front of the user.
    Show,
    /// Sends the user a notification.
    Notify,
    /// Starts, instructs or stops other agents.
    Agents,
    /// Asks the language servers.
    Code,
    /// Changes files through the language servers.
    CodeChanges,
    /// Uses the agent's browser tab.
    Browser,
    /// Runs the tests and programs of the project, also in the debugger.
    Running,
    /// Runs a command, commits, pushes or restarts CI jobs.
    Effects,
    /// Finds and uses the services the user connected.
    Connectors,
    /// Looks at and uses other apps of the user's Mac.
    Mac,
}

impl Group {
    /// Whether its tools leave everything as it is.
    pub fn is_read_only(self) -> bool {
        matches!(self, Group::Read | Group::Show | Group::Notify | Group::Code)
    }
}

/// Which groups the user switched on beside those that are always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offered {
    pub code: bool,
    pub browser: bool,
    pub running: bool,
    /// Only where the user switched it on and the server can do it.
    pub mac: bool,
}

impl Default for Offered {
    fn default() -> Offered {
        Offered {
            code: true,
            browser: true,
            running: true,
            mac: false,
        }
    }
}

impl Offered {
    pub const ALL: Offered = Offered {
        code: true,
        browser: true,
        running: true,
        mac: true,
    };

    fn has(self, group: Group) -> bool {
        match group {
            Group::Code | Group::CodeChanges => self.code,
            Group::Browser => self.browser,
            Group::Running => self.running,
            Group::Mac => self.mac,
            Group::Read | Group::Show | Group::Notify | Group::Agents | Group::Effects | Group::Connectors => true,
        }
    }
}

/// A tool as an agent sees it.
#[derive(Debug, Clone, Copy)]
pub struct Tool {
    pub name: &'static str,
    pub group: Group,
    pub description: &'static str,
    /// Its arguments: name, type, whether it is required, description.
    arguments: &'static [Argument],
}

#[derive(Debug, Clone, Copy)]
struct Argument {
    name: &'static str,
    kind: Kind,
    required: bool,
    description: &'static str,
}

#[derive(Debug, Clone, Copy)]
enum Kind {
    Text,
    Number,
    Flag,
    Texts,
    /// A whole number that may be below zero.
    Signed,
    /// Fields of a page with their texts.
    Fields,
    OneOf(&'static [&'static str]),
    /// Fields another tool names.
    Object,
}

const fn needs(name: &'static str, kind: Kind, description: &'static str) -> Argument {
    Argument {
        name,
        kind,
        required: true,
        description,
    }
}

const fn takes(name: &'static str, kind: Kind, description: &'static str) -> Argument {
    Argument {
        name,
        kind,
        required: false,
        description,
    }
}

const WORKSPACE: Argument = takes(
    "workspace",
    Kind::Text,
    "The workspace's id from `workspaces`; your own by default.",
);
const THREAD: Argument = needs(
    "thread",
    Kind::Text,
    "The thread's id from `workspaces` or `start_thread`.",
);
const PATH: Argument = needs("path", Kind::Text, "The file, absolute or from your working folder.");
const SERVER: Argument = takes(
    "server",
    Kind::Text,
    "The id of another server of the user's from `servers`, to use what is connected there; this one by default.",
);
const PROJECT: Argument = takes(
    "project",
    Kind::Text,
    "With `server`: the id of one of its projects from `servers`.",
);
const LINE: Argument = needs("line", Kind::Number, "The line the symbol is on, from 1.");
const SYMBOL: Argument = needs("symbol", Kind::Text, "The name exactly as written on that line.");
const OCCURRENCE: Argument = takes(
    "occurrence",
    Kind::Number,
    "Which occurrence on the line, from 1; 1 by default.",
);
const ELEMENT: Argument = needs(
    "element",
    Kind::Text,
    "The element's id from the last `browser_read`, such as e12.",
);

const fn tool(name: &'static str, group: Group, description: &'static str, arguments: &'static [Argument]) -> Tool {
    Tool {
        name,
        group,
        description,
        arguments,
    }
}

const LISTS: [&[Tool]; 9] = [
    reading::TOOLS,
    agents::TOOLS,
    code::TOOLS,
    browser::TOOLS,
    running::TOOLS,
    effects::TOOLS,
    connectors::TOOLS,
    servers::TOOLS,
    mac::TOOLS,
];

/// The tool that finds the actions of connected services.
const FINDS: &str = "find_connector_tools";
/// Where the listed tool carries the services connected for the agent, for what it reads of the server as a whole.
const KNOWN: &str = "editor/connected";

/// The services connected for the agent, as its `listed` tools carry them.
pub fn known(listed: &[Value]) -> Option<&str> {
    listed.iter().find_map(|tool| tool["_meta"][KNOWN].as_str())
}

/// Every tool, in the order an agent lists them.
pub fn all() -> impl Iterator<Item = &'static Tool> {
    LISTS.into_iter().flatten()
}

/// The tool called `name`.
pub fn find(name: &str) -> Option<&'static Tool> {
    all().find(|tool| tool.name == name)
}

/// The tools of the groups that are `offered`.
pub fn offered(offered: Offered) -> impl Iterator<Item = &'static Tool> {
    all().filter(move |tool| offered.has(tool.group))
}

impl Tool {
    /// The JSON Schema of its arguments.
    pub fn schema(&self) -> Value {
        let properties: serde_json::Map<String, Value> = (self.arguments.iter())
            .map(|argument| (argument.name.to_owned(), argument.schema()))
            .collect();
        let required: Vec<&str> = (self.arguments.iter())
            .filter(|argument| argument.required)
            .map(|argument| argument.name)
            .collect();
        json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
    }

    /// The tool as `tools/list` names it.
    pub fn listed(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": self.schema(),
            "annotations": {
                "readOnlyHint": self.group.is_read_only(),
                "destructiveHint": self.group == Group::Effects,
                "openWorldHint": matches!(
                    self.group,
                    Group::Browser | Group::Running | Group::Effects | Group::Connectors | Group::Mac
                ),
            },
        })
    }

    /// The same with `known`, the services connected for the agent, where this is the tool that finds their actions.
    pub fn listed_knowing(&self, known: Option<&str>) -> Value {
        let mut listed = self.listed();
        if let Some(known) = known.filter(|_| self.name == FINDS) {
            listed["description"] = format!("{known} {}", self.description).into();
            listed["_meta"] = json!({KNOWN: known});
        }
        listed
    }

    /// Why `arguments` do not fit the tool, for the agent to mend; `None` when they do.
    pub fn misfit(&self, arguments: &Value) -> Option<String> {
        let empty = serde_json::Map::new();
        let given = match arguments {
            Value::Null => &empty,
            Value::Object(given) => given,
            _ => return Some("arguments must be an object".to_owned()),
        };
        if let Some(missing) = self
            .arguments
            .iter()
            .find(|a| a.required && !given.contains_key(a.name))
        {
            return Some(format!("`{}` is missing", missing.name));
        }
        given.iter().find_map(|(name, value)| {
            let Some(argument) = self.arguments.iter().find(|a| a.name == name) else {
                return Some(format!("{} takes no `{name}`", self.name));
            };
            (!argument.kind.fits(value)).then(|| format!("`{name}` must be {}", argument.kind.name()))
        })
    }
}

impl Argument {
    fn schema(&self) -> Value {
        let mut schema = match self.kind {
            Kind::Text => json!({"type": "string"}),
            Kind::Number => json!({"type": "integer", "minimum": 0}),
            Kind::Flag => json!({"type": "boolean"}),
            Kind::Texts => json!({"type": "array", "items": {"type": "string"}, "minItems": 1}),
            Kind::Signed => json!({"type": "integer"}),
            Kind::Fields => json!({
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {"element": {"type": "string"}, "text": {"type": "string"}},
                    "required": ["element", "text"],
                    "additionalProperties": false,
                },
                "minItems": 1,
            }),
            Kind::OneOf(values) => json!({"type": "string", "enum": values}),
            Kind::Object => json!({"type": "object", "additionalProperties": true}),
        };
        if let Some(schema) = schema.as_object_mut() {
            schema.insert("description".to_owned(), self.description.into());
        }
        schema
    }
}

impl Kind {
    fn fits(self, value: &Value) -> bool {
        match self {
            Kind::Text => value.is_string(),
            Kind::Number => value.is_u64(),
            Kind::Flag => value.is_boolean(),
            Kind::Texts => (value.as_array()).is_some_and(|all| !all.is_empty() && all.iter().all(Value::is_string)),
            Kind::Signed => value.is_i64(),
            Kind::Fields => (value.as_array()).is_some_and(|all| !all.is_empty() && all.iter().all(is_field)),
            Kind::OneOf(values) => value.as_str().is_some_and(|value| values.contains(&value)),
            Kind::Object => value.is_object(),
        }
    }

    fn name(self) -> String {
        match self {
            Kind::Text => "a string".to_owned(),
            Kind::Number => "a whole number".to_owned(),
            Kind::Flag => "true or false".to_owned(),
            Kind::Texts => "a list of strings".to_owned(),
            Kind::Signed => "a whole number, also below zero".to_owned(),
            Kind::Fields => "a list of objects with `element` and `text`".to_owned(),
            Kind::OneOf(values) => format!("one of {}", values.join(", ")),
            Kind::Object => "an object".to_owned(),
        }
    }
}

fn is_field(value: &Value) -> bool {
    value.as_object().is_some_and(|field| field.len() == 2) && value["element"].is_string() && value["text"].is_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_fit_every_agent() {
        for (at, tool) in all().enumerate() {
            assert!(all().take(at).all(|other| other.name != tool.name), "{}", tool.name);
            assert!(
                tool.name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{}",
                tool.name
            );
        }
    }

    #[test]
    fn no_tool_answers_a_request_accepts_an_order_or_trusts_a_folder() {
        for word in ["answer", "approve", "accept", "decide", "trust", "allow", "setting"] {
            assert!(all().all(|tool| !tool.name.contains(word)), "{word}");
        }
    }

    #[test]
    fn a_switched_off_group_is_not_listed() {
        let names = |on: Offered| offered(on).map(|tool| tool.name).collect::<Vec<_>>();
        let plain = names(Offered {
            code: false,
            browser: false,
            running: false,
            mac: false,
        });
        assert!(plain.contains(&"start_thread") && plain.contains(&"push"));
        assert!(!plain.contains(&"rename_symbol") && !plain.contains(&"browser_open"));
        assert_eq!(names(Offered::ALL).len(), all().count());
    }

    #[test]
    fn arguments_are_checked_by_name_and_type() {
        let definition = find("definition").unwrap();
        let whole = json!({"path": "a.rs", "line": 3, "symbol": "x"});
        assert_eq!(definition.misfit(&whole), None);
        assert_eq!(definition.misfit(&Value::Null).unwrap(), "`path` is missing");
        let wrong = json!({"path": "a.rs", "line": "3", "symbol": "x"});
        assert_eq!(definition.misfit(&wrong).unwrap(), "`line` must be a whole number");
        let more = json!({"path": "a.rs", "line": 3, "symbol": "x", "column": 1});
        assert_eq!(definition.misfit(&more).unwrap(), "definition takes no `column`");
        let scroll = find("browser_scroll").unwrap();
        assert_eq!(
            scroll.misfit(&json!({"direction": "left"})).unwrap(),
            "`direction` must be one of up, down"
        );
        assert_eq!(find("workspaces").unwrap().misfit(&Value::Null), None);
        let form = find("browser_fill_form").unwrap();
        assert_eq!(form.misfit(&json!({"fields": [{"element": "e1", "text": "a"}]})), None);
        assert!(
            form.misfit(&json!({"fields": [{"element": "e1", "text": 1}]}))
                .is_some()
        );
        assert!(form.misfit(&json!({"fields": [{"element": "e1"}]})).is_some());
        let mouse = find("browser_mouse").unwrap();
        assert_eq!(
            mouse.misfit(&json!({"action": "wheel", "x": 1, "y": 1, "down": -200})),
            None
        );
    }

    #[test]
    fn a_listed_tool_says_what_it_needs_and_whether_it_changes_anything() {
        let listed = find("push").unwrap().listed();
        assert_eq!(listed["annotations"]["readOnlyHint"], false);
        assert_eq!(listed["annotations"]["destructiveHint"], true);
        assert_eq!(listed["inputSchema"]["required"], json!([]));
        assert_eq!(
            find("definition").unwrap().listed()["annotations"]["readOnlyHint"],
            true
        );
    }
}
