//! The setup of a project before its first order (E227): what it offers, the trial run of its check commands on the
//! base branch in a worktree of its own under the gate sandbox, and confirming it, which writes the workflow file and
//! confirms its check commands on this Mac (E190). Only for trusted folders (E22), since it starts commands.

use std::path::{Path, PathBuf};

use crate::model::setup::{CopyChoice, Setup, SetupCommand, Trial};
use ide_core::Cancel;
use ide_core::explain::Explained;
use ide_factory::effect::SandboxRun;
use ide_factory::gates::CommandOutcome;
use ide_factory::station::RiskClass;
use ide_factory::workflow::WORKFLOW_FILE;
use ide_factory::workflow::rules::Rules;
use ide_git::thread_trees::order;
use splat_i18n::{t, tf};

use super::{Delivery, Leitstand, gates, git, siblings};

/// Paths the worktrees usually need besides what git holds, chosen at first when `true`.
const OFFERED: [(&str, bool); 4] = [
    ("node_modules", true),
    (".env", false),
    (".env.local", false),
    (".envrc", false),
];

/// The check commands of `rules`, each once.
fn commands(rules: &Rules) -> Vec<SetupCommand> {
    let mut seen: Vec<SetupCommand> = Vec::new();
    for class in [RiskClass::Low, RiskClass::Medium, RiskClass::High] {
        for gate in rules.gates_for(class) {
            let command = SetupCommand::new(&gate.name, &gate.run);
            if !seen.contains(&command) {
                seen.push(command);
            }
        }
    }
    seen
}

/// What the setup of `root` offers under `rules`; reads the disk.
fn found(root: &Path, rules: &Rules) -> Setup {
    let copy = OFFERED
        .iter()
        .filter(|(path, _)| root.join(path).exists())
        .map(|(path, chosen)| CopyChoice::new(path, *chosen || rules.copy().iter().any(|c| c == path)))
        .collect();
    let dependencies = siblings::targets(root)
        .iter()
        .filter_map(|folder| folder.file_name())
        .map(|name| format!("../{}", name.to_string_lossy()))
        .collect();
    Setup::new(commands(rules), copy, dependencies, rules.sandbox(), Vec::new())
}

/// Why `outcome` of the command `name` failed, or `None` when it passed.
fn failure(name: &str, outcome: &CommandOutcome) -> Option<String> {
    if outcome.timed_out {
        return Some(tf("„{}“ hat das Zeitlimit überschritten.", &[name]));
    }
    if outcome.output_cut {
        return Some(tf("„{}“ hat zu viel ausgegeben.", &[name]));
    }
    match outcome.exit {
        Some(0) if outcome.left_behind.is_empty() => None,
        Some(0) => Some(tf(
            "„{}“ hinterlässt Dateien: {}",
            &[name, &outcome.left_behind.join(", ")],
        )),
        Some(code) => Some(tf("„{}“ endet mit Code {}.", &[name, &code.to_string()])),
        None => Some(tf("„{}“ ist nicht gelaufen.", &[name])),
    }
}

/// What a trial with these inputs needs on its thread.
struct Run {
    root: PathBuf,
    project: PathBuf,
    commands: Vec<SetupCommand>,
    copy: Vec<String>,
    run: SandboxRun,
    login: Vec<(String, String)>,
    /// Milliseconds since the epoch, which name the trial's worktree.
    stamp: u64,
}

/// Runs the trial: a worktree of the base branch, each command in it under the gate sandbox until one fails, then
/// the worktree goes again. Blocks.
fn trial(run: &Run) -> Trial {
    let failed = |reason: String| Trial::Failed {
        reason,
        excerpt: String::new(),
    };
    let repos = match git::open(&run.root, &run.login) {
        Ok(repos) => repos,
        Err(error) => return failed(ide_core::explain::Explain::explain(&error)),
    };
    let base = repos.main.current_branch().ok().flatten();
    let id = format!("trial-{}", run.stamp);
    let tree = match order::create(&repos.main, &run.root, &id, "", &id, base.as_deref()) {
        Ok(tree) => tree,
        Err(_) => return failed(t("Der Basis-Branch lässt sich nicht auschecken.").into()),
    };
    siblings::link(&run.root, &tree.path);
    let outcome = commands_in(run, &tree.path, &repos, &run.project.join("trial").join(&id));
    if let Err(error) = order::remove(&repos.main, &tree, &[], true) {
        ide_core::diag::report(
            "removing the trial's worktree",
            ide_core::explain::Explain::explain(&error),
        );
    }
    let _ = ide_factory::kept::remove_dir(&run.project.join("trial").join(&id));
    outcome
}

