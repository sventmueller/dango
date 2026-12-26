//! A check that could not run is no passed check (E508): the order stops with the reason, spends no review round,
//! records no result and goes on when the user tries again; a paused order asks for the check again once it runs.

mod support;

use ide_factory::budget::DailyAccount;
use ide_factory::effect::Effect;
use ide_factory::effect::{PublishEffect, SessionEffect};
use ide_factory::event::Phase;
use ide_factory::evidence::Deviation;
use ide_factory::fault::Fault;
use ide_factory::gates::{GateStep, SecretScan};
use ide_factory::publish::{Outgoing, PublishFailure, PublishStep};
use ide_factory::relevance::{Change, ChangeKind};
use ide_factory::station::FailReason;
use ide_factory::{Condition, InputKind, PauseReason, Stage, Station, WaitReason, checks};
use support::{App, BROKEN, WORKFLOW, cause, rules};

fn app(stage: Stage) -> App {
    App::new(stage, rules(WORKFLOW))
}

fn stopped_by(check: &str) -> Condition {
    Condition::Failed(FailReason::Effect {
        effect: check.into(),
        fault: Fault::said(BROKEN),
    })
}

/// Lets the effect `tag` fail once in an order of its own, which must stop by `check`, and tries again.
fn stops_and_goes_on(tag: &'static str, check: &str) -> App {
    let mut app = app(Stage::One);
    app.broken.insert(tag);
    let id = app.order_with("o1", |sheet| sheet.scope = vec!["src/**".into()]);
    app.settle();
    assert_eq!(app.condition(&id), stopped_by(check), "{tag}");
    assert_eq!(app.get(&id).phase(), Phase::Idle, "{tag}");
    assert_eq!(app.get(&id).review().rounds(), 0, "{tag} costs no review round");
    assert!(app.get(&id).review().evidence().is_none(), "{tag} seals nothing");
    app.assert_replays();
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(
        app.condition(&id),
        Condition::Waiting(WaitReason::Acceptance),
        "{tag} runs again"
    );
    app.assert_replays();
    app
}

#[test]
fn an_unreadable_diff_does_not_pass_the_path_scope() {
    let mut app = app(Stage::One);
    app.broken.insert("diff_names");
    let outside = || vec![Change::new("Makefile", ChangeKind::Modified)];
    app.diffs.push_back(outside());
    let id = app.order_with("o1", |sheet| sheet.scope = vec!["src/**".into()]);
    app.settle();
    assert_eq!(app.condition(&id), stopped_by(checks::CHANGED_FILES));
    assert!(app.get(&id).review().gates().is_empty(), "no check counts as passed");
    assert!(app.get(&id).review().classification().is_none());
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(
        app.condition(&id),
        Condition::Waiting(WaitReason::LateSpecApproval),
        "the diff read now leaves the scope"
    );
}

#[test]
fn each_check_of_the_review_that_could_not_run_stops_the_order_until_it_is_tried_again() {
    for (tag, check) in [
        ("diff_names", checks::CHANGED_FILES),
        ("run_gate", checks::GATE),
        ("read_manifest", checks::MANIFEST),
    ] {
        let app = stops_and_goes_on(tag, check);
        assert_eq!(app.asked("send_prompt"), 1, "{tag} costs no turn");
    }
}

#[test]
fn the_reviewer_gets_no_empty_diff_when_its_input_could_not_be_read() {
    let mut app = app(Stage::Two);
    app.broken.insert("collect_review_input");
    let id = app.order("o1");
    app.settle();
    app.send(InputKind::Approve(id.clone()));
    app.settle();
    assert_eq!(app.condition(&id), stopped_by(checks::REVIEW_INPUT));
    let prompts = app.asked("send_prompt");
    app.hold.insert("send_prompt");
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.asked("send_prompt"), prompts + 1);
    let Some(Effect::Session(SessionEffect::SendPrompt { text, .. })) = app.take("send_prompt") else {
        panic!("the reviewer is prompted")
    };
    assert!(text.contains("+fn csv() {}"), "{text}");
}

