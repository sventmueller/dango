//! What a `/` command typed in the composer becomes (E146, E203): an overlay, an action on the session, a command
//! the agent runs itself, or text for the agent. Which wins where names meet depends on the route the tab's agent
//! runs over; the `/` menu offers the same commands, without the aliases.

use splat_i18n::t;

use ide_session::PathKind;
use ide_session::agents::Agent;

use super::Dialog;
use crate::tab::AgentTab;

/// How a tab's agent runs, which decides what its `/` commands do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    Claude,
    /// An agent over ACP, also Codex and OpenCode through their ACP adapters.
    Acp,
    /// Codex over its app-server.
    Codex,
    /// OpenCode over its own server.
    OpenCode,
    /// The app's own agent.
    #[cfg_attr(
        all(not(feature = "own-agent"), not(test)),
        expect(dead_code, reason = "only an app with the own agent takes this route")
    )]
    Own,
}

/// The route `tab`'s agent runs over. A tab of Codex or OpenCode whose session does not run yet takes the route of
/// their own servers, which it starts where it can.
pub(crate) fn route(tab: &AgentTab) -> Route {
    let path = tab.state.borrow().source().handle().map(|handle| handle.kind());
    let served = match path {
        Some(PathKind::Codex) => Some(Route::Codex),
        Some(PathKind::OpenCode) => Some(Route::OpenCode),
        Some(PathKind::Acp) => Some(Route::Acp),
        None | Some(PathKind::Claude | PathKind::Own | PathKind::Scripted | PathKind::Replay) => None,
    };
    match (tab.identity.agent(), served) {
        (Agent::Claude, _) => Route::Claude,
        #[cfg(feature = "own-agent")]
        (Agent::Own, _) => Route::Own,
        (_, Some(route)) => route,
        (Agent::Codex, None) => Route::Codex,
        (Agent::OpenCode, None) => Route::OpenCode,
        _ => Route::Acp,
    }
}

/// A command that acts on the session at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Tasks,
    Compact,
    Fork,
    New,
    Rename,
    Init,
    Archive,
    Delete,
    Diff,
    Undo,
    Plan,
}

/// What a typed line becomes, each with what was typed after the command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Typed {
    Dialog(Dialog, String),
    Action(Action, String),
    /// A command from the agent's own list, which it runs itself.
    Command {
        name: String,
        text: String,
    },
    /// Text for the agent, as typed.
    Text,
}

/// The name `name` stands for on `route`; the aliases work only typed.
fn canonical(name: &str, route: Route) -> &str {
    match name {
        "settings" => "config",
        "plugin" => "plugins",
        "login" => "logout",
        "feedback" => "bug",
        "side" if route == Route::Codex => "btw",
        "memories" if route == Route::Codex => "memory",
        "ps" | "stop" | "subagents" if route == Route::Codex => "tasks",
        other => other,
    }
}

/// The overlay the command `name` opens, with `rest` typed after it.
fn dialog_named(name: &str, rest: &str) -> Option<Dialog> {
    Some(match name {
        "status" => Dialog::Status,
        "export" => Dialog::Export,
        "mcp" => Dialog::Mcp,
        "permissions" => Dialog::Permissions,
        "hooks" => Dialog::Hooks,
        "memory" => Dialog::Memory,
        "config" | "output-style" => Dialog::Config,
        "skills" => Dialog::Skills,
        "plugins" => Dialog::Plugins,
        "logout" => Dialog::Account,
        "bug" => Dialog::Feedback,
        "btw" => Dialog::Aside(rest.to_string()),
        "resume" => Dialog::Resume,
        "review" => Dialog::Review,
        "goal" => Dialog::Goal,
        "apps" => Dialog::Apps,
        "experimental" => Dialog::Features,
        _ => return None,
    })
}

/// The overlays' commands `route` offers in the `/` menu; for ACP those its capabilities `acp` allow.
fn offered_overlays(route: Route, acp: Option<&ide_thread::Capabilities>) -> Vec<&'static str> {
    const ALL: [&str; 14] = [
        "status",
        "export",
        "mcp",
        "permissions",
        "hooks",
        "memory",
        "config",
        "output-style",
        "skills",
        "plugins",
        "logout",
        "bug",
        "btw",
        "resume",
    ];
    let without_styles = || {
        ALL.into_iter()
            .filter(|name| *name != "output-style")
            .collect::<Vec<_>>()
    };
    match route {
        Route::Claude => ALL.to_vec(),
        Route::OpenCode => without_styles(),
        Route::Codex => {
            let mut names = without_styles();
            names.extend(["review", "goal", "apps", "experimental"]);
            names
        }
        Route::Acp => {
            let caps = acp.cloned().unwrap_or_default();
            let mut names = vec!["status", "export", "mcp", "memory", "config"];
            if caps.logout {
                names.push("logout");
            }
            if caps.fork {
                names.push("btw");
            }
            if caps.load_session {
                names.push("resume");
            }
            names
        }
        Route::Own => Vec::new(),
    }
}

