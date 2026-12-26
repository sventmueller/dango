//! The overlays' management for Claude Code: control requests over the running session and the CLI's own writers run
//! once each on the work lane.

use std::path::PathBuf;
use std::time::Duration;

use ide_claude::Session;
use ide_claude::cli::{Cli, CliError, HookAt, HookEdit, PermissionEdit};
use ide_core::explain::Explained;
use serde_json::{Map, Value, json};

use super::model::{
    Account, Aside, Behavior, Blocked, Exported, FeedbackKind, Hook, HookDraft, Hooks, MarketChange, McpCaps, McpDraft,
    McpServer, McpState, Memory, PermissionCaps, PermissionRule, Permissions, PluginCaps, PluginChange, PluginStep,
    Plugins, Scope, Settings, Skill, StatusSection, Transport,
};
use super::{Done, Manage, claude_map, claude_words};

/// How long to wait for the login shell's environment a writer runs with.
const ENVIRONMENT: Duration = Duration::from_secs(10);
/// How long a change waits for the session to read the settings file again, and how often it looks.
const CAUGHT_UP: Duration = Duration::from_secs(4);
const LOOK_AGAIN: Duration = Duration::from_millis(150);

pub(super) struct Claude {
    session: Option<Session>,
    cwd: PathBuf,
    /// The output style in effect and the ones to choose from, as the CLI announced them.
    styles: Option<(String, Vec<String>)>,
    environment: Env,
}

/// The login shell's environment the CLI's writers run with, waiting up to the given time for it.
pub(super) type Env = std::sync::Arc<dyn Fn(Duration) -> Vec<(String, String)> + Send + Sync>;

impl Claude {
    pub(super) fn new(
        session: Option<Session>,
        cwd: PathBuf,
        styles: Option<(String, Vec<String>)>,
        environment: Env,
    ) -> Claude {
        Claude {
            session,
            cwd,
            styles,
            environment,
        }
    }

    fn session(&self) -> Result<&Session, Explained> {
        self.session
            .as_ref()
            .ok_or_else(|| Explained(splat_i18n::t("Die Sitzung läuft nicht.").to_string()))
    }

    /// Writes `edit` and answers once the session lists the hooks as it left them.
    fn edit_hook(&self, edit: HookEdit, done: Done<()>) {
        let session = self.session.clone();
        self.with_cli(
            move |cli| {
                let before = session.as_ref().and_then(|session| {
                    (session.hooks_listing().wait())
                        .inspect_err(|error| ide_core::diag::report("listing the hooks before a change", error))
                        .ok()
                });
                cli.edit_hook(&edit)?;
                if let Some(before) = before {
                    catch_up(session.as_ref(), Session::hooks_listing, |listed| {
                        listed.hooks != before.hooks
                    });
                }
                Ok(())
            },
            done,
        );
    }

    /// Runs `work` with the CLI on the work lane and answers through `done`, also when the lane is full.
    fn with_cli<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Cli) -> Result<T, CliError> + Send + 'static,
        done: Done<T>,
    ) {
        let (cwd, environment) = (self.cwd.clone(), self.environment.clone());
        super::on_work(
            move || {
                let env = environment(ENVIRONMENT);
                let Some(program) = crate::agents::find_claude(&env) else {
                    return Err(Explained(splat_i18n::t("Claude Code nicht gefunden").to_string()));
                };
                work(&Cli::new(program, env, cwd)).map_err(|e| Explained::of(&e))
            },
            done,
        );
    }
}

/// Waits until what `ask` reads from the running session holds `written`, as the session follows its settings files with
/// a delay and an overlay that loads at once would show the state before the change; blocks the work lane, never the
/// session's reader.
fn catch_up<T: ide_claude::control::Answer>(
    session: Option<&Session>,
    ask: impl Fn(&Session) -> ide_claude::Reply<T>,
    written: impl Fn(&T) -> bool,
) {
    let Some(session) = session else { return };
    let until = std::time::Instant::now() + CAUGHT_UP;
    loop {
        match ask(session).wait() {
            Ok(listed) if written(&listed) || std::time::Instant::now() >= until => return,
            Ok(_) => std::thread::sleep(LOOK_AGAIN),
            Err(error) => return ide_core::diag::report("waiting until the session follows its settings", error),
        }
    }
}

