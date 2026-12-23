//! The `leitstand-split` scenario (E221, E222): the scripted planner first asks a question, which the order's tab
//! answers, then proposes three sub-orders, the second and third building on the first. At the specification's approval
//! (G1) the tab renames the third and comments the second, then approves. The two dependent sub-orders wait while the
//! first runs; each is accepted as it waits, and the parent is done once all three are taken over.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_factory::event::Phase;
use ide_factory::options::NewOrder;
use ide_factory::routing::{Agent, AgentStatus};
use ide_factory::{Condition, OrderId, Role, Station, WaitReason};
use ide_session::{End, Script, ScriptTurn, Step};
use ide_ui_factory::model::detail::PartChoice;
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua};

use super::super::helpers::{wait_within, window_of};
use super::super::{check, finish, give_up, give_up_saying, snapshot};
use crate::util::constant;
use ide_leitstand::Command;

const PROJECT: &str = "leitstand-split-project";
const WORKFLOW: &str = "[[gates.command]]\nname = \"check\"\nrun = \"true\"\n";
const QUESTION: &str = "Which folder do the notes go to?";
const ANSWER: &str = "One folder per part.";
/// The parts: title, allowed paths and the file its builder writes.
const PARTS: [(&str, &str, &str); 3] = [
    ("Basis", "a/**", "a/base.txt"),
    ("Aufbau", "b/**", "b/build.txt"),
    ("Abschluss", "c/**", "c/end.txt"),
];
const RENAMED: &str = "Abschluss neu";
const COMMENT: &str = "Keep it to one line.";
/// How long a run of stations may take: planner, builders, gates and reviewers of three sub-orders, under load.
const STATIONS: Duration = Duration::from_secs(300);
const SHORT: Duration = Duration::from_secs(30);

/// A turn that says `text` and succeeds.
fn saying(text: &str) -> ScriptTurn {
    ScriptTurn::new(vec![Step::Say(text.into())], End::Succeed)
}

fn condition(root: &Path, id: &OrderId) -> Option<Condition> {
    crate::window::app()
        .leitstand()
        .with_order(root, id, |o| o.condition().clone())
}

pub(crate) fn run() {
    let cx = crate::window::app();
    ide_leitstand::probe::use_scripts(cx.leitstand(), scripts());
    let ready = [Agent::Claude, Agent::Codex].map(|a| (a.clone(), AgentStatus::ready(&a)));
    ide_leitstand::probe::use_agents(cx.leitstand(), Some(BTreeMap::from(ready)));
    let files = [("README.md", "# Split\n"), (".dango/factory.toml", WORKFLOW)];
    super::folder::ready(scenario(), PROJECT, &files, start);
}

/// The scenario the run is: `leitstand-split` in the Mac's language, `leitstand-split-rtl` in Arabic, right to left.
fn scenario() -> &'static str {
    if std::env::var("IDE_SELFTEST").is_ok_and(|s| s == "leitstand-split-rtl") {
        "leitstand-split-rtl"
    } else {
        "leitstand-split"
    }
}

/// The planner's question and split, a builder per part and the reviewer's verdict.
fn scripts() -> BTreeMap<(String, Role), Script> {
    let questions = serde_json::json!({ "questions": [QUESTION] }).to_string();
    let parts: Vec<serde_json::Value> = PARTS
        .iter()
        .enumerate()
        .map(|(index, (title, paths, file))| {
            let after: Vec<usize> = if index == 0 { Vec::new() } else { vec![1] };
            serde_json::json!({
                "title": title,
                "goal": format!("Write {file}."),
                "criteria": [format!("{file} says hello")],
                "paths": [paths],
                "after": after,
                "risk": "low",
            })
        })
        .collect();
    let split = serde_json::json!({ "split": parts }).to_string();
    let verdict = r#"{"criteria":[{"id":"K1","verdict":"met","reason":"the file says hello"}],"findings":[]}"#;
    let mut scripts = BTreeMap::from([
        (
            (String::new(), Role::Planner),
            Script::new(vec![saying(&questions), saying(&split)]),
        ),
        (
            (String::new(), Role::Reviewer),
            Script::new(vec![saying(verdict), saying(verdict)]),
        ),
    ]);
    for (title, (_, _, file)) in [PARTS[0].0, PARTS[1].0, RENAMED].into_iter().zip(PARTS) {
        let turn = ScriptTurn::new(
            vec![
                Step::Say("I confirm the criteria.".into()),
                Step::Write {
                    path: file.into(),
                    contents: "hello\n".into(),
                },
                Step::Say("Done.".into()),
            ],
            End::Succeed,
        );
        scripts.insert((title.to_string(), Role::Builder), Script::new(vec![turn]));
    }
    scripts
}

