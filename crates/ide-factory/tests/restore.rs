//! Restarts (E167, C66): orders come back from their logs paused, an operation begun without its end is verified
//! before anything repeats, a failed log write starts no side effect, and a log cut at any byte restores to the
//! state of its complete lines (E96: fixed seed and case count, like the other crates' properties).

mod support;

use ide_factory::effect::SessionEffect;
use ide_factory::event::{Event, OpResult, Phase};
use ide_factory::ids::{CommitHash, TreeHash};
use ide_factory::log::{read, repair};
use ide_factory::{Condition, Factory, InputKind, PauseReason, Stage, Stamp, Station};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use support::{App, WORKFLOW, rules};

fn restart(app: &App) -> App {
    app.restart_with(rules(WORKFLOW))
}

#[test]
fn quitting_pauses_running_orders_and_a_restart_brings_them_back_paused() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.hold.insert("send_prompt");
    let id = app.order("o1");
    app.settle();
    app.send(InputKind::Quit);
    assert_eq!(app.condition(&id), Condition::Paused(PauseReason::AppEnded));
    let mut next = restart(&app);
    assert_eq!(next.condition(&id), Condition::Paused(PauseReason::AppEnded));
    assert!(next.get(&id).crew().turn().is_none());
    assert_eq!(next.asked("send_prompt"), 0, "nothing is sent after a restart (E64)");
    next.send(InputKind::Resume(None));
    next.settle();
    assert_eq!(next.station(&id), Station::Acceptance);
    let resumed = next
        .effects
        .iter()
        .any(|e| matches!(e, ide_factory::Effect::Session(SessionEffect::StartSession { resume: Some(token), .. }) if token.as_str() == "resume-1"));
    assert!(resumed, "the builder's session is resumed, not started anew");
}

#[test]
fn a_crash_without_quitting_also_comes_back_paused() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.hold.insert("run_gate");
    let id = app.order("o1");
    app.settle();
    let next = restart(&app);
    assert_eq!(next.condition(&id), Condition::Paused(PauseReason::AppEnded));
    let last = read(&next.logs[&id]).entries.last().cloned().unwrap();
    assert!(matches!(last.event, Event::Condition { .. }), "the pause is logged");
}

#[test]
fn orders_resume_by_themselves_only_when_the_setting_says_so() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.hold.insert("send_prompt");
    let id = app.order("o1");
    app.settle();
    let mut defaults = ide_factory::workflow::UserDefaults::default();
    defaults.set_resume_after_restart(true);
    let mut next = app.restart_with(support::rules_with(&defaults, WORKFLOW));
    assert_eq!(next.condition(&id), Condition::Running);
    next.settle();
    assert_eq!(next.station(&id), Station::Acceptance);
}

/// An app whose order's commit after the first turn is begun but not answered.
fn committing() -> (App, ide_factory::OrderId) {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.hold.insert("commit");
    let id = app.order("o1");
    app.settle();
    assert!(matches!(app.get(&id).phase(), Phase::Committing { .. }));
    (app, id)
}

#[test]
fn a_commit_that_happened_before_its_end_was_logged_is_not_made_again() {
    let (app, id) = committing();
    let mut next = restart(&app);
    assert_eq!(next.asked("verify"), 1);
    next.verified.push_back(Some(OpResult::Committed {
        commit: CommitHash::new("c1"),
        tree: TreeHash::new("t1"),
        base: Some(CommitHash::new("tip")),
    }));
    next.settle();
    assert_eq!(next.get(&id).phase(), Phase::Refs);
    assert_eq!(
        next.get(&id).work().head(),
        Some((&CommitHash::new("c1"), &TreeHash::new("t1")))
    );
    assert_eq!(
        next.get(&id).base().commit,
        Some(CommitHash::new("tip")),
        "the commit the worktree was made at becomes the base"
    );
    next.send(InputKind::Resume(Some(id.clone())));
    next.settle();
    assert_eq!(next.asked("commit"), 0);
    assert_eq!(next.station(&id), Station::Acceptance);
}

#[test]
fn a_commit_that_did_not_happen_is_scanned_and_made_again() {
    let (app, id) = committing();
    let mut next = restart(&app);
    next.verified.push_back(None);
    next.settle();
    assert_eq!(next.get(&id).phase(), Phase::TurnScan);
    next.send(InputKind::Resume(Some(id.clone())));
    next.settle();
    assert_eq!(next.asked("commit"), 1);
    assert_eq!(next.station(&id), Station::Acceptance);
}

