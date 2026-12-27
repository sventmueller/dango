//! Registering the app's tool server with the agents on this Mac that the app does not start (docs/phase-40.md, E579),
//! as the settings say, and the one question whether they get it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_core::reading::{Ended, Ticket};
use ide_core::settings::{Settings, State};
use ide_mcp::harness::{self, Harness, Registered, Standing, Step};
use ide_mcp::opencode_file;
pub(crate) use ide_mcp::settings::off_ids;
use ide_mcp::settings::{ASKED, OUTSIDE};
use ide_process::Supervisor;
use ide_process::tool::{self, Helper, Output};
use ide_ui_common::alert::{self, Alert, Role};
use splat_i18n::{t, tf};

use crate::window::AppContext;
use crate::window::Back;

/// How long an agent's command may take; Claude Code starts the server it is asked about and waits for it.
const COMMAND: Duration = Duration::from_secs(60);

/// How long the look waits for the login shell's environment.
const ENVIRONMENT: Duration = Duration::from_secs(30);

/// How long after the first look the question comes, and how long it waits for a window that is free.
const ASK_AFTER: Duration = Duration::from_secs(60);

/// How the agents outside stand to the tool server, by id.
type Standings = BTreeMap<&'static str, Standing>;

/// The app launched and its program lies in its place.
pub(super) fn launched(cx: &Rc<AppContext>) {
    changed(cx);
}

/// The user changed who gets the tools.
pub(crate) fn changed(cx: &AppContext) {
    sync(cx, super::folder().join(ide_mcp::PROGRAM));
}

/// Registers `program` with the agents the user switched on and takes it back from the others, off the main thread.
pub(crate) fn sync(cx: &AppContext, program: PathBuf) {
    // A self-test would reach the user's own agents.
    if is_self_test() {
        return;
    }
    let settings = Settings::load_user();
    // A damaged file names no agents, which would take the registration back from all of them.
    if !settings.problems().is_empty() {
        return;
    }
    let ticket = cx.settings().outside_agents().looking.borrow_mut().begin();
    let Some(ticket) = ticket else { return };
    let (back, theirs, again) = (cx.back(), ticket.clone(), program.clone());
    let on = settings.get(&OUTSIDE);
    let started = crate::util::spawn("outside-agents", move || {
        let found = ide_core::panic::contained(|| look(&program, &on)).flatten();
        ended(back, theirs, found, program);
    });
    if let Err(why) = started {
        let failed = Harness::ALL.map(|harness| (harness.id(), Standing::Failed(why.0.clone())));
        ended(cx.back(), ticket, Some(failed.into()), again);
    }
}

fn is_self_test() -> bool {
    ide_ui_common::unattended::is() || std::env::var_os(ide_server::HOME_VAR).is_some()
}

/// Takes in what a look `found`, none without the login shell's environment, and looks again where the settings
/// changed meanwhile.
fn ended(back: Back, ticket: Ticket<()>, found: Option<Standings>, program: PathBuf) {
    crate::util::main_soon(move || {
        back.with(|cx| {
            let agents = cx.settings().outside_agents();
            let ended = agents.looking.borrow_mut().end(&ticket);
            if let Some(found) = found {
                *agents.standings.borrow_mut() = found;
            }
            ide_ui_settings::app_tools_changed(cx.settings());
            if ended == (Ended::Current { again: true }) {
                sync(cx, program);
            } else {
                plan_question(cx);
            }
        });
    });
}

/// Brings every agent's registration of `program` in line with `on`, the ids of those that are to have it.
fn look(program: &Path, on: &[String]) -> Option<Standings> {
    let env = crate::environment::wait(ENVIRONMENT)?;
    let helper = Helper {
        supervisor: Supervisor::global(),
        env,
        timeout: COMMAND,
        cancel: None,
    };
    let path = tool::var(env, "PATH");
    let home = ide_core::home();
    let standings = Harness::ALL.map(|harness| {
        let standing = match tool::which(harness.command(), path) {
            None => Standing::NotInstalled,
            Some(command) => {
                let run = |args: &[&str]| {
                    helper
                        .run(&command, args, &home, &mut |_| {})
                        .map_err(|error| Explained::of(&std::io::Error::from(error)))
                };
                let wanted = on.iter().any(|id| id == harness.id());
                settle(harness, program, wanted, &run).unwrap_or_else(|why| Standing::Failed(why.0))
            }
        };
        if let Standing::Failed(why) = &standing {
            ide_core::diag::report(&format!("registering the tools with {}", harness.name()), why);
        }
        (harness.id(), standing)
    });
    Some(standings.into())
}

