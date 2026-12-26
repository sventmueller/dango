//! The setup of a project before its first order (E227): what it offers, the trial run of its check commands on the
//! base branch in a worktree of its own under the gate sandbox, and confirming it, which writes the workflow file and
//! confirms its check commands on this Mac (E190). Only for trusted folders (E22), since it starts commands.

use std::path::{Path, PathBuf};

use crate::model::setup::{CopyChoice, Setup, SetupCommand, Trial};
use ide_core::Cancel;
use ide_core::explain::{Explain, Explained};
use ide_factory::effect::SandboxRun;
use ide_factory::gates::CommandOutcome;
use ide_factory::ids::ConfirmationHash;
use ide_factory::station::RiskClass;
use ide_factory::workflow::edit::has;
use ide_factory::workflow::rules::{Confirmations, Rules};
use ide_factory::workflow::{UserDefaults, WORKFLOW_FILE, parse};
use ide_git::thread_trees::order;
use splat_i18n::{t, tf};

use super::delivery::{Delivery, SetupNews};
use super::job::{Job, Place};
use super::owed::Owed;
use super::{Leitstand, environment, gates, git, siblings, threads};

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

/// What `rules` alone say about the setup.
fn ruled(rules: &Rules) -> Setup {
    Setup::new(commands(rules), Vec::new(), Vec::new(), rules.sandbox(), Vec::new()).with_rules(rules)
}

/// The setup `shown` under the rules `now` instead of `before`, with what the user typed and chose kept; none when
/// the rules say the same about it.
fn reread(shown: &Setup, before: &Rules, now: &Rules) -> Option<Setup> {
    let (old, new) = (ruled(before), ruled(now));
    if old == new {
        return None;
    }
    let runs = |setup: &Setup| -> Vec<String> { setup.commands().iter().map(|c| c.run().to_string()).collect() };
    let typed = runs(shown) != runs(&old) && !shown.runnable().is_empty();
    let runs = runs(if typed { shown } else { &new });
    let sandbox = if shown.sandbox() == old.sandbox() {
        new.sandbox()
    } else {
        shown.sandbox()
    };
    let copied: Vec<bool> = shown.copy().iter().map(CopyChoice::chosen).collect();
    let mut next = new.with_offers(shown.copy().to_vec(), shown.dependencies().to_vec());
    next.choose(&runs, &copied, sandbox);
    Some(next)
}

/// The rules of `root` become `now`: a setup that shows already, such as one opened before the workflow file was
/// read, shows its check commands and test services from now on.
pub(super) fn rules_changed(leitstand: &Leitstand, root: &Path, now: &Rules) {
    if let Some(folder) = leitstand.folders.borrow_mut().get_mut(root)
        && let Some(next) = (folder.setup.as_ref()).and_then(|shown| reread(shown, folder.factory.rules(), now))
    {
        folder.setup = Some(next);
    }
}

/// What the setup of `root` offers under `rules`, chosen as the workflow file lists it where it has a list; reads the
/// disk.
fn found(root: &Path, rules: &Rules) -> Setup {
    let file = root.join(WORKFLOW_FILE);
    let text = ide_core::diag::unless_missing("reading a project's setup", &file, std::fs::read_to_string(&file));
    let decided = text.is_some_and(|text| has(&text, &["worktree", "copy"]));
    let copy = OFFERED
        .iter()
        .filter(|(path, _)| root.join(path).exists())
        .map(|(path, chosen)| CopyChoice::new(path, (*chosen && !decided) || rules.copy().iter().any(|c| c == path)))
        .collect();
    let dependencies = siblings::targets(root)
        .iter()
        .filter_map(|folder| folder.file_name())
        .map(|name| format!("../{}", name.to_string_lossy()))
        .collect();
    ruled(rules).with_offers(copy, dependencies)
}

