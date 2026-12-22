use ide_core::explain::Explained;
use ide_session::manage::model::{
    Account, App, Aside, AutoMemory, Behavior, Exported, Feature, Features, FeedbackKind, Goal, GoalStatus, Hook,
    HookDraft, HookEvent, Hooks, InstructionFile, Marketplace, McpCaps, McpDraft, McpServer, McpState, Memory,
    PermissionCaps, PermissionRule, Permissions, Plugin, PluginCaps, PluginStep, Plugins, ReviewTarget, Scope, Setting,
    Settings, Skill, StatusSection, Transport,
};
use ide_session::manage::{Facts, ManageCall, ManageReply};
use serde_json::json;

/// A reason an action is greyed, one the other process knows.
const BLOCKED: Option<&str> = Some("Dieser Agent kann das hier nicht.");

fn aside() -> Aside {
    Aside {
        question: "Which bed is driest?".into(),
        answer: "The tomatoes".into(),
        note: Some("another model answered".into()),
    }
}

fn draft() -> McpDraft {
    McpDraft {
        name: "github".into(),
        transport: Transport::Stdio,
        command: vec!["npx".into(), "github-mcp".into()],
        url: "https://api.example.com/mcp".into(),
        env: vec![("TOKEN".into(), "x".into())],
        headers: vec![("Authorization".into(), "Bearer x".into())],
        scope: Scope::Project,
    }
}

fn rule() -> PermissionRule {
    PermissionRule {
        behavior: Behavior::Ask,
        rule: "Bash(git push *)".into(),
        source: "projectSettings".into(),
        place: ".claude/settings.json".into(),
        wording: Some("pushing".into()),
        editable: true,
    }
}

fn hook() -> Hook {
    Hook {
        event: "PreToolUse".into(),
        matcher: "Bash".into(),
        kind: "command".into(),
        text: "./check.sh".into(),
        place: "~/.claude/settings.json".into(),
        source: "userSettings".into(),
        definition: Some(json!({"type": "command", "command": "./check.sh"})),
    }
}

fn hook_draft() -> HookDraft {
    HookDraft {
        event: "PreToolUse".into(),
        matcher: "Bash".into(),
        command: "./check.sh".into(),
        timeout: Some(30),
        scope: Scope::User,
    }
}

fn skill() -> Skill {
    Skill {
        name: "water".into(),
        shown: "Water".into(),
        description: "Waters the beds".into(),
        source: "project".into(),
        tokens: Some(1200),
        enabled: true,
        handles: json!({"path": ".claude/skills/water"}),
    }
}

fn feature() -> Feature {
    Feature {
        name: "web_search".into(),
        shown: "Web search".into(),
        description: "Searches the web".into(),
        stage: "beta".into(),
        enabled: true,
        blocked: BLOCKED,
    }
}

