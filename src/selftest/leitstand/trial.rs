//! The `leitstand-trial` scenario (E227): in a project without a workflow file the draft of its first order starts with
//! the setup and "Starten" stays off; a check command that fails on the base branch is named with why, cannot be
//! confirmed, and no workflow file appears. A second project brings an unconfirmed workflow file with a test service,
//! whose image the setup names (E492). The command that passes is the `leitstand-server` scenario's.

use std::path::PathBuf;
use std::time::Duration;

use ide_factory::workflow::WORKFLOW_FILE;
use ide_ui_factory::probe::{DraftControl, DraftSeen, DraftTyped};
use splat_i18n::t;

use super::super::helpers::{self, wait_within, window_of};
use super::super::{check, finish, give_up, give_up_saying, snapshot};
use crate::leitstand::factory;
use crate::util::main_soon;

const SCENARIO: &str = "leitstand-trial";
const RED: &str = "leitstand-trial-red";
const SERVICES: &str = "leitstand-trial-services";
const SERVED: &str = "[[gates.command]]\nname = \"database\"\nrun = \"sh check.sh\"\n\n[[gates.service]]\n\
                      name = \"postgres\"\nimage = \"postgres:17.12-alpine\"\nport = 5432\nvariable = \"DB_PORT\"\n";
const FAILS: &str = "echo the suite is broken; exit 3";
/// A trial makes a worktree, runs the command under the sandbox and removes the worktree again.
pub(super) const TRIAL: Duration = Duration::from_secs(90);
const SHORT: Duration = Duration::from_secs(20);

pub(crate) fn run() {
    ide_leitstand::probe::use_agents(
        crate::context::app().leitstand(),
        Some(std::collections::BTreeMap::from([(
            ide_factory::routing::Agent::Claude,
            ide_factory::routing::AgentStatus::ready(&ide_factory::routing::Agent::Claude),
        )])),
    );
    project(RED, &[], |root| typed(root, FAILS, red));
}

/// The scenario that runs, since `leitstand-server` takes the same steps.
fn scenario() -> String {
    std::env::var("IDE_SELFTEST").unwrap_or_else(|_| SCENARIO.into())
}

/// Makes the folder `name` with a README and `more`, commits it, opens it trusted and opens a draft in it, then `then`.
pub(super) fn project(name: &'static str, more: &[(&str, &str)], then: fn(PathBuf)) {
    let files = [&[("README.md", "# Trial\n")], more].concat();
    let root = match helpers::make_project(name, &files) {
        Ok(root) => root,
        Err(error) => return give_up_saying(&scenario(), "the scenario's folder is made", error.to_string()),
    };
    std::thread::spawn(move || {
        let made = super::order::commit(&root);
        main_soon(move || match made {
            Ok(()) => opened(helpers::open_trusted(&root), then),
            Err(error) => give_up_saying(&scenario(), "the test repository has its first commit", error),
        });
    });
}

pub(super) fn seen(root: &std::path::Path) -> Option<DraftSeen> {
    let controller = window_of(root)?;
    ide_ui_factory::probe::draft(controller.handle(), controller.context().factory_ui())
}

pub(super) fn press(root: &std::path::Path, control: DraftControl) -> bool {
    window_of(root).is_some_and(|c| ide_ui_factory::probe::press_draft(c.handle(), c.context().factory_ui(), control))
}

fn opened(root: PathBuf, then: fn(PathBuf)) {
    let probe = root.clone();
    wait_within(
        TRIAL,
        move || {
            // A server may know the folder before its window has the panel, without which no draft opens.
            let panel =
                window_of(&probe).and_then(|c| ide_ui_factory::probe::panel(c.handle(), c.context().factory_ui()));
            panel.is_some() && factory(&crate::context::app(), &probe).loaded()
        },
        move |shown| {
            let Some(controller) = window_of(&root).filter(|_| shown) else {
                return give_up(&scenario(), "the folder's window opens with its Leitstand");
            };
            ide_ui_factory::new_order(controller.handle(), controller.context().factory_ui());
            let probe = root.clone();
            wait_within(
                SHORT,
                move || seen(&probe).is_some_and(|s| s.setup.is_some()),
                move |setup| {
                    let shown = seen(&root);
                    check(
                        "the first draft of a project without confirmed check commands starts with the setup and \
                         keeps \"Starten\" off",
                        setup
                            && shown.as_ref().is_some_and(|s| {
                                !s.start && s.messages.iter().any(|m| m == t("Erst die Einrichtung abschließen."))
                            }),
                        format!("{shown:?}"),
                    );
                    then(root);
                },
            );
        },
    );
}

/// Types the title, a criterion and `command`, then runs the trial and waits for its end before `then`.
pub(super) fn typed(root: PathBuf, command: &'static str, then: fn(PathBuf)) {
    let typing = DraftTyped {
        title: "Notes".into(),
        description: "Write the notes.".into(),
        criteria: vec!["notes.txt holds notes".into()],
        setup_command: Some(command.into()),
        ..DraftTyped::default()
    };
    let filled = window_of(&root)
        .is_some_and(|c| ide_ui_factory::probe::type_into_draft(c.handle(), c.context().factory_ui(), &typing));
    // Where a server runs the setup, it takes the command a moment later.
    let probe = root.clone();
    wait_within(
        SHORT,
        move || filled && press(&probe, DraftControl::Trial),
        move |pressed| {
            if !pressed {
                let detail = format!("typed {filled}, {:?}", seen(&root));
                return give_up_saying(&scenario(), "the setup takes a command and starts its trial", detail);
            }
            trial_ends(root, then);
        },
    );
}

fn trial_ends(root: PathBuf, then: fn(PathBuf)) {
    let trial = |root: &std::path::Path| seen(root).and_then(|s| s.setup).filter(|s| s.can_try).map(|s| s.trial);
    let (probe, before) = (root.clone(), trial(&root));
    wait_within(
        TRIAL,
        move || trial(&probe).is_some_and(|now| now != t("Probelauf läuft …") && Some(now) != before),
        move |ended| {
            if !ended {
                return give_up(&scenario(), "the trial run ends");
            }
            then(root);
        },
    );
}

/// The red trial names why, keeps confirming off and leaves no workflow file.
fn red(root: PathBuf) {
    let shown = seen(&root);
    let setup = shown.as_ref().and_then(|s| s.setup.as_ref());
    check(
        "a check command that fails on the base branch names its exit, cannot be confirmed and writes no workflow file",
        setup.is_some_and(|s| !s.can_confirm && s.trial.contains('3'))
            && shown.as_ref().is_some_and(|s| !s.start)
            && !root.join(WORKFLOW_FILE).exists(),
        format!("{shown:?}"),
    );
    project(SERVICES, &[(WORKFLOW_FILE, SERVED)], services);
}

/// The setup names the image a check command gets as its test service, also when the draft opened before the workflow
/// file was read.
fn services(root: PathBuf) {
    let line = splat_i18n::tf("Testdienste: {}", &["postgres:17.12-alpine"]);
    let probe = root.clone();
    wait_within(
        SHORT,
        move || {
            (seen(&probe).and_then(|s| s.setup)).is_some_and(|s| s.services == line && s.commands == ["sh check.sh"])
        },
        move |named| {
            check(
                "the setup shows the workflow file's check command and names the images of its test services",
                named,
                format!("{:?}", seen(&root)),
            );
            if let Some(window) = window_of(&root).and_then(|c| c.window()) {
                snapshot(&window, "leitstand-trial-services");
            }
            finish(SCENARIO);
        },
    );
}
