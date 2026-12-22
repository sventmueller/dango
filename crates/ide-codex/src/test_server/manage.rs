//! The stand-in's answers to the management calls, in the shapes Codex 0.172 answers them. The methods of the
//! experimental API that 0.167 lacks are refused as unknown unless the scenario is `new`.

use std::io::Write;

use serde_json::{Value, json};

use super::{OLDER_THREAD, Server, THREAD, thread};

/// The methods only the scenario `new` knows.
const YOUNG: [&str; 4] = [
    "memory/status",
    "memory/reset",
    "thread/memoryMode/set",
    "collaborationMode/list",
];

/// How many apps the stand-in's directory lists that the account never connected.
const DIRECTORY: usize = 3000;

fn plugin(name: &str, installed: bool) -> Value {
    json!({"id": format!("{name}@openai-curated"), "name": name, "version": "1.2.0",
           "localVersion": if installed { json!("1.1.0") } else { Value::Null }, "enabled": installed,
           "installed": installed, "authPolicy": "ON_INSTALL", "installPolicy": "AVAILABLE",
           "availability": "AVAILABLE", "keywords": [],
           "source": {"type": "local", "path": format!("/home/.codex/plugins/openai-curated/{name}")},
           "interface": {"displayName": name.to_uppercase(), "shortDescription": format!("Works with {name}"),
                         "capabilities": [], "screenshots": [], "screenshotUrls": []}})
}

fn hook(key: &str, event: &str, matcher: Option<&str>, command: &str, trust: [&str; 2]) -> Value {
    json!({"key": key, "eventName": event, "matcher": matcher, "handlerType": "command", "command": command,
           "async": false, "sourcePath": format!("/work/.codex/{key}.json"), "source": trust[0],
           "trustStatus": trust[1], "enabled": true, "isManaged": false, "currentHash": "h1", "displayOrder": 0,
           "timeoutSec": 60})
}

fn app(id: &str, name: &str) -> Value {
    json!({"id": id, "name": name, "description": format!("{name} for Codex"), "isAccessible": true,
           "isEnabled": true, "installUrl": format!("https://apps.example.test/{id}"), "pluginDisplayNames": []})
}

/// The first page of the account's apps: one connected, then a directory as long as the real one, none of it connected.
fn directory() -> Vec<Value> {
    let listed = (0..DIRECTORY).map(|n| {
        let mut app = app(&format!("directory_{n}"), &format!("Directory app {n}"));
        app["isAccessible"] = json!(false);
        app
    });
    std::iter::once(app("connector_github", "GitHub"))
        .chain(listed)
        .collect()
}

fn feature(name: &str, stage: &str, enabled: bool) -> Value {
    json!({"name": name, "stage": stage, "displayName": name.replace('_', " "), "description": null,
           "announcement": null, "enabled": enabled, "defaultEnabled": false})
}

/// The answers of the plugin and marketplace calls.
fn plugins(method: &str, params: &Value) -> Option<Value> {
    let market = "/home/.codex/plugins/openai-curated/marketplace.json";
    Some(match method {
        "plugin/list" => json!({"marketplaces": [{"name": "openai-curated", "path": market,
            "interface": {"displayName": "OpenAI"}, "plugins": [plugin("github", true), plugin("figma", false)]}],
            "marketplaceLoadErrors": [], "featuredPluginIds": ["figma@openai-curated"]}),
        "plugin/read" => {
            let name = params["pluginName"].as_str().unwrap_or("github");
            json!({"plugin": {"summary": plugin(name, name == "github"), "marketplaceName": "openai-curated",
                "marketplacePath": market, "description": "Pull requests and issues",
                "skills": [{"name": "triage", "description": "Sorts issues", "enabled": true}],
                "apps": [], "appTemplates": [], "hooks": [], "mcpServers": [name]}})
        }
        "plugin/install" => json!({"appsNeedingAuth": [{"id": "connector_figma", "name": "Figma"}],
                                   "authPolicy": "ON_INSTALL"}),
        "plugin/uninstall" => json!({}),
        "marketplace/add" => json!({"alreadyAdded": false, "installedRoot": "/home/.codex/plugins/team",
                                    "marketplaceName": "team"}),
        "marketplace/remove" => json!({"marketplaceName": params["marketplaceName"],
                                       "installedRoot": "/home/.codex/plugins/team"}),
        "marketplace/upgrade" => json!({"errors": [], "selectedMarketplaces": ["openai-curated"],
                                        "upgradedRoots": []}),
        _ => return None,
    })
}

