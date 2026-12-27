use super::*;

const OURS: &str = "/Users/me/Library/Application Support/id/mcp/ide-mcp";
const DEBUG: &str = "/Users/me/Library/Application Support/id.debug/mcp/ide-mcp";

fn read(harness: Harness, stdout: &str) -> Result<Registered, Explained> {
    harness.registered(true, stdout, "", Path::new(OURS))
}

/// What the agent prints for an entry that starts `command`.
fn printed(harness: Harness, command: &str) -> String {
    let id = harness.id();
    match harness {
        Harness::Claude => format!(
            "{SERVER}:\n  Scope: User config (available in all your projects)\n  Status: ✘ Failed to connect\n  Type: stdio\n  Command: {command}\n  Args: --client {id}\n\nTo remove this server, run: claude mcp remove {SERVER} -s user\n"
        ),
        Harness::Codex => format!(
            r#"{{"name":"{SERVER}","enabled":true,"transport":{{"type":"stdio","command":"{command}","args":["--client","{id}"]}}}}"#
        ),
        Harness::OpenCode => format!(
            r#"[{{"type":"document","path":"/c/opencode.json","info":{{"mcp":{{"servers":{{"{SERVER}":{{"type":"local","command":["{command}","--client","{id}"]}}}}}}}}}},{{"type":"directory","path":"/c"}}]"#
        ),
        Harness::Antigravity => format!(
            "NAME   TYPE   STATUS   COMMAND/URL\ndocs  stdio  enabled  /opt/docs\n{SERVER}  stdio  enabled  {command} --client {id}\n"
        ),
    }
}

#[test]
fn every_agent_s_entry_is_told_by_the_program_it_starts() {
    for harness in Harness::ALL {
        assert_eq!(
            read(harness, &printed(harness, OURS)),
            Ok(Registered::Ours),
            "{harness:?}"
        );
        assert_eq!(
            read(harness, &printed(harness, DEBUG)),
            Ok(Registered::Elsewhere),
            "{harness:?}"
        );
        assert_eq!(
            read(harness, &printed(harness, "/opt/other")),
            Ok(Registered::Other),
            "{harness:?}"
        );
    }
}

#[test]
fn an_entry_that_is_an_address_is_another_s() {
    let claude = format!("{SERVER}:\n  Type: http\n  URL: https://example.org/mcp\n");
    assert_eq!(read(Harness::Claude, &claude), Ok(Registered::Other));
    let codex = r#"{"transport":{"type":"streamable_http","url":"http://127.0.0.1/mcp"}}"#;
    assert_eq!(read(Harness::Codex, codex), Ok(Registered::Other));
    let opencode = format!(r#"[{{"info":{{"mcp":{{"{SERVER}":{{"type":"remote","url":"http://x"}}}}}}}}]"#);
    assert_eq!(read(Harness::OpenCode, &opencode), Ok(Registered::Other));
    let antigravity = format!("NAME TYPE STATUS COMMAND/URL\n{SERVER}  http  enabled  https://example.org/mcp");
    assert_eq!(read(Harness::Antigravity, &antigravity), Ok(Registered::Other));
}

#[test]
fn without_an_entry_there_is_none() {
    let missing = "No MCP server named \"x\". Run `claude mcp add` to add one.";
    let program = Path::new(OURS);
    assert_eq!(
        Harness::Claude.registered(false, "", missing, program),
        Ok(Registered::No)
    );
    let missing = "Error: No MCP server named 'x' found.";
    assert_eq!(
        Harness::Codex.registered(false, "", missing, program),
        Ok(Registered::No)
    );
    assert_eq!(
        read(Harness::OpenCode, r#"[{"type":"directory","path":"/c"}]"#),
        Ok(Registered::No)
    );
    assert_eq!(
        read(Harness::Antigravity, "No MCP servers configured."),
        Ok(Registered::No)
    );
    let similar = format!("NAME TYPE STATUS COMMAND/URL\n{SERVER}-old  stdio  enabled  /opt/other");
    assert_eq!(read(Harness::Antigravity, &similar), Ok(Registered::No));
}

#[test]
fn an_agent_that_does_not_answer_is_not_taken_for_one_without_an_entry() {
    let broken = "\nError: failed to load bootstrap configuration\n\nCaused by:\n    0: config.toml:1:5\n";
    for harness in Harness::ALL {
        assert_eq!(
            harness.registered(false, "", broken, Path::new(OURS)),
            Err(Explained("failed to load bootstrap configuration".to_owned()))
        );
    }
    assert_eq!(read(Harness::OpenCode, "not json"), Err(Explained(String::new())));
}

#[test]
fn only_a_missing_entry_is_added_and_only_ours_is_removed() {
    for harness in Harness::ALL {
        assert_eq!(harness.step(true, Registered::No), Step::Add);
        assert_eq!(harness.step(false, Registered::No), Step::Leave);
        assert_eq!(harness.step(true, Registered::Ours), Step::Leave);
        for wanted in [true, false] {
            assert_eq!(harness.step(wanted, Registered::Other), Step::Leave);
            assert_eq!(harness.step(wanted, Registered::Elsewhere), Step::Leave);
        }
    }
    assert_eq!(Harness::Claude.step(false, Registered::Ours), Step::Remove);
    assert_eq!(Harness::OpenCode.step(false, Registered::Ours), Step::Remove);
}

#[test]
fn it_is_registered_for_the_user_and_says_with_whom() {
    let args = Harness::Claude.adds(Path::new(OURS));
    assert_eq!(
        args,
        ["mcp", "add", "-s", "user", SERVER, "--", OURS, "--client", "claude"]
    );
    assert!(Harness::OpenCode.adds(Path::new(OURS)).contains(&"--global".to_owned()));
}