/// Asks `harness`, whose command `run` runs, what it has registered, and adds or removes `program` where that differs
/// from what is `wanted`.
fn settle(
    harness: Harness,
    program: &Path,
    wanted: bool,
    run: &dyn Fn(&[&str]) -> Result<Output, Explained>,
) -> Result<Standing, Explained> {
    ide_core::main_guard::blocking("the commands of an agent");
    let said = run(harness.asks())?;
    let registered = harness.registered(said.succeeded(), &said.stdout, &said.stderr, program)?;
    let (args, then) = match harness.step(wanted, registered) {
        Step::Leave => return Ok(Standing::Has(registered)),
        Step::Add if !program.is_file() => return Err(Explained(t("Das Programm der Werkzeuge fehlt").to_owned())),
        Step::Add => (harness.adds(program), Registered::Ours),
        Step::Remove => match harness.removes() {
            Some(args) => (args.iter().map(ToString::to_string).collect(), Registered::No),
            None => return take_out(&said.stdout, program),
        },
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = run(&args)?;
    if done.succeeded() {
        Ok(Standing::Has(then))
    } else {
        Err(Explained(harness::reason(&done.stderr)))
    }
}

/// Takes the entry for `program` out of OpenCode's file, which `said` names.
fn take_out(said: &str, program: &Path) -> Result<Standing, Explained> {
    let sources = serde_json::from_str(said).map_err(|error| Explained(error.to_string()))?;
    let file = opencode_file::holder(&sources).ok_or_else(|| Explained(String::new()))?;
    opencode_file::take_out(&file, program).map_err(|error| Explained::of(&error))?;
    Ok(Standing::Has(Registered::No))
}

/// Whether any of the agents is on this Mac.
fn any_installed(standings: &Standings) -> bool {
    standings.values().any(|standing| *standing != Standing::NotInstalled)
}

/// Has the question come after a while, unless the user answered it, chose in the settings already or has none of the
/// agents. A debug build has a program and settings of its own and does not ask for them.
fn plan_question(cx: &AppContext) {
    let agents = cx.settings().outside_agents();
    if cfg!(debug_assertions) || agents.asking.get() || !any_installed(&agents.standings.borrow()) || !is_open() {
        return;
    }
    agents.asking.set(true);
    let back = cx.back();
    ide_core::main_thread::main_after(ASK_AFTER, move || {
        back.with(|cx| {
            cx.settings().outside_agents().asking.set(false);
            ask(cx);
        });
    });
}

/// Whether the question still waits for an answer.
fn is_open() -> bool {
    !State::load_user().get(&ASKED) && Settings::load_user().get(&OUTSIDE).is_empty()
}

/// Asks as a sheet on the front window; without one that is free, later.
fn ask(cx: &AppContext) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    if !is_open() {
        return;
    }
    let agents = cx.settings().outside_agents();
    // The answer counts for all of them, also for one installed later.
    let names = Harness::ALL.map(Harness::name);
    let front = crate::window::frontmost_in(cx, mtm).and_then(|front| front.window());
    let Some(window) = front.filter(|window| window.attachedSheet().is_none()) else {
        return plan_question(cx);
    };
    agents.asking.set(true);
    let name = ide_product::NAME;
    let back = cx.back();
    Alert::new(mtm, &tf("{} für {} verfügbar machen?", &[name, &listed(&names)]))
        .informative(&tf(
            "Agenten in anderen Terminals können dann {} bedienen, etwa andere Agenten starten, den Browser und die Sprachserver verwenden. Bevor sie etwas bewirken, fragt {} nach. Du kannst das in den Einstellungen unter „Agenten“ ändern.",
            &[name, name],
        ))
        .button(t("Verfügbar machen"), Role::Plain)
        .button(t("Nicht jetzt"), Role::CancelOnEscape)
        .sheet(&window, move |response| {
            back.with(|cx| {
                cx.settings().outside_agents().asking.set(false);
                answered(cx, alert::first(response));
            });
        });
}