/// The answers of the lists, two of them paginated.
fn list(method: &str, params: &Value) -> Option<Value> {
    let second = !params["cursor"].is_null();
    Some(match method {
        "hooks/list" => json!({"data": [{"cwd": "/work", "hooks": [
            hook("lint", "preToolUse", Some("Bash"), "./lint.sh", ["project", "untrusted"]),
            hook("notify", "stop", None, "say done", ["user", "trusted"])],
            "warnings": ["hooks.json: unknown key `when`"], "errors": []}]}),
        "permissionProfile/list" if second => json!({"data": [
            {"id": ":danger-full-access", "description": null, "allowed": true}], "nextCursor": null}),
        "permissionProfile/list" => json!({"data": [
            {"id": ":read-only", "description": null, "allowed": true},
            {"id": ":workspace", "description": null, "allowed": true}], "nextCursor": "profiles-2"}),
        "app/list" if second => json!({"data": [app("connector_slack", "Slack")], "nextCursor": null}),
        "app/list" => json!({"data": directory(), "nextCursor": "apps-2"}),
        "experimentalFeature/list" => json!({"data": [feature("unified_exec", "beta", true),
            feature("web_search_request", "stable", false), feature("js_repl", "underDevelopment", false)],
            "nextCursor": null}),
        "experimentalFeature/enablement/set" => json!({"enablement": params["enablement"]}),
        "account/usage/read" => json!({"summary": {"lifetimeTokens": 1_250_000, "peakDailyTokens": 310_000,
            "longestRunningTurnSec": 540, "currentStreakDays": 4, "longestStreakDays": 12},
            "dailyUsageBuckets": [{"startDate": "2026-11-29", "tokens": 120_000},
                                  {"startDate": "2026-11-30", "tokens": 310_000}]}),
        _ => return None,
    })
}

impl<W: Write> Server<W> {
    pub(super) fn manage(&mut self, id: &Value, method: &str, params: &Value) -> bool {
        if self.young(id, method) || self.thread_call(id, method, params) {
            return true;
        }
        if let Some(result) = plugins(method, params).or_else(|| list(method, params)) {
            self.reply(id, result);
            return true;
        }
        let result = match method {
            "account/read" if self.scenario == "signin" => json!({"account": null, "requiresOpenaiAuth": true}),
            "account/read" => json!({"account": {"type": "chatgpt", "email": "dev@example.test", "planType": "plus"},
                                     "requiresOpenaiAuth": true}),
            "model/list" => json!({"data": [
                {"id": "gpt-5.5", "model": "gpt-5.5", "displayName": "GPT-5.5", "description": "", "hidden": false,
                 "isDefault": true, "defaultReasoningEffort": "medium", "inputModalities": ["text", "image"],
                 "supportedReasoningEfforts": [{"reasoningEffort": "low", "description": ""},
                                               {"reasoningEffort": "medium", "description": ""},
                                               {"reasoningEffort": "high", "description": ""}]},
                {"id": "gpt-5.5-mini", "model": "gpt-5.5-mini", "displayName": "Mini", "description": "",
                 "hidden": false, "isDefault": false, "defaultReasoningEffort": "low",
                 "supportedReasoningEfforts": [{"reasoningEffort": "low", "description": ""}]}],
                "nextCursor": null}),
            "thread/list" => {
                let mut older = thread(json!([]), Some("Begun in the terminal"));
                older["id"] = json!(OLDER_THREAD);
                json!({"data": [thread(json!([]), Some("Earlier")), older], "nextCursor": null})
            }
            "thread/revert" => json!({"thread": thread(json!([]), None)}),
            "thread/fork" => json!({"thread": {"id": "thr_fork", "preview": "", "cwd": "/work", "createdAt": 3,
                                    "updatedAt": 3, "forkedFromId": params["threadId"]}}),
            "config/read" => json!({"config": {"model": "gpt-5.5"}, "origins": {}}),
            "config/value/write" | "config/batchWrite" => {
                json!({"filePath": "/home/.codex/config.toml", "version": "v2", "status": "ok"})
            }
            "mcpServerStatus/list" => json!({"data": [{"name": "docs", "authStatus": "notLoggedIn",
                "tools": {"search": {}}, "resources": [], "resourceTemplates": []}], "nextCursor": null}),
            "mcpServer/oauth/login" => json!({"authorizationUrl": "https://auth.example.test/mcp", "loginId": "m1"}),
            "skills/list" => json!({"data": [{"cwd": "/work", "errors": [], "skills": [{"name": "review",
                "description": "Reviews", "path": "/work/.codex/skills/review/SKILL.md", "enabled": true,
                "scope": "repo"}]}]}),
            "skills/config/write" => json!({"effectiveEnabled": params["enabled"]}),
            "account/rateLimits/read" => json!({"rateLimits": {"primary": {"usedPercent": 42,
                "windowDurationMins": 300, "resetsAt": 2000000000}}}),
            "account/login/start" => json!({"type": "chatgpt", "authUrl": "https://auth.example.test/login",
                                            "loginId": "l1"}),
            "feedback/upload" => json!({"threadId": params["threadId"]}),
            "config/mcpServer/reload" | "account/logout" | "account/login/cancel" => json!({}),
            _ => return false,
        };
        self.reply(id, result);
        if method == "account/login/start" {
            self.note("account/login/completed", json!({"loginId": "l1", "success": true}));
        }
        if method == "mcpServer/oauth/login" {
            let name = params["name"].as_str().unwrap_or_default();
            let completed = if name == "docs" {
                json!({"name": name, "success": true})
            } else {
                json!({"name": name, "success": false, "error": "no such server"})
            };
            self.note("mcpServer/oauthLogin/completed", completed);
        }
        true
    }