/// Removes the allow rule `rule` Claude stored in `scope` of `project` through Claude's own writer, run with the login
/// shell's environment from `environment`, or straight from the settings file where Claude Code is missing or too
/// old for that writer; `done` runs on the work lane.
pub fn remove_allow_rule(
    project: PathBuf,
    scope: Scope,
    rule: String,
    environment: crate::Environment,
    done: Done<()>,
) {
    let source = claude_map::settings_source(scope);
    let file = match scope {
        Scope::Local => Some(ide_claude::rules::Scope::Local),
        Scope::Project => Some(ide_claude::rules::Scope::Project),
        Scope::User => None,
    };
    super::on_work(
        move || {
            let env = environment(ENVIRONMENT);
            let edit = PermissionEdit::Remove {
                rule: rule.clone(),
                behavior: "allow".to_string(),
                source: source.to_string(),
            };
            let written = crate::agents::find_claude(&env)
                .map(|program| Cli::new(program, env, project.clone()).edit_permission_rules(&edit));
            match (written, file) {
                (Some(Ok(_)), _) => Ok(()),
                (None | Some(Err(CliError::Unknown)), Some(file)) => {
                    ide_claude::rules::remove_allow_rule(&project, file, &rule)
                        .map(|_| ())
                        .map_err(|e| Explained::of(&e))
                }
                (None | Some(Err(CliError::Unknown)), None) => Err(super::unavailable()),
                (Some(Err(error)), _) => Err(Explained::of(&error)),
            }
        },
        done,
    );
}

fn explained<T>(answer: Result<T, ide_claude::ControlError>) -> Result<T, Explained> {
    answer.map_err(|e| Explained::of(&e))
}

/// Answers the settings overlay with what the session reported, on the work lane: the CLI's folder comes from the
/// login shell's environment, which may take seconds to be known, and the report arrives on the session's reader,
/// which must go on reading the CLI's frames meanwhile.
fn answer_settings(
    report: Result<ide_claude::control::SettingsReport, Explained>,
    environment: impl FnOnce() -> Vec<(String, String)> + Send + 'static,
    styles: Option<(String, Vec<String>)>,
    project: PathBuf,
    done: Done<Settings>,
) {
    super::on_work(
        move || {
            let report = report?;
            let config = ide_claude::history::config_dir(&environment());
            Ok(claude_map::settings(&report, styles, &config, &project))
        },
        done,
    );
}

impl Manage for Claude {
    fn live(&self) -> bool {
        self.session.is_some()
    }

    fn status(&self, done: Done<Vec<StatusSection>>) {
        match self.session() {
            Ok(session) => session.status_report().then(move |report| {
                done(explained(report).map(|report| {
                    report
                        .sections
                        .into_iter()
                        .map(|section| StatusSection {
                            title: claude_words::status_name(&section.title).to_string(),
                            rows: section.rows.into_iter().map(status_row).collect(),
                        })
                        .collect()
                }))
            }),
            Err(why) => done(Err(why)),
        }
    }

    fn export(&self, done: Done<Exported>) {
        match self.session() {
            Ok(session) => session.export_conversation().then(move |exported| {
                done(explained(exported).map(|exported| Exported {
                    text: exported.text,
                    file_name: exported.default_filename,
                }))
            }),
            Err(why) => done(Err(why)),
        }
    }

    fn aside(&self, question: &str, before: &[Aside], done: Done<Aside>) {
        let history = before
            .iter()
            .map(|aside| ide_claude::control::SideExchange {
                question: aside.question.clone(),
                answer: aside.answer.clone(),
            })
            .collect();
        let asked = question.to_string();
        match self.session() {
            Ok(session) => session
                .side_question(question, history)
                .then(move |answer| done(explained(answer).map(|answer| claude_map::aside(asked, answer)))),
            Err(why) => done(Err(why)),
        }
    }