fn commands_in(run: &Run, worktree: &Path, repos: &git::Repos, folders: &Path) -> Trial {
    for path in &run.copy {
        if let Err(error) = super::freeze::copy_listed(&run.root, worktree, path, &run.copy) {
            return Trial::Failed {
                reason: tf("„{}“ lässt sich nicht mitkopieren: {}", &[path, &error.to_string()]),
                excerpt: String::new(),
            };
        }
    }
    let copy = git::open_in(repos, worktree).ok();
    let (mut took, mut tests) = (0, None::<u32>);
    for (index, command) in run.commands.iter().enumerate() {
        let job = gates::Job {
            env: ide_process::order_env::for_orders(&run.login, &[]),
            rules: gates::rules(None, &run.root),
            common_dir: copy.as_ref().map(|c| c.common_dir().to_path_buf()),
            dependencies: siblings::targets(&run.root),
            links: siblings::links(&run.root, worktree),
            images: None,
            worktree: worktree.to_path_buf(),
            folder: folders.join(index.to_string()),
            run: SandboxRun {
                command: command.run().to_string(),
                ..run.run.clone()
            },
            label: tf("Probelauf von „{}“", &[command.name()]),
            cancel: Cancel::new(),
        };
        let outcome = gates::run(&job, copy.as_ref());
        took += outcome.duration_ms;
        if let Some(count) = &outcome.tests {
            tests = Some(tests.unwrap_or(0) + count.ran);
        }
        if let Some(reason) = failure(command.name(), &outcome) {
            return Trial::Failed {
                reason,
                excerpt: outcome.excerpt,
            };
        }
    }
    Trial::Passed { took, tests }
}

/// The setup `root` still needs before its first order, or `None` once its check commands are confirmed on this
/// Mac. The first call looks on the disk lane for what to offer.
pub fn setup(leitstand: &Leitstand, root: &Path) -> Option<Setup> {
    let rules = {
        let folders = leitstand.folders.borrow();
        let folder = folders.get(root)?;
        if folder.factory.rules().gates_confirmed() {
            return None;
        }
        if let Some(setup) = &folder.setup {
            return Some(setup.clone());
        }
        folder.factory.rules().clone()
    };
    let shown = Setup::new(commands(&rules), Vec::new(), Vec::new(), rules.sandbox(), Vec::new());
    if let Some(folder) = leitstand.folders.borrow_mut().get_mut(root) {
        folder.setup = Some(shown.clone());
    }
    let (root, back) = (root.to_path_buf(), leitstand.back());
    let queued = ide_core::lane::DISK.try_run(move || {
        let setup = found(&root, &rules);
        back.deliver(Delivery::SetupFound(root, Box::new(setup)));
    });
    if queued.is_err() {
        ide_core::diag::report("looking for a project's setup", "the disk lane took no more work");
    }
    Some(shown)
}

/// What the disk lane found for the setup of `root`; the user's choices so far stay.
pub(super) fn setup_found(leitstand: &Leitstand, root: &Path, found: Setup) {
    if let Some(folder) = leitstand.folders.borrow_mut().get_mut(root) {
        let mut setup = found;
        if let Some(shown) = &folder.setup {
            let runs: Vec<String> = shown.commands().iter().map(|c| c.run().to_string()).collect();
            let chosen: Vec<bool> = setup.copy().iter().map(CopyChoice::chosen).collect();
            setup.choose(&runs, &chosen, shown.sandbox());
        }
        folder.setup = Some(setup);
    }
    leitstand.changed(root);
}

/// Takes the user's choices for the setup of `root`.
pub fn choose_setup(
    leitstand: &Leitstand,
    root: &Path,
    runs: &[String],
    copied: &[bool],
    sandbox: ide_factory::workflow::GateSandbox,
) {
    if let Some(setup) = leitstand
        .folders
        .borrow_mut()
        .get_mut(root)
        .and_then(|f| f.setup.as_mut())
    {
        setup.choose(runs, copied, sandbox);
    }
}

/// Starts the trial run of the setup of `root` as it stands.
pub fn try_setup(leitstand: &Leitstand, root: &Path) {
    let services = leitstand.bridge.services();
    if !services.is_trusted(root) {
        return;
    }
    let run = {
        let mut folders = leitstand.folders.borrow_mut();
        let Some(folder) = folders.get_mut(root) else { return };
        let rules = folder.factory.rules().clone();
        let project = folder.project.clone();
        let Some(setup) = folder.setup.as_mut().filter(|s| s.can_try()) else {
            return;
        };
        setup.started();
        (
            setup.key(),
            Run {
                root: root.to_path_buf(),
                project,
                commands: setup.runnable().into_iter().cloned().collect(),
                copy: setup.chosen(),
                run: SandboxRun {
                    command: String::new(),
                    env: rules.gate_env().clone(),
                    network: rules.network().to_vec(),
                    sockets: rules.sockets().to_vec(),
                    sandbox: setup.sandbox(),
                    deadline_ms: rules.limits().gate_ms(),
                    output_limit: rules.limits().gate_output_bytes(),
                },
                login: Vec::new(),
                stamp: leitstand.clock.now().wall,
            },
        )
    };
    leitstand.changed(root);
    let (key, mut run) = run;
    let back = leitstand.back();
    let started = crate::spawn("factory-trial", move || {
        run.login = super::effects::login(&*services);
        let trial = trial(&run);
        back.deliver(Delivery::Trial(run.root, key, trial));
    });
    if let Err(why) = started {
        ide_core::diag::report("starting a project's trial run", why);
    }
}