    /// Refuses what 0.167 does not know, as an old server does.
    fn young(&mut self, id: &Value, method: &str) -> bool {
        if !YOUNG.contains(&method) {
            return false;
        }
        if self.scenario != "new" {
            self.error(id, -32601, &format!("method not found: {method}"));
            return true;
        }
        let result = match method {
            "memory/status" => json!({"v2ConsolidatedThreads": 3, "v2Ready": true}),
            "collaborationMode/list" => json!({"data": [
                {"name": "Plan", "mode": "plan", "model": null, "reasoning_effort": "medium"},
                {"name": "Default", "mode": "default", "model": null, "reasoning_effort": null}]}),
            _ => json!({}),
        };
        self.reply(id, result);
        true
    }

    /// The calls that act on the thread, some of which the server follows with a notification.
    fn thread_call(&mut self, id: &Value, method: &str, params: &Value) -> bool {
        match method {
            "review/start" => {
                let turn = json!({"id": "turn-review", "items": [], "status": "inProgress"});
                self.reply(id, json!({"reviewThreadId": THREAD, "turn": turn}));
                self.note("turn/started", json!({"turn": turn}));
                let done = json!({"id": "turn-review", "items": [], "status": "completed"});
                self.note("turn/completed", json!({"turn": done}));
            }
            "thread/goal/get" => self.reply(id, json!({"goal": self.goal})),
            "thread/goal/set" => {
                let old = self
                    .goal
                    .take()
                    .unwrap_or_else(|| json!({"objective": "", "status": "active"}));
                let given = |name: &str| params.get(name).filter(|v| !v.is_null()).unwrap_or(&old[name]).clone();
                let goal = json!({"threadId": THREAD, "createdAt": 1, "updatedAt": 2, "tokensUsed": 1500,
                    "timeUsedSeconds": 42, "tokenBudget": given("tokenBudget"), "objective": given("objective"),
                    "status": given("status")});
                self.goal = Some(goal.clone());
                self.reply(id, json!({"goal": goal}));
                self.note("thread/goal/updated", json!({"goal": goal, "turnId": null}));
            }
            "thread/goal/clear" => {
                let cleared = self.goal.take().is_some();
                self.reply(id, json!({"cleared": cleared}));
                self.note("thread/goal/cleared", json!({}));
            }
            "thread/name/set" => {
                self.reply(id, json!({}));
                self.note("thread/name/updated", json!({"threadName": params["name"]}));
            }
            "thread/compact/start" | "thread/archive" | "thread/delete" => self.reply(id, json!({})),
            _ => return false,
        }
        true
    }
}
