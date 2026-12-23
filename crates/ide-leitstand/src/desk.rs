//! Checks at the builder's request (E493): its sandbox reaches no database, so a script leaves the name of a check in a
//! folder, and the app runs that check in the gate sandbox and leaves the result in another folder the builder only
//! reads. Files instead of a tool server work with every agent and need no hole in its sandbox. Only names of confirmed
//! check commands count, and only while the builder's turn runs.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ide_core::explain::Explain;
use ide_core::{Cancel, LockRepairing};
use ide_factory::effect::{SandboxRun, ScanRange};
use ide_factory::gates::{CommandOutcome, judge_command};
use ide_factory::{Effect, OrderId};

use super::gates::{self, Job, Place};
use super::{Folders, store};

/// How often a request is looked for while a builder's turn runs.
const LOOK: Duration = Duration::from_millis(300);

/// How long the work after a turn waits for a stopped check, longer than the supervisor takes to confirm an end.
const QUIET: Duration = Duration::from_secs(15);

/// The most of a request that is read.
const REQUEST_LIMIT: u64 = 1024;

const SCRIPT: &str = "check";
const PENDING: &str = "pending";

/// The folder below `desk` where the builder asks, the one it may write to.
pub(super) fn asks(desk: &Path) -> PathBuf {
    desk.join("ask")
}

/// The folder below `desk` with the script and the results.
pub(super) fn answers(desk: &Path) -> PathBuf {
    desk.join("answers")
}

/// Makes the folders below `desk` anew, so nothing an earlier builder left reaches the next one.
pub(super) fn prepare(desk: &Path) -> io::Result<()> {
    ide_factory::order_files::remove_dir(desk)?;
    std::fs::create_dir_all(asks(desk))?;
    std::fs::create_dir_all(answers(desk))?;
    std::fs::write(answers(desk).join(SCRIPT), script(desk))
}

/// `path` as one word of a shell.
fn quoted(path: &Path) -> String {
    ide_core::shell_quote::quote(&path.to_string_lossy())
}

/// The script waits less than the two minutes agents give a command by default.
fn script(desk: &Path) -> String {
    format!(
        "ask={}\nanswers={}\n{}",
        quoted(&asks(desk)),
        quoted(&answers(desk)),
        r#"if ! mkdir "$ask/lock" 2>/dev/null; then
  echo "Another check request is in progress. Try again later."
  exit 75
fi
trap 'rmdir "$ask/lock"' EXIT
trap 'exit 2' HUP INT TERM
if [ -f "$ask/pending" ]; then
  if [ "$(tail -n +2 "$ask/pending")" != "$*" ]; then
    echo "Another check is pending. Run the previous command again to collect its result."
    exit 75
  fi
else
  printf '%s-%s\n%s\n' "$$" "$(date +%s)" "$*" > "$ask/new" && mv "$ask/new" "$ask/pending" || exit 2
fi
token=$(head -n 1 "$ask/pending")
waited=0
while [ "$waited" -lt 90 ]; do
  if [ -f "$answers/$token.txt" ]; then
    rm -f "$ask/pending"
    code=$(head -n 1 "$answers/$token.txt")
    tail -n +2 "$answers/$token.txt"
    exit "$code"
  fi
  sleep 1
  waited=$((waited + 1))
done
echo "The check is still running. Run the same command again to go on waiting."
exit 75
"#
    )
}

/// The check commands a builder may ask for, by name.
pub(super) type Checks = Vec<(String, SandboxRun)>;

/// What the prompt of a builder says about its checks; for the model, so not translated.
fn note(desk: &Path, checks: &Checks) -> String {
    let script = quoted(&answers(desk).join(SCRIPT));
    let names: Vec<String> = checks.iter().map(|(name, _)| format!("`{name}`")).collect();
    format!(
        "## Checks your sandbox cannot run\n\nYour own commands reach no network and no database. `sh {script} NAME` runs \
         one of the project's checks outside your sandbox, with its test services, and prints the result; without a name it runs all \
         of them. The names: {}. All checks run again after your turn, so use it only where you need the result \
         earlier.",
        names.join(", ")
    )
}