/// The trial with the choices `key` of `root` ended.
pub(super) fn trial_ended(leitstand: &Leitstand, root: &Path, key: u64, trial: Trial) {
    if let Some(setup) = leitstand
        .folders
        .borrow_mut()
        .get_mut(root)
        .and_then(|f| f.setup.as_mut())
    {
        setup.tried(key, trial);
    }
    leitstand.changed(root);
}

/// Writes the workflow file of `root` with the setup's choices and confirms its check commands, if the trial of
/// exactly these choices passed.
pub fn confirm_setup(leitstand: &Leitstand, root: &Path) {
    let Some((setup, confirmed)) = leitstand.folders.borrow().get(root).and_then(|f| {
        f.setup
            .clone()
            .filter(Setup::can_confirm)
            .map(|s| (s, f.confirmations.clone()))
    }) else {
        return;
    };
    let (root, back) = (root.to_path_buf(), leitstand.back());
    let defaults = leitstand.defaults();
    leitstand.bridge.with_environment(move |login| {
        let path = login.iter().find(|(name, _)| name == "PATH").map(|(_, v)| v.as_str());
        let queued = ide_core::lane::DISK.try_run(move || {
            let written = write(&root, &setup).map(|()| {
                super::rules::load(&root, &defaults, &confirmed, path)
                    .gate_hash()
                    .to_string()
            });
            back.deliver(Delivery::SetupWritten(root, written));
        });
        if queued.is_err() {
            ide_core::diag::report("writing a project's setup", "the disk lane took no more work");
        }
    });
}

/// The workflow file of `root` is written, with the hash of its check commands, or what went wrong.
pub(super) fn setup_written(leitstand: &Leitstand, root: &Path, written: Result<String, Explained>) {
    match written {
        Ok(hash) => {
            if let Some(folder) = leitstand.folders.borrow_mut().get_mut(root) {
                folder.setup = None;
            }
            leitstand.confirm(root, hash);
        }
        Err(reason) => {
            if let Some(setup) = leitstand
                .folders
                .borrow_mut()
                .get_mut(root)
                .and_then(|f| f.setup.as_mut())
            {
                let key = setup.key();
                setup.tried(
                    key,
                    Trial::Failed {
                        reason: reason.0,
                        excerpt: String::new(),
                    },
                );
            }
        }
    }
    leitstand.changed(root);
}

/// Writes the workflow file of `root` with `setup`'s choices into what it holds.
fn write(root: &Path, setup: &Setup) -> Result<(), Explained> {
    let file = root.join(WORKFLOW_FILE);
    let text = setup.file(ide_factory::kept::read_text(&file).as_deref())?;
    ide_factory::kept::write_text(&file, &text).map_err(|error| Explained::of(&error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_ends_badly_says_why() {
        let passed = CommandOutcome {
            exit: Some(0),
            ..CommandOutcome::default()
        };
        assert_eq!(failure("check", &passed), None);
        let red = CommandOutcome {
            exit: Some(1),
            ..CommandOutcome::default()
        };
        assert!(failure("check", &red).is_some_and(|why| why.contains('1')));
        let dirty = CommandOutcome {
            exit: Some(0),
            left_behind: vec!["out.txt".into()],
            ..CommandOutcome::default()
        };
        assert!(failure("check", &dirty).is_some_and(|why| why.contains("out.txt")));
    }

    #[test]
    fn writing_keeps_what_the_file_held() {
        let root = std::env::temp_dir().join(format!("leitstand-trial-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".dango")).unwrap_or_default();
        std::fs::write(root.join(WORKFLOW_FILE), "# kept\nversion = 1\n").unwrap_or_default();
        let mut setup = Setup::default();
        setup.choose(&["make test".into()], &[], ide_factory::workflow::GateSandbox::Strict);
        assert_eq!(write(&root, &setup), Ok(()));
        let text = std::fs::read_to_string(root.join(WORKFLOW_FILE)).unwrap_or_default();
        assert!(text.starts_with("# kept\n") && text.contains("make test"), "{text}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
