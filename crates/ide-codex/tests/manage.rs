//! The management calls added for the overlays of Codex 0.172: what they send and read is checked against the
//! schema Codex generates, the stand-in answers in that schema, and the experimental ones count as unsupported on a
//! Codex that does not know them.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

mod common;

use std::collections::BTreeMap;

use common::{answer, check, message, ready, wait};
use ide_codex::protocol::method;
use ide_codex::test_server::{ASIDE_ASK, THREAD};
use ide_codex::wire::RpcError;
use ide_codex::{
    CodexError, Event, GoalStatus, GoalUpdate, HookHandler, PluginOrigin, PluginSource, ReviewTarget, SessionError,
};
use serde_json::{Value, json};

/// The requests this crate sends that the stable list of 0.167 lacks: the experimental ones.
const NOT_IN_0_167: [&str; 7] = [
    method::BACKGROUND_LIST,
    method::BACKGROUND_TERMINATE,
    method::REMOTE_CONTROL_DISABLE,
    method::MEMORY_STATUS,
    method::MEMORY_RESET,
    method::THREAD_MEMORY_MODE_SET,
    method::COLLABORATION_MODE_LIST,
];

/// The schemas of the parameters and the result of each new request; `None` for a request without parameters.
const SCHEMAS: [(&str, Option<&str>, &str); 30] = [
    ("plugin/list", Some("PluginListParams"), "PluginListResponse"),
    ("plugin/read", Some("PluginReadParams"), "PluginReadResponse"),
    ("plugin/install", Some("PluginInstallParams"), "PluginInstallResponse"),
    (
        "plugin/uninstall",
        Some("PluginUninstallParams"),
        "PluginUninstallResponse",
    ),
    (
        "marketplace/add",
        Some("MarketplaceAddParams"),
        "MarketplaceAddResponse",
    ),
    (
        "marketplace/remove",
        Some("MarketplaceRemoveParams"),
        "MarketplaceRemoveResponse",
    ),
    (
        "marketplace/upgrade",
        Some("MarketplaceUpgradeParams"),
        "MarketplaceUpgradeResponse",
    ),
    ("hooks/list", Some("HooksListParams"), "HooksListResponse"),
    (
        "permissionProfile/list",
        Some("PermissionProfileListParams"),
        "PermissionProfileListResponse",
    ),
    ("review/start", Some("ReviewStartParams"), "ReviewStartResponse"),
    (
        "thread/compact/start",
        Some("ThreadCompactStartParams"),
        "ThreadCompactStartResponse",
    ),
    ("thread/goal/get", Some("ThreadGoalGetParams"), "ThreadGoalGetResponse"),
    ("thread/goal/set", Some("ThreadGoalSetParams"), "ThreadGoalSetResponse"),
    (
        "thread/goal/clear",
        Some("ThreadGoalClearParams"),
        "ThreadGoalClearResponse",
    ),
    ("thread/name/set", Some("ThreadSetNameParams"), "ThreadSetNameResponse"),
    ("thread/archive", Some("ThreadArchiveParams"), "ThreadArchiveResponse"),
    ("thread/delete", Some("ThreadDeleteParams"), "ThreadDeleteResponse"),
    (
        "thread/unsubscribe",
        Some("ThreadUnsubscribeParams"),
        "ThreadUnsubscribeResponse",
    ),
    ("app/list", Some("AppsListParams"), "AppsListResponse"),
    (
        "experimentalFeature/list",
        Some("ExperimentalFeatureListParams"),
        "ExperimentalFeatureListResponse",
    ),
    (
        "experimentalFeature/enablement/set",
        Some("ExperimentalFeatureEnablementSetParams"),
        "ExperimentalFeatureEnablementSetResponse",
    ),
    (
        "account/usage/read",
        Some("NullableGetAccountTokenUsageParams"),
        "GetAccountTokenUsageResponse",
    ),
    ("memory/status", Some("MemoryStatusParams"), "MemoryStatusResponse"),
    ("memory/reset", None, "MemoryResetResponse"),
    (
        "thread/memoryMode/set",
        Some("ThreadMemoryModeSetParams"),
        "ThreadMemoryModeSetResponse",
    ),
    (
        "collaborationMode/list",
        Some("CollaborationModeListParams"),
        "CollaborationModeListResponse",
    ),
    ("thread/fork", Some("ThreadForkParams"), "ThreadForkResponse"),
    ("thread/start", Some("ThreadStartParams"), "ThreadStartResponse"),
    ("turn/start", Some("TurnStartParams"), "TurnStartResponse"),
    ("turn/interrupt", Some("TurnInterruptParams"), "TurnInterruptResponse"),
];

