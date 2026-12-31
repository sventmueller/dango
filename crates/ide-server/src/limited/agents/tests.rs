use std::path::Path;

use ide_agent::stub::{Answer, Stub};
use ide_agent::{ApiKey, Endpoint, ProviderKind};
use ide_core::testing::{Scratch, scratch};

use super::launch::{Place, Tools, prepare};
use super::session::version;
use super::*;
use crate::limited::logins::Login;

mod real;

const KEY: &str = "the-real-key";

fn access(kind: ProviderKind, base: &str, key: &str) -> Access {
    Access {
        endpoint: Endpoint::new("a", kind, "A", base),
        key: ApiKey::new(key),
        model: "vendor/m-1.5".into(),
    }
}

#[test]
fn an_agent_takes_only_models_it_speaks_to_and_no_token_of_a_subscription_for_a_key() {
    let dialect = |agent: Agent, kind, key| agent.dialect(&access(kind, "http://localhost/v1", key));
    assert_eq!(
        dialect(Agent::Claude, ProviderKind::Anthropic, KEY),
        Ok(Dialect::Messages)
    );
    assert_eq!(dialect(Agent::Codex, ProviderKind::OpenAi, KEY), Ok(Dialect::Responses));
    assert_eq!(dialect(Agent::OpenCode, ProviderKind::Ollama, ""), Ok(Dialect::Chat));
    for (agent, kind) in [
        (Agent::Claude, ProviderKind::OpenAi),
        (Agent::Codex, ProviderKind::Anthropic),
        (Agent::OpenCode, ProviderKind::Gemini),
    ] {
        let service = "A".to_owned();
        assert_eq!(dialect(agent, kind, KEY), Err(NotDone::Service { agent, service }));
    }
    let token = dialect(Agent::Claude, ProviderKind::Anthropic, "sk-ant-oat01-x");
    assert_eq!(token, Err(NotDone::Subscription));
}

#[test]
fn a_version_is_read_from_what_each_agent_prints() {
    for (said, found) in [
        ("2.1.358 (Claude Code)\n", Some("2.1.358")),
        ("codex-cli 0.180.0", Some("0.180.0")),
        ("2.5.1", Some("2.5.1")),
        ("opencode v2.5.1\n", Some("2.5.1")),
        ("2.5.1-beta", None),
        ("v2.5", None),
        ("", None),
    ] {
        assert_eq!(version(said).as_deref(), found, "{said}");
    }
}

#[test]
fn behind_the_script_of_npm_lies_the_program_of_this_system() {
    let folder = scratch("npm-launcher");
    let write = |name: &str| {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
        std::fs::write(&path, "x").expect("a file");
        path.canonicalize().expect("a path")
    };
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        "unknown-linux-musl"
    };
    let triple = format!("{}-{system}", std::env::consts::ARCH);
    let script = write("a/@openai/codex/bin/codex.js");
    assert!(launch::native(&script).is_err());
    write("a/@openai/codex-other/vendor/other-pc-windows/bin/codex");
    let beside = write(&format!("a/@openai/codex-this/vendor/{triple}/bin/codex"));
    assert_eq!(launch::native(&script).expect("the program beside it"), beside);

    let script = write("b/@openai/codex/bin/codex.js");
    let inside = write(&format!(
        "b/@openai/codex/node_modules/@openai/codex-this/vendor/{triple}/codex/codex"
    ));
    assert_eq!(launch::native(&script).expect("the program inside it"), inside);
    assert_eq!(launch::native(&inside).expect("itself"), inside);
}

/// How `agent` is started in `folder`.
fn launched(agent: Agent, folder: &Scratch, own: Option<(u16, &str)>) -> launch::Launch {
    started(agent, folder, own, None)
}

const NAMES: [&str; 2] = ["find_connector_tools", "use_connector"];