/// Keeps the answer; agreeing counts for every agent the app knows, which the question named, so that one installed later has the tools at the
/// next launch.
fn answered(cx: &AppContext, agreed: bool) {
    if agreed {
        let all = Harness::ALL.map(|harness| harness.id().to_owned()).to_vec();
        let written = Settings::load_user().set(&OUTSIDE, &all);
        if !ide_ui_common::unsaved::kept("saving which agents get the app's tools", written) {
            return;
        }
    }
    let written = State::load_user().set(&ASKED, &true);
    ide_ui_common::unsaved::kept("remembering the answer about other agents", written);
    if agreed {
        super::settings_changed();
        changed(cx);
    }
}

/// `names` as a list in a sentence.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [most @ .., last] => tf("{} und {}", &[&most.join(", "), last]),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use ide_process::Ending;

    use super::*;

    fn output(code: i32, stdout: &str, stderr: &str) -> Output {
        Output {
            ending: Ending::Code(code),
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    /// What came of settling Codex with this test's own program, and the commands it was given.
    fn settled(wanted: bool, asked: &Output, done: &Output) -> (Result<Standing, Explained>, Vec<String>) {
        let ran = RefCell::new(Vec::new());
        let run = |args: &[&str]| {
            let first = ran.borrow().is_empty();
            ran.borrow_mut().push(args[1].to_owned());
            Ok(if first { asked.clone() } else { done.clone() })
        };
        let standing = settle(Harness::Codex, &program(), wanted, &run);
        (standing, ran.into_inner())
    }

    fn program() -> PathBuf {
        std::env::current_exe().unwrap()
    }

    fn entry(command: &Path) -> Output {
        let json = serde_json::json!({"transport": {"type": "stdio", "command": command}});
        output(0, &json.to_string(), "")
    }

    #[test]
    fn an_agent_is_told_only_what_it_does_not_have_yet() {
        let (none, fine) = (
            output(1, "", "Error: No MCP server named 'x' found."),
            output(0, "", ""),
        );
        let has = |registered| Ok(Standing::Has(registered));
        let told = |commands: &[&str]| commands.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(
            settled(true, &none, &fine),
            (has(Registered::Ours), told(&["get", "add"]))
        );
        assert_eq!(settled(false, &none, &fine), (has(Registered::No), told(&["get"])));
        let ours = entry(&program());
        assert_eq!(settled(true, &ours, &fine), (has(Registered::Ours), told(&["get"])));
        assert_eq!(
            settled(false, &ours, &fine),
            (has(Registered::No), told(&["get", "remove"]))
        );
        let other = entry(Path::new("/opt/other"));
        for wanted in [true, false] {
            assert_eq!(settled(wanted, &other, &fine), (has(Registered::Other), told(&["get"])));
        }
    }

    #[test]
    fn a_failure_is_told_and_nothing_is_added_after_one() {
        let broken = output(1, "", "Error: config.toml is damaged\nmore");
        let (standing, ran) = settled(true, &broken, &broken);
        assert_eq!(
            (standing, ran.len()),
            (Err(Explained("config.toml is damaged".to_owned())), 1)
        );
        let none = output(1, "", "Error: No MCP server named 'x' found.");
        assert_eq!(
            settled(true, &none, &broken).0,
            Err(Explained("config.toml is damaged".to_owned()))
        );
    }

    #[test]
    fn the_question_comes_once_one_of_the_agents_is_on_this_mac() {
        let with = |standing| any_installed(&[("claude", Standing::NotInstalled), ("codex", standing)].into());
        assert!(!with(Standing::NotInstalled));
        assert!(with(Standing::Has(Registered::No)));
        assert!(with(Standing::Failed(String::new())));
        assert_eq!(listed(&["Codex"]), "Codex");
        assert_eq!(
            listed(&["Claude Code", "Codex", "OpenCode"]),
            "Claude Code, Codex und OpenCode"
        );
    }
}