#[derive(Default)]
struct State {
    /// The checks of the running turn; none between turns.
    checks: Option<Checks>,
    /// What stops the running check.
    running: Option<Cancel>,
    ended: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// Where one builder session asks for checks.
#[derive(Clone)]
pub(super) struct Desk {
    shared: Arc<Shared>,
    folder: PathBuf,
}

impl Desk {
    /// Takes requests for the checks of `place`, whose folder is the desk's, on a thread of its own; none without that
    /// thread, so no prompt offers checks nobody runs.
    fn start(place: Place, login: Vec<(String, String)>, title: String) -> Option<Desk> {
        let desk = Desk {
            shared: Arc::default(),
            folder: place.folder.clone(),
        };
        let serving = desk.clone();
        if let Err(why) = crate::spawn("order-checks", move || serving.serve(&place, &login, &title)) {
            ide_core::diag::report("taking a builder's checks", why);
            return None;
        }
        Some(desk)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state.lock_repairing("a builder's checks", |state| {
            state.checks = None;
            state.running = None;
        })
    }

    /// A turn begins, whose requests are for `checks`.
    fn open(&self, checks: Checks) {
        let _ = std::fs::remove_file(asks(&self.folder).join(PENDING));
        let _ = std::fs::remove_dir(asks(&self.folder).join("lock"));
        self.state().checks = Some(checks);
        self.shared.changed.notify_all();
    }

    /// The turn is over: no request counts any more, and a running check stops.
    pub(super) fn close(&self) {
        let running = {
            let mut state = self.state();
            state.checks = None;
            state.running.clone()
        };
        if let Some(cancel) = running {
            cancel.cancel();
        }
    }

    /// No turn follows: the thread ends.
    fn end(&self) {
        self.state().ended = true;
        self.close();
        self.shared.changed.notify_all();
    }

    /// Waits until no check runs, so none writes in the worktree while the work after a turn reads it.
    pub(super) fn quiet(&self) {
        let state = self.state();
        let waited = self
            .shared
            .changed
            .wait_timeout_while(state, QUIET, |state| state.running.is_some())
            .unwrap_or_else(PoisonError::into_inner);
        if waited.1.timed_out() {
            ide_core::diag::report("stopping a builder's check", "it still runs");
        }
    }

    fn serve(&self, place: &Place, login: &[(String, String)], title: &str) {
        let mut answered = String::new();
        loop {
            {
                let state = self.state();
                let state = self
                    .shared
                    .changed
                    .wait_while(state, |state| state.checks.is_none() && !state.ended)
                    .unwrap_or_else(PoisonError::into_inner);
                if state.ended {
                    return;
                }
            }
            match request(&asks(&self.folder)).filter(|(token, _)| *token != answered) {
                Some((token, name)) => {
                    self.answer(place, login, title, &token, &name);
                    answered = token;
                }
                None => std::thread::sleep(LOOK),
            }
        }
    }

    /// Runs what the request asks for and leaves its result.
    fn answer(&self, place: &Place, login: &[(String, String)], title: &str, token: &str, name: &str) {
        let cancel = Cancel::new();
        let checks = {
            let mut state = self.state();
            let Some(checks) = state.checks.clone() else { return };
            state.running = Some(cancel.clone());
            checks
        };
        self.shared.changed.notify_all();
        let chosen = chosen(&checks, name);
        let (code, text) = if chosen.is_empty() {
            let names: Vec<&str> = checks.iter().map(|(name, _)| name.as_str()).collect();
            (
                2,
                format!("There is no check `{name}`. The checks: {}", names.join(", ")),
            )
        } else {
            run_all(chosen, place, login, title, &cancel)
        };
        let file = answers(&self.folder).join(format!("{token}.txt"));
        if let Err(error) = store::write_atomically(&file, format!("{code}\n{text}\n").as_bytes()) {
            ide_core::diag::report("answering a builder's check", error);
        }
        self.state().running = None;
        self.shared.changed.notify_all();
    }
}

/// The request in `folder`: its token and the name it asks for. The builder writes there, so a link, a large file and
/// a token that is no plain file name count as none.
fn request(folder: &Path) -> Option<(String, String)> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(folder.join(PENDING))
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(REQUEST_LIMIT).read_to_string(&mut text).ok()?;
    let (token, name) = text.split_once('\n')?;
    let plain = !token.is_empty() && token.len() <= 40 && token.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    plain.then(|| (token.to_string(), name.trim().to_string()))
}

/// The checks `name` asks for: all without a name.
fn chosen<'a>(checks: &'a Checks, name: &str) -> Vec<&'a (String, SandboxRun)> {
    checks.iter().filter(|(n, _)| name.is_empty() || n == name).collect()
}