#[test]
fn a_turn_whose_scan_could_not_run_is_not_committed_and_scanned_again_without_another_turn() {
    let mut app = app(Stage::One);
    app.broken.insert("scan_secrets");
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.station(&id), Station::Build);
    assert_eq!(app.condition(&id), stopped_by(checks::SECRETS_SCAN));
    assert_eq!(app.asked("commit"), 0);
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    assert_eq!((app.asked("send_prompt"), app.asked("commit")), (1, 1));
    app.assert_replays();
}

#[test]
fn a_scan_of_the_review_that_could_not_run_is_no_missing_gitleaks() {
    let mut app = app(Stage::One);
    app.hold.insert("diff_names");
    let id = app.order("o1");
    app.settle();
    app.broken.insert("scan_secrets");
    app.hold.clear();
    app.settle();
    assert_eq!(app.station(&id), Station::Review);
    assert_eq!(app.condition(&id), stopped_by(checks::SECRETS_SCAN));
    let secrets = |app: &App| {
        let gates = app.get(&id).review().gates();
        gates.iter().any(|g| g.step == GateStep::Secrets)
    };
    assert!(!secrets(&app), "the scan has no result");
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert!(secrets(&app));
    let evidence = app.get(&id).review().evidence().expect("sealed");
    assert!(!evidence.deviations().contains(&Deviation::SecretsNotChecked));
}

#[test]
fn a_gitleaks_that_is_not_installed_stays_a_noted_deviation() {
    let mut app = app(Stage::One);
    app.scans.extend([SecretScan::NotInstalled, SecretScan::NotInstalled]);
    let id = app.order("o1");
    app.settle();
    let evidence = app.get(&id).review().evidence().expect("sealed");
    assert!(evidence.deviations().contains(&Deviation::SecretsNotChecked));
}

#[test]
fn unknown_refs_are_no_unchanged_refs() {
    let app = stops_and_goes_on("compare_refs", checks::REF_WATCH);
    assert_eq!(
        app.asked("snapshot_refs"),
        app.asked("compare_refs"),
        "each comparison has a snapshot of its own turn"
    );
}

#[test]
fn work_that_no_turn_made_gets_a_snapshot_for_its_ref_watch() {
    let mut app = app(Stage::One);
    let id = app.order("o1");
    app.settle();
    app.send(InputKind::Edited(id.clone()));
    app.settle();
    app.hold.insert("send_prompt");
    app.send(InputKind::BackToBuilder(id.clone(), "Also handle quotes.".into()));
    app.settle();
    app.hold.clear();
    app.send(InputKind::ByHand(id.clone()));
    app.pending.clear();
    let before = app.effects.len();
    app.send(InputKind::BackToLeitstand(id.clone()));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    let since: Vec<String> = app.effects[before..].iter().map(support::kind).collect();
    let at = |name: &str| since.iter().position(|kind| kind == name);
    assert!(at("snapshot_refs").is_some_and(|snapshot| Some(snapshot) < at("compare_refs")));
}

#[test]
fn a_paused_order_keeps_its_pause_and_asks_for_the_check_again() {
    let mut app = app(Stage::One);
    app.hold.insert("diff_names");
    app.broken.insert("diff_names");
    let id = app.order("o1");
    app.settle();
    let diff = app.take("diff_names").expect("the diff is asked for");
    app.send(InputKind::Windows(false));
    let failed = app.reply(&diff).expect("the diff's failure");
    app.send(failed);
    assert_eq!(app.condition(&id), Condition::Paused(PauseReason::NoWindow));
    app.hold.clear();
    app.send(InputKind::Windows(true));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    assert_eq!(app.asked("diff_names"), 2);
    app.assert_replays();
}

#[test]
fn a_manifest_that_could_not_be_read_before_the_take_over_takes_nothing_over() {
    let mut app = app(Stage::One);
    let id = app.order("o1");
    app.settle();
    app.broken.insert("read_manifest");
    app.accept(&id);
    app.settle();
    assert_eq!(app.condition(&id), stopped_by(checks::MANIFEST));
    assert_eq!(app.asked("take_over"), 0);
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.station(&id), Station::Done);
}