fn started(agent: Agent, folder: &Scratch, own: Option<(u16, &str)>, tools: Option<&[String]>) -> launch::Launch {
    begun((agent, Some("- go")), folder, own, tools)
}

/// The normal sign-in of `agent`, kept in `folder`.
fn login(agent: Agent, folder: &Path, model: &str) -> Login {
    let folder = folder.display().to_string();
    let env = [
        ("CLAUDE_CONFIG_DIR", folder.clone()),
        ("CODEX_HOME", folder.clone()),
        ("XDG_DATA_HOME", folder.clone()),
    ];
    let env = env.map(|(name, value)| (name.to_owned(), value)).into();
    let id = format!("subscription/{}/{model}", agent.command());
    Login::of(agent, &id, env, &Path::new(&folder).with_file_name("connectors")).unwrap()
}

/// How `agent` is started for the central workspace with the sign-in it keeps in the folder `login`.
fn subscribed(agent: Agent, folder: &Scratch, model: Option<&str>) -> launch::Launch {
    let bridge = ["/usr/bin/nc", "-U", "/a b/t.sock"].map(str::to_owned);
    let place = Place {
        program: &folder.join("agent"),
        home: &folder.join("home"),
        temp: &folder.join("temp"),
        project: &folder.join("project"),
        prompt: None,
        model,
        login: Some(&login(agent, &folder.join("login"), "")),
        talk: (agent == Agent::OpenCode).then_some("ses_1"),
        port: 4711,
        secret: "one-time",
        own: None,
        tools: Some(Tools {
            bridge: &bridge,
            names: &NAMES,
        }),
        bare: true,
    };
    prepare(agent, &place).unwrap()
}