/// Runs `checks` until one fails; the exit code and the text the script gives the builder.
fn run_all(
    checks: Vec<&(String, SandboxRun)>,
    place: &Place,
    login: &[(String, String)],
    title: &str,
    cancel: &Cancel,
) -> (i32, String) {
    let mut lines = Vec::new();
    for (name, run) in checks {
        if cancel.is_cancelled() {
            break;
        }
        let label = splat_i18n::tf("Prüfstation {} von „{}“", &[name, title]);
        let ran = Job::at(place.clone(), run.clone(), None, label, cancel.clone(), login).and_then(|(job, copy)| {
            let before = gates::left_behind(&copy)?;
            let mut outcome = gates::run(&job, Some(&copy))?;
            // The builder's own changes are not committed yet, so only what the check added counts.
            outcome.left_behind.retain(|path| !before.contains(path));
            Ok(outcome)
        });
        let outcome = match ran {
            Ok(outcome) => outcome,
            Err(why) => {
                lines.push(not_run(name, &why.explain()));
                return (1, lines.join("\n"));
            }
        };
        let (passed, line) = told(name, &outcome);
        lines.push(line);
        if !passed {
            return (1, lines.join("\n"));
        }
    }
    if cancel.is_cancelled() {
        return (2, "The check was stopped.".into());
    }
    (0, lines.join("\n"))
}

/// What the builder reads of the check `name` that could not run.
fn not_run(name: &str, why: &str) -> String {
    format!("Check `{name}` did not run, which is not your work's fault: {why}")
}

/// Whether the check `name` passed, and the text about it.
fn told(name: &str, outcome: &CommandOutcome) -> (bool, String) {
    let seconds = outcome.duration_ms / 1000;
    if outcome.services_failed {
        return (false, not_run(name, &outcome.excerpt));
    }
    match judge_command(outcome) {
        Ok(()) => (true, format!("Check `{name}` passed in {seconds} s.")),
        Err(failure) => (
            false,
            format!(
                "Check `{name}` failed after {seconds} s: {failure:?}\n\n{}",
                outcome.excerpt
            ),
        ),
    }
}

impl Folders {
    /// The folder where the builder of `order` asks for checks, once the user confirmed the project's check commands.
    pub(super) fn desk_folder(&self, root: &Path, order: &OrderId) -> Option<PathBuf> {
        let folders = self.borrow();
        let folder = folders.get(root)?;
        let rules = folder.factory.rules();
        (rules.has_gates() && rules.gates_confirmed()).then(|| store::desk(&folder.project, order))
    }

    /// A builder session of `order` started, which asks at `place`.
    pub(super) fn open_desk(&self, order: &OrderId, place: Place, login: Vec<(String, String)>, title: &str) {
        let mut folders = self.borrow_mut();
        let Some(folder) = folders.get_mut(&place.root) else {
            return;
        };
        let earlier = folder.work.desks.remove(order);
        if let Some(desk) = Desk::start(place, login, title.to_string()) {
            folder.work.desks.insert(order.clone(), desk);
        }
        if let Some(earlier) = earlier {
            earlier.end();
        }
    }

    /// A turn of the builder of `order` begins: its desk takes requests for the current checks, and its prompt ends with
    /// what this returns.
    pub(super) fn take_checks(&self, root: &Path, order: &OrderId) -> Option<String> {
        let folders = self.borrow();
        let folder = folders.get(root)?;
        let desk = folder.work.desks.get(order)?;
        let rules = folder.factory.rules();
        let checks: Checks = rules
            .gates_for(folder.factory.order(order)?.risk())
            .iter()
            .map(|gate| (gate.name.clone(), rules.gate_run(&gate.run)))
            .collect();
        if checks.is_empty() || !rules.gates_confirmed() {
            return None;
        }
        let note = note(&desk.folder, &checks);
        desk.open(checks);
        Some(note)
    }

    pub(super) fn desk(&self, root: &Path, order: &OrderId) -> Option<Desk> {
        self.borrow().get(root)?.work.desks.get(order).cloned()
    }

    /// Closes the desk of an order whose turn is over or stops with `effect`, and ends it with the order's worktree.
    pub(super) fn close_desk(&self, root: &Path, effect: &Effect) {
        let Some(order) = effect.order() else { return };
        match effect {
            Effect::ScanSecrets {
                range: ScanRange::Pending,
                ..
            }
            | Effect::CompareRefs { .. }
            | Effect::StopTurn { .. }
            | Effect::EndSession { .. } => {
                if let Some(desk) = self.desk(root, order) {
                    desk.close();
                }
            }
            Effect::RemoveWorktree { .. } | Effect::DeleteOrder { .. } => {
                if let Some(desk) = self.desk(root, order) {
                    desk.end();
                }
            }
            _ => {}
        }
    }

