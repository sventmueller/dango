//! The tools the app offers an agent. Names, descriptions and errors are English, as the agents' own tools are.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What a tool does, which decides whether the user is asked ([`crate::policy`]) and which switch turns it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Reads what the app shows.
    Read,
    /// Brings something in front of the user.
    Show,
    /// Starts, instructs or stops other agents.
    Agents,
    /// Asks the language servers.
    Code,
    /// Changes files through the language servers.
    CodeChanges,
    /// Uses the agent's browser tab.
    Browser,
    /// Runs a command, commits, pushes or restarts CI jobs.
    Effects,
}

impl Group {
    /// Whether its tools leave everything as it is.
    pub fn is_read_only(self) -> bool {
        matches!(self, Group::Read | Group::Show | Group::Code)
    }
}

/// Which groups the user switched on beside those that are always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offered {
    pub code: bool,
    pub browser: bool,
}

impl Default for Offered {
    fn default() -> Offered {
        Offered::ALL
    }
}

impl Offered {
    pub const ALL: Offered = Offered {
        code: true,
        browser: true,
    };

    fn has(self, group: Group) -> bool {
        match group {
            Group::Code | Group::CodeChanges => self.code,
            Group::Browser => self.browser,
            Group::Read | Group::Show | Group::Agents | Group::Effects => true,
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
    OneOf(&'static [&'static str]),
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

/// Every tool, in the order an agent lists them.
pub const TOOLS: &[Tool] = &[
    tool(
        "workspaces",
        Group::Read,
        "List the open workspaces with their agent threads, terminals and work orders, each with its id and state, and \
         what waits for the user. Start here for the ids the other tools take.",
        &[],
    ),
    tool(
        "read_thread",
        Group::Read,
        "Read an agent thread: its state, what it asks the user and its latest messages.",
        &[
            THREAD,
            takes(
                "messages",
                Kind::Number,
                "How many of the latest messages; 20 by default, at most 200.",
            ),
        ],
    ),
    tool(
        "wait_for_threads",
        Group::Read,
        "Wait until every named thread is done or one needs the user, then say where each stands. Use it instead of \
         reading threads again and again.",
        &[
            needs("threads", Kind::Texts, "The threads' ids."),
            takes(
                "seconds",
                Kind::Number,
                "How long at most; 600 by default, at most 3600.",
            ),
        ],
    ),
    tool(
        "read_terminal",
        Group::Read,
        "Read the last lines of a terminal.",
        &[needs("terminal", Kind::Text, "The terminal's id from `workspaces`.")],
    ),
    tool(
        "ci_status",
        Group::Read,
        "List the CI runs of the branch with their jobs.",
        &[WORKSPACE],
    ),
    tool(
        "ci_log",
        Group::Read,
        "Read the end of a CI job's log.",
        &[needs("job", Kind::Text, "The job's id from `ci_status`."), WORKSPACE],
    ),
    tool(
        "read_order",
        Group::Read,
        "Read a work order of the Software Factory: its stage, checks and changed files.",
        &[needs("order", Kind::Text, "The order's id from `workspaces`.")],
    ),
    tool(
        "show_file",
        Group::Show,
        "Open a file in the user's editor, at a line if you name one. Only when the user should look at it.",
        &[PATH, takes("line", Kind::Number, "The line to show, from 1.")],
    ),
    tool(
        "show_changes",
        Group::Show,
        "Show the user the uncommitted changes of a file as a diff.",
        &[PATH],
    ),
    tool(
        "start_thread",
        Group::Agents,
        "Start another coding agent on a task in a thread of its own, which the user sees beside yours. It knows \
         nothing of your conversation, so the prompt must stand on its own. Returns the thread's id; follow it with \
         `wait_for_threads`. At most three run at once, and an agent started this way cannot start others.",
        &[
            needs(
                "agent",
                Kind::Text,
                "The agent's id from `workspaces`, such as claude or codex.",
            ),
            needs("prompt", Kind::Text, "The whole task."),
            WORKSPACE,
        ],
    ),
    tool(
        "send_prompt",
        Group::Agents,
        "Send a message to a thread you started; it queues while the agent works.",
        &[THREAD, needs("text", Kind::Text, "The message.")],
    ),
    tool(
        "stop_thread",
        Group::Agents,
        "Stop the turn of a thread you started.",
        &[THREAD],
    ),
    tool(
        "hand_over",
        Group::Agents,
        "Hand your own task to another agent, when the user asks for it. The app opens a thread for it with your \
         conversation and your summary; stop working on the task afterwards.",
        &[
            needs("agent", Kind::Text, "The agent's id from `workspaces`."),
            needs(
                "summary",
                Kind::Text,
                "What the goal is, what is done, what was tried without success, and what comes next.",
            ),
        ],
    ),
    tool(
        "new_order",
        Group::Agents,
        "Put a work order into the Software Factory, which plans, builds and checks it in a worktree of its own; the \
         user accepts the result.",
        &[
            needs(
                "text",
                Kind::Text,
                "What it should achieve and how to tell; the first line is its title.",
            ),
            WORKSPACE,
        ],
    ),
    tool(
        "diagnostics",
        Group::Code,
        "List the errors and warnings the language servers report, for one file or the project. Quicker than a build \
         after an edit.",
        &[takes("path", Kind::Text, "The file; the whole project by default.")],
    ),
    tool(
        "definition",
        Group::Code,
        "Find where a symbol is defined, with the language server. Returns path:line:column: text.",
        &[PATH, LINE, SYMBOL, OCCURRENCE],
    ),
    tool(
        "references",
        Group::Code,
        "Find every use of a symbol, its declaration included, with the language server. More reliable than a text \
         search.",
        &[PATH, LINE, SYMBOL, OCCURRENCE],
    ),
    tool(
        "callers",
        Group::Code,
        "Find the functions that call a function, or with `outgoing` those it calls.",
        &[
            PATH,
            LINE,
            SYMBOL,
            OCCURRENCE,
            takes("outgoing", Kind::Flag, "List what it calls instead."),
        ],
    ),
    tool(
        "symbols",
        Group::Code,
        "Find functions, types and other symbols of the project by a part of their name.",
        &[needs("query", Kind::Text, "A part of the name.")],
    ),
    tool(
        "code_actions",
        Group::Code,
        "List the quick fixes and refactorings the language servers offer at a line, each with an id for \
         `apply_code_action`; a new listing replaces the ids.",
        &[
            PATH,
            LINE,
            takes("symbol", Kind::Text, "Narrows them to this name on the line."),
            OCCURRENCE,
        ],
    ),
    tool(
        "rename_symbol",
        Group::CodeChanges,
        "Rename a symbol in every file of the project with the language server, as one undoable step.",
        &[
            PATH,
            LINE,
            SYMBOL,
            OCCURRENCE,
            needs("new_name", Kind::Text, "The new name."),
        ],
    ),
    tool(
        "apply_code_action",
        Group::CodeChanges,
        "Apply a code action `code_actions` listed. One that needs a server command is refused.",
        &[needs("id", Kind::Number, "Its id.")],
    ),
    tool(
        "browser_open",
        Group::Browser,
        "Open a page in your own browser tab, which the user can watch. It shares no logins with the user's tabs. The \
         user is asked once for each site beyond this Mac.",
        &[needs("url", Kind::Text, "The address, such as http://localhost:5173.")],
    ),
    tool(
        "browser_read",
        Group::Browser,
        "Read the page: its text and the elements you can use, each with an id for `browser_click` and `browser_type`.",
        &[],
    ),
    tool(
        "browser_click",
        Group::Browser,
        "Click an element of the page.",
        &[ELEMENT],
    ),
    tool(
        "browser_type",
        Group::Browser,
        "Fill a field of the page, replacing what it holds, or choose the option of a list.",
        &[
            ELEMENT,
            needs("text", Kind::Text, "The text."),
            takes("submit", Kind::Flag, "Submit its form afterwards."),
        ],
    ),
    tool(
        "browser_scroll",
        Group::Browser,
        "Scroll the page by about a screen.",
        &[needs("direction", Kind::OneOf(&["up", "down"]), "Where to.")],
    ),
    tool(
        "browser_screenshot",
        Group::Browser,
        "Take a picture of the visible part of the page, to check how it looks or to prove that it works.",
        &[],
    ),
    tool(
        "browser_console",
        Group::Browser,
        "List the errors and messages the page wrote to its console since it loaded.",
        &[],
    ),
    tool(
        "run_in_terminal",
        Group::Effects,
        "Open a terminal the user sees and run a command in it, such as a development server that should outlive your \
         turn. The user is asked each time; use your own shell for everything else.",
        &[needs("command", Kind::Text, "The command line."), WORKSPACE],
    ),
    tool(
        "commit",
        Group::Effects,
        "Commit every change of the workspace after a check for secrets. The user is asked each time.",
        &[needs("message", Kind::Text, "The commit message."), WORKSPACE],
    ),
    tool(
        "push",
        Group::Effects,
        "Push the branch. The user is asked each time.",
        &[WORKSPACE],
    ),
    tool(
        "rerun_ci",
        Group::Effects,
        "Run the failed jobs of a CI run again. The user is asked each time.",
        &[needs("run", Kind::Text, "The run's id from `ci_status`."), WORKSPACE],
    ),
];

/// The tool called `name`.
pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The tools of the groups that are `offered`.
pub fn offered(offered: Offered) -> impl Iterator<Item = &'static Tool> {
    TOOLS.iter().filter(move |tool| offered.has(tool.group))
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
                "openWorldHint": matches!(self.group, Group::Browser | Group::Effects),
            },
        })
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
            Kind::OneOf(values) => json!({"type": "string", "enum": values}),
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
            Kind::OneOf(values) => value.as_str().is_some_and(|value| values.contains(&value)),
        }
    }

    fn name(self) -> String {
        match self {
            Kind::Text => "a string".to_owned(),
            Kind::Number => "a whole number".to_owned(),
            Kind::Flag => "true or false".to_owned(),
            Kind::Texts => "a list of strings".to_owned(),
            Kind::OneOf(values) => format!("one of {}", values.join(", ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_fit_every_agent() {
        for (at, tool) in TOOLS.iter().enumerate() {
            assert!(TOOLS[..at].iter().all(|other| other.name != tool.name), "{}", tool.name);
            assert!(
                tool.name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{}",
                tool.name
            );
        }
    }

    #[test]
    fn no_tool_answers_a_request_accepts_an_order_or_trusts_a_folder() {
        for word in ["answer", "approve", "accept", "trust", "allow", "setting"] {
            assert!(TOOLS.iter().all(|tool| !tool.name.contains(word)), "{word}");
        }
    }

    #[test]
    fn a_switched_off_group_is_not_listed() {
        let names = |on: Offered| offered(on).map(|tool| tool.name).collect::<Vec<_>>();
        let plain = names(Offered {
            code: false,
            browser: false,
        });
        assert!(plain.contains(&"start_thread") && plain.contains(&"push"));
        assert!(!plain.contains(&"rename_symbol") && !plain.contains(&"browser_open"));
        assert_eq!(names(Offered::ALL).len(), TOOLS.len());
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