    fn mcp_caps(&self) -> McpCaps {
        McpCaps {
            live: None,
            toggle: None,
            reconnect: None,
            sign_in: None,
            add: None,
            remove: None,
            restart: Some(splat_i18n::t("Änderungen gelten sofort.")),
            transports: Transport::ALL.to_vec(),
            scopes: Scope::ALL.to_vec(),
        }
    }

    fn mcp_servers(&self, done: Done<Vec<McpServer>>) {
        match self.session() {
            Ok(session) => session.mcp_status().then(move |status| {
                done(explained(status).map(|status| status.mcp_servers.into_iter().map(server).collect()))
            }),
            Err(why) => done(Err(why)),
        }
    }

    fn mcp_toggle(&self, name: &str, enabled: bool, done: Done<()>) {
        match self.session() {
            Ok(session) => session.mcp_toggle(name, enabled).then(move |r| done(explained(r))),
            Err(why) => done(Err(why)),
        }
    }

    fn mcp_reconnect(&self, name: &str, done: Done<()>) {
        match self.session() {
            Ok(session) => session.mcp_reconnect(name).then(move |r| done(explained(r))),
            Err(why) => done(Err(why)),
        }
    }

    fn mcp_sign_in(&self, name: &str, done: Done<Option<String>>) {
        match self.session() {
            Ok(session) => session.mcp_sign_in(name).then(move |answer| {
                done(explained(answer).and_then(|answer| match answer.error {
                    Some(why) => Err(Explained(why)),
                    None => Ok(answer.auth_url),
                }))
            }),
            Err(why) => done(Err(why)),
        }
    }

    fn mcp_sign_in_answer(&self, name: &str, url: &str, done: Done<()>) {
        match self.session() {
            Ok(session) => session.mcp_callback_url(name, url).then(move |r| done(explained(r))),
            Err(why) => done(Err(why)),
        }
    }

    fn mcp_sign_out(&self, name: &str, done: Done<()>) {
        match self.session() {
            Ok(session) => session.mcp_sign_out(name).then(move |r| done(explained(r))),
            Err(why) => done(Err(why)),
        }
    }

    fn mcp_add(&self, draft: McpDraft, done: Done<()>) {
        let definition = definition(&draft);
        self.with_cli(
            move |cli| cli.mcp_add(&draft.name, &definition, draft.scope.id()).map(|_| ()),
            done,
        );
    }

    fn mcp_remove(&self, name: &str, scope: Scope, done: Done<()>) {
        let name = name.to_string();
        self.with_cli(move |cli| cli.mcp_remove(&name, scope.id()).map(|_| ()), done);
    }

    fn permission_caps(&self) -> PermissionCaps {
        PermissionCaps {
            add: None,
            remove: None,
            scopes: Scope::ALL.to_vec(),
        }
    }

    fn permissions(&self, done: Done<Permissions>) {
        match self.session() {
            Ok(session) => session
                .permission_rules()
                .then(move |rules| done(explained(rules).map(claude_map::permissions))),
            Err(why) => done(Err(why)),
        }
    }

    fn rule_add(&self, rule: &str, behavior: Behavior, scope: Scope, done: Done<()>) {
        let edit = PermissionEdit::Add {
            rules: vec![rule.to_string()],
            behavior: behavior.id().to_string(),
            destination: claude_map::settings_source(scope).to_string(),
        };
        let (session, rule, source) = (
            self.session.clone(),
            rule.to_string(),
            claude_map::settings_source(scope),
        );
        self.with_cli(
            move |cli| {
                let answer = cli.edit_permission_rules(&edit)?;
                // The CLI may store a rule in another spelling than the user typed.
                let stored = answer["stored"][0].as_str().unwrap_or(&rule);
                catch_up(session.as_ref(), Session::permission_rules, |listed| {
                    lists(listed, stored, behavior, source)
                });
                Ok(())
            },
            done,
        );
    }