/// A sample of every call of the management.
pub(crate) fn calls() -> Vec<(&'static str, ManageCall)> {
    samples!(ManageCall {
        "abilities": ManageCall::Abilities => ManageCall::Abilities,
        "status": ManageCall::Status => ManageCall::Status,
        "export": ManageCall::Export => ManageCall::Export,
        "plugins": ManageCall::Plugins => ManageCall::Plugins,
        "plugin_install": ManageCall::PluginInstall { .. } => ManageCall::PluginInstall {
            id: "water@garden".into(),
            scope: Scope::Local,
            update: true,
            accept: Some("9f86d081".into()),
        },
        "set_plugin": ManageCall::SetPlugin { .. } => ManageCall::SetPlugin {
            id: "water@garden".into(),
            scope: Scope::User,
            on: true,
        },
        "plugin_remove": ManageCall::PluginRemove { .. } => ManageCall::PluginRemove {
            id: "water@garden".into(),
            scope: Scope::Project,
        },
        "market_add": ManageCall::MarketAdd(_) => ManageCall::MarketAdd("ada/garden-plugins".into()),
        "market_update": ManageCall::MarketUpdate(_) => ManageCall::MarketUpdate("garden".into()),
        "market_remove": ManageCall::MarketRemove(_) => ManageCall::MarketRemove("garden".into()),
        "account": ManageCall::Account => ManageCall::Account,
        "sign_out": ManageCall::SignOut => ManageCall::SignOut,
        "send_feedback": ManageCall::SendFeedback { .. } => ManageCall::SendFeedback {
            kind: FeedbackKind::Idea,
            title: "More water".into(),
            description: "The beds dry out".into(),
        },
        "set_setting": ManageCall::SetSetting { .. } => ManageCall::SetSetting {
            key: "theme".into(),
            value: "dark".into(),
        },
        "aside": ManageCall::Aside { .. } => ManageCall::Aside {
            question: "And the roses?".into(),
            before: vec![aside()],
        },
        "mcp_servers": ManageCall::McpServers => ManageCall::McpServers,
        "set_mcp": ManageCall::SetMcp { .. } => ManageCall::SetMcp {
            name: "github".into(),
            on: true,
        },
        "mcp_reconnect": ManageCall::McpReconnect(_) => ManageCall::McpReconnect("github".into()),
        "mcp_sign_in": ManageCall::McpSignIn(_) => ManageCall::McpSignIn("github".into()),
        "mcp_sign_in_answer": ManageCall::McpSignInAnswer { .. } => ManageCall::McpSignInAnswer {
            name: "github".into(),
            url: "http://localhost:4242/callback?code=x".into(),
        },
        "mcp_sign_out": ManageCall::McpSignOut(_) => ManageCall::McpSignOut("github".into()),
        "mcp_add": ManageCall::McpAdd(_) => ManageCall::McpAdd(draft()),
        "mcp_remove": ManageCall::McpRemove { .. } => ManageCall::McpRemove {
            name: "github".into(),
            scope: Scope::Local,
        },
        "permissions": ManageCall::Permissions => ManageCall::Permissions,
        "rule_add": ManageCall::RuleAdd { .. } => ManageCall::RuleAdd {
            rule: "Bash(git push *)".into(),
            behavior: Behavior::Deny,
            scope: Scope::Project,
        },
        "rule_remove": ManageCall::RuleRemove(_) => ManageCall::RuleRemove(rule()),
        "hooks": ManageCall::Hooks => ManageCall::Hooks,
        "hook_add": ManageCall::HookAdd(_) => ManageCall::HookAdd(hook_draft()),
        "hook_replace": ManageCall::HookReplace { .. } => ManageCall::HookReplace {
            old: hook(),
            draft: hook_draft(),
        },
        "hook_remove": ManageCall::HookRemove(_) => ManageCall::HookRemove(hook()),
        "memory": ManageCall::Memory => ManageCall::Memory,
        "set_auto_memory": ManageCall::SetAutoMemory(_) => ManageCall::SetAutoMemory(true),
        "auto_memory": ManageCall::AutoMemory => ManageCall::AutoMemory,
        "memory_reset": ManageCall::MemoryReset => ManageCall::MemoryReset,
        "settings": ManageCall::Settings => ManageCall::Settings,
        "set_style": ManageCall::SetStyle(_) => ManageCall::SetStyle("Explanatory".into()),
        "skills": ManageCall::Skills => ManageCall::Skills,
        "set_skill": ManageCall::SetSkill { .. } => ManageCall::SetSkill {
            skill: skill(),
            on: false,
        },
        "goal": ManageCall::Goal => ManageCall::Goal,
        "set_goal": ManageCall::SetGoal { .. } => ManageCall::SetGoal {
            objective: Some("Water every bed".into()),
            status: Some(GoalStatus::Paused),
        },
        "clear_goal": ManageCall::ClearGoal => ManageCall::ClearGoal,
        "review": ManageCall::Review(_) => ManageCall::Review(ReviewTarget::BaseBranch("main".into())),
        "apps": ManageCall::Apps => ManageCall::Apps,
        "features": ManageCall::Features => ManageCall::Features,
        "set_feature": ManageCall::SetFeature { .. } => ManageCall::SetFeature {
            feature: feature(),
            on: false,
        },
    })
}

fn facts() -> Facts {
    Facts {
        feedback_sends: BLOCKED,
        mcp_caps: McpCaps {
            live: BLOCKED,
            toggle: None,
            reconnect: None,
            sign_in: BLOCKED,
            add: None,
            remove: None,
            restart: BLOCKED,
            transports: vec![Transport::Stdio, Transport::Sse],
            scopes: vec![Scope::Local, Scope::User],
        },
        permission_caps: PermissionCaps {
            add: None,
            remove: BLOCKED,
            scopes: vec![Scope::Project],
        },
        hooks_blocked: BLOCKED,
        skills_blocked: None,
        plugin_caps: PluginCaps {
            scopes: vec![(Scope::User, None), (Scope::Project, BLOCKED)],
            install: None,
            toggle: BLOCKED,
            update: None,
            remove: None,
            markets: BLOCKED,
        },
    }
}

fn plugins() -> Plugins {
    Plugins {
        installed: vec![Plugin {
            id: "water@garden".into(),
            name: "water".into(),
            marketplace: "garden".into(),
            description: "Waters the beds".into(),
            version: Some("1.2.0".into()),
            scope: Some(Scope::User),
            enabled: true,
            installs: Some(310),
            update_blocked: BLOCKED,
        }],
        available: Vec::new(),
        marketplaces: vec![Marketplace {
            name: "garden".into(),
            source: "ada/garden-plugins".into(),
        }],
    }
}