    /// The app quits: every desk ends, and with it the checks that run.
    pub(super) fn end_desks(&self) {
        for folder in self.borrow().values() {
            for desk in folder.work.desks.values() {
                desk.end();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn place(scratch: &Path) -> Place {
        let worktree = scratch.join("work tree");
        std::fs::create_dir_all(&worktree).unwrap();
        // A gate runs the tests with `GIT_DIR` set to its private copy of the repository, which must not reach this git.
        let made = std::process::Command::new("/usr/bin/git")
            .args(["init", "--quiet"])
            .current_dir(&worktree)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .status()
            .unwrap();
        assert!(made.success());
        let worktree = worktree.canonicalize().unwrap();
        Place {
            root: worktree.clone(),
            worktree,
            frozen: None,
            folder: scratch.join("it's a desk"),
        }
    }

    fn check(name: &str, command: &str) -> (String, SandboxRun) {
        let rules = ide_factory::workflow::rules::Rules::default();
        (name.to_string(), rules.gate_run(command))
    }

    fn ask(desk: &Path, name: &str) -> (Option<i32>, String) {
        let output = std::process::Command::new("/bin/sh")
            .arg(answers(desk).join(SCRIPT))
            .args((!name.is_empty()).then_some(name))
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    }

    #[test]
    fn only_the_same_request_can_collect_a_late_answer() {
        let folder = ide_core::testing::scratch("desk-pending");
        prepare(&folder).unwrap();
        std::fs::write(asks(&folder).join(PENDING), "12-34\nunit\n").unwrap();
        std::fs::write(answers(&folder).join("12-34.txt"), "0\npassed\n").unwrap();
        std::fs::create_dir(asks(&folder).join("lock")).unwrap();
        assert_eq!(ask(&folder, "unit").0, Some(75));
        std::fs::remove_dir(asks(&folder).join("lock")).unwrap();
        assert_eq!(ask(&folder, "integration").0, Some(75));
        assert_eq!(ask(&folder, "").0, Some(75));
        assert_eq!(ask(&folder, "unit"), (Some(0), "passed\n".into()));
        assert!(!asks(&folder).join(PENDING).exists());
    }

    #[test]
    fn the_script_brings_back_what_the_confirmed_checks_did() {
        let scratch = ide_core::testing::scratch("leitstand-desk");
        let place = place(&scratch);
        prepare(&place.folder).unwrap();
        let folder = place.folder.clone();
        let login = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        let desk = Desk::start(place, login, "Export".into()).unwrap();
        desk.open(vec![
            check("unit", "echo fine"),
            check("database", "echo broken; exit 3"),
        ]);
        let (code, text) = ask(&folder, "unit");
        assert_eq!(code, Some(0), "{text}");
        assert!(text.contains("`unit` passed"), "{text}");
        let (code, text) = ask(&folder, "");
        assert_eq!(code, Some(1), "{text}");
        assert!(text.contains("`unit` passed") && text.contains("broken"), "{text}");
        let (code, text) = ask(&folder, "rm -rf /");
        assert_eq!(code, Some(2), "{text}");
        assert!(text.contains("unit, database"), "{text}");
        desk.end();
    }

    #[test]
    fn the_end_of_a_turn_stops_its_check() {
        let scratch = ide_core::testing::scratch("leitstand-desk-close");
        let place = place(&scratch);
        prepare(&place.folder).unwrap();
        let folder = place.folder.clone();
        let login = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        let desk = Desk::start(place, login, "Export".into()).unwrap();
        desk.open(vec![check("slow", "sleep 60")]);
        std::fs::write(asks(&folder).join(PENDING), "1-1\nslow\n").unwrap();
        let started = Instant::now();
        let (state, waited) = (desk.shared.changed)
            .wait_timeout_while(desk.state(), Duration::from_secs(10), |state| state.running.is_none())
            .unwrap();
        assert!(!waited.timed_out(), "the check never started");
        drop(state);
        desk.close();
        desk.quiet();
        assert!(desk.state().running.is_none());
        assert!(started.elapsed() < Duration::from_secs(30));
        desk.end();
    }

    #[test]
    fn a_request_that_is_a_link_or_names_a_path_counts_as_none() {
        let scratch = ide_core::testing::scratch("leitstand-desk-request");
        let pending = scratch.join(PENDING);
        std::fs::write(&pending, "12-34\nunit\n").unwrap();
        assert_eq!(request(&scratch), Some(("12-34".into(), "unit".into())));
        std::fs::write(&pending, "../../x\nunit\n").unwrap();
        assert_eq!(request(&scratch), None);
        std::fs::remove_file(&pending).unwrap();
        std::fs::write(scratch.join("elsewhere"), "12-34\nunit\n").unwrap();
        std::os::unix::fs::symlink(scratch.join("elsewhere"), &pending).unwrap();
        assert_eq!(request(&scratch), None);
    }
}