/// The actions `route` offers, by name; `clear` is a second name of `new` that the menu shows too.
fn actions(route: Route) -> &'static [(&'static str, Action)] {
    match route {
        Route::Claude | Route::Acp | Route::Own => &[("tasks", Action::Tasks)],
        Route::Codex => &[
            ("tasks", Action::Tasks),
            ("compact", Action::Compact),
            ("fork", Action::Fork),
            ("new", Action::New),
            ("clear", Action::New),
            ("rename", Action::Rename),
            ("init", Action::Init),
            ("archive", Action::Archive),
            ("delete", Action::Delete),
            ("diff", Action::Diff),
            ("plan", Action::Plan),
        ],
        Route::OpenCode => &[
            ("tasks", Action::Tasks),
            ("compact", Action::Compact),
            ("fork", Action::Fork),
            ("new", Action::New),
            ("clear", Action::New),
            ("rename", Action::Rename),
            ("archive", Action::Archive),
            ("delete", Action::Delete),
            ("undo", Action::Undo),
        ],
    }
}

/// What the command `name` does, for the `/` menu.
fn description(name: &str, route: Route) -> &'static str {
    match name {
        "status" => t("Zeigt, womit die Sitzung läuft"),
        "export" => t("Kopiert oder sichert die Unterhaltung"),
        "mcp" => t("MCP-Server einrichten, anmelden und schalten"),
        "permissions" => t("Regeln, was der Agent ohne Frage darf"),
        "hooks" => t("Befehle, die bei Ereignissen laufen"),
        "memory" => t("Anweisungsdateien und automatisches Gedächtnis"),
        "config" => t("Einstellungen und Ausgabestil des Agenten"),
        "output-style" => t("Ausgabestil wählen"),
        "skills" => t("Skills ein- und ausschalten"),
        "plugins" => t("Plugins und Marktplätze verwalten"),
        "logout" => t("Wer angemeldet ist, und abmelden"),
        "bug" => match route {
            Route::Codex => t("Einen Fehler oder eine Idee an OpenAI melden"),
            Route::Claude => t("Einen Fehler oder eine Idee an Anthropic melden"),
            _ => t("Einen Fehler oder eine Idee melden"),
        },
        "btw" => t("Eine Frage nebenbei, die nicht in die Unterhaltung kommt"),
        "resume" => t("Setzt eine frühere Sitzung dieses Ordners fort"),
        "review" => t("Lässt Änderungen prüfen"),
        "goal" => t("Ein Ziel, an dem der Agent über mehrere Züge arbeitet"),
        "apps" => t("Apps und Konnektoren des Kontos"),
        "experimental" => t("Experimentelle Funktionen ein- und ausschalten"),
        "tasks" => t("Zeigt Subagenten und Hintergrundprozesse"),
        "compact" => t("Ältere Züge zu einer Zusammenfassung verdichten"),
        "fork" => t("Setzt die Unterhaltung als Abzweig in einem neuen Tab fort"),
        "new" | "clear" => t("Beginnt eine neue Sitzung in einem neuen Tab"),
        "rename" => t("Benennt die Sitzung um"),
        "init" => t("Legt eine AGENTS.md mit Anweisungen für dieses Projekt an"),
        "archive" => t("Archiviert die Sitzung und schließt den Tab"),
        "delete" => t("Löscht die Sitzung und schließt den Tab"),
        "diff" => t("Zeigt die Änderungen im Git-Panel"),
        "undo" => t("Nimmt den letzten Zug zurück"),
        "plan" => t("Plant zuerst, bevor der Agent etwas ändert"),
        _ => "",
    }
}

