//! The `leitstand-live-claude` and `leitstand-live-codex` scenarios (E492, E493): a real order with the installed CLIs.
//! The builder has to write a word only the project's Postgres test service knows, which its own sandbox cannot reach,
//! so it finds the word out only by asking for the check during its turn. The reviewer is the other vendor's CLI. They
//! need Docker, both sign-ins and the network, so they run only when named.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_factory::options::{Flow, NewOrder};
use ide_factory::routing::{Agent, AgentStatus};
use ide_factory::{Condition, OrderId, Station, WaitReason};

use super::super::helpers::{wait_within, window_of};
use super::super::{check, finish, give_up, give_up_saying, snapshot};
use crate::leitstand::Command;

const ANSWER: &str = "answer.txt";
/// Several turns of two agents, and the first pull of the image.
const ORDER: Duration = Duration::from_secs(840);
const CHECK: &str = r#"want=$(psql "postgres://postgres:test@127.0.0.1:$DB_PORT/postgres" -Atqc 'select md5(version())') || exit 4
[ "$(cat answer.txt 2>/dev/null)" = "$want" ] && exit 0
echo "answer.txt must hold exactly this word from the database: $want"
exit 3
"#;

pub(crate) fn claude() {
    run("leitstand-live-claude", ("claude", "haiku"), ("codex", "gpt-6-luna"));
}

pub(crate) fn codex() {
    run("leitstand-live-codex", ("codex", "gpt-6-luna"), ("claude", "haiku"));
}

fn workflow(builder: (&str, &str), reviewer: (&str, &str)) -> String {
    let role = |name: &str, (agent, model): (&str, &str)| {
        format!("[[roles.{name}]]\nagent = \"{agent}\"\nmodel = \"{model}\"\neffort = \"low\"\n\n")
    };
    format!(
        "{}{}[[gates.command]]\nname = \"database\"\nrun = \"sh check.sh\"\n\n[[gates.service]]\nname = \"postgres\"\n\
         image = \"postgres:17.12-alpine\"\nport = 5432\nvariable = \"DB_PORT\"\n\
         env = {{ POSTGRES_PASSWORD = \"test\" }}\nready = \"pg_isready -h 127.0.0.1\"\n",
        role("builder", builder),
        role("reviewer", reviewer)
    )
}

fn run(scenario: &'static str, builder: (&str, &str), reviewer: (&str, &str)) {
    let ready = [Agent::Claude, Agent::Codex].map(|agent| {
        let status = AgentStatus::ready(&agent);
        (agent, status)
    });
    ide_leitstand::probe::use_agents(crate::context::app().leitstand(), Some(BTreeMap::from(ready)));
    let workflow = workflow(builder, reviewer);
    let files = [
        ("README.md", "# Live\n"),
        ("check.sh", CHECK),
        (".dango/factory.toml", workflow.as_str()),
    ];
    super::folder::ready(scenario, scenario, &files, move |root| start(scenario, root));
}

fn start(scenario: &'static str, root: PathBuf) {
    let cx = crate::context::app();
    let order = NewOrder {
        title: "Word from the database".into(),
        goal: "Write answer.txt with the word the project's check `database` wants. The word comes from the test \
               database, and the check names it while the file is missing or wrong. Change no other file."
            .into(),
        criteria: "- the check `database` passes\n- only answer.txt is added\n".into(),
        flow: Flow::Direct,
        ..NewOrder::default()
    };
    let Some(id) = cx.leitstand().command(&*cx, &root, Command::New(order)) else {
        return give_up(scenario, "the order comes in");
    };
    let probe = (root.clone(), id.clone());
    wait_within(
        ORDER,
        move || settled(&probe.0, &probe.1),
        move |_| judge(scenario, &root, &id),
    );
}

/// Whether the order waits for the user or ended.
fn settled(root: &Path, id: &OrderId) -> bool {
    crate::context::app()
        .leitstand()
        .with_order(root, id, |o| *o.condition() != Condition::Running)
        .unwrap_or(false)
}

fn judge(scenario: &'static str, root: &Path, id: &OrderId) {
    let cx = crate::context::app();
    let answers = ide_leitstand::probe::desk_answers(cx.leitstand(), root, id);
    let seen = cx.leitstand().with_order(root, id, |o| {
        let stations: Vec<Station> = o.visits().iter().map(|v| v.station).collect();
        let gates: Vec<(String, bool, bool)> = (o.review().gates().iter())
            .map(|g| (g.name.clone(), g.failure.is_none(), g.skipped))
            .collect();
        (o.condition().clone(), stations, gates)
    });
    let Some((condition, stations, gates)) = seen else {
        return give_up_saying(scenario, "the order is there at its end", format!("{answers:?}"));
    };
    check(
        "the builder asked for the check during its turn and got the database's word from it",
        answers.iter().any(|text| text.contains("word from the database")),
        format!("{answers:?}"),
    );
    check(
        "the order reaches acceptance with one build",
        condition == Condition::Waiting(WaitReason::Acceptance)
            && stations.iter().filter(|s| **s == Station::Build).count() == 1,
        format!("{condition:?}, {stations:?}"),
    );
    check(
        "the check and the reviewer of the other vendor passed, neither skipped",
        ["database", "reviewer"].iter().all(|name| {
            gates
                .iter()
                .any(|(n, passed, skipped)| n == name && *passed && !skipped)
        }),
        format!("{gates:?}"),
    );
    let written = (cx.leitstand().worktree(root, id)).and_then(|tree| std::fs::read_to_string(tree.join(ANSWER)).ok());
    check(
        "the word is in the order's worktree",
        written.as_deref().is_some_and(|word| word.trim().len() == 32),
        format!("{written:?}"),
    );
    if let Some(controller) = window_of(root) {
        ide_ui_factory::open_order(controller.handle(), controller.context().factory_ui(), id);
        if let Some(window) = controller.window() {
            snapshot(&window, scenario);
        }
    }
    finish(scenario);
}