    fn rule_remove(&self, rule: &PermissionRule, done: Done<()>) {
        let edit = PermissionEdit::Remove {
            rule: rule.rule.clone(),
            behavior: rule.behavior.id().to_string(),
            source: rule.source.clone(),
        };
        let (session, removed) = (self.session.clone(), rule.clone());
        self.with_cli(
            move |cli| {
                cli.edit_permission_rules(&edit)?;
                catch_up(session.as_ref(), Session::permission_rules, |listed| {
                    !lists(listed, &removed.rule, removed.behavior, &removed.source)
                });
                Ok(())
            },
            done,
        );
    }

    fn hooks_blocked(&self) -> Blocked {
        None
    }

    fn hooks(&self, done: Done<Hooks>) {
        match self.session() {
            Ok(session) => session
                .hooks_listing()
                .then(move |listing| done(explained(listing).map(claude_map::hooks))),
            Err(why) => done(Err(why)),
        }
    }

    fn hook_add(&self, draft: HookDraft, done: Done<()>) {
        let edit = HookEdit::Add {
            source: claude_map::settings_source(draft.scope).to_string(),
            hook: claude_map::hook_definition(&draft),
            event: draft.event,
            matcher: draft.matcher,
        };
        self.edit_hook(edit, done);
    }

    fn hook_replace(&self, old: &Hook, draft: HookDraft, done: Done<()>) {
        let edit = HookEdit::Replace {
            source: old.source.clone(),
            hook: claude_map::hook_definition(&draft),
            event: draft.event,
            matcher: draft.matcher,
            target: target(old),
        };
        self.edit_hook(edit, done);
    }

    fn hook_remove(&self, hook: &Hook, done: Done<()>) {
        let edit = HookEdit::Remove {
            source: hook.source.clone(),
            target: target(hook),
        };
        self.edit_hook(edit, done);
    }

    fn memory(&self, done: Done<Memory>) {
        match self.session() {
            Ok(session) => session
                .memory_dialog()
                .then(move |dialog| done(explained(dialog).map(claude_map::memory))),
            Err(why) => done(Err(why)),
        }
    }

    fn set_auto_memory(&self, on: bool, done: Done<()>) {
        let session = self.session.clone();
        self.with_cli(
            move |cli| {
                cli.set_auto_memory(on)?;
                catch_up(session.as_ref(), Session::memory_dialog, |dialog| {
                    dialog.auto_memory.enabled == on
                });
                Ok(())
            },
            done,
        );
    }

    fn settings(&self, done: Done<Settings>) {
        let styles = self.styles.clone();
        let project = self.cwd.clone();
        let environment = self.environment.clone();
        match self.session() {
            Ok(session) => session.settings().then(move |report| {
                let environment = move || environment(ENVIRONMENT);
                answer_settings(explained(report), environment, styles, project, done);
            }),
            Err(why) => done(Err(why)),
        }
    }

    fn set_style(&self, style: &str, done: Done<()>) {
        match self.session() {
            Ok(session) => {
                let reload = session.clone();
                session.set_output_style(style).then(move |set| match explained(set) {
                    Ok(()) => reload
                        .reload_output_styles()
                        .then(move |r| done(explained(r).map(|_| ()))),
                    Err(why) => done(Err(why)),
                });
            }
            Err(why) => done(Err(why)),
        }
    }

    fn skills(&self, done: Done<Vec<Skill>>) {
        match self.session() {
            Ok(session) => session
                .skills_dialog()
                .then(move |dialog| done(explained(dialog).map(claude_map::skills))),
            Err(why) => done(Err(why)),
        }
    }

    fn plugin_caps(&self) -> PluginCaps {
        PluginCaps::all()
    }