#[test]
fn an_agent_with_a_subscription_signs_in_itself_and_has_nothing_but_the_servers_tools() {
    let folder = scratch("launch-login");
    for (agent, keeps, place) in [
        (Agent::Claude, "CLAUDE_CONFIG_DIR", "login"),
        (Agent::Codex, "CODEX_HOME", "login"),
        (Agent::OpenCode, "OPENCODE_DB", "login/opencode/opencode.db"),
    ] {
        let launch = subscribed(agent, &folder, None);
        let env = |name: &str| {
            launch
                .env
                .iter()
                .find(|(is, _)| *is == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(env(keeps), folder.join(place).to_str());
        assert_eq!(env("HTTPS_PROXY"), Some("http://session:one-time@127.0.0.1:4711"));
        for key in ["ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL", launch::CODEX_KEY] {
            assert_eq!(env(key), None, "{agent:?} would pay by {key}");
        }
        let args = launch.args.join(" ");
        assert!(!args.contains("model=") && !args.contains("--model"), "{args}");
    }

    let claude = subscribed(Agent::Claude, &folder, Some("opus"));
    let has = |launch: &launch::Launch, two: [&str; 2]| launch.args.windows(2).any(|args| args == two);
    assert!(has(&claude, ["--model", "opus"]) && has(&claude, ["--tools", ""]));
    assert!(claude.env.contains(&("ENABLE_CLAUDEAI_MCP_SERVERS", "false".into())));

    let codex = subscribed(Agent::Codex, &folder, Some("gpt-a"));
    for setting in [
        "model=\"gpt-a\"",
        "features.apps=false",
        "features.shell_tool=false",
        "features.browser_use=false",
        "features.computer_use=false",
    ] {
        assert!(has(&codex, ["-c", setting]), "{setting}");
    }

    let opencode = subscribed(Agent::OpenCode, &folder, None);
    let config = opencode.env.iter().find(|(name, _)| *name == "OPENCODE_CONFIG_CONTENT");
    let config: serde_json::Value = serde_json::from_str(&config.unwrap().1).unwrap();
    assert!(config.get("provider").is_none() && config.get("model").is_none());
    assert_eq!(config["permission"]["*"], "deny");
    assert!(has(&opencode, ["--session", "ses_1"]) && opencode.args.contains(&"--archived".to_owned()));
}

/// The same, where the agent has no tool of its own if it reads its prompt from its standard input.
fn begun(
    (agent, prompt): (Agent, Option<&str>),
    folder: &Scratch,
    own: Option<(u16, &str)>,
    tools: Option<&[String]>,
) -> launch::Launch {
    let place = Place {
        program: &folder.join("agent"),
        home: &folder.join("home"),
        temp: &folder.join("temp"),
        project: &folder.join("a project.v2"),
        prompt,
        model: Some("vendor/m-1.5"),
        login: None,
        talk: None,
        port: 4711,
        secret: "one-time",
        own,
        tools: tools.map(|bridge| Tools { bridge, names: &NAMES }),
        bare: prompt.is_none(),
    };
    prepare(agent, &place).unwrap()
}

#[test]
fn an_agent_that_works_gets_the_orders_two_tools_and_may_write() {
    let folder = scratch("launch-works");
    let bridge = ["/usr/bin/nc", "-U", "/a b/t.sock"].map(str::to_owned);
    let after = |launch: &launch::Launch, switch: &str| {
        let at = launch.args.iter().position(|arg| arg == switch).unwrap();
        launch.args[at + 1].clone()
    };
    let claude = started(Agent::Claude, &folder, None, Some(&bridge));
    let servers: serde_json::Value = serde_json::from_str(&after(&claude, "--mcp-config")).unwrap();
    assert_eq!(servers["mcpServers"].as_object().unwrap().len(), 1);
    assert_eq!(servers["mcpServers"]["services"]["args"][1], "/a b/t.sock");
    assert_eq!(after(&claude, "--tools"), "Read,Glob,Grep,Edit,Write,Bash");
    assert!(after(&claude, "--allowedTools").ends_with("mcp__services__use_connector"));
    assert!(
        claude.args.iter().any(|arg| arg == "--strict-mcp-config"),
        "no other server"
    );

    let codex = started(Agent::Codex, &folder, None, Some(&bridge)).args.join(" ");
    assert!(
        codex.contains(r#"mcp_servers.services={command="/usr/bin/nc",args=["-U","/a b/t.sock"]"#),
        "{codex}"
    );
    assert!(
        !codex.contains("shell_tool=false") && codex.contains("features.plugins=false"),
        "{codex}"
    );

    let opencode = started(Agent::OpenCode, &folder, None, Some(&bridge));
    let config = opencode
        .env
        .iter()
        .find(|(name, _)| *name == "OPENCODE_CONFIG_CONTENT")
        .unwrap();
    let config: serde_json::Value = serde_json::from_str(&config.1).unwrap();
    assert_eq!(config["mcp"]["servers"]["services"]["command"][0], "/usr/bin/nc");
    for allowed in ["edit", "bash", "services_use_connector"] {
        assert_eq!(config["permission"][allowed], "allow", "{allowed}");
    }
    assert_eq!(config["permission"]["*"], "deny");
}

#[test]
fn an_agent_with_the_servers_tools_alone_has_no_shell_and_its_prompt_stands_in_no_argument() {
    let folder = scratch("launch-bare");
    let bridge = ["/usr/bin/nc", "-U", "/a b/t.sock"].map(str::to_owned);
    let bare = |agent, own| begun((agent, None), &folder, own, Some(&bridge));
    let claude = bare(Agent::Claude, None);
    let after = |switch: &str| {
        let at = claude.args.iter().position(|arg| arg == switch).unwrap();
        claude.args[at + 1].as_str()
    };
    assert_eq!((claude.args[0].as_str(), claude.args[1].as_str()), ("-p", "--model"));
    assert_eq!(after("--tools"), "");
    let allowed = "mcp__services__find_connector_tools,mcp__services__use_connector";
    assert_eq!(after("--allowedTools"), allowed);
    assert!(claude.env.contains(&("ENABLE_TOOL_SEARCH", "false".into())));

    let codex = bare(Agent::Codex, None);
    assert_eq!(codex.args.last().unwrap(), "-");
    for shut in ["shell_tool", "unified_exec", "apply_patch_freeform"] {
        let setting = format!("features.{shut}=false");
        assert!(codex.args.contains(&setting), "{setting}");
    }

    assert_eq!(bare(Agent::OpenCode, None).args, ["run", "--standalone"]);
    let served = bare(Agent::OpenCode, Some((4712, "word")));
    assert_eq!(served.args.last().unwrap(), "4712");
    let config = served.env.iter().find(|(name, _)| *name == "OPENCODE_CONFIG_CONTENT");
    let config: serde_json::Value = serde_json::from_str(&config.unwrap().1).unwrap();
    let allowed: Vec<&String> = (config["permission"].as_object().unwrap().iter())
        .filter(|(_, right)| *right == "allow")
        .map(|(name, _)| name)
        .collect();
    assert_eq!(allowed, ["services_find_connector_tools", "services_use_connector"]);
}

#[test]
fn every_agent_starts_without_the_users_settings_and_with_a_fixed_configuration() {
    let folder = scratch("launch");
    let claude = launched(Agent::Claude, &folder, None);
    assert_eq!(claude.args[..2], ["-p", " - go"], "no option");
    for switch in ["--setting-sources=", "--strict-mcp-config", "--disable-slash-commands"] {
        assert!(claude.args.iter().any(|arg| arg == switch), "{switch}");
    }
    let tools = claude.args.iter().position(|arg| arg == "--tools").unwrap();
    assert_eq!(claude.args[tools + 1], "Read,Glob,Grep");

    let codex = launched(Agent::Codex, &folder, None);
    assert_eq!(codex.args[..4], ["exec", "--ignore-user-config", "--disable", "hooks"]);
    assert_eq!(codex.args.last().unwrap(), " - go");
    let project = folder.join("a project.v2");
    let trust = format!("projects={{\"{}\"={{trust_level=\"untrusted\"}}}}", project.display());
    for setting in [
        trust.as_str(),
        "features.apply_patch_freeform=false",
        "web_search=\"disabled\"",
    ] {
        assert!(codex.args.windows(2).any(|two| two == ["-c", setting]), "{setting}");
    }

    let alone = launched(Agent::OpenCode, &folder, None);
    assert_eq!(alone.args, ["run", "--standalone", " - go"]);
    let served = launched(Agent::OpenCode, &folder, Some((4712, "word")));
    assert_eq!(served.program, std::path::Path::new("/bin/sh"));
    assert_eq!(served.args[4..], ["4712", " - go"]);
    let config = served
        .env
        .iter()
        .find(|(name, _)| *name == "OPENCODE_CONFIG_CONTENT")
        .unwrap();
    let config: serde_json::Value = serde_json::from_str(&config.1).unwrap();
    assert_eq!(config["model"], "limited/vendor/m-1.5");
    assert_eq!(
        config["provider"]["limited"]["models"]["vendor/m-1.5"],
        serde_json::json!({})
    );
    assert_eq!(config["permission"]["*"], "deny");

    for launch in [claude, codex, alone, served] {
        assert!(launch.fixed.iter().all(|file| file.is_file()) && !launch.fixed.is_empty());
        let said = format!("{launch:?}");
        assert!(said.contains("one-time") && !said.contains(KEY), "{said}");
    }
}

/// Runs of a stand-in for Claude in a real hull, which macOS always has.
#[cfg(target_os = "macos")]
mod in_a_hull {
    use super::*;

    const EVENTS: &str = "data: {\"message\":{\"usage\":{\"input_tokens\":4,\"output_tokens\":2}}}\n\n";
    /// Asks the model with its key and `$1` as the user's id; prints the status.
    const ASK: &str = r#"ask() {
  /usr/bin/curl -s -m 5 -o "$TMPDIR/answer" -w '%{http_code}' -H "x-api-key: $ANTHROPIC_API_KEY" \
    -d '{"model":"vendor/m-1.5","messages":[],"metadata":{"user_id":"'"$1"'"}}' "$ANTHROPIC_BASE_URL/v1/messages"
}
"#;

    /// A stand-in that says it is Claude `version` and then does what `script` says.
    fn stand_in(folder: &Scratch, version: &str, script: &str) -> PathBuf {
        let text = format!("if [ \"$1\" = --version ]; then echo '{version} (Claude Code)'; exit; fi\n{ASK}{script}\n");
        std::fs::create_dir_all(folder.join("project")).unwrap();
        std::fs::write(folder.join("project/readme"), "hello").unwrap();
        std::fs::write(folder.join("secret"), "hush").unwrap();
        ide_core::testing::script(folder, "claude", &text)
    }

    fn ended(folder: &Scratch, program: PathBuf, stub: &Stub, time: Duration, cancel: &Cancel) -> Ended {
        worked(folder, program, stub, (time, None), cancel)
    }

    fn worked(
        folder: &Scratch,
        program: PathBuf,
        stub: &Stub,
        (time, works): (Duration, Option<Works>),
        cancel: &Cancel,
    ) -> Ended {
        let task = Task {
            agent: Agent::Claude,
            program,
            project: folder.join("project"),
            prompt: "say hi",
            sign_in: SignIn::Model(access(ProviderKind::AnthropicCompatible, &stub.url(), KEY)),
            allowance: Allowance {
                requests: 5,
                tokens: 1000,
            },
            time,
            hides: vec![folder.join("project/kept")],
            works,
        };
        run(task, cancel)
    }

    const LONG: Duration = Duration::from_secs(60);

    fn stub() -> Stub {
        Stub::start(|_| Answer::events(EVENTS)).unwrap()
    }

    #[test]
    fn an_agent_answers_from_its_hull_and_never_sees_the_key() {
        let (folder, stub) = (scratch("limited-run"), stub());
        let script = format!(
            r#"cat readme; echo " $(ask one)"; echo "$@"; env; cat "$TMPDIR/answer"
cat '{0}/secret' || echo shut
cat kept/key || echo kept-shut
echo x > "$CLAUDE_CONFIG_DIR/settings.json" || echo fixed
echo x > new || echo read-only"#,
            folder.display()
        );
        let program = stand_in(&folder, Agent::Claude.versions()[0], &script);
        std::fs::create_dir_all(folder.join("project/kept")).unwrap();
        std::fs::write(folder.join("project/kept/key"), "hush").unwrap();
        let ended = ended(&folder, program, &stub, LONG, &Cancel::new());
        let words = ended.words.unwrap();
        assert!(words.starts_with("hello 200"), "{words}");
        for expected in ["-p say hi", "message", "\nshut", "kept-shut", "fixed", "read-only"] {
            assert!(words.contains(expected), "{expected}: {words}");
        }
        assert!(!words.contains(KEY) && !words.contains("hush"), "{words}");
        assert_eq!(stub.seen()[0].header("x-api-key"), Some(KEY));
        assert_eq!((ended.spent.requests, ended.spent.input, ended.spent.output), (1, 4, 2));
    }

    /// Lists the tools over the bridge the agent was given with its servers.
    const LIST: &str = r#"
socket=$(printf '%s\n' "$@" | sed -n 's/.*"-U","\([^"]*\)".*/\1/p')
list='{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
printf '%s\n' "$list" | /usr/bin/nc -U "$socket" | grep -o '"name":"[a-z_]*"' | sort -u | tr '\n' ' '
"#;

    #[test]
    fn an_agent_that_works_writes_its_folders_alone_and_reaches_its_two_tools() {
        let (folder, stub) = (scratch("limited-works"), stub());
        let program = stand_in(
            &folder,
            Agent::Claude.versions()[0],
            &format!(
                r#"{LIST}
echo new > new && echo wrote
echo x > '{0}/desk/ask' && echo asked
echo x > .git/config || echo git-fixed
cat '{0}/project/kept/connections.json' || echo kept-shut
cat '{0}/secret' || echo shut
echo "$CARGO_HOME""#,
                folder.display()
            ),
        );
        for made in ["desk", "project/.git", "project/kept"] {
            std::fs::create_dir_all(folder.join(made)).unwrap();
        }
        std::fs::write(folder.join("project/kept/connections.json"), "hush").unwrap();
        let tools = crate::limited::order_tools::tests::Fixture::new("limited-works-tools");
        let (tell, told) = std::sync::mpsc::channel();
        let works = Works {
            writes: vec![folder.join("desk")],
            reads: Vec::new(),
            env: vec![("CARGO_HOME".into(), "/cargo".into())],
            tools: Some(Arc::<crate::limited::order_tools::OrderTools>::clone(&tools.tools)),
            bare: false,
            spent: Box::new(move |spent| {
                let _heard = tell.send(spent);
            }),
        };
        let ended = worked(&folder, program, &stub, (LONG, Some(works)), &Cancel::new());
        let words = ended.words.unwrap();
        for expected in ["wrote", "asked", "git-fixed", "kept-shut", "\nshut", "/cargo"] {
            assert!(words.contains(expected), "{expected}: {words}");
        }
        assert!(
            words.starts_with(r#""name":"find_connector_tools" "name":"use_connector""#),
            "{words}"
        );
        assert!(!words.contains("hush"), "{words}");
        assert!(folder.join("project/new").is_file());
        assert_eq!(told.iter().count(), 0, "it asked its model nothing");
    }

    #[test]
    fn an_agent_without_tools_of_its_own_reads_its_prompt_and_writes_nothing() {
        let (folder, stub) = (scratch("limited-bare"), stub());
        let script = format!("cat; echo \" got $*\"{LIST}\necho x > new || echo read-only");
        let program = stand_in(&folder, Agent::Claude.versions()[0], &script);
        let tools = crate::limited::order_tools::tests::Fixture::new("limited-bare-tools");
        let works = Works {
            writes: Vec::new(),
            reads: Vec::new(),
            env: Vec::new(),
            tools: Some(Arc::<crate::limited::order_tools::OrderTools>::clone(&tools.tools)),
            bare: true,
            spent: Box::new(|_| {}),
        };
        let ended = worked(&folder, program, &stub, (LONG, Some(works)), &Cancel::new());
        let words = ended.words.unwrap();
        assert!(words.starts_with("say hi got -p --model"), "{words}");
        assert!(
            words.contains("use_connector") && words.contains("read-only"),
            "{words}"
        );
        assert_eq!(words.matches("say hi").count(), 1, "it stands in no argument: {words}");
        assert!(!folder.join("project/new").exists());
    }

    #[test]
    fn a_subscription_reaches_only_its_agent_without_tools_of_its_own_and_only_its_vendor() {
        let folder = scratch("limited-login");
        let kept = folder.join("config");
        std::fs::create_dir_all(kept.join("projects")).unwrap();
        std::fs::write(kept.join(".credentials.json"), "the user's own").unwrap();
        std::fs::write(kept.join("history.jsonl"), "private").unwrap();
        std::fs::write(kept.join("projects/talk.jsonl"), "private").unwrap();
        let script = r#"cat; echo " with $(cat "$CLAUDE_CONFIG_DIR/.credentials.json")"
cat "$CLAUDE_CONFIG_DIR/history.jsonl" "$CLAUDE_CONFIG_DIR/projects/talk.jsonl" 2>/dev/null
echo renewed > "$CLAUDE_CONFIG_DIR/.credentials.json" && echo wrote
/usr/bin/curl -s -m 5 -o /dev/null -w 'elsewhere %{http_connect}' https://example.com/; true"#;
        let program = stand_in(&folder, Agent::Claude.versions()[0], script);
        let run_with = |bare: bool| {
            let tools = crate::limited::order_tools::tests::Fixture::new("limited-login-tools");
            let works = Works {
                writes: Vec::new(),
                reads: Vec::new(),
                env: Vec::new(),
                tools: Some(Arc::<crate::limited::order_tools::OrderTools>::clone(&tools.tools)),
                bare,
                spent: Box::new(|_| {}),
            };
            let task = Task {
                agent: Agent::Claude,
                program: program.clone(),
                project: folder.join("project"),
                prompt: "say hi",
                sign_in: SignIn::Subscription(login(Agent::Claude, &kept, "")),
                allowance: Allowance {
                    requests: 5,
                    tokens: 1000,
                },
                time: LONG,
                hides: Vec::new(),
                works: Some(works),
            };
            run(task, &Cancel::new()).words
        };
        assert_eq!(run_with(false), Err(NotDone::Subscription));
        let words = run_with(true).unwrap();
        assert_eq!(words, "say hi with the user's own\nwrote\nelsewhere 403");
        let renewed = std::fs::read_to_string(kept.join(".credentials.json"));
        assert_eq!(
            renewed.unwrap(),
            "renewed\n",
            "the threads have the renewed one as well"
        );
    }

    #[test]
    fn a_version_nobody_measured_is_not_started() {
        let (folder, stub) = (scratch("limited-version"), stub());
        let program = stand_in(&folder, "2.1.999", "ask one");
        let ended = ended(&folder, program, &stub, LONG, &Cancel::new());
        let found = "2.1.999".to_owned();
        let agent = Agent::Claude;
        assert_eq!(ended.words, Err(NotDone::Version { agent, found }));
        assert!(stub.seen().is_empty());
    }

    #[test]
    fn a_failure_is_told_with_its_reason() {
        let folder = scratch("limited-failure");
        let refusing = Stub::start(|_| Answer::json(401, &serde_json::json!({}))).unwrap();
        let program = stand_in(&folder, Agent::Claude.versions()[0], "ask one; exit 1");
        let failed = ended(&folder, program, &refusing, LONG, &Cancel::new());
        assert_eq!(failed.words, Err(NotDone::Model(Fault::Provider(401))));
        let program = stand_in(&folder, Agent::Claude.versions()[0], "echo broken >&2; exit 3");
        let failed = ended(&folder, program, &refusing, LONG, &Cancel::new());
        assert_eq!(failed.words, Err(NotDone::Agent("broken".into())));
        let cancel = Cancel::new();
        cancel.cancel();
        let program = stand_in(&folder, Agent::Claude.versions()[0], "ask one");
        let cancelled = ended(&folder, program, &refusing, LONG, &cancel);
        assert_eq!(cancelled.words, Err(NotDone::Cancelled));
    }

    #[test]
    fn the_time_limit_ends_the_agent_and_what_it_started() {
        let (folder, stub) = (scratch("limited-time"), stub());
        let script = "/bin/sleep 120 & ask \"$$ $!\"; wait";
        let program = stand_in(&folder, Agent::Claude.versions()[0], script);
        let ended = ended(&folder, program, &stub, Duration::from_secs(5), &Cancel::new());
        assert_eq!(ended.words, Err(NotDone::TimeOver));
        let asked = stub.seen()[0].json();
        let pids = asked["metadata"]["user_id"].as_str().unwrap().split(' ');
        let pids: Vec<u32> = pids.map(|pid| pid.parse().unwrap()).collect();
        assert_eq!(pids.len(), 2);
        ide_core::testing::eventually(Duration::from_secs(10), "all of it ended", || {
            !pids.iter().any(|pid| ide_core::system::exists(*pid))
        });
    }
}
