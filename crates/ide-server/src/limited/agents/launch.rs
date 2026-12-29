//! How each agent is started for one answer, with the switches measured in docs/phase-42.md. They are the second layer:
//! what the agent may do is set by its hull.

use std::io;
use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use serde_json::{Value, json};

use super::Agent;

/// The names the session's model has in the configuration of an agent.
const PROVIDER: &str = "limited";
const CODEX_KEY: &str = "LIMITED_KEY";
/// The name of the server of tools, by which the agents call them.
pub(super) const TOOLS: &str = "services";
/// How long one call of them may take, in seconds.
const CALL: u64 = 300;

/// What a start depends on.
pub(super) struct Place<'a> {
    pub(super) program: &'a Path,
    pub(super) home: &'a Path,
    pub(super) temp: &'a Path,
    pub(super) project: &'a Path,
    /// None where the agent reads it from its standard input.
    pub(super) prompt: Option<&'a str>,
    pub(super) model: &'a str,
    /// The port of the exit, and the secret it takes for a key.
    pub(super) port: u16,
    pub(super) secret: &'a str,
    /// The port of the agent's own server and that one's password, where it needs a server.
    pub(super) own: Option<(u16, &'a str)>,
    /// Those of an agent that works, whose own tools may write then as well.
    pub(super) tools: Option<Tools<'a>>,
}

/// The tools an agent has from the server.
#[derive(Clone, Copy)]
pub(super) struct Tools<'a> {
    /// The command that answers for them.
    pub(super) bridge: &'a [String],
    pub(super) names: &'a [&'static str],
    /// It has none of its own beside them.
    pub(super) bare: bool,
}

/// What is started, and in which surroundings.
#[derive(Debug, Default)]
pub(super) struct Launch {
    pub(super) program: PathBuf,
    pub(super) args: Vec<String>,
    pub(super) env: Vec<(&'static str, String)>,
    /// The agent's configuration, which it cannot change.
    pub(super) fixed: Vec<PathBuf>,
}

/// The program itself where `found` is the script npm installs for it, which would need Node in the hull.
pub(super) fn native(found: &Path) -> io::Result<PathBuf> {
    let found = found.canonicalize()?;
    if found.extension().is_none_or(|extension| extension != "js") {
        return Ok(found);
    }
    // npm lays the package of this system beside the main one or inside its own folder of packages.
    let package = found.parent().and_then(Path::parent);
    let places = package.into_iter().flat_map(|package| {
        let beside = package.parent().map(Path::to_path_buf);
        [
            Some(package.join("node_modules/@openai")),
            beside,
            Some(package.to_path_buf()),
        ]
    });
    let folders = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten();
    let vendors = places.flatten().flat_map(|place| {
        let inner = folders(place.clone()).map(|entry| entry.path().join("vendor"));
        inner.chain([place.join("vendor")]).collect::<Vec<_>>()
    });
    let triple = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        "linux"
    };
    let built = vendors.flat_map(folders).filter(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name.starts_with(std::env::consts::ARCH) && name.contains(triple)
    });
    let mut programs = built.flat_map(|entry| ["bin/codex", "codex/codex"].map(|program| entry.path().join(program)));
    programs.find(|program| program.is_file()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("no program behind {}", found.display()),
        )
    })
}

/// The files and folders `program` consists of: its bundle, or itself with the helpers named after it.
pub(super) fn parts(program: &Path) -> io::Result<Vec<PathBuf>> {
    let is_bundle = |folder: &&Path| folder.extension().is_some_and(|extension| extension == "app");
    if let Some(bundle) = program.ancestors().find(is_bundle) {
        return Ok(vec![bundle.to_path_buf()]);
    }
    let mut parts = vec![program.to_path_buf()];
    if let (Some(folder), Some(name)) = (program.parent(), program.file_name()) {
        let prefix = format!("{}-", name.to_string_lossy());
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_type()?.is_file() && entry.file_name().to_string_lossy().starts_with(&prefix) {
                parts.push(entry.path());
            }
        }
    }
    Ok(parts)
}

/// Writes the configuration of `agent` into its new home and says how it is started.
pub(super) fn prepare(agent: Agent, place: &Place<'_>) -> io::Result<Launch> {
    match agent {
        Agent::Claude => claude(place),
        Agent::Codex => codex(place),
        Agent::OpenCode => opencode(place),
    }
}

/// `prompt` as an argument that no agent takes for an option.
fn worded(prompt: &str) -> String {
    let prompt = prompt.trim();
    if prompt.starts_with('-') {
        format!(" {prompt}")
    } else {
        prompt.to_owned()
    }
}

fn text(path: &Path) -> io::Result<String> {
    let text = path
        .to_str()
        .ok_or_else(|| io::Error::other("a folder has no readable name"))?;
    Ok(text.to_owned())
}

