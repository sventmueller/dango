use ide_agent_core::json::read;
use serde_json::json;

use super::*;

#[test]
fn an_opened_thread_reads_whole_and_tells_a_present_policy() {
    let full: ThreadOpened = read(
        &json!({"thread": {"id": "t", "turns": [{"id": "a", "status": "completed"}, 7]},
        "model": "gpt", "modelProvider": "openai", "reasoningEffort": "high", "cwd": "/w",
        "approvalPolicy": "never", "sandbox": {"type": "readOnly"}}),
    );
    assert_eq!(full.thread.id.as_deref(), Some("t"));
    let turns: Vec<_> = full.thread.turns.iter().map(|t| t.id.as_deref()).collect();
    assert_eq!(turns, [Some("a"), None]);
    assert_eq!(
        (
            full.model.as_deref(),
            full.model_provider.as_deref(),
            full.reasoning_effort.as_deref()
        ),
        (Some("gpt"), Some("openai"), Some("high"))
    );
    assert_eq!(full.cwd.as_deref(), Some("/w"));
    assert_eq!(full.approval_policy, Some(Some("never".into())));
    assert_eq!(full.sandbox.and_then(|s| s.kind).as_deref(), Some("readOnly"));

    let odd: ThreadOpened = read(&json!({"thread": "t", "model": 1, "approvalPolicy": {"granular": {}},
        "sandbox": null}));
    assert!(odd.thread.id.is_none() && odd.model.is_none());
    assert_eq!(odd.approval_policy, Some(None), "there, but no name");
    assert!(odd.sandbox.is_some_and(|s| s.kind.is_none()), "there, as null");
    let none: ThreadOpened = read(&json!({}));
    assert!(none.approval_policy.is_none() && none.sandbox.is_none());
    assert!(read::<ThreadOpened>(&json!([1])).thread.id.is_none());
}

#[test]
fn a_turn_answer_names_its_turn_and_keeps_its_error() {
    let full: TurnAnswer = read(
        &json!({"turn": {"id": "u", "status": "failed", "error": {"message": "m"}},
        "reviewThreadId": "r"}),
    );
    assert_eq!(
        (full.turn.id.as_deref(), full.turn.status.as_deref()),
        (Some("u"), Some("failed"))
    );
    assert_eq!(full.turn.error, json!({"message": "m"}));
    assert_eq!(full.review_thread_id.as_deref(), Some("r"));
    let odd: TurnAnswer = read(&json!({"turn": ["u"], "reviewThreadId": null}));
    assert!(odd.turn.id.is_none() && odd.turn.error.is_null() && odd.review_thread_id.is_none());
    assert_eq!(
        read::<TurnHead>(&json!({"id": 1, "error": "boom"})).error,
        json!("boom")
    );
}

#[test]
fn an_account_reads_only_as_an_object() {
    let full: AccountRead = read(
        &json!({"account": {"type": "chatgpt", "email": "a@b", "planType": "pro"},
        "requiresOpenaiAuth": true}),
    );
    let account = full.account.unwrap();
    assert_eq!(
        (
            account.kind.as_deref(),
            account.email.as_deref(),
            account.plan_type.as_deref()
        ),
        (Some("chatgpt"), Some("a@b"), Some("pro"))
    );
    assert!(full.requires_openai_auth);
    let odd: AccountRead = read(&json!({"account": "chatgpt", "requiresOpenaiAuth": "yes"}));
    assert!(odd.account.is_none() && !odd.requires_openai_auth);
    assert!(read::<AccountRead>(&json!({"account": null})).account.is_none());
    assert!(
        read::<AccountRead>(&json!({"account": {}}))
            .account
            .is_some_and(|a| a.kind.is_none())
    );
}

