//! Running the script of an automation in its workspace's folder, with the login shell's environment and the active
//! accounts of the agents, so what it asks of `claude` or `codex` goes to the subscription in use.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ide_automations::{Ending as RunEnding, Outcome};
use ide_core::atomic_write;
use ide_process::complete::{Failure, Limits, Run};
use ide_process::{Ending, Kind, Supervisor};
use ide_session::accounts::{self, Harness};
use splat_i18n::{t, tf};

use crate::automation_book::RunId;
use crate::hub::Hub;

/// How much of the end of what it printed is read.
const READ: u64 = 64 * 1024;

/// Writes what it prints to the file named first, in the order it came, and becomes the program after it.
const INTO_FILE: &str = r#"exec >"$1" 2>&1; shift; exec "$@""#;

pub(super) struct Script {
    pub(super) name: String,
    pub(super) text: String,
    pub(super) again_at_limit: bool,
    pub(super) folder: PathBuf,
    /// How long it may run.
    pub(super) longest: Duration,
}

/// Runs `script` to its end and tells the book how it went.
pub(super) fn run(hub: &Hub, run: &RunId, script: &Script) {
    let automations = hub.automations();
    let (mut outcome, mut output) = attempt(hub, run, script);
    if outcome == Outcome::Failed && script.again_at_limit && next_accounts(hub) {
        (outcome, output) = attempt(hub, run, script);
    }
    {
        let mut state = automations.state();
        if let Some(at) = state.scripts.iter().position(|name| *name == script.name) {
            state.scripts.swap_remove(at);
        }
    }
    let ending = if outcome == Outcome::Done {
        RunEnding::done(output)
    } else {
        RunEnding::failed(output)
    };
    super::end(hub, run, ending);
}

fn attempt(hub: &Hub, run: &RunId, script: &Script) -> (Outcome, String) {
    let Some(runs) = hub.automations().runs.get() else {
        return (Outcome::Failed, String::new());
    };
    let folder = runs.join(&run.automation);
    let (file, printed) = (folder.join("script"), folder.join("output"));
    if let Err(why) = std::fs::create_dir_all(&folder).and_then(|()| atomic_write::write_script(&file, &script.text)) {
        return (Outcome::Failed, why.to_string());
    }
    let mut command = Command::new("/bin/sh");
    command.args(["-c", INTO_FILE, "sh"]).arg(&printed);
    if !script.text.starts_with("#!") {
        command.arg("/bin/sh");
    }
    command
        .arg(&file)
        .current_dir(&script.folder)
        .env_clear()
        .envs(environment(hub));
    let ran = Run {
        supervisor: Supervisor::global(),
        limits: Limits::new(script.longest),
        cancel: None,
    }
    .command(command, Kind::Tool, script.name.as_str(), None);
    let (outcome, why) = match ran {
        Ok(finished) if finished.succeeded() => (Outcome::Done, String::new()),
        Ok(finished) => (Outcome::Failed, ended(&finished.ending)),
        Err(Failure::Timeout) => (
            Outcome::Failed,
            t("Das Skript lief zu lange und wurde beendet.").to_owned(),
        ),
        Err(why) => (Outcome::Failed, why.to_string()),
    };
    let said = end_of(&printed);
    let output = match (said.is_empty(), why.is_empty()) {
        (_, true) => said,
        (true, false) => why,
        (false, false) => format!("{}\n{why}", said.trim_end()),
    };
    (outcome, output)
}

fn ended(ending: &Ending) -> String {
    match ending {
        Ending::Code(code) => tf("Beendet mit Code {}.", &[&code.to_string()]),
        other => tf("Beendet mit {}.", &[&format!("{other:?}")]),
    }
}

/// The end of what the file at `path` holds.
fn end_of(path: &Path) -> String {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(path)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(READ)))?;
        let mut bytes = Vec::new();
        file.take(READ).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    read().map_or_else(
        |why| {
            ide_core::diag::report("reading what an automation's script printed", why);
            String::new()
        },
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// The login shell's environment with the active account of each agent.
fn environment(hub: &Hub) -> Vec<(String, String)> {
    let mut env = hub.agents().login_environment().to_vec();
    for harness in Harness::ALL {
        ready(hub, harness, &mut env);
    }
    env
}

fn ready(hub: &Hub, harness: Harness, env: &mut Vec<(String, String)>) {
    if let Some(chosen) = hub.accounts().chosen(harness)
        && let Err(why) = chosen.prepare(env)
    {
        ide_core::diag::report("preparing an account for an automation", why);
    }
}

/// Switches each agent whose active subscription is used up to the next one, where the user wants that; whether one
/// took over. Asks the agents for their usage, as a script does not say why it failed.
fn next_accounts(hub: &Hub) -> bool {
    if !hub.accounts().switch() {
        return false;
    }
    let mut switched = false;
    for harness in Harness::ALL {
        let Some(active) = hub.accounts().active(harness) else {
            continue;
        };
        let mut env = hub.agents().login_environment().to_vec();
        ready(hub, harness, &mut env);
        let home = ide_core::home();
        let windows = match harness {
            Harness::Claude => {
                ide_session::prepare::find_claude(&env).and_then(|program| accounts::usage_of(&program, env, &home))
            }
            Harness::Codex => accounts::codex_usage_of(env, &home),
        };
        let spent = (windows.into_iter().flatten())
            .filter(|window| window.utilization.is_some_and(|used| used >= 100.0))
            .max_by_key(|window| window.resets_at);
        if let Some(window) = spent {
            switched |= (hub.accounts().limit_reached(harness, &active, window.resets_at)).is_some();
        }
    }
    switched
}