/// What `order` stands at, for a check's details.
fn state(root: &Path, id: &OrderId) -> String {
    crate::window::app()
        .leitstand()
        .with_order(root, id, |o| {
            format!("{id}: {:?} {:?} {:?}", o.station(), o.condition(), o.phase())
        })
        .unwrap_or_else(|| format!("{id}: gone"))
}

fn plan(root: &Path, id: &OrderId) -> Option<ide_ui_factory::probe::PlanSeen> {
    let controller = window_of(root)?;
    ide_ui_factory::probe::plan(controller.handle(), controller.context().factory_ui(), id)
}

fn start(root: PathBuf) {
    let cx = crate::window::app();
    let order = NewOrder {
        title: "Notizen in drei Teilen".into(),
        goal: "Write a note into each of three folders.".into(),
        criteria: "- each folder has its note\n".into(),
        ..NewOrder::default()
    };
    let Some(id) = cx.leitstand().command(&*cx, &root, Command::New(order)) else {
        return give_up(scenario(), "the order comes in");
    };
    let probe = (root.clone(), id.clone());
    wait_within(
        STATIONS,
        move || {
            matches!(
                condition(&probe.0, &probe.1),
                Some(Condition::Waiting(WaitReason::Clarification { .. }))
            )
        },
        move |asked| {
            let Some(controller) = window_of(&root).filter(|_| asked) else {
                return give_up_saying(scenario(), "the planner asks first", state(&root, &id));
            };
            if !ide_ui_factory::open_order(controller.handle(), controller.context().factory_ui(), &id) {
                return give_up(scenario(), "the order's tab opens");
            }
            answer(root, id);
        },
    );
}

/// Answers the planner's question in the tab, then waits for the proposed split.
fn answer(root: PathBuf, id: OrderId) {
    let shown = plan(&root, &id);
    check(
        "the planner's question shows in the order's tab with a field for the answer",
        shown.as_ref().is_some_and(|p| p.questions == [QUESTION]),
        format!("{shown:?}"),
    );
    let answered = window_of(&root).is_some_and(|c| {
        ide_ui_factory::probe::answer_questions(c.handle(), c.context().factory_ui(), &id, &[ANSWER.to_string()])
    });
    if !answered {
        return give_up(scenario(), "the tab takes the answer");
    }
    let probe = (root.clone(), id.clone());
    wait_within(
        STATIONS,
        move || condition(&probe.0, &probe.1) == Some(Condition::Waiting(WaitReason::SplitApproval)),
        move |proposed| {
            let prompts = ide_leitstand::probe::prompts_of(crate::window::app().leitstand(), &id);
            check(
                "the answer reaches the planner, which then proposes a split for G1",
                proposed && prompts.iter().any(|p| p.contains(ANSWER)),
                state(&root, &id),
            );
            approve(root, id);
        },
    );
}

