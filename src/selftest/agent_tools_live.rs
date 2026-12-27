//! The `agent-tools-live` scenario: the installed Claude, Codex, OpenCode and Antigravity each call one of the app's
//! tools in a real turn. Needs signed-in CLIs and the network, so it runs only when named.

use std::rc::Rc;
use std::time::Duration;

use ide_process::tool;
use ide_thread::{EntryKind, Lane, Status, ToolStatus};
use ide_ui_agent::{Agent, AgentKey, AgentTab};

use super::agent::tab_of;
use super::{check, finish, give_up, helpers};

const NAME: &str = "agent-tools-live";
/// How long an agent may take to start, and for its turn.
const TURN: Duration = Duration::from_secs(120);
const TOOL: &str = "workspaces";
const ANTIGRAVITY: &str = "antigravity-acp";

pub(crate) fn run() {
    helpers::open_project(NAME, NAME, &[("notes.txt", "notes\n")], |_| {
        let installed = crate::mcp::folder().join(ide_mcp::PROGRAM);
        helpers::wait_until(
            move || installed.is_file() && crate::environment::get().is_some(),
            |ready| {
                if !ready {
                    return give_up(NAME, "the tools' program lies where agents start it");
                }
                use_installed();
                ask(
                    Agent::Claude,
                    ["Claude starts", "Claude calls the app's tool without a question"],
                    || {
                        ask(
                            Agent::Codex,
                            ["Codex starts", "Codex calls the app's tool without a question"],
                            || {
                                let names = ["OpenCode starts", "OpenCode calls the app's tool without a question"];
                                ask(Agent::OpenCode, names, || {
                                    let names = [
                                        "Antigravity starts",
                                        "Antigravity calls the app's tool without a question",
                                    ];
                                    ask(Agent::of_thread(ANTIGRAVITY), names, || finish(NAME));
                                });
                            },
                        );
                    },
                );
            },
        );
    });
}

/// Has the tabs start the Codex, OpenCode and Antigravity of this Mac, which a self-test otherwise never does.
fn use_installed() {
    let env = crate::environment::get().unwrap_or_default();
    let program = |name| tool::which(name, tool::var(env, "PATH"));
    ide_ui_agent::probe::set_test_codex(
        program("codex").map(|program| ide_codex::Launch::new(program, env.to_vec(), helpers::root(NAME))),
    );
    ide_ui_agent::probe::set_test_opencode(
        program("opencode").map(|program| ide_opencode::Launch::new(program, env.to_vec(), helpers::root(NAME))),
    );
    ide_ui_agent::probe::set_test_launch(program("agy").map(|program| {
        let args = vec!["acp".to_owned()];
        ide_acp::Launch::new(
            ANTIGRAVITY,
            "Antigravity",
            program,
            args,
            env.to_vec(),
            helpers::root(NAME),
        )
    }));
}

/// Has `agent` call the tool in a tab of its own; the names are those of the checks that it starts and calls it.
fn ask(agent: Agent, [starts, calls]: [&'static str; 2], then: impl FnOnce() + 'static) {
    let Some(controller) = helpers::window_of(&helpers::root(NAME)) else {
        return give_up(NAME, "the window is open");
    };
    let claude = agent == Agent::Claude;
    let Some(tab) = ide_ui_agent::open_agent(&ide_ui_agent::state(), &*controller, agent, None) else {
        return give_up(NAME, "the tab opens");
    };
    if claude {
        ide_ui_agent::probe::tab(&tab).use_model("haiku");
        ide_ui_agent::probe::tab(&tab).keep_remote_control_off();
    }
    let key = tab.key;
    let live = move || tab_of(key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).is_live() && rests(&tab));
    helpers::wait_within(TURN, live, move |live| {
        let Some(tab) = tab_of(key).filter(|_| live) else {
            check(starts, false, seen(key));
            return then();
        };
        ide_ui_agent::probe::tab(&tab).type_and_send(&format!(
            "Call the tool `{TOOL}` of the MCP server `{}` once, use no other tool, then reply with exactly one word: done.",
            ide_mcp::SERVER
        ));
        helpers::wait_within(
            TURN,
            move || tab_of(key).is_none_or(|tab| called(&tab).is_some() && rests(&tab)),
            move |_| {
                let status = tab_of(key).and_then(|tab| called(&tab));
                check(
                    calls,
                    status == Some(ToolStatus::Completed) && helpers::no_alert(),
                    format!("{status:?}: {}", seen(key)),
                );
                then();
            },
        );
    });
}

fn rests(tab: &Rc<AgentTab>) -> bool {
    tab.snapshot().status() == Status::Idle
}

/// How the call of the tool went, once there is one.
fn called(tab: &Rc<AgentTab>) -> Option<ToolStatus> {
    let thread = tab.snapshot();
    let entries = thread.entries(&Lane::Main).iter();
    entries.rev().find_map(|entry| match &entry.kind {
        EntryKind::ToolCall(call) if names_tool(call) => Some(call.status.clone()),
        _ => None,
    })
}

/// Whether `call` is one of the tool, by itself or in the code OpenCode runs its tools from.
fn names_tool(call: &ide_thread::ToolCall) -> bool {
    call.name.contains(TOOL) || call.title.contains(TOOL) || call.input.to_string().contains(TOOL)
}

fn seen(key: AgentKey) -> String {
    let Some(tab) = tab_of(key) else {
        return "the tab is gone".to_owned();
    };
    let shown = ide_ui_agent::probe::tab(&tab).inspect().visible.join(" | ");
    format!("{} {shown}", tab.problem_words().unwrap_or_default())
}
