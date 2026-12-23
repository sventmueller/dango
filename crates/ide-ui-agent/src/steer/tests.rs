use ide_thread::{PermissionRequest, PlanApproval, Question, RequestState, RuleScope};

use super::super::cards::request::ALLOW_ALWAYS;
use super::*;
use crate::reply::declines;

fn permission(options: Vec<PermissionOption>) -> EntryKind {
    EntryKind::PermissionRequest(PermissionRequest {
        request_id: "r".into(),
        tool_call: None,
        tool_name: "Bash".into(),
        title: None,
        description: None,
        reason: None,
        blocked_path: None,
        input: serde_json::Value::Null,
        options,
        default_to_no: false,
        state: RequestState::Pending,
        answered_by: None,
    })
}

#[test]
fn only_what_the_agent_declines_with_the_turn_going_on_is_declinable() {
    let question = EntryKind::Question(Question {
        request_id: Some("q".into()),
        tool_call: "t".into(),
        items: Vec::new(),
        state: RequestState::Pending,
        answered_by: None,
    });
    assert!(declines(&question, false));
    assert!(declines(
        &permission(vec![PermissionOption::AllowOnce, PermissionOption::Deny]),
        false
    ));
    assert!(
        !declines(&permission(vec![PermissionOption::AllowOnce]), false),
        "without a refusing option the agent would hear a cancellation"
    );
    assert!(
        !declines(
            &permission(vec![PermissionOption::AllowOnce, PermissionOption::DenyAlways]),
            false
        ),
        "refusing always keeps a rule nobody asked for"
    );
    let plan = EntryKind::PlanApproval(PlanApproval {
        request_id: Some("p".into()),
        tool_call: "t".into(),
        plan: "1. a".into(),
        state: RequestState::Pending,
        answered_by: None,
    });
    assert!(declines(&plan, true), "Claude goes on planning");
    assert!(!declines(&plan, false));
}

#[test]
fn every_permission_option_stands_for_its_own_button() {
    let always = PermissionOption::AllowAlways {
        suggestion: 0,
        rule: "Read".into(),
        scope: RuleScope::Session,
    };
    assert_eq!(tag_of(&PermissionOption::AllowOnce), Some(ALLOW_ONCE));
    assert_eq!(tag_of(&always), Some(ALLOW_ALWAYS));
    assert_eq!(tag_of(&PermissionOption::Deny), Some(DENY));
    assert_eq!(tag_of(&PermissionOption::DenyAlways), Some(DENY_ALWAYS));
    let newer = PermissionOption::Unknown(ide_core::unknown::Unknown::named("allow_for_an_hour"));
    assert_eq!(tag_of(&newer), None, "nobody can give it here");
}

fn offer(id: &str, label: &str, effort: bool, checked: bool, tag: usize) -> Offer {
    Offer {
        setting: Setting {
            id: id.into(),
            label: label.into(),
        },
        effort,
        checked,
        via_model: false,
        tag,
    }
}

fn setting(id: &str, label: &str) -> Setting {
    Setting {
        id: id.into(),
        label: label.into(),
    }
}

#[test]
fn the_checked_offers_are_the_chosen_model_and_effort() {
    let offers = [
        offer("opus", "Opus 4.5", false, false, 0),
        offer("sonnet", "Sonnet 4.5", false, true, 1),
        offer("low", "Niedrig", true, false, 0),
        offer("high", "Hoch", true, true, 1),
    ];
    let settings = settings_of(&offers, || panic!("a checked model needs no running one"));
    assert_eq!(settings.model, Some(setting("sonnet", "Sonnet 4.5")));
    assert_eq!(settings.effort, Some(setting("high", "Hoch")));
    assert_eq!(
        settings.models,
        [setting("opus", "Opus 4.5"), setting("sonnet", "Sonnet 4.5")]
    );
    assert_eq!(settings.efforts, [setting("low", "Niedrig"), setting("high", "Hoch")]);
}

#[test]
fn without_a_checked_model_the_running_one_is_found_by_its_name() {
    let offers = [
        offer("opus", "Opus 4.5", false, false, 0),
        offer("sonnet", "Sonnet 4.5", false, false, 1),
    ];
    let settings = settings_of(&offers, || Some("claude-opus-4-5-20251101".into()));
    assert_eq!(
        settings.model,
        Some(setting("opus", "Opus 4.5")),
        "the offer's alias stands for the full id"
    );
    assert_eq!(settings.effort, None);
    assert!(settings.efforts.is_empty());
}

#[test]
fn a_running_model_nobody_offers_is_shown_by_its_own_name() {
    let offers = [offer("sonnet", "Sonnet 4.5", false, false, 0)];
    let settings = settings_of(&offers, || Some("claude-haiku-4-5".into()));
    assert_eq!(settings.model, Some(setting("claude-haiku-4-5", "Haiku 4.5")));
}

#[test]
fn an_effort_with_the_running_models_name_does_not_stand_for_it() {
    let offers = [offer("x", "Opus 4.5", true, false, 0)];
    let settings = settings_of(&offers, || Some("claude-opus-4-5".into()));
    assert_eq!(settings.model, Some(setting("claude-opus-4-5", "Opus 4.5")));
    assert!(settings.models.is_empty());
}

#[test]
fn nothing_running_and_nothing_checked_chooses_nothing() {
    assert_eq!(settings_of(&[], || None), Settings::default());
}

#[test]
fn an_offer_is_found_by_its_id_among_models_or_efforts_alone() {
    let offers = || {
        vec![
            offer("high", "Hoch (Modell)", false, false, 0),
            offer("high", "Hoch", true, false, 3),
        ]
    };
    assert_eq!(offered(offers(), "high", true).map(|o| o.tag), Some(3));
    assert_eq!(offered(offers(), "high", false).map(|o| o.tag), Some(0));
    assert!(
        offered(offers(), "low", true).is_none(),
        "one no longer offered is ignored"
    );
}

#[test]
fn only_an_effort_outside_the_model_action_takes_the_effort_action() {
    let mut thought = offer("t", "Gründlich", true, false, 0);
    assert!(thought.picks_effort());
    thought.via_model = true;
    assert!(
        !thought.picks_effort(),
        "an ACP agent's thought level is picked as a model"
    );
    assert!(!offer("m", "Opus", false, false, 0).picks_effort());
}