#[test]
fn a_failed_log_write_starts_no_side_effect_and_pauses() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.hold.insert("scan_secrets");
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.get(&id).phase(), Phase::TurnScan);
    let scan = app.take("scan_secrets").unwrap();
    let reply = app.reply(&scan).unwrap();
    app.unwritable.insert(id.clone());
    app.send(reply);
    assert_eq!(
        app.asked("commit"),
        0,
        "the commit whose beginning is not logged is not made"
    );
    assert_eq!(app.condition(&id), Condition::Paused(PauseReason::LogUnwritable));
    assert_eq!(app.get(&id).work().open_operations(), 0);
    assert_eq!(app.get(&id).phase(), Phase::TurnScan);
    app.unwritable.clear();
    app.hold.clear();
    app.send(InputKind::Resume(Some(id.clone())));
    app.settle();
    assert_eq!(app.asked("commit"), 1, "the commit is made once");
    assert_eq!(app.station(&id), Station::Acceptance);
    app.assert_replays();
}

#[test]
fn a_log_with_a_gap_restores_up_to_the_gap() {
    let text = full_log();
    let lines: Vec<&str> = text.lines().collect();
    let gap: String = lines
        .iter()
        .enumerate()
        .filter(|(n, _)| *n != 10)
        .map(|(_, line)| format!("{line}\n"))
        .collect();
    let before: String = lines[..10].iter().map(|line| format!("{line}\n")).collect();
    let at = Stamp::new(1, 1);
    let restored = Factory::restore(Stage::One, rules(WORKFLOW), &[gap], at);
    let oracle = Factory::restore(Stage::One, rules(WORKFLOW), &[before], at);
    let id = ide_factory::OrderId("o1".into());
    assert_eq!(restored.problems.len(), 1);
    assert_eq!(restored.problems[0].stopped_at, Some(11));
    assert_eq!(restored.factory.order(&id), oracle.factory.order(&id));
}

#[test]
fn a_take_over_interrupted_before_its_end_was_logged_is_checked() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    let id = app.order("o1");
    app.settle();
    app.hold.insert("take_over");
    app.accept(&id);
    app.settle();
    let mut next = restart(&app);
    next.verified.push_back(Some(OpResult::TakenOver {
        commit: CommitHash::new("m"),
    }));
    next.settle();
    assert!(next.get(&id).work().taken_over());
    next.send(InputKind::Resume(Some(id.clone())));
    next.settle();
    assert_eq!(next.station(&id), Station::Done);
    assert_eq!(next.asked("take_over"), 0);
}

/// An app whose order's reversal of a rejected hunk is begun but not answered.
fn rejecting() -> (App, ide_factory::OrderId) {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    let id = app.order("o1");
    app.settle();
    app.hold.insert("reject_hunks");
    let fingerprint = app.fingerprint(&id);
    app.send(InputKind::Accept {
        order: id.clone(),
        fingerprint,
        rejected: vec![ide_factory::HunkId("src/lib.rs#2".into())],
    });
    app.settle();
    assert_eq!(app.get(&id).phase(), Phase::Rejecting);
    assert_eq!(app.get(&id).work().open_operations(), 1);
    (app, id)
}

#[test]
fn hunks_reversed_before_their_end_was_logged_are_not_reversed_again() {
    let (app, id) = rejecting();
    let mut next = restart(&app);
    assert_eq!(next.asked("verify"), 1);
    next.verified.push_back(Some(OpResult::Reversed));
    next.verified.push_back(Some(OpResult::Reversed));
    next.settle();
    assert_eq!(
        next.get(&id).work().open_operations(),
        1,
        "a paused order commits nothing yet"
    );
    next.send(InputKind::Resume(Some(id.clone())));
    next.settle();
    assert_eq!(next.asked("reject_hunks"), 0);
    assert_eq!(next.asked("commit"), 1, "the reversal is committed");
    assert_eq!(next.station(&id), Station::Done);
    next.assert_replays();
}

#[test]
fn hunks_not_reversed_before_a_crash_are_reversed_once() {
    let (app, id) = rejecting();
    let mut next = restart(&app);
    next.verified.push_back(None);
    next.settle();
    assert_eq!(next.get(&id).phase(), Phase::Rejecting);
    next.send(InputKind::Resume(Some(id.clone())));
    next.settle();
    assert_eq!(next.asked("reject_hunks"), 1);
    assert_eq!(next.station(&id), Station::Done);
    next.assert_replays();
}