/// Why `outcome` of the command `name` failed, or `None` when it passed.
fn failure(name: &str, outcome: &CommandOutcome) -> Option<String> {
    if outcome.services_failed {
        return Some(outcome.excerpt.clone());
    }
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
        Err(error) => return failed(error.explain()),
    };
    let base = match repos.main.current_branch() {
        Ok(base) => base,
        Err(error) => return failed(error.explain()),
    };
    let id = format!("trial-{}", run.stamp);
    let tree = match order::create(&repos.main, &run.root, &id, "", &id, base.as_deref()) {
        Ok(tree) => tree,
        Err(error) => {
            ide_core::diag::report("making the trial's worktree", format!("{error:?}"));
            return failed(t("Der Basis-Branch lässt sich nicht auschecken.").into());
        }
    };
    siblings::link(&run.root, &tree.path);
    let outcome = commands_in(run, &tree.path, &repos, &run.project.join("trial").join(&id));
    if let Err(error) = order::remove(&repos.main, &tree, &[], true) {
        ide_core::diag::report("removing the trial's worktree", error.explain());
    }
    if let Err(error) = ide_factory::order_files::remove_dir(&run.project.join("trial").join(&id)) {
        ide_core::diag::report("removing the trial's folder", error);
    }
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
    let (mut took, mut tests) = (0, None::<u32>);
    for (index, command) in run.commands.iter().enumerate() {
        let place = Place {
            root: run.root.clone(),
            worktree: worktree.to_path_buf(),
            frozen: None,
            folder: folders.join(index.to_string()),
        };
        let command_run = SandboxRun {
            command: command.run().to_string(),
            ..run.run.clone()
        };
        let label = tf("Probelauf von „{}“", &[command.name()]);
        let ran = Job::within(repos, place, command_run, None, label, Cancel::new(), &run.login)
            .and_then(|(job, copy)| gates::run(&job, Some(&copy)));
        let outcome = match ran {
            Ok(outcome) => outcome,
            Err(why) => {
                return Trial::Failed {
                    reason: why.explain(),
                    excerpt: String::new(),
                };
            }
        };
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
    let shown = ruled(&rules);
    if let Some(folder) = leitstand.folders.borrow_mut().get_mut(root) {
        folder.setup = Some(shown.clone());
    }
    let (root, back) = (root.to_path_buf(), leitstand.back());
    let queued = ide_core::lane::DISK.try_run(move || {
        let setup = found(&root, &rules);
        back.deliver(Delivery::Setup(root, SetupNews::Found(Box::new(setup))));
    });
    if queued.is_err() {
        ide_core::diag::report("looking for a project's setup", "the disk lane took no more work");
    }
    Some(shown)
}

/// What the disk lane found for the setup of `root`; the user's choices so far stay.
pub(super) fn setup_found(leitstand: &Leitstand, root: &Path, found: Setup) {
    if let Some(folder) = leitstand.folders.borrow_mut().get_mut(root) {
        // The rules may have changed since the search began, so only what it found on the disk counts.
        folder.setup = Some(match folder.setup.take() {
            Some(shown) => shown.with_offers(found.copy().to_vec(), found.dependencies().to_vec()),
            None => found,
        });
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
        let Some(setup) = folder.setup.as_mut().filter(|s| s.can_try() && s.matches_rules(&rules)) else {
            return;
        };
        setup.started();
        (
            setup.key(),
            Run {
                root: root.to_path_buf(),
                project,
                commands: setup.runnable().into_iter().cloned().collect(),
                copy: setup.copied(rules.copy()),
                run: SandboxRun {
                    sandbox: setup.sandbox(),
                    ..rules.gate_run("")
                },
                login: Vec::new(),
                stamp: leitstand.clock.now().wall,
            },
        )
    };
    leitstand.changed(root);
    let (key, mut run) = run;
    let folder = root.to_path_buf();
    let owed = Owed::new(leitstand.back(), move |why| {
        let failed = Trial::Failed {
            reason: why.explain(),
            excerpt: String::new(),
        };
        Delivery::Setup(folder, SetupNews::Tried(key, failed))
    });
    let started = threads::spawn("factory-trial", move || {
        run.login = environment::login(&*services);
        let trial = trial(&run);
        owed.answer(Delivery::Setup(run.root, SetupNews::Tried(key, trial)));
    });
    if let Err(why) = started {
        ide_core::diag::report("starting a project's trial run", why);
    }
}