/// Writes `content` as the file at `path`, whose folder is new.
fn written(path: PathBuf, content: &str) -> io::Result<PathBuf> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    atomic_write::write_private(&path, content.as_bytes())?;
    Ok(path)
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn is_bare(place: &Place<'_>) -> bool {
    place.tools.is_some_and(|tools| tools.bare)
}

/// The switches for Claude's tools: its own, those it need not ask for, and the server of the others.
fn claude_tools(place: &Place<'_>) -> Vec<String> {
    let none = || owned(&["--mcp-config", r#"{"mcpServers":{}}"#, "--tools", "Read,Glob,Grep"]);
    let Some(tools) = place.tools else { return none() };
    let [program, args @ ..] = tools.bridge else {
        return none();
    };
    let own = if tools.bare {
        ""
    } else {
        "Read,Glob,Grep,Edit,Write,Bash"
    };
    let servers = json!({"mcpServers": {TOOLS: {"type": "stdio", "command": program, "args": args}}});
    let mut allowed: Vec<String> = Some(own.to_owned()).filter(|own| !own.is_empty()).into_iter().collect();
    allowed.extend(tools.names.iter().map(|name| format!("mcp__{TOOLS}__{name}")));
    let mut switches = vec!["--mcp-config".to_owned(), servers.to_string()];
    switches.extend(owned(&["--tools", own, "--allowedTools", &allowed.join(",")]));
    switches
}

fn claude(place: &Place<'_>) -> io::Result<Launch> {
    let config = place.home.join("claude");
    let settings = written(config.join("settings.json"), "{}")?;
    let model = || place.model.to_owned();
    let mut args = vec!["-p".to_owned()];
    args.extend(place.prompt.map(worded));
    args.extend(["--model".to_owned(), model()]);
    args.extend(owned(&["--setting-sources=", "--strict-mcp-config"]));
    args.extend(claude_tools(place));
    args.extend(owned(&[
        "--permission-mode",
        "dontAsk",
        "--disable-slash-commands",
        "--no-session-persistence",
    ]));
    // It would otherwise look the server's tools up with one more tool of its own, which a bare session has not.
    let upfront = is_bare(place).then(|| ("ENABLE_TOOL_SEARCH", "false".to_owned()));
    let mut env: Vec<(&'static str, String)> = upfront.into_iter().collect();
    env.extend([
        ("CLAUDE_CONFIG_DIR", text(&config)?),
        // Without it the agent writes to /tmp/claude-<uid>, which the hull shuts.
        ("CLAUDE_CODE_TMPDIR", text(place.temp)?),
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()),
        ("DISABLE_AUTOUPDATER", "1".into()),
        ("ANTHROPIC_BASE_URL", format!("http://127.0.0.1:{}", place.port)),
        ("ANTHROPIC_API_KEY", place.secret.to_owned()),
        // Side tasks would otherwise ask for a smaller model, which the exit refuses.
        ("ANTHROPIC_DEFAULT_HAIKU_MODEL", model()),
        ("ANTHROPIC_SMALL_FAST_MODEL", model()),
        ("CLAUDE_CODE_SUBAGENT_MODEL", model()),
    ]);
    Ok(Launch {
        program: place.program.to_path_buf(),
        args,
        env,
        fixed: vec![settings],
    })
}

fn codex(place: &Place<'_>) -> io::Result<Launch> {
    let config = place.home.join("codex");
    let settings = written(config.join("config.toml"), "")?;
    // JSON's strings are also TOML's.
    let quoted = |text: &str| Value::from(text).to_string();
    let base = quoted(&format!("http://127.0.0.1:{}/v1", place.port));
    let project = quoted(&text(place.project)?);
    let mut args = owned(&[
        "exec",
        "--ignore-user-config",
        "--disable",
        "hooks",
        "--skip-git-repo-check",
    ]);
    // The hull stands in for the agent's own sandbox, which does not start inside it on macOS.
    args.extend(owned(&["--ephemeral", "--dangerously-bypass-approvals-and-sandbox"]));
    let mut settings_given = vec![
        format!("model={}", quoted(place.model)),
        format!("model_provider=\"{PROVIDER}\""),
        format!(
            "model_providers.{PROVIDER}={{name=\"{PROVIDER}\",base_url={base},wire_api=\"responses\",env_key=\"{CODEX_KEY}\"}}"
        ),
        // A path in the name of the setting would be cut at its dots.
        format!("projects={{{project}={{trust_level=\"untrusted\"}}}}"),
        "web_search=\"disabled\"".to_owned(),
    ];
    if let Some([program, args @ ..]) = place.tools.map(|tools| tools.bridge) {
        let args: Vec<String> = args.iter().map(|arg| quoted(arg)).collect();
        let (program, args) = (quoted(program), args.join(","));
        settings_given.push(format!(
            "mcp_servers.{TOOLS}={{command={program},args=[{args}],required=true,tool_timeout_sec={CALL},default_tools_approval_mode=\"approve\"}}"
        ));
    }
    // Else its shell stays: Codex reads files with nothing else, and the hull holds what the shell may do.
    let shut = ["view_image", "code_mode", "js_repl", "multi_agent", "plugins"];
    let bare = is_bare(place);
    let patches = (place.tools.is_none() || bare).then_some("apply_patch_freeform");
    let shell = bare.then_some(["shell_tool", "unified_exec"]).into_iter().flatten();
    let shut = shut.into_iter().chain(patches).chain(shell);
    settings_given.extend(shut.map(|feature| format!("features.{feature}=false")));
    args.extend(
        settings_given
            .into_iter()
            .flat_map(|setting| ["-c".to_owned(), setting]),
    );
    args.push(place.prompt.map_or_else(|| "-".to_owned(), worded));
    Ok(Launch {
        program: place.program.to_path_buf(),
        args,
        env: vec![("CODEX_HOME", text(&config)?), (CODEX_KEY, place.secret.to_owned())],
        fixed: vec![settings],
    })
}

/// Starts OpenCode's server at the port `$2`, waits until it answers there and has it work on the prompt `$3`, or on
/// what its standard input says without one.
const SERVED: &str = r#""$1" serve --hostname 127.0.0.1 --port "$2" >"$TMPDIR/serve.log" 2>&1 &
served=$!
tries=0
until /usr/bin/nc -z -w 1 127.0.0.1 "$2" </dev/null >/dev/null 2>&1; do
  tries=$((tries + 1))
  if [ "$tries" -ge 150 ] || ! kill -0 "$served" 2>/dev/null; then
    tail -c 2000 "$TMPDIR/serve.log" >&2
    kill "$served" 2>/dev/null
    exit 1
  fi
  sleep 0.2
done
if [ $# -gt 2 ]; then
  "$1" run --server "http://127.0.0.1:$2" "$3"
else
  "$1" run --server "http://127.0.0.1:$2"
fi
code=$?
kill "$served" 2>/dev/null
exit "$code"
"#;

fn opencode(place: &Place<'_>) -> io::Result<Launch> {
    let folder = place.home.join(".config");
    let settings = written(folder.join("opencode/opencode.json"), "{}")?;
    let model = format!("{PROVIDER}/{}", place.model);
    let options = json!({"baseURL": format!("http://127.0.0.1:{}/v1", place.port), "apiKey": place.secret});
    let mut allowed = Vec::new();
    if !is_bare(place) {
        allowed.extend(["read".to_owned(), "glob".into(), "grep".into()]);
    }
    let mut servers = serde_json::Map::new();
    if let Some(tools) = place.tools {
        if !tools.bare {
            allowed.extend(["edit".to_owned(), "bash".into()]);
        }
        allowed.extend(tools.names.iter().map(|name| format!("{TOOLS}_{name}")));
        let command = tools.bridge;
        let server = json!({
            "type": "local", "command": command, "codemode": false, "timeout": {"execution": CALL * 1000},
        });
        servers.insert(TOOLS.to_owned(), server);
    }
    let mut permission = serde_json::Map::from_iter([("*".to_owned(), Value::from("deny"))]);
    permission.extend(allowed.into_iter().map(|name| (name, Value::from("allow"))));
    let mut config = json!({
        "provider": {PROVIDER: {
            "npm": "@ai-sdk/openai-compatible", "options": options, "models": {place.model: {}},
        }},
        "model": model,
        "small_model": model,
        "permission": permission,
        "share": "disabled",
        "autoupdate": false,
    });
    if let Some(config) = config.as_object_mut().filter(|_| !servers.is_empty()) {
        config.insert("mcp".to_owned(), json!({"servers": servers}));
    }
    let on = || "1".to_owned();
    let mut env = vec![
        ("XDG_CONFIG_HOME", text(&folder)?),
        ("OPENCODE_CONFIG_CONTENT", config.to_string()),
        ("OPENCODE_DISABLE_PROJECT_CONFIG", on()),
        ("OPENCODE_DISABLE_CLAUDE_CODE", on()),
        ("OPENCODE_DISABLE_MODELS_FETCH", on()),
        ("OPENCODE_DISABLE_AUTOUPDATE", on()),
    ];
    let prompt = place.prompt.map(worded);
    let (program, mut args) = match place.own {
        Some((port, password)) => {
            env.push(("OPENCODE_PASSWORD", password.to_owned()));
            let program = text(place.program)?;
            let args = ["-c", SERVED, "opencode", &program, &port.to_string()];
            (PathBuf::from("/bin/sh"), owned(&args))
        }
        None => (place.program.to_path_buf(), owned(&["run", "--standalone"])),
    };
    args.extend(prompt);
    Ok(Launch {
        program,
        args,
        env,
        fixed: vec![settings],
    })
}