    fn plugins(&self, done: Done<Plugins>) {
        self.with_cli(super::claude_plugins::list, done);
    }

    fn plugin_install(&self, id: &str, scope: Scope, update: bool, accept: Option<String>, done: Done<PluginStep>) {
        let (id, session) = (id.to_string(), self.session.clone());
        self.with_cli(
            move |cli| super::claude_plugins::install(cli, session.as_ref(), &id, scope, update, accept.as_deref()),
            done,
        );
    }

    fn plugin_change(&self, id: &str, scope: Scope, change: PluginChange, done: Done<()>) {
        let (id, session) = (id.to_string(), self.session.clone());
        self.with_cli(
            move |cli| super::claude_plugins::change(cli, session.as_ref(), &id, scope, change),
            done,
        );
    }

    fn market_change(&self, name: &str, change: MarketChange, done: Done<()>) {
        let (name, session) = (name.to_string(), self.session.clone());
        self.with_cli(
            move |cli| super::claude_plugins::market(cli, session.as_ref(), &name, change),
            done,
        );
    }

    fn account(&self, done: Done<Account>) {
        self.with_cli(|cli| cli.auth_status().map(claude_map::account), done);
    }

    fn sign_out(&self, done: Done<()>) {
        self.with_cli(|cli| cli.auth_logout().map(|_| ()), done);
    }

    fn feedback_sends(&self) -> Option<&'static str> {
        Some(splat_i18n::t(
            "Claude Code sendet an Anthropic: deine Beschreibung, die ganze Unterhaltung dieser Sitzung mit den Pfaden darin und sein bereinigtes Fehlerprotokoll. Ohne Anthropic-Konto legt es den Bericht stattdessen als ZIP auf diesem Mac ab.",
        ))
    }

    fn send_feedback(&self, kind: FeedbackKind, title: &str, description: &str, done: Done<String>) {
        match self.session() {
            Ok(session) => session
                .submit_feedback(kind.id(), title, description)
                .then(move |result| done(explained(result).and_then(claude_map::feedback))),
            Err(why) => done(Err(why)),
        }
    }

    fn set_skill(&self, skill: &Skill, on: bool, done: Done<()>) {
        let (name, handles) = (skill.name.clone(), skill.handles.clone());
        let session = self.session.clone();
        self.with_cli(
            move |cli| {
                cli.set_skill_state(&name, if on { "on" } else { "off" }, &handles)?;
                if let Some(session) = session {
                    // The listing follows the file once the CLI reads its skills again.
                    if let Err(error) = session.reload_skills().wait() {
                        ide_core::diag::report("having the session read its skills again", error);
                    }
                }
                Ok(())
            },
            done,
        );
    }
}

fn lists(rules: &ide_claude::control::PermissionRules, rule: &str, behavior: Behavior, source: &str) -> bool {
    rules
        .state
        .rules
        .iter()
        .any(|row| row.rule == rule && row.behavior == behavior.id() && row.source == source)
}

/// A row of `/status` in the app's words.
fn status_row(row: ide_claude::control::StatusRow) -> (Option<String>, String) {
    let value = claude_words::status_value(row.label.as_deref().unwrap_or_default(), &row.value);
    (
        row.label.map(|label| claude_words::status_name(&label).to_string()),
        value,
    )
}

fn target(hook: &Hook) -> HookAt {
    HookAt {
        event: hook.event.clone(),
        matcher: hook.matcher.clone(),
        hook: hook.definition.clone().unwrap_or(Value::Null),
    }
}

/// A server as `mcp_status` reports it, in the neutral model.
fn server(state: ide_claude::control::McpServerState) -> McpServer {
    let status = match state.status.as_str() {
        "connected" => McpState::Connected,
        "pending" => McpState::Pending,
        "failed" => McpState::Failed,
        "needs-auth" => McpState::NeedsSignIn,
        "disabled" => McpState::Disabled,
        _ => McpState::Unknown,
    };
    let remote = matches!(state.transport.as_deref(), Some("http" | "sse" | "ws"));
    McpServer {
        tools: (status == McpState::Connected).then_some(state.tools.len()),
        state: status,
        detail: state.error,
        transport: state.transport,
        scope: state.scope.as_deref().and_then(Scope::from_id),
        name: state.name,
        remote,
    }
}