fn mcp_server() -> McpServer {
    McpServer {
        name: "github".into(),
        state: McpState::NeedsSignIn,
        detail: Some("sign in to use it".into()),
        transport: Some("http".into()),
        scope: Some(Scope::Project),
        tools: Some(4),
        remote: true,
    }
}

fn memory() -> Memory {
    Memory {
        files: vec![InstructionFile {
            label: "Project".into(),
            place: "CLAUDE.md".into(),
            path: "/home/ada/garden/CLAUDE.md".into(),
            exists: true,
        }],
        folders: vec![("Auto memory".into(), "/home/ada/.claude/memory".into())],
        automatic: Some((true, false)),
    }
}

fn settings() -> Settings {
    Settings {
        settings: vec![Setting {
            key: "theme".into(),
            label: "Theme".into(),
            value: "Dark".into(),
            source: "user".into(),
            choices: vec![("dark".into(), "Dark".into()), ("light".into(), "Light".into())],
            current: "dark".into(),
        }],
        styles: Some(("Explanatory".into(), vec!["Default".into(), "Explanatory".into()])),
        styles_blocked: BLOCKED,
        files: vec![("User".into(), "/home/ada/.claude/settings.json".into())],
    }
}

/// A sample of every reply of the management.
pub(crate) fn replies() -> Vec<(&'static str, ManageReply)> {
    samples!(ManageReply {
        "abilities": ManageReply::Abilities(_) => ManageReply::Abilities(Ok(Box::new(facts()))),
        "status": ManageReply::Status(_) => ManageReply::Status(Ok(vec![StatusSection {
            title: "Session".into(),
            rows: vec![(Some("Model".into()), "Opus".into()), (None, "Signed in".into())],
        }])),
        "exported": ManageReply::Exported(_) => ManageReply::Exported(Ok(Exported {
            text: "# Beds".into(),
            file_name: "beds.md".into(),
        })),
        "plugins": ManageReply::Plugins(_) => ManageReply::Plugins(Ok(plugins())),
        "plugin_step": ManageReply::PluginStep(_) => ManageReply::PluginStep(Ok(PluginStep::Note(
            "restart the session to use it".into(),
        ))),
        "done": ManageReply::Done(Ok(_)) => ManageReply::Done(Ok(())),
        "done_error": ManageReply::Done(Err(_)) => {
            ManageReply::Done(Err(Explained("this agent cannot do that".into())))
        },
        "account": ManageReply::Account(_) => ManageReply::Account(Ok(Account {
            signed_in: true,
            method: "Claude account".into(),
            name: Some("ada@example.com".into()),
        })),
        "text": ManageReply::Text(_) => ManageReply::Text(Ok("Compacted".into())),
        "aside": ManageReply::Aside(_) => ManageReply::Aside(Ok(aside())),
        "mcp_servers": ManageReply::McpServers(_) => ManageReply::McpServers(Ok(vec![mcp_server()])),
        "address": ManageReply::Address(_) => ManageReply::Address(Ok(Some("https://example.com/auth".into()))),
        "permissions": ManageReply::Permissions(_) => ManageReply::Permissions(Ok(Permissions {
            rules: vec![rule()],
            folders: vec!["/home/ada/notes".into()],
        })),
        "hooks": ManageReply::Hooks(_) => ManageReply::Hooks(Ok(Hooks {
            hooks: vec![hook()],
            events: vec![HookEvent {
                name: "PreToolUse".into(),
                summary: "Before a tool runs".into(),
                matcher: true,
            }],
            notes: vec!["a file could not be read".into()],
        })),
        "memory": ManageReply::Memory(_) => ManageReply::Memory(Ok(memory())),
        "auto_memory": ManageReply::AutoMemory(_) => ManageReply::AutoMemory(Ok(Some(AutoMemory {
            on: true,
            blocked: BLOCKED,
            status: Some("12 memories".into()),
            reset: None,
        }))),
        "settings": ManageReply::Settings(_) => ManageReply::Settings(Ok(settings())),
        "skills": ManageReply::Skills(_) => ManageReply::Skills(Ok(vec![skill()])),
        "goal": ManageReply::Goal(_) => ManageReply::Goal(Ok(Some(Goal {
            objective: "Water every bed".into(),
            status: GoalStatus::UsageLimited,
            token_budget: Some(500_000),
            tokens_used: 12_000,
            seconds_used: 340,
        }))),
        "apps": ManageReply::Apps(_) => ManageReply::Apps(Ok(vec![App {
            name: "Calendar".into(),
            description: "Your events".into(),
            reachable: true,
            enabled: false,
        }])),
        "features": ManageReply::Features(_) => ManageReply::Features(Ok(Features {
            features: vec![feature()],
            session_only: true,
        })),
    })
}