#[test]
fn an_order_sent_back_while_its_hunks_were_being_reversed_reverses_none_at_the_build() {
    let (mut app, id) = rejecting();
    app.hold.insert("send_prompt");
    app.send(InputKind::BackToBuilder(id.clone(), "Do it differently.".into()));
    app.settle();
    let mut next = restart(&app);
    next.verified.push_back(None);
    next.settle();
    assert_eq!(
        (next.station(&id), next.get(&id).phase()),
        (Station::Build, Phase::Idle)
    );
    next.send(InputKind::Resume(Some(id.clone())));
    next.settle();
    assert_eq!(next.asked("reject_hunks"), 0);
    next.assert_replays();
}

/// The log `text` as if a newer build wrote its last line.
fn continued_by_a_newer_build(text: &str) -> String {
    let start = text.trim_end().rfind('\n').map_or(0, |n| n + 1);
    format!("{}{}", &text[..start], text[start..].replacen("\"v\":1", "\"v\":2", 1))
}

#[test]
fn an_order_a_newer_build_went_on_with_is_only_shown() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.hold.insert("commit");
    let id = app.order("o1");
    app.settle();
    let text = continued_by_a_newer_build(&app.logs[&id]);
    let at = Stamp::new(1, app.wall + 1);
    let mut defaults = ide_factory::workflow::UserDefaults::default();
    defaults.set_resume_after_restart(true);
    let restored = Factory::restore(Stage::One, support::rules_with(&defaults, WORKFLOW), &[text], at);
    assert!(restored.problems[0].newer && !restored.problems[0].cut);
    assert!(restored.step.log.is_empty() && restored.step.effects.is_empty());
    let mut next = App::with(restored.factory);
    let before = next.get(&id).clone();
    assert!(before.newer() && before.station() == Station::Build);
    for command in [
        InputKind::Resume(Some(id.clone())),
        InputKind::Continue(id.clone()),
        InputKind::Abort(id.clone()),
        InputKind::Delete(id.clone()),
    ] {
        let step = next.send(command);
        assert_eq!(step.refusals.len(), 1);
        assert!(step.log.is_empty() && step.effects.is_empty());
    }
    for input in [
        InputKind::Resume(None),
        InputKind::Windows(false),
        InputKind::Windows(true),
        InputKind::Quit,
        InputKind::Tick,
    ] {
        let step = next.send(input);
        assert!(step.log.is_empty() && step.effects.is_empty());
    }
    assert_eq!(*next.get(&id), before);
}

#[test]
fn an_order_only_a_newer_build_wrote_is_named() {
    let text = full_log().replace("\"v\":1", "\"v\":2");
    let restored = Factory::restore(Stage::One, rules(WORKFLOW), &[text], Stamp::new(1, 1));
    let id = ide_factory::OrderId("o1".into());
    assert_eq!(restored.problems[0].order, Some(id.clone()));
    assert!(restored.problems[0].newer);
    assert!(restored.factory.order(&id).is_some_and(ide_factory::Order::newer));
}

/// A log as builds before the phase belonged to its station wrote it, with a failure in the app's own words.
const OLD_LOG: &str = r#"{"v":1,"order":"o1","seq":0,"at":{"mono":1,"wall":1001},"event":{"event":"created","title":"Export","goal":"CSV","criteria":[],"options":{"risk":RISK,"scope":[],"budget":null,"casting":{},"skip_spec_approval":false},"base":{"branch":"main","commit":"base0"},"stage":"one"}}
{"v":1,"order":"o1","seq":1,"at":{"mono":2,"wall":1002},"event":{"event":"phase","phase":{"phase":"slot"}}}
{"v":1,"order":"o1","seq":2,"at":{"mono":3,"wall":1003},"event":{"event":"entered","station":"build"}}
{"v":1,"order":"o1","seq":3,"at":{"mono":3,"wall":1003},"event":{"event":"phase","phase":{"phase":"idle"}}}
{"v":1,"order":"o1","seq":4,"at":{"mono":3,"wall":1003},"event":{"event":"begun","op":"o1-1","action":{"action":"prepare_worktree","branch":"order/o1","base":"base0","location":LOCATION},"pre":{"pre":"commit","commit":"base0"},"target":{"target":"worktree_ready","branch":"order/o1"}}}
{"v":1,"order":"o1","seq":5,"at":{"mono":3,"wall":1003},"event":{"event":"phase","phase":{"phase":"preparing","op":"o1-1"}}}
{"v":1,"order":"o1","seq":6,"at":{"mono":4,"wall":1004},"event":{"event":"finished","op":"o1-1","result":{"result":"failed","detail":"Git ist fehlgeschlagen."}}}
{"v":1,"order":"o1","seq":7,"at":{"mono":4,"wall":1004},"event":{"event":"phase","phase":{"phase":"idle"}}}
{"v":1,"order":"o1","seq":8,"at":{"mono":4,"wall":1004},"event":{"event":"condition","condition":{"condition":"failed","why":{"reason":"effect","effect":"prepare worktree","detail":"Git ist fehlgeschlagen."}}}}
"#;