fn methods(version: &str) -> Value {
    let path = format!("{}/tests/fixtures/{version}/methods.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn names(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().filter_map(Value::as_str).collect()
}

#[test]
fn every_request_is_in_the_stable_list_of_0_167_or_named_as_experimental() {
    let old = methods("schema");
    let new = methods("schema-0.172");
    let stable = names(&old["clientRequests"]);
    let known: Vec<&str> = names(&new["clientRequests"])
        .into_iter()
        .chain(names(&new["experimentalClientRequests"]))
        .collect();
    for request in method::CLIENT_REQUESTS {
        assert!(
            stable.contains(&request) || NOT_IN_0_167.contains(&request),
            "{request} is neither stable in 0.167 nor named as experimental"
        );
    }
    for request in NOT_IN_0_167 {
        assert!(!stable.contains(&request), "{request} is stable in 0.167");
        assert!(known.contains(&request), "{request} is unknown to 0.172");
    }
}

/// Plays `lines` against the stand-in as `scenario`, the handshake and a thread first; the answers by request id
/// and the notifications.
fn play(scenario: &str, lines: &[Value]) -> (BTreeMap<i64, Value>, Vec<Value>) {
    let mut input = vec![
        json!({"id": 1, "method": "initialize", "params": ide_codex::initialize_params()}),
        json!({"method": "initialized"}),
        json!({"id": 2, "method": "thread/start", "params": {"cwd": "/work"}}),
    ];
    input.extend_from_slice(lines);
    let text: String = input.iter().map(|l| format!("{l}\n")).collect();
    let mut output = Vec::new();
    ide_codex::test_server::run(text.as_bytes(), &mut output, scenario, None);
    let mut answers = BTreeMap::new();
    let mut notes = Vec::new();
    for line in String::from_utf8(output).unwrap().lines() {
        let message: Value = serde_json::from_str(line).unwrap();
        match message["id"].as_i64() {
            Some(id) if message.get("method").is_none() => {
                answers.insert(id, message);
            }
            _ => notes.push(message),
        }
    }
    (answers, notes)
}

#[test]
fn the_stand_in_answers_the_new_requests_as_0_172_describes_them() {
    let thread = json!({"threadId": THREAD});
    let requests = [
        ("plugin/list", json!({"cwds": ["/work"]})),
        (
            "plugin/read",
            json!({"pluginName": "github", "remoteMarketplaceName": "openai-curated"}),
        ),
        (
            "plugin/install",
            json!({"pluginName": "figma", "remoteMarketplaceName": "openai-curated"}),
        ),
        ("plugin/uninstall", json!({"pluginId": "github@openai-curated"})),
        ("marketplace/add", json!({"source": "team/plugins"})),
        ("marketplace/remove", json!({"marketplaceName": "team"})),
        ("marketplace/upgrade", json!({})),
        ("hooks/list", thread.clone()),
        ("permissionProfile/list", json!({"cwd": "/work"})),
        (
            "permissionProfile/list",
            json!({"cwd": "/work", "cursor": "profiles-2"}),
        ),
        (
            "review/start",
            json!({"threadId": THREAD, "target": {"type": "uncommittedChanges"}}),
        ),
        ("thread/compact/start", thread.clone()),
        ("thread/goal/get", thread.clone()),
        (
            "thread/goal/set",
            json!({"threadId": THREAD, "objective": "Ship it", "origin": "user"}),
        ),
        ("thread/goal/clear", json!({"threadId": THREAD, "origin": "user"})),
        ("thread/name/set", json!({"threadId": THREAD, "name": "Renamed"})),
        ("thread/archive", thread.clone()),
        ("thread/delete", thread.clone()),
        ("app/list", json!({})),
        ("app/list", json!({"cursor": "apps-2"})),
        ("experimentalFeature/list", json!({})),
        (
            "experimentalFeature/enablement/set",
            json!({"enablement": {"unified_exec": false}}),
        ),
        ("account/usage/read", json!({})),
        ("memory/status", json!({})),
        ("memory/reset", Value::Null),
        ("thread/memoryMode/set", json!({"threadId": THREAD, "mode": "disabled"})),
        ("collaborationMode/list", json!({})),
    ];
    let lines: Vec<Value> = requests
        .iter()
        .enumerate()
        .map(|(n, (method, params))| json!({"id": 10 + n, "method": method, "params": params}))
        .collect();
    let (answers, notes) = play("new", &lines);
    for (n, (method, _)) in requests.iter().enumerate() {
        let answer = &answers[&(10 + i64::try_from(n).unwrap())];
        let (_, _, response) = SCHEMAS.iter().find(|(m, _, _)| m == method).unwrap();
        assert!(answer.get("error").is_none(), "{method}: {answer}");
        check(response, &answer["result"], false);
    }
    let note = |name: &str| notes.iter().find(|n| n["method"] == name).unwrap()["params"].clone();
    check("ThreadGoalUpdatedNotification", &note("thread/goal/updated"), false);
    check("ThreadGoalClearedNotification", &note("thread/goal/cleared"), false);
}

#[test]
fn a_side_thread_of_the_stand_in_opens_and_answers_as_0_172_does() {
    let lines = [
        json!({"id": 10, "method": "thread/fork", "params": {"threadId": THREAD, "ephemeral": true,
            "excludeTurns": true, "lastTurnId": "turn-1", "approvalPolicy": "never", "sandbox": "read-only"}}),
        json!({"id": 11, "method": "turn/start", "params": {"threadId": "thr_aside_1",
            "input": [{"type": "text", "text": "Why?", "text_elements": []}]}}),
        json!({"id": ASIDE_ASK, "result": {"decision": "decline"}}),
        json!({"id": 12, "method": "thread/unsubscribe", "params": {"threadId": "thr_aside_1"}}),
    ];
    let (answers, notes) = play("basic", &lines);
    check("ThreadForkResponse", &answers[&10]["result"], false);
    check("ThreadUnsubscribeResponse", &answers[&12]["result"], false);
    let started = notes
        .iter()
        .find(|n| n["method"] == "thread/started" && n["params"]["thread"]["ephemeral"] == true)
        .unwrap();
    check("ThreadStartedNotification", &started["params"], false);
    assert_eq!(started["params"]["thread"]["forkedFromId"], THREAD);
    assert!(started["params"]["thread"]["parentThreadId"].is_null());
    assert!(
        notes
            .iter()
            .any(|n| n["method"] == "turn/completed" && n["params"]["threadId"] == "thr_aside_1")
    );
}

/// Checks every request of `sent` whose method has a schema here against it.
fn check_sent(sent: &[Value]) -> usize {
    let mut checked = 0;
    for request in sent {
        let Some(name) = request["method"].as_str() else {
            continue;
        };
        if request.get("id").is_some() {
            assert!(
                method::CLIENT_REQUESTS.contains(&name),
                "{name} is no constant of protocol::method"
            );
        }
        if let Some((_, Some(params), _)) = SCHEMAS.iter().find(|(m, _, _)| *m == name) {
            check(params, &request["params"], true);
            checked += 1;
        }
    }
    checked
}

#[test]
fn the_new_calls_send_what_the_schema_defines_and_read_the_answers_into_their_types() {
    let run = ready("new", "manage-new");
    let list = answer(run.session.plugins()).unwrap();
    let market = &list.marketplaces[0];
    assert_eq!(market.plugins.len(), 2);
    assert!(market.plugins[0].installed && market.plugins[0].local_version.as_deref() == Some("1.1.0"));
    assert!(matches!(market.plugins[0].source, PluginSource::Local { .. }));
    let origin = PluginOrigin::Path(market.path.clone().unwrap());
    let detail = answer(run.session.plugin_read("github", &origin)).unwrap();
    assert_eq!(detail.mcp_servers, ["github"]);
    let installed = answer(
        run.session
            .plugin_install("figma", &PluginOrigin::Remote("openai-curated".into())),
    )
    .unwrap();
    assert_eq!(installed.apps_needing_auth[0].name, "Figma");
    answer(run.session.plugin_uninstall("github@openai-curated")).unwrap();
    assert_eq!(
        answer(run.session.marketplace_add("team/plugins", Some("main")))
            .unwrap()
            .marketplace_name,
        "team"
    );
    answer(run.session.marketplace_remove("team")).unwrap();
    assert_eq!(
        answer(run.session.marketplace_upgrade(None)).unwrap().selected,
        ["openai-curated"]
    );
    let hooks = answer(run.session.hooks()).unwrap();
    assert_eq!((hooks[0].hooks.len(), hooks[0].warnings.len()), (2, 1));
    assert!(matches!(&hooks[0].hooks[0].handler, HookHandler::Command { command, .. } if command == "./lint.sh"));
    assert_eq!(hooks[0].hooks[0].trust_status, "untrusted");
    let profiles = answer(run.session.permission_profiles()).unwrap();
    assert_eq!(profiles.len(), 3, "both pages");
    let apps = answer(run.session.apps()).unwrap();
    assert_eq!(apps.iter().filter(|app| app.is_accessible).count(), 2, "both pages");
    let features = answer(run.session.experimental_features()).unwrap();
    assert_eq!(features.len(), 3);
    let set = answer(run.session.set_experimental_feature("js_repl", true)).unwrap();
    assert_eq!(set.get("js_repl"), Some(&true));
    let usage = answer(run.session.usage()).unwrap();
    assert_eq!((usage.summary.lifetime_tokens, usage.daily.len()), (Some(1_250_000), 2));
    assert!(answer(run.session.memory_status()).unwrap().ready);
    answer(run.session.memory_reset()).unwrap();
    answer(run.session.set_memory_mode(false).unwrap()).unwrap();
    let modes = answer(run.session.collaboration_modes()).unwrap();
    assert_eq!(modes[0].mode.as_deref(), Some("plan"));
    let commit = ReviewTarget::Commit {
        sha: "abc123".into(),
        title: None,
    };
    assert_eq!(answer(run.session.review(&commit).unwrap()).unwrap().thread_id, THREAD);
    answer(run.session.compact().unwrap()).unwrap();
    answer(run.session.set_name("Renamed").unwrap()).unwrap();
    wait("the name", || run.session.with_thread(|t| t.title() == "Renamed"));
    answer(run.session.archive().unwrap()).unwrap();
    answer(run.session.delete().unwrap()).unwrap();
    let sent = run.sent();
    assert!(check_sent(&sent) >= 20, "the new requests were checked");
    assert_eq!(run.last("permissionProfile/list")["params"]["cursor"], "profiles-2");
    assert!(run.last("memory/reset").get("params").is_none());
}

#[test]
fn goals_are_set_and_cleared_as_the_user_and_their_notifications_reach_the_ui() {
    let run = ready("basic", "manage-goal");
    assert_eq!(answer(run.session.goal_get().unwrap()).unwrap(), None);
    let update = GoalUpdate {
        objective: Some("Ship it".into()),
        token_budget: Some(50_000),
        ..GoalUpdate::default()
    };
    let goal = answer(run.session.goal_set(&update).unwrap()).unwrap();
    assert_eq!((goal.objective.as_str(), goal.token_budget), ("Ship it", Some(50_000)));
    assert_eq!(run.last("thread/goal/set")["params"]["origin"], "user");
    wait("the goal", || run.session.goal().is_some());
    assert!(run.events.has(|e| matches!(e, Event::Goal)));
    let paused = GoalUpdate {
        status: Some(GoalStatus::Paused),
        ..GoalUpdate::default()
    };
    answer(run.session.goal_set(&paused).unwrap()).unwrap();
    wait("the paused goal", || {
        run.session
            .goal()
            .is_some_and(|g| g.status == GoalStatus::Paused && g.objective == "Ship it")
    });
    assert!(answer(run.session.goal_clear().unwrap()).unwrap());
    assert_eq!(run.last("thread/goal/clear")["params"]["origin"], "user");
    wait("no goal", || run.session.goal().is_none());
    check_sent(&run.sent());
}

#[test]
fn the_experimental_requests_are_unsupported_on_codex_0_167() {
    let run = ready("basic", "manage-young");
    let status = answer(run.session.memory_status()).unwrap_err();
    assert!(status.is_unsupported(), "{status:?}");
    assert!(answer(run.session.collaboration_modes()).unwrap_err().is_unsupported());
    assert!(
        answer(run.session.set_memory_mode(true).unwrap())
            .unwrap_err()
            .is_unsupported()
    );
    assert!(answer(run.session.memory_reset()).unwrap_err().is_unsupported());
    assert!(answer(run.session.plugins()).is_ok());
}

#[test]
fn unsupported_recognises_the_three_shapes_of_an_unknown_request() {
    let server = |code, message: &str| SessionError::Own(CodexError::Server(RpcError::new(code, message)));
    assert!(server(RpcError::METHOD_NOT_FOUND, "method not found").is_unsupported());
    assert!(server(-32600, "Invalid request: unknown variant `memory/status`").is_unsupported());
    assert!(server(-32600, "thread/memoryMode/set requires experimentalApi capability").is_unsupported());
    assert!(!server(-32600, "no rollout found for thread id thr_1").is_unsupported());
    assert!(!SessionError::Closed.is_unsupported());
}

#[test]
fn a_collaboration_mode_goes_out_with_the_next_turn_and_the_model_in_use() {
    let run = ready("new", "manage-plan");
    run.session.set_collaboration_mode(Some("plan")).unwrap();
    run.session.send(message("quick")).unwrap();
    wait("the turn", || run.sent_methods().iter().any(|m| m == "turn/start"));
    let params = run.last("turn/start")["params"].clone();
    assert_eq!(
        params["collaborationMode"],
        json!({"mode": "plan", "settings": {"model": "gpt-5.5", "reasoning_effort": "medium",
            "developer_instructions": null}})
    );
    assert!(params.get("permissions").is_none());
    check("TurnStartParams", &params, true);
}

#[test]
fn the_collaboration_option_is_offered_once_listed_and_goes_out_with_the_next_turn() {
    let run = ready("new", "manage-plan-option");
    wait("the modes", || {
        run.session.capabilities().collaboration_modes.len() == 2
    });
    run.session.set_option("collaboration", "plan").unwrap();
    assert_eq!(run.session.capabilities().collaboration.as_deref(), Some("plan"));
    assert!(run.events.has(|e| matches!(e, Event::Capabilities)));
    run.session.send(message("quick")).unwrap();
    wait("the turn", || run.sent_methods().iter().any(|m| m == "turn/start"));
    let params = run.last("turn/start")["params"].clone();
    assert_eq!(params["collaborationMode"]["mode"], "plan");
    assert_eq!(params["collaborationMode"]["settings"]["model"], "gpt-5.5");
    check("TurnStartParams", &params, true);
    run.session.set_option("collaboration", "default").unwrap();
    assert_eq!(run.session.capabilities().collaboration, None);
}

#[test]
fn a_codex_without_collaboration_modes_offers_none() {
    let run = ready("basic", "manage-plan-none");
    wait("the list was asked for", || {
        run.sent_methods().iter().any(|m| m == "collaborationMode/list")
    });
    assert!(run.session.capabilities().collaboration_modes.is_empty());
}

#[test]
fn the_usage_probe_reads_the_windows_without_opening_a_thread() {
    let (launch, log) = common::launch("basic", "usage-probe");
    let supervisor = ide_process::Supervisor::new();
    let limits = ide_codex::read_usage(&supervisor, &launch, std::time::Duration::from_secs(15)).unwrap();
    assert_eq!(limits[0].window, "five_hour");
    let sent: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|m| m["method"].as_str().map(str::to_string))
        .collect();
    assert_eq!(sent, ["initialize", "initialized", "account/rateLimits/read"]);
}

#[test]
fn the_usage_probe_reports_a_missing_program() {
    let (mut launch, _) = common::launch("basic", "usage-missing");
    launch.program = launch.cwd.join("no-codex");
    let result = ide_codex::read_usage(
        &ide_process::Supervisor::new(),
        &launch,
        std::time::Duration::from_secs(5),
    );
    assert!(matches!(result, Err(SessionError::NotFound(_))));
}