pub(super) fn trial_ended(leitstand: &Leitstand, root: &Path, key: u64, trial: Trial) {
    if let Some(setup) = leitstand
        .folders
        .borrow_mut()
        .get_mut(root)
        .and_then(|f| f.setup.as_mut())
        && setup.started_with(key)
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
    let (folder, root) = (root.to_path_buf(), root.to_path_buf());
    let owed = Owed::new(leitstand.back(), move |why| {
        Delivery::Setup(folder, SetupNews::Written(Err(Explained::of(&why))))
    });
    let defaults = leitstand.defaults();
    leitstand.bridge.with_environment(move |login| {
        let path = login.iter().find(|(name, _)| name == "PATH").map(|(_, v)| v.as_str());
        let queued = ide_core::lane::DISK.try_run(move || {
            let written = write(&root, &setup, &defaults, &confirmed, path);
            owed.answer(Delivery::Setup(root, SetupNews::Written(written)));
        });
        if queued.is_err() {
            ide_core::diag::report("writing a project's setup", "the disk lane took no more work");
        }
    });
}

/// The workflow file of `root` is written, with the hash of its check commands, or what went wrong.
pub(super) fn setup_written(leitstand: &Leitstand, root: &Path, written: Result<ConfirmationHash, Explained>) {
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

/// Check the exact input of the edit, and confirm only the hash of the text we write.
fn write(
    root: &Path,
    setup: &Setup,
    defaults: &UserDefaults,
    confirmed: &Confirmations,
    path: Option<&str>,
) -> Result<ConfirmationHash, Explained> {
    let file = root.join(WORKFLOW_FILE);
    let read = || match std::fs::read_to_string(&file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Explained::of(&error)),
    };
    let changed = || Explained(t("Die Prüfbefehle haben sich inzwischen geändert.").into());
    let existing = read()?;
    let parsed = existing.as_deref().map(parse).transpose().map_err(|_| changed())?;
    let before = Rules::new(defaults, parsed.as_ref().map(|p| &p.workflow), confirmed);
    if !setup.matches_rules(&super::rules::with_detected(root, path, before, confirmed)) {
        return Err(changed());
    }
    let text = setup.file(existing.as_deref())?;
    let edited = parse(&text).map_err(|_| changed())?;
    let after = Rules::new(defaults, Some(&edited.workflow), confirmed);
    if read()? != existing {
        return Err(changed());
    }
    replace(&file, &text).map_err(|error| Explained::of(&error))?;
    // Rules built from a file in this process always have the hash of their commands.
    after.gate_hash().cloned().ok_or_else(changed)
}