/// Renames the third part and comments the second at the specification's approval (G1), then approves the split.
fn approve(root: PathBuf, id: OrderId) {
    let shown = plan(&root, &id).map(|p| p.parts).unwrap_or_default();
    let titles: Vec<&str> = shown.iter().map(PartChoice::title).collect();
    check(
        "the proposed split shows each sub-order with its title to edit",
        titles == PARTS.map(|p| p.0),
        format!("{shown:?}"),
    );
    let Some(controller) = window_of(&root) else {
        return give_up(scenario(), "the folder's window stays open");
    };
    if let Some(window) = controller.window() {
        snapshot(&window, scenario());
        window.setAppearance(NSAppearance::appearanceNamed(constant!(NSAppearanceNameDarkAqua)).as_deref());
        snapshot(&window, &format!("{}-dark", scenario()));
        window.setAppearance(None);
    }
    let choices: Vec<PartChoice> = shown
        .iter()
        .enumerate()
        .map(|(index, c)| match index {
            1 => PartChoice::new(c.title(), c.merge_into(), c.struck(), COMMENT),
            2 => PartChoice::new(RENAMED, c.merge_into(), c.struck(), c.comment()),
            _ => c.clone(),
        })
        .collect();
    let approved =
        ide_ui_factory::probe::approve_split(controller.handle(), controller.context().factory_ui(), &id, &choices);
    if !approved {
        return give_up(scenario(), "\"Teilaufträge anlegen\" can be pressed");
    }
    let probe = (root.clone(), id.clone());
    wait_within(
        SHORT,
        move || children(&probe.0, &probe.1).len() == PARTS.len(),
        move |made| parts_made(root, id, made),
    );
}

fn children(root: &Path, id: &OrderId) -> Vec<OrderId> {
    crate::window::app()
        .leitstand()
        .with_order(root, id, |o| o.family().children().to_vec())
        .unwrap_or_default()
}

/// The sub-orders exist with the edits; the dependent ones wait for the first.
fn parts_made(root: PathBuf, id: OrderId, made: bool) {
    let kids = children(&root, &id);
    let cx = crate::window::app();
    let titles: Vec<String> = kids
        .iter()
        .filter_map(|c| cx.leitstand().with_order(&root, c, |o| o.title().to_string()))
        .collect();
    let waiting: Vec<bool> = kids
        .iter()
        .skip(1)
        .map(|c| {
            cx.leitstand()
                .with_order(&root, c, |o| o.phase() == Phase::Predecessors && !o.finished())
                .unwrap_or(false)
        })
        .collect();
    let commented = kids
        .get(1)
        .and_then(|c| {
            cx.leitstand()
                .with_order(&root, c, |o| o.options().part().and_then(|p| p.comment.clone()))
        })
        .flatten();
    check(
        "approving makes the three sub-orders with the new title and the comment, and the two that build on the \
         first wait for it",
        made && titles == [PARTS[0].0, PARTS[1].0, RENAMED]
            && waiting == [true, true]
            && commented.as_deref() == Some(COMMENT),
        format!("{titles:?} {waiting:?} {commented:?}"),
    );
    accept_all(root, id);
}

/// Accepts each sub-order as it waits until the parent is done.
fn accept_all(root: PathBuf, id: OrderId) {
    let probe = (root.clone(), id.clone());
    wait_within(
        STATIONS,
        move || {
            accept_waiting(&probe.0, &probe.1);
            crate::window::app()
                .leitstand()
                .with_order(&probe.0, &probe.1, |o| o.station() == Station::Done)
                .unwrap_or(false)
        },
        move |done| {
            let shown = plan(&root, &id);
            let kids: Vec<String> = children(&root, &id).iter().map(|c| state(&root, c)).collect();
            let notes = PARTS.iter().all(|(_, _, file)| root.join(file).is_file());
            check(
                "each sub-order is accepted on its own, and the parent is done once all three are taken over",
                done && notes && shown.as_ref().is_some_and(|p| p.children.len() == PARTS.len()),
                format!("{} / {kids:?} / {shown:?}", state(&root, &id)),
            );
            finish(scenario());
        },
    );
}

fn accept_waiting(root: &Path, parent: &OrderId) {
    let cx = crate::window::app();
    for child in children(root, parent) {
        let fingerprint = cx
            .leitstand()
            .with_order(root, &child, |o| {
                (*o.condition() == Condition::Waiting(WaitReason::Acceptance))
                    .then(|| o.review().evidence().map(|e| e.fingerprint().to_string()))
                    .flatten()
            })
            .flatten();
        if let Some(fingerprint) = fingerprint {
            let command = Command::Accept {
                order: child,
                fingerprint,
                rejected: Vec::new(),
            };
            cx.leitstand().command(&*cx, root, command);
        }
    }
}