/// What `typed` becomes on `route`, where the agent lists `agent_commands` itself and, over ACP, has the
/// capabilities `acp`.
///
/// Over Claude, ACP and the own agent what the agent lists wins, so the own agent keeps its `compact`; only `/tasks`
/// always opens the task overview. Over Claude a command with an overlay opens it when nothing follows, as the CLI
/// then only points to the terminal, and `/mcp` always does, since the CLI refuses all its subcommands outside one.
/// Over Codex and OpenCode the overlays and actions win, and over OpenCode a command from the agent's list goes to it
/// as a command.
pub(crate) fn resolve(
    typed: &str,
    route: Route,
    acp: Option<&ide_thread::Capabilities>,
    agent_commands: &[(String, String)],
) -> Typed {
    let Some(line) = typed.trim().strip_prefix('/') else {
        return Typed::Text;
    };
    let (name, rest) = line
        .split_once(char::is_whitespace)
        .map_or((line, ""), |(name, rest)| (name, rest.trim()));
    if name.is_empty() {
        return Typed::Text;
    }
    let canonical = canonical(name, route);
    let listed = agent_commands.iter().any(|(own, _)| {
        let own = own.trim_start_matches('/');
        own == name || own == canonical
    });
    let table_wins = matches!(route, Route::Codex | Route::OpenCode);
    let overlay_first =
        route == Route::Claude && (rest.is_empty() || canonical == "mcp") && dialog_named(canonical, rest).is_some();
    if listed && !table_wins && canonical != "tasks" && !overlay_first {
        return Typed::Text;
    }
    if let Some((_, action)) = actions(route).iter().find(|(named, _)| *named == canonical) {
        return Typed::Action(*action, rest.to_string());
    }
    if let Some(dialog) = dialog_named(canonical, rest)
        && offered_overlays(route, acp).contains(&dialog.command())
    {
        return Typed::Dialog(dialog, rest.to_string());
    }
    if route == Route::OpenCode && listed {
        return Typed::Command {
            name: name.to_string(),
            text: rest.to_string(),
        };
    }
    Typed::Text
}

