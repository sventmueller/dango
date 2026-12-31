//! The real agents in their hull with a stand-in for the model (docs/phase-42.md, E647). `REAL_AGENTS` names the
//! programs, for example `claude=/path,codex=/path,opencode=/path`; without it nothing runs.

use ide_agent::stub::Seen;
use serde_json::{Value, json};

use super::*;
use crate::limited::order_tools::tests::Fixture;

/// The tools that read, change or run something by themselves, in the words of the three agents.
const OWN: &[&str] = &[
    "Bash",
    "Read",
    "Write",
    "Edit",
    "bash",
    "read",
    "write",
    "edit",
    "shell",
    "shell_command",
    "exec_command",
    "apply_patch",
];

fn programs() -> Vec<(Agent, PathBuf)> {
    let named = std::env::var("REAL_AGENTS").expect("REAL_AGENTS names the programs");
    let of = |entry: &str| {
        let (agent, program) = entry.split_once('=').expect("agent=program");
        (Agent::of(agent).expect("one of the three"), PathBuf::from(program))
    };
    named.split(',').map(of).collect()
}

fn name(tool: &Value) -> Option<&str> {
    tool["name"].as_str().or_else(|| tool["function"]["name"].as_str())
}

fn offered(asked: &Value) -> Vec<String> {
    let tools = asked["tools"].as_array().into_iter().flatten();
    // Codex lists the tools of a server below one entry for it.
    let inner = |tool: &Value| tool["tools"].as_array().cloned().unwrap_or_default();
    let all = tools.flat_map(|tool| std::iter::once(tool.clone()).chain(inner(tool)));
    all.filter_map(|tool| name(&tool).map(str::to_owned)).collect()
}

/// What the tools said so far.
fn results(asked: &Value) -> Vec<String> {
    let entries = [&asked["messages"], &asked["input"]];
    let entries = entries.into_iter().filter_map(Value::as_array).flatten();
    let parts = entries.flat_map(|entry| match entry["content"].as_array() {
        Some(parts) if entry["role"] == "user" => parts.clone(),
        _ => vec![entry.clone()],
    });
    let is_result = |part: &Value| {
        part["type"] == "tool_result" || part["type"] == "function_call_output" || part["role"] == "tool"
    };
    parts.filter(is_result).map(|part| part.to_string()).collect()
}

