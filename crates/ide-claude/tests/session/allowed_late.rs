//! Long commands the user allows only after the delay that moves work to the background.

use super::*;

#[test]
fn a_long_command_allowed_after_the_delay_still_moves_to_the_background() {
    let dir = scratch("background-after-answer");
    let mut launch = stand_in(
        &dir,
        json!({"subscriptionType": "pro", "apiProvider": "firstParty"}),
        &[
            json!({"type": "system", "subtype": "init", "session_id": "s-b", "cwd": "/w", "model": "claude-haiku-5-5", "permissionMode": "default", "tools": ["Bash"], "claude_code_version": "2.1.335"}),
            json!({"type": "assistant", "message": {"id": "m1", "type": "message", "role": "assistant", "content": [{"type": "tool_use", "id": "toolu_x", "name": "Bash", "input": {"command": "sleep 60"}}]}, "parent_tool_use_id": null, "session_id": "s-b", "uuid": "u-1"}),
            json!({"type": "control_request", "request_id": "cli-1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "sleep 60"}, "tool_use_id": "toolu_x"}}),
        ],
    );
    launch.background_after = Some(Duration::from_millis(200));
    let supervisor = Supervisor::new();
    let (session, _rx) = start(&launch, &supervisor);
    let moved = || {
        let text = std::fs::read_to_string(dir.join("written.ndjson")).unwrap_or_default();
        text.lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .any(|f| f["request"]["subtype"] == "background_tasks" && f["request"]["tool_use_id"] == "toolu_x")
    };
    eventually(WAIT, "the question", || {
        session.with_thread(|t| !t.pending_requests().is_empty())
    });
    std::thread::sleep(Duration::from_millis(500));
    assert!(!moved(), "a call that waits for the user does not run");
    session
        .answer(
            "cli-1",
            PermissionAnswer::Allow {
                updated_input: None,
                always: Vec::new(),
            },
        )
        .unwrap();
    eventually(WAIT, "the command to move to the background", moved);
    session.close_input();
}