/// The definition `claude mcp add-json` takes for `draft`.
fn definition(draft: &McpDraft) -> Value {
    let pairs = |pairs: &[(String, String)]| -> Map<String, Value> {
        pairs.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))).collect()
    };
    match draft.transport {
        Transport::Stdio => {
            let (command, args) = draft
                .command
                .split_first()
                .map_or((String::new(), &[][..]), |(c, a)| (c.clone(), a));
            let mut definition = json!({ "type": "stdio", "command": command, "args": args });
            if !draft.env.is_empty() {
                definition["env"] = Value::Object(pairs(&draft.env));
            }
            definition
        }
        Transport::Http | Transport::Sse => {
            let mut definition = json!({ "type": draft.transport.id(), "url": draft.url });
            if !draft.headers.is_empty() {
                definition["headers"] = Value::Object(pairs(&draft.headers));
            }
            definition
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_becomes_the_definition_the_cli_takes() {
        let stdio = McpDraft {
            name: "docs".into(),
            transport: Transport::Stdio,
            command: vec!["npx".into(), "-y".into(), "docs-mcp".into()],
            url: String::new(),
            env: vec![("KEY".into(), "v".into())],
            headers: Vec::new(),
            scope: Scope::Project,
        };
        assert_eq!(
            definition(&stdio),
            json!({ "type": "stdio", "command": "npx", "args": ["-y", "docs-mcp"], "env": { "KEY": "v" } })
        );
        let http = McpDraft {
            transport: Transport::Http,
            url: "https://x.example/mcp".into(),
            headers: vec![("Authorization".into(), "Bearer t".into())],
            ..stdio
        };
        assert_eq!(
            definition(&http),
            json!({ "type": "http", "url": "https://x.example/mcp", "headers": { "Authorization": "Bearer t" } })
        );
    }

    /// The login shell's environment is looked up on the work lane, not on the session's reader that delivers the
    /// report, so the CLI's frames keep coming while it is not known yet.
    #[test]
    fn the_settings_wait_for_the_environment_off_the_sessions_reader() {
        let (sent, looked_up) = std::sync::mpsc::channel();
        let (answered, answer) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let reader = std::thread::Builder::new()
            .name("claude-reader".into())
            .spawn(move || {
                let environment = move || {
                    sent.send(std::thread::current().name().map(str::to_string)).unwrap();
                    let _ = released.recv_timeout(std::time::Duration::from_secs(10));
                    Vec::new()
                };
                let done: Done<Settings> = Box::new(move |settings| answered.send(settings.is_ok()).unwrap());
                answer_settings(Ok(Default::default()), environment, None, PathBuf::from("/p"), done);
            })
            .unwrap();
        reader.join().unwrap();
        let thread = looked_up.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert!(
            thread.as_deref().is_some_and(|name| name.starts_with("ide-work")),
            "{thread:?}"
        );
        assert!(
            answer.try_recv().is_err(),
            "the settings came before the environment was known"
        );
        release.send(()).unwrap();
        assert_eq!(answer.recv_timeout(std::time::Duration::from_secs(10)), Ok(true));
    }

    #[test]
    fn the_states_map_onto_the_neutral_model() {
        let failed = server(ide_claude::control::McpServerState {
            name: "broken".into(),
            status: "failed".into(),
            error: Some("ENOENT".into()),
            transport: Some("stdio".into()),
            scope: Some("user".into()),
            ..Default::default()
        });
        assert_eq!(failed.state, McpState::Failed);
        assert_eq!(failed.scope, Some(Scope::User));
        assert!(!failed.remote && failed.tools.is_none());
    }
}