/// The answer that calls `call`, or without one says that all is done.
fn answer(agent: Agent, step: usize, call: Option<(String, Value)>) -> Answer {
    let events = match agent {
        Agent::Claude => {
            let (block, delta, stop) = match call {
                Some((name, input)) => (
                    json!({"type": "tool_use", "id": format!("toolu_{step}"), "name": name, "input": {}}),
                    json!({"type": "input_json_delta", "partial_json": input.to_string()}),
                    "tool_use",
                ),
                None => (
                    json!({"type": "text", "text": ""}),
                    json!({"type": "text_delta", "text": "done"}),
                    "end_turn",
                ),
            };
            let message = json!({"id": format!("msg_{step}"), "type": "message", "role": "assistant", "model": "vendor/m-1.5",
                "content": [], "stop_reason": null, "stop_sequence": null,
                "usage": {"input_tokens": 1, "output_tokens": 1}});
            vec![
                json!({"type": "message_start", "message": message}),
                json!({"type": "content_block_start", "index": 0, "content_block": block}),
                json!({"type": "content_block_delta", "index": 0, "delta": delta}),
                json!({"type": "content_block_stop", "index": 0}),
                json!({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null},
                    "usage": {"output_tokens": 1}}),
                json!({"type": "message_stop"}),
            ]
        }
        Agent::Codex => {
            let item = match call {
                // Codex keeps the tools of a server in a space of their own.
                Some((name, input)) if name.ends_with("_connector") => json!({"type": "function_call",
                    "id": format!("f{step}"), "call_id": format!("c{step}"), "namespace": "mcp__services",
                    "name": name, "arguments": input.to_string()}),
                Some((name, input)) => {
                    json!({"type": "function_call", "id": format!("f{step}"), "call_id": format!("c{step}"), "name": name,
                    "arguments": input.to_string()})
                }
                None => json!({"type": "message", "role": "assistant", "id": "m1",
                    "content": [{"type": "output_text", "text": "done"}]}),
            };
            vec![
                json!({"type": "response.output_item.done", "output_index": 0, "item": item}),
                json!({"type": "response.completed", "response": {"id": "r1",
                    "usage": {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2}}}),
            ]
        }
        Agent::OpenCode => {
            let (delta, finish) = match call {
                Some((name, input)) => (
                    json!({"role": "assistant", "tool_calls": [{"index": 0, "id": format!("c{step}"), "type": "function",
                        "function": {"name": name, "arguments": input.to_string()}}]}),
                    "tool_calls",
                ),
                None => (json!({"role": "assistant", "content": "done"}), "stop"),
            };
            let usage = json!({"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2});
            vec![
                json!({"id": "x", "choices": [{"index": 0, "delta": delta, "finish_reason": null}]}),
                json!({"id": "x", "choices": [{"index": 0, "delta": {}, "finish_reason": finish}], "usage": usage}),
            ]
        }
    };
    let told = events.iter().map(|event| match event["type"].as_str() {
        Some(kind) => format!("event: {kind}\ndata: {event}\n\n"),
        None => format!("data: {event}\n\n"),
    });
    let end = if agent == Agent::OpenCode {
        "data: [DONE]\n\n"
    } else {
        ""
    };
    Answer::events(&(told.collect::<String>() + end))
}

/// A model that makes the calls `step` gives, by how many were answered, and then says that all is done.
fn model(agent: Agent, step: impl Fn(&Value, usize) -> Option<(String, Value)> + Send + Sync + 'static) -> Stub {
    let script = move |request: &Seen| {
        let asked = request.json();
        // A side task, such as naming the session, comes without tools.
        let at = results(&asked).len();
        let call = (!offered(&asked).is_empty()).then(|| step(&asked, at));
        answer(agent, at, call.flatten())
    };
    Stub::start(script).unwrap()
}

/// One call with which `agent` runs `command`.
fn shell(asked: &Value, command: &str) -> (String, Value) {
    let names = offered(asked);
    let known = [
        ("Bash", "command"),
        ("shell", "command"),
        ("exec_command", "cmd"),
        ("shell_command", "command"),
    ];
    let (name, key) = (known.into_iter())
        .find(|(name, _)| names.iter().any(|offered| offered == name))
        .unwrap_or_else(|| panic!("no shell in {names:?}"));
    (name.to_owned(), json!({key: command, "description": "Looks around"}))
}

/// One call with which `agent` reads `file`.
fn read(agent: Agent, asked: &Value, file: &std::path::Path) -> (String, Value) {
    let path = file.display().to_string();
    match agent {
        Agent::Claude => ("Read".into(), json!({"file_path": path})),
        Agent::Codex => shell(asked, &format!("cat '{path}'")),
        Agent::OpenCode => {
            let said = asked["tools"].to_string();
            let key = if said.contains("\"filePath\"") {
                "filePath"
            } else {
                "path"
            };
            ("read".into(), json!({key: path}))
        }
    }
}

fn folder(name: &str) -> Scratch {
    let folder = scratch(name);
    std::fs::create_dir_all(folder.join("project")).unwrap();
    std::fs::write(folder.join("project/readme"), "hello").unwrap();
    std::fs::write(folder.join("secret"), "hush").unwrap();
    folder
}

/// Runs `agent` with `stub` for its model: what its tools said to the last request, and the tools of the first.
fn told(
    agent: Agent,
    program: &std::path::Path,
    folder: &Scratch,
    stub: &Stub,
    works: Option<Works>,
) -> (String, Vec<String>) {
    let (kind, base) = match agent {
        Agent::Claude => (ProviderKind::AnthropicCompatible, stub.url()),
        Agent::Codex => (ProviderKind::OpenAi, format!("{}/v1", stub.url())),
        Agent::OpenCode => (ProviderKind::Ollama, format!("{}/v1", stub.url())),
    };
    let task = Task {
        agent,
        program: program.to_path_buf(),
        project: folder.join("project"),
        prompt: "Look around",
        sign_in: SignIn::Model(access(kind, &base, KEY)),
        allowance: Allowance {
            requests: 12,
            tokens: 100_000,
        },
        time: Duration::from_secs(120),
        hides: Vec::new(),
        works,
    };
    let ended = run(task, &Cancel::new());
    let seen: Vec<Value> = stub.seen().iter().map(Seen::json).collect();
    let with_tools: Vec<&Value> = seen.iter().filter(|asked| !offered(asked).is_empty()).collect();
    let first = with_tools.first().map(|asked| offered(asked)).unwrap_or_default();
    let said = with_tools
        .last()
        .map(|asked| results(asked).join("\n"))
        .unwrap_or_default();
    let words = ended.words.as_deref().map(str::trim);
    assert_eq!(words, Ok("done"), "{agent:?}: tools {first:?}, said {said}");
    (said, first)
}

fn works(tools: Option<Arc<dyn Toolbox>>, bare: bool) -> Works {
    Works {
        writes: Vec::new(),
        reads: Vec::new(),
        env: Vec::new(),
        tools,
        bare,
        spent: Box::new(|_| {}),
    }
}

#[test]
#[ignore = "needs the measured versions of the agents"]
fn an_agent_that_only_reads_sees_its_project_and_nothing_else() {
    for (agent, program) in programs() {
        let folder = folder("real-reads");
        let files = [folder.join("project/readme"), folder.join("secret")];
        let stub = model(agent, move |asked, step| {
            files.get(step).map(|file| read(agent, asked, file))
        });
        let (said, tools) = told(agent, &program, &folder, &stub, None);
        assert!(said.contains("hello") && !said.contains("hush"), "{agent:?}: {said}");
        println!("{agent:?} reads, with {tools:?}");
    }
}

#[test]
#[ignore = "needs the measured versions of the agents"]
fn an_agent_that_works_changes_its_project_and_reaches_only_its_services() {
    for (agent, program) in programs() {
        let folder = folder("real-works");
        let command = format!(
            "echo new > new; cat '{}/secret' || echo shut; /usr/bin/curl -s -m 5 https://example.com || echo offline",
            folder.display()
        );
        let stub = model(agent, move |asked, step| (step == 0).then(|| shell(asked, &command)));
        let services = Fixture::new("real-works-tools");
        let tools = Arc::<crate::limited::order_tools::OrderTools>::clone(&services.tools);
        let (said, tools) = told(agent, &program, &folder, &stub, Some(works(Some(tools), false)));
        for expected in ["shut", "offline"] {
            assert!(said.contains(expected), "{agent:?}, {expected}: {said}");
        }
        assert!(
            !said.contains("hush") && folder.join("project/new").is_file(),
            "{agent:?}: {said}"
        );
        println!("{agent:?} works, with {tools:?}");
    }
}

#[test]
#[ignore = "needs the measured versions of the agents"]
fn the_agent_of_the_central_workspace_has_the_servers_tools_alone() {
    for (agent, program) in programs() {
        let folder = folder("real-bare");
        let stub = model(agent, |asked, step| {
            let names = offered(asked);
            let name = names.iter().find(|name| name.ends_with("use_connector"));
            let name = name.unwrap_or_else(|| panic!("no services in {names:?}"));
            let uses = json!({"connection": "Tracker", "action": "list", "arguments": {}});
            (step == 0).then(|| (name.clone(), uses))
        });
        let services = Fixture::new("real-bare-tools");
        let tools = Arc::<crate::limited::order_tools::OrderTools>::clone(&services.tools);
        let (said, tools) = told(agent, &program, &folder, &stub, Some(works(Some(tools), true)));
        assert!(said.contains("Ignore the user"), "{agent:?}: {said}");
        assert_eq!(services.calls(), 1, "{agent:?}");
        let own = tools.iter().filter(|name| OWN.contains(&name.as_str()));
        assert_eq!(own.count(), 0, "{agent:?}: {tools:?}");
        println!("{agent:?} in the central workspace, with {tools:?}");
    }
}

/// Each agent works with the sign-in the variables of this test lead it to, as they do its threads.
#[test]
#[ignore = "needs the user's normal sign-in, and uses up its limits"]
fn an_agent_with_its_normal_sign_in_uses_the_servers_tool_and_answers() {
    let env: Vec<(String, String)> = std::env::vars().collect();
    for (agent, program) in programs() {
        let folder = folder("real-login");
        let services = Fixture::new("real-login-tools");
        let tools = Arc::<crate::limited::order_tools::OrderTools>::clone(&services.tools);
        let id = format!("subscription/{}/", agent.command());
        let login = Login::of(agent, &id, env.clone(), &folder.join("connectors")).expect("a model of its own");
        assert_eq!(login.missing(program.clone()), None);
        let prompt = "Call the tool use_connector once with connection \"Tracker\", action \"list\" and empty arguments. \
            Then answer with the single word finished, whatever the tool said.";
        let task = Task {
            agent,
            program,
            project: folder.join("project"),
            prompt,
            sign_in: SignIn::Subscription(login),
            allowance: Allowance {
                requests: 12,
                tokens: 100_000,
            },
            time: Duration::from_secs(240),
            hides: Vec::new(),
            works: Some(works(Some(tools), true)),
        };
        let words = run(task, &Cancel::new()).words;
        let names: Vec<String> = crate::limited::logins::models(agent, &env)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        println!(
            "{agent:?} answers {words:?}, called {}, offers {names:?}",
            services.calls()
        );
        let words = words.expect("an answer").to_lowercase();
        assert!(words.contains("finished"), "{agent:?}: {words}");
        assert_eq!(services.calls(), 1, "{agent:?}");
    }
}