#[test]
fn a_list_and_a_page_keep_their_entries_and_tell_the_last_page() {
    assert_eq!(read::<Data>(&json!({"data": [1]})).data, json!([1]));
    assert!(read::<Data>(&json!({"data": null})).data.is_null());
    assert!(read::<Data>(&json!({})).data.is_null());

    let page: Page = read(&json!({"data": [{"a": 1}, 2], "nextCursor": "c"}));
    assert_eq!(page.data, Some(vec![json!({"a": 1}), json!(2)]));
    assert_eq!(page.next_cursor.as_ref().and_then(Cursor::next), Some("c"));
    let last: Page = read(&json!({"data": [], "nextCursor": null}));
    assert!(last.next_cursor.is_none());
    let odd: Page = read(&json!({"data": {"a": 1}, "nextCursor": 5}));
    assert!(odd.data.is_none());
    assert!(
        odd.next_cursor.as_ref().is_some_and(|c| c.next().is_none()),
        "goes on, but nowhere"
    );
    assert!(read::<Page>(&json!({})).next_cursor.is_none());
}

#[test]
fn mcp_servers_name_their_tools_and_a_list_is_needed() {
    let list: McpServerList = read(&json!({"data": [
        {"name": "s", "authStatus": "oAuth", "tools": {"b": {}, "a": 1}, "toolsError": "e"},
        "not a server", {"name": 2, "tools": ["a"]}]}));
    let servers = list.data.unwrap();
    assert_eq!(servers[0].name.as_deref(), Some("s"));
    assert_eq!(servers[0].auth_status.as_deref(), Some("oAuth"));
    assert_eq!(servers[0].tools.keys().collect::<Vec<_>>(), ["b", "a"]);
    assert_eq!(servers[0].tools_error.as_deref(), Some("e"));
    assert!(servers[1].name.is_none());
    assert!(servers[2].name.is_none() && servers[2].tools.0.is_empty());
    assert!(read::<McpServerList>(&json!({"data": {}})).data.is_none());
}

#[test]
fn small_answers_read_whole_or_in_part() {
    let init: Initialized = read(&json!({"userAgent": "codex/1", "codexHome": "/h"}));
    assert_eq!(
        (init.user_agent.as_deref(), init.codex_home.as_deref()),
        (Some("codex/1"), Some("/h"))
    );
    assert!(read::<Initialized>(&json!({"userAgent": 1})).user_agent.is_none());

    assert_eq!(
        read::<SkillWritten>(&json!({"effectiveEnabled": false})).effective_enabled,
        Some(false)
    );
    assert_eq!(
        read::<SkillWritten>(&json!({"effectiveEnabled": "no"})).effective_enabled,
        None
    );

    let login: LoginStart = read(&json!({"type": "chatgptDeviceCode", "loginId": "l", "userCode": "U",
        "verificationUrl": "https://v", "authUrl": 3}));
    assert_eq!(login.kind.as_deref(), Some("chatgptDeviceCode"));
    assert_eq!(
        (
            login.login_id.as_deref(),
            login.user_code.as_deref(),
            login.verification_url.as_deref()
        ),
        (Some("l"), Some("U"), Some("https://v"))
    );
    assert!(login.auth_url.is_none());

    assert!(read::<GoalCleared>(&json!({"cleared": true})).cleared);
    assert!(!read::<GoalCleared>(&json!({"cleared": 1})).cleared);

    assert_eq!(
        read::<GoalAnswer>(&json!({"goal": {"a": 1}})).goal,
        Some(json!({"a": 1}))
    );
    assert_eq!(read::<GoalAnswer>(&json!({"goal": null})).goal, None);
    assert_eq!(read::<GoalAnswer>(&json!({"goal": 3})).goal, Some(json!(3)));

    assert_eq!(
        read::<EnablementSet>(&json!({"enablement": {"x": true}})).enablement,
        json!({"x": true})
    );
    assert!(read::<EnablementSet>(&json!({})).enablement.is_null());

    assert_eq!(read::<PluginRead>(&json!({"plugin": null})).plugin, Some(Value::Null));
    assert_eq!(read::<PluginRead>(&json!({})).plugin, None);

    let pairing: PairingAnswer = read(&json!({"manualPairingCode": "M", "pairingCode": "P", "expiresAt": 5}));
    assert_eq!(
        (
            pairing.manual_pairing_code.as_deref(),
            pairing.pairing_code.as_deref(),
            pairing.expires_at
        ),
        (Some("M"), Some("P"), Some(5))
    );
    let odd: PairingAnswer = read(&json!({"manualPairingCode": null, "expiresAt": -1}));
    assert!(odd.manual_pairing_code.is_none() && odd.expires_at.is_none());
}