#[test]
fn an_outgoing_text_whose_scan_could_not_run_sends_nothing_and_can_be_sent_again() {
    let mut app = app(Stage::One);
    let id = app.order("o1");
    app.settle();
    app.hold.insert("scan_outgoing");
    let texts = Outgoing::new("CSV export", "Adds it.", "");
    let fingerprint = app.fingerprint(&id);
    let publish = |fingerprint| InputKind::Publish {
        order: id.clone(),
        fingerprint,
        rejected: Vec::new(),
        texts: texts.clone(),
    };
    app.send(publish(Some(fingerprint)));
    app.settle();
    let Some(Effect::Publish(PublishEffect::ScanOutgoing { run_id, .. })) = app.take("scan_outgoing") else {
        panic!("the outgoing text is scanned first")
    };
    app.send(InputKind::Scanned(id.clone(), run_id, Err(cause(BROKEN))));
    let failure = PublishFailure::Step {
        step: PublishStep::Push,
        fault: Fault::said(BROKEN),
    };
    assert_eq!(app.get(&id).work().publication().unwrap().failure(), Some(&failure));
    assert_eq!(app.asked("push"), 0);
    app.send(publish(None));
    assert_eq!(app.asked("scan_outgoing"), 2);
}

#[test]
fn a_scope_the_planner_wrote_that_is_no_pattern_stands_for_that_very_path() {
    let mut app = app(Stage::Two);
    app.plans
        .push_back("# Spec\n\n## Criteria\n- exports CSV\n\n## Path scope\n- src/[id\n\n## Risk\nlow\n".into());
    app.diffs.push_back(vec![Change::new("src/[id", ChangeKind::Modified)]);
    let id = app.order_with("o1", |sheet| sheet.flow = ide_factory::options::Flow::Planned);
    app.settle();
    app.send(InputKind::Approve(id.clone()));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    assert_eq!(app.get(&id).review().rounds(), 0);
}

#[test]
fn no_turn_starts_while_nobody_knows_what_the_day_spent() {
    let mut app = app(Stage::One);
    app.send(InputKind::Day(Err(cause(BROKEN))));
    let id = app.order("o1");
    app.settle();
    assert_eq!(app.condition(&id), stopped_by(checks::DAY_BUDGET));
    assert_eq!(app.asked("send_prompt"), 0);
    assert_eq!(app.asked("start_session"), 0);
    app.assert_replays();
    app.send(InputKind::Day(Ok(DailyAccount::new("2026-11-16"))));
    app.settle();
    assert_eq!(
        app.condition(&id),
        Condition::Waiting(WaitReason::Acceptance),
        "the order goes on by itself"
    );
    app.assert_replays();
}

#[test]
fn an_order_stops_before_its_next_turn_when_the_day_is_lost_between_two() {
    let mut app = app(Stage::One);
    let id = app.order("o1");
    app.settle();
    let turns = app.asked("send_prompt");
    app.send(InputKind::Day(Err(cause(BROKEN))));
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
    app.send(InputKind::BackToBuilder(id.clone(), "Again".into()));
    app.settle();
    assert_eq!(app.condition(&id), stopped_by(checks::DAY_BUDGET));
    assert_eq!(app.asked("send_prompt"), turns);
}

#[test]
fn going_on_without_the_day_asks_the_app_for_it_and_shows_a_new_reason() {
    let mut app = app(Stage::One);
    app.send(InputKind::Day(Err(cause("before"))));
    let id = app.order("o1");
    app.settle();
    app.send(InputKind::Continue(id.clone()));
    app.settle();
    assert_eq!(app.asked("read_day"), 1);
    assert_eq!(app.asked("send_prompt"), 0);
    app.send(InputKind::Day(Err(cause(BROKEN))));
    assert_eq!(app.condition(&id), stopped_by(checks::DAY_BUDGET));
    app.send(InputKind::Day(Ok(DailyAccount::default())));
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::Acceptance));
}

#[test]
fn an_order_that_stopped_in_an_earlier_run_goes_on_only_when_the_user_says_so() {
    let mut app = app(Stage::One);
    app.send(InputKind::Day(Err(cause(BROKEN))));
    let id = app.order("o1");
    app.settle();
    let mut later = app.restart_with(rules(WORKFLOW));
    later.send(InputKind::Day(Ok(DailyAccount::default())));
    later.settle();
    assert_eq!(later.condition(&id), stopped_by(checks::DAY_BUDGET));
    later.send(InputKind::Continue(id.clone()));
    later.settle();
    assert_eq!(later.condition(&id), Condition::Waiting(WaitReason::Acceptance));
}