#[test]
fn a_log_from_before_the_typed_phases_and_faults_replays_to_the_same_state() {
    let risk = serde_json::to_string(&ide_factory::options::RiskChoice::default()).unwrap();
    let location = serde_json::to_string(&ide_factory::workflow::WorktreeLocation::default()).unwrap();
    let text = OLD_LOG.replace("RISK", &risk).replace("LOCATION", &location);
    let log = read(&text);
    assert_eq!((log.entries.len(), log.stopped_at), (9, None));
    let replayed = |n: usize| ide_factory::Order::replay(&log.entries[..n]).unwrap();
    let id = ide_factory::OperationId("o1-1".into());
    assert_eq!(
        (replayed(2).station(), replayed(2).phase()),
        (Station::Intake, Phase::Slot)
    );
    assert_eq!(
        (replayed(3).station(), replayed(3).phase()),
        (Station::Build, Phase::Idle)
    );
    assert_eq!(replayed(6).phase(), Phase::Preparing { op: id });
    let failed = ide_factory::FailReason::Effect {
        effect: "prepare worktree".into(),
        fault: ide_factory::fault::Fault::said("Git ist fehlgeschlagen."),
    };
    assert_eq!(
        (replayed(9).phase(), replayed(9).condition()),
        (Phase::Idle, &Condition::Failed(failed))
    );
}

/// The log of one order taken through every station.
fn full_log() -> String {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.gates.push_back(ide_factory::gates::CommandOutcome {
        exit: Some(2),
        excerpt: "error".into(),
        ..ide_factory::gates::CommandOutcome::default()
    });
    let id = app.order("o1");
    app.settle();
    app.accept(&id);
    app.settle();
    assert_eq!(app.station(&id), Station::Done);
    app.logs[&id].clone()
}

fn config() -> Config {
    Config {
        cases: 256,
        rng_seed: RngSeed::Fixed(0x00fa_c702),
        ..Config::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn a_log_cut_at_any_byte_restores_to_its_complete_lines(fraction in 0.0f64..=1.0) {
        let text = full_log();
        prop_assert!(text.is_ascii());
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "a position within the text")]
        let cut = ((text.len() as f64) * fraction) as usize;
        let cut = cut.min(text.len());
        let prefix = &text[..cut];
        let lines_end = prefix.rfind('\n').map_or(0, |n| n + 1);
        let rest_is_an_entry = read(&prefix[lines_end..]).entries.len() == 1;
        let whole = if rest_is_an_entry { prefix } else { &text[..lines_end] };
        let at = Stamp::new(1, 1);
        let restored = Factory::restore(Stage::One, rules(WORKFLOW), &[prefix.to_string()], at);
        let oracle = Factory::restore(Stage::One, rules(WORKFLOW), &[whole.to_string()], at);
        let id = ide_factory::OrderId("o1".into());
        prop_assert_eq!(restored.factory.order(&id), oracle.factory.order(&id));
        let cut_tail = prefix.len() > whole.len();
        prop_assert_eq!(restored.problems.iter().any(|p| p.cut), cut_tail);
        if let Some(order) = restored.factory.order(&id) {
            prop_assert!(*order.condition() != Condition::Running || order.station() == Station::Done);
            prop_assert!(order.crew().turn().is_none());
        }
        let kept = repair(prefix).map_or_else(|| prefix.to_string(), |r| r.kept);
        prop_assert!(kept.is_empty() || kept.ends_with('\n'), "an append after it starts a line of its own");
        let repaired = Factory::restore(Stage::One, rules(WORKFLOW), &[kept], at);
        prop_assert_eq!(repaired.factory.order(&id), oracle.factory.order(&id));
        prop_assert!(repaired.problems.iter().all(|p| !p.cut && p.stopped_at.is_none()));
    }
}

#[test]
fn after_another_sleep_the_restored_order_really_moves() {
    let mut app = App::new(Stage::One, rules(WORKFLOW));
    app.hold.insert("send_prompt");
    let id = app.order("o1");
    app.settle();
    app.send(InputKind::Sleep);
    assert_eq!(app.condition(&id), Condition::Paused(PauseReason::Sleep));
    let mut next = restart(&app);
    assert_eq!(next.condition(&id), Condition::Paused(PauseReason::AppEnded));
    next.send(InputKind::Sleep);
    next.send(InputKind::Wake);
    next.send(InputKind::Resume(None));
    next.settle();
    assert_eq!(next.station(&id), Station::Acceptance);
}