/// Puts `text` in place of the user's file whole, where a link leads and with the permissions it had.
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    match file.canonicalize() {
        Ok(real) => ide_core::atomic_write::write_keeping_permissions(&real, text.as_bytes()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            ide_core::atomic_write::write(file, text.as_bytes())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_projects_rules_are_replaced_whole_where_their_link_leads() {
        use std::os::unix::fs::PermissionsExt;
        let root = ide_core::testing::scratch("trial-replace");
        let (real, link) = (root.join("real.toml"), root.join("link.toml"));
        replace(&real, "old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let old = std::fs::File::open(&real).unwrap();
        replace(&link, "new").unwrap();
        assert_eq!(
            std::io::read_to_string(old).unwrap(),
            "old",
            "a reader keeps the whole old file"
        );
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o640);
    }

    #[test]
    fn a_service_change_invalidates_a_running_trial_and_blocks_a_stale_write() {
        let root = ide_core::testing::scratch("trial-services");
        let file = root.join(WORKFLOW_FILE);
        let text =
            "[[gates.command]]\nname='db'\nrun='check'\n[[gates.service]]\nimage='db'\nport=80\nvariable='PORT'\n";
        let defaults = UserDefaults::default();
        let confirmed = Confirmations::default();
        let load = || super::super::rules::load(&root, &defaults, &confirmed, None);
        replace(&file, text).unwrap();
        let before = load();
        let mut setup = ruled(&before);
        setup.started();
        let key = setup.key();
        for change in ["port=81", "variable='OTHER'", "ready='true'", "env={A='b'}"] {
            let next = match change.split_once('=').unwrap().0 {
                "port" => text.replace("port=80", change),
                "variable" => text.replace("variable='PORT'", change),
                _ => format!("{text}{change}\n"),
            };
            replace(&file, &next).unwrap();
            let mut shown = reread(&setup, &before, &load()).unwrap();
            shown.tried(key, Trial::Passed { took: 1, tests: None });
            assert!(!shown.can_confirm());
            assert!(write(&root, &setup, &defaults, &confirmed, None).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), next);
        }
        replace(&file, text).unwrap();
        assert_eq!(
            Some(&write(&root, &setup, &defaults, &confirmed, None).unwrap()),
            load().gate_hash()
        );
    }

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
    fn a_setup_opened_before_the_workflow_file_was_read_takes_its_commands_and_services() {
        let rules = |text: &str| {
            let parsed = ide_factory::workflow::parse(text).unwrap();
            Rules::new(&Default::default(), Some(&parsed.workflow), &Default::default())
        };
        let before = rules("");
        let now = rules(
            "[[gates.command]]\nname = \"db\"\nrun = \"make db\"\n\n[[gates.service]]\nimage = \"postgres:17\"\n\
             port = 5432\nvariable = \"DB_PORT\"\n",
        );
        let copy = vec![CopyChoice::new(".env", true)];
        let mut shown = ruled(&before).with_offers(copy.clone(), Vec::new());
        let untouched = reread(&shown, &before, &now).unwrap();
        assert_eq!(untouched.commands(), [SetupCommand::new("db", "make db")]);
        assert_eq!(untouched.services(), ["postgres:17"]);
        assert_eq!(untouched.copy(), copy);
        shown.choose(&["make mine".into()], &[true], shown.sandbox());
        let key = shown.key();
        shown.tried(key, Trial::Passed { took: 1, tests: None });
        let typed = reread(&shown, &before, &now).unwrap();
        assert_eq!(typed.commands(), [SetupCommand::new("db", "make mine")]);
        assert!(!typed.can_confirm(), "a trial without the services counts no more");
        assert_eq!(reread(&untouched, &now, &now), None);
    }

    #[test]
    fn confirming_a_file_as_it_is_leaves_its_classes_and_copies() {
        let root = ide_core::testing::scratch("trial-confirm");
        let text = "version = 1\n\n[worktree]\ncopy = [\"fixtures/local.db\"]\n\n[gates]\nsandbox = \"strict\"\n\n\
                    [[gates.command]]\nname = \"e2e\"\nrun = \"make e2e\"\nclasses = [\"high\"]\n";
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::create_dir_all(root.join(".dango")).unwrap();
        std::fs::write(root.join(WORKFLOW_FILE), text).unwrap();
        let (defaults, confirmed) = (UserDefaults::default(), Confirmations::default());
        let setup = found(&root, &super::super::rules::load(&root, &defaults, &confirmed, None));
        assert_eq!(
            setup.copy(),
            [CopyChoice::new("node_modules", false)],
            "the file decided against it"
        );
        write(&root, &setup, &defaults, &confirmed, None).unwrap();
        assert_eq!(std::fs::read_to_string(root.join(WORKFLOW_FILE)).unwrap(), text);
    }

    #[test]
    fn writing_keeps_what_the_file_held() {
        let root = std::env::temp_dir().join(format!("leitstand-trial-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".dango")).unwrap_or_default();
        std::fs::write(root.join(WORKFLOW_FILE), "# kept\nversion = 1\n").unwrap_or_default();
        let mut setup = ruled(&Rules::default());
        setup.choose(&["make test".into()], &[], ide_factory::workflow::GateSandbox::Strict);
        assert!(write(&root, &setup, &UserDefaults::default(), &Confirmations::default(), None).is_ok());
        let text = std::fs::read_to_string(root.join(WORKFLOW_FILE)).unwrap_or_default();
        assert!(text.starts_with("# kept\n") && text.contains("make test"), "{text}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