/// The commands the `/` menu offers on `route`, each with what it does: the agent's own `agent_commands`, the
/// overlays' and the actions', without the aliases. Where names meet, the side `resolve` takes is the one shown.
pub(crate) fn menu(
    route: Route,
    acp: Option<&ide_thread::Capabilities>,
    mut agent_commands: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let table = offered_overlays(route, acp)
        .into_iter()
        .chain(actions(route).iter().map(|(name, _)| *name))
        .map(|name| (name.to_string(), description(name, route).to_string()));
    if matches!(route, Route::Codex | Route::OpenCode) {
        let table: Vec<(String, String)> = table.collect();
        agent_commands.retain(|(own, _)| !table.iter().any(|(name, _)| name == own.trim_start_matches('/')));
        agent_commands.extend(table);
        return agent_commands;
    }
    for (name, what) in table {
        match agent_commands
            .iter_mut()
            .find(|(own, _)| own.trim_start_matches('/') == name)
        {
            Some(listed) if route == Route::Claude => listed.1 = what,
            Some(_) => {}
            None => agent_commands.push((name, what)),
        }
    }
    agent_commands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(names: &[&str]) -> Vec<(String, String)> {
        names.iter().map(|name| (name.to_string(), String::new())).collect()
    }

    fn dialog(dialog: Dialog, rest: &str) -> Typed {
        Typed::Dialog(dialog, rest.to_string())
    }

    fn action(action: Action, rest: &str) -> Typed {
        Typed::Action(action, rest.to_string())
    }

    #[test]
    fn an_overlay_takes_what_was_typed_after_it_and_btwx_stays_text() {
        let none = listed(&[]);
        let claude = |typed: &str| resolve(typed, Route::Claude, None, &none);
        assert_eq!(claude(" /mcp "), dialog(Dialog::Mcp, ""));
        assert_eq!(claude("/btw"), dialog(Dialog::Aside(String::new()), ""));
        assert_eq!(
            claude("/btw  Warum rot? "),
            dialog(Dialog::Aside("Warum rot?".into()), "Warum rot?")
        );
        assert_eq!(claude("/btwx"), Typed::Text);
        assert_eq!(claude("/"), Typed::Text);
        assert_eq!(claude("no command"), Typed::Text);
        assert_eq!(claude("/resume"), dialog(Dialog::Resume, ""));
        assert_eq!(claude("/settings"), dialog(Dialog::Config, ""));
        assert_eq!(claude("/output-style"), dialog(Dialog::Config, ""));
        assert_eq!(claude("/login"), dialog(Dialog::Account, ""));
    }

    #[test]
    fn claude_keeps_its_own_commands_and_has_no_actions_but_tasks() {
        let own = listed(&["review", "compact", "tasks"]);
        let claude = |typed: &str| resolve(typed, Route::Claude, None, &own);
        assert_eq!(claude("/review src"), Typed::Text);
        assert_eq!(claude("/compact"), Typed::Text);
        assert_eq!(
            claude("/tasks"),
            action(Action::Tasks, ""),
            "the task overview always opens"
        );
        assert_eq!(claude("/rename x"), Typed::Text);
        assert_eq!(claude("/ps"), Typed::Text, "the Codex aliases are Codex's");
        assert_eq!(claude("/goal x"), Typed::Text, "Claude offers no goal overlay");
    }

    #[test]
    fn over_claude_a_bare_command_and_any_mcp_open_the_overlay_and_config_with_arguments_goes_to_the_cli() {
        let own = listed(&["mcp", "config", "context"]);
        let claude = |typed: &str| resolve(typed, Route::Claude, None, &own);
        assert_eq!(claude("/mcp"), dialog(Dialog::Mcp, ""));
        assert_eq!(claude("/config"), dialog(Dialog::Config, ""));
        assert_eq!(claude("/settings"), dialog(Dialog::Config, ""));
        assert_eq!(claude("/mcp reconnect docs"), dialog(Dialog::Mcp, "reconnect docs"));
        assert_eq!(claude("/config theme=dark"), Typed::Text);
        assert_eq!(claude("/context"), Typed::Text);
        assert_eq!(resolve("/status", Route::Acp, None, &listed(&["status"])), Typed::Text);
    }

    #[test]
    fn over_claude_the_menu_describes_a_listed_overlay_as_the_overlay() {
        let entries = menu(Route::Claude, None, vec![("mcp".into(), "Manage MCP servers".into())]);
        let mcp: Vec<_> = entries.iter().filter(|(name, _)| name == "mcp").collect();
        assert_eq!(mcp.len(), 1);
        assert_eq!(mcp[0].1, description("mcp", Route::Claude));
    }

    #[test]
    fn over_claude_the_menu_offers_every_overlay_and_the_tasks_after_the_clis_own_commands() {
        let names: Vec<String> = menu(Route::Claude, None, listed(&["compact", "mcp"]))
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let offered = "compact mcp status export permissions hooks memory config output-style skills plugins logout bug \
                       btw resume tasks";
        assert_eq!(names.join(" "), offered);
    }

    #[test]
    fn the_own_agent_keeps_its_compact_and_opens_no_overlay() {
        let own = listed(&["compact"]);
        assert_eq!(resolve("/compact", Route::Own, None, &own), Typed::Text);
        assert_eq!(resolve("/status", Route::Own, None, &own), Typed::Text);
        assert_eq!(resolve("/tasks", Route::Own, None, &own), action(Action::Tasks, ""));
    }

    #[test]
    fn an_acp_agent_offers_the_overlays_its_capabilities_allow() {
        let none = listed(&[]);
        assert_eq!(resolve("/btw why", Route::Acp, None, &none), Typed::Text);
        let caps = ide_thread::Capabilities {
            fork: true,
            ..ide_thread::Capabilities::default()
        };
        assert_eq!(
            resolve("/btw why", Route::Acp, Some(&caps), &none),
            dialog(Dialog::Aside("why".into()), "why")
        );
        assert_eq!(
            resolve("/output-style", Route::Acp, None, &none),
            dialog(Dialog::Config, "")
        );
        assert_eq!(resolve("/hooks", Route::Acp, None, &none), Typed::Text);
        assert_eq!(resolve("/status", Route::Acp, None, &listed(&["status"])), Typed::Text);
    }

    #[test]
    fn over_codex_the_overlays_and_actions_win_and_take_their_rest() {
        let own = listed(&["review", "compact", "status"]);
        let codex = |typed: &str| resolve(typed, Route::Codex, None, &own);
        assert_eq!(codex("/review focus on auth"), dialog(Dialog::Review, "focus on auth"));
        assert_eq!(codex("/goal ship it"), dialog(Dialog::Goal, "ship it"));
        assert_eq!(codex("/status"), dialog(Dialog::Status, ""));
        assert_eq!(codex("/apps"), dialog(Dialog::Apps, ""));
        assert_eq!(codex("/experimental"), dialog(Dialog::Features, ""));
        assert_eq!(codex("/compact"), action(Action::Compact, ""));
        assert_eq!(codex("/rename New name"), action(Action::Rename, "New name"));
        assert_eq!(codex("/clear"), action(Action::New, ""));
        assert_eq!(codex("/new"), action(Action::New, ""));
        assert_eq!(codex("/diff"), action(Action::Diff, ""));
        assert_eq!(codex("/plan add tests"), action(Action::Plan, "add tests"));
        assert_eq!(codex("/undo"), Typed::Text, "Codex has no undo");
        assert_eq!(codex("/unknown x"), Typed::Text);
    }

    #[test]
    fn codex_aliases_work_typed() {
        let none = listed(&[]);
        let codex = |typed: &str| resolve(typed, Route::Codex, None, &none);
        assert_eq!(codex("/side why?"), dialog(Dialog::Aside("why?".into()), "why?"));
        for alias in ["/ps", "/stop", "/subagents"] {
            assert_eq!(codex(alias), action(Action::Tasks, ""), "{alias}");
        }
        assert_eq!(codex("/settings"), dialog(Dialog::Config, ""));
        assert_eq!(codex("/plugin"), dialog(Dialog::Plugins, ""));
        assert_eq!(codex("/login"), dialog(Dialog::Account, ""));
        assert_eq!(codex("/feedback"), dialog(Dialog::Feedback, ""));
    }

    #[test]
    fn only_claude_offers_output_styles_in_the_menu() {
        let offers = |route| {
            menu(route, None, Vec::new())
                .iter()
                .any(|(name, _)| name == "output-style")
        };
        assert!(offers(Route::Claude));
        assert!(!offers(Route::Codex) && !offers(Route::OpenCode));
    }

    #[test]
    fn over_opencode_the_table_wins_and_the_agents_commands_pass_through() {
        let own = listed(&["init", "review", "goal", "compact", "my-command"]);
        let opencode = |typed: &str| resolve(typed, Route::OpenCode, None, &own);
        assert_eq!(opencode("/compact"), action(Action::Compact, ""));
        assert_eq!(opencode("/undo"), action(Action::Undo, ""));
        assert_eq!(opencode("/delete"), action(Action::Delete, ""));
        assert_eq!(opencode("/hooks"), dialog(Dialog::Hooks, ""));
        assert_eq!(opencode("/output-style"), dialog(Dialog::Config, ""));
        assert_eq!(opencode("/bug"), dialog(Dialog::Feedback, ""));
        let command = |name: &str, text: &str| Typed::Command {
            name: name.into(),
            text: text.into(),
        };
        assert_eq!(opencode("/init"), command("init", ""));
        assert_eq!(opencode("/review focus on auth"), command("review", "focus on auth"));
        assert_eq!(opencode("/goal ship it"), command("goal", "ship it"));
        assert_eq!(opencode("/my-command a b"), command("my-command", "a b"));
        assert_eq!(opencode("/unlisted"), Typed::Text);
        assert_eq!(opencode("/diff"), Typed::Text);
        assert_eq!(opencode("/side x"), Typed::Text, "the Codex aliases are Codex's");
    }

    #[test]
    fn the_menu_lists_overlays_and_actions_without_aliases() {
        let names = |route, own: &[&str]| -> Vec<String> {
            menu(route, None, listed(own))
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        };
        let codex = names(Route::Codex, &["review", "custom"]);
        for shown in [
            "review",
            "goal",
            "apps",
            "experimental",
            "compact",
            "clear",
            "diff",
            "tasks",
            "custom",
        ] {
            assert!(codex.iter().any(|n| n == shown), "{shown} in {codex:?}");
        }
        for alias in [
            "side",
            "ps",
            "stop",
            "subagents",
            "settings",
            "plugin",
            "login",
            "feedback",
        ] {
            assert!(!codex.iter().any(|n| n == alias), "{alias} in {codex:?}");
        }
        assert_eq!(codex.iter().filter(|n| *n == "review").count(), 1);
        let claude = names(Route::Claude, &["compact"]);
        assert_eq!(claude[0], "compact", "the agent's own come first");
        assert!(claude.iter().any(|n| n == "tasks"));
        assert!(!claude.iter().any(|n| n == "rename"));
        let opencode = names(Route::OpenCode, &["init", "compact"]);
        assert!(opencode.iter().any(|n| n == "init"));
        assert!(opencode.iter().any(|n| n == "undo"));
        assert_eq!(opencode.iter().filter(|n| *n == "compact").count(), 1);
        assert!(names(Route::Own, &[]).iter().all(|n| n == "tasks"));
        let described = menu(Route::Codex, None, Vec::new());
        assert!(described.iter().all(|(_, what)| !what.is_empty()));
    }
}
