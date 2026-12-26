use super::*;

fn always(suggestion: usize, rule: &str, scope: RuleScope) -> PermissionOption {
    PermissionOption::AllowAlways {
        suggestion,
        rule: rule.into(),
        scope,
    }
}

#[test]
fn only_options_that_store_a_rule_are_offered_as_rules() {
    let options = [
        PermissionOption::AllowOnce,
        always(2, "Bash(cargo test:*)", RuleScope::Project),
        PermissionOption::Deny,
        always(0, "Read", RuleScope::Session),
    ];
    assert_eq!(
        always_rules(&options),
        [
            (2, "Bash(cargo test:*)".to_string(), RuleScope::Project),
            (0, "Read".to_string(), RuleScope::Session),
        ]
    );
    assert!(always_rules(&[PermissionOption::AllowOnce, PermissionOption::Deny]).is_empty());
}

#[test]
fn a_button_finds_the_option_it_stands_for() {
    let options = [
        PermissionOption::AllowOnce,
        always(0, "Read", RuleScope::Session),
        PermissionOption::Deny,
        PermissionOption::DenyAlways,
    ];
    assert_eq!(option_of(&options, ALLOW_ONCE), Some(0));
    assert_eq!(option_of(&options, DENY), Some(2));
    assert_eq!(option_of(&options, DENY_ALWAYS), Some(3));
    assert_eq!(
        option_of(&options, ALLOW_ALWAYS),
        None,
        "allowing always goes by its rule"
    );
    assert_eq!(option_of(&[PermissionOption::AllowOnce], DENY), None);
}

#[test]
fn an_acp_agent_hears_the_chosen_rule_before_any_button() {
    let options = [PermissionOption::AllowOnce, always(0, "Read", RuleScope::Session)];
    assert_eq!(acp_option(&options, ALLOW_ALWAYS, Some(5)), Some(5));
    assert_eq!(acp_option(&options, DENY, Some(1)), Some(1));
}

#[test]
fn an_acp_agent_allowed_always_without_a_rule_hears_the_first_such_option() {
    let options = [
        PermissionOption::AllowOnce,
        PermissionOption::Deny,
        always(3, "Read", RuleScope::Session),
        always(1, "Bash", RuleScope::Project),
    ];
    assert_eq!(acp_option(&options, ALLOW_ALWAYS, None), Some(2));
    assert_eq!(acp_option(&[PermissionOption::AllowOnce], ALLOW_ALWAYS, None), None);
}

#[test]
fn an_acp_agent_hears_the_option_of_the_other_buttons() {
    let options = [PermissionOption::Deny, PermissionOption::AllowOnce];
    assert_eq!(acp_option(&options, ALLOW_ONCE, None), Some(1));
    assert_eq!(acp_option(&options, DENY, None), Some(0));
    assert_eq!(
        acp_option(&options, DENY_ALWAYS, None),
        None,
        "without the option the agent would hear a cancellation"
    );
    assert_eq!(acp_option(&options, 0, None), None);
}

#[test]
fn an_answer_the_agent_did_not_take_leaves_the_request_waiting() {
    assert_eq!(sent(Ok(7), "answering"), Ok(7));
    assert_eq!(
        sent::<()>(Err(Explained("gone".into())), "answering"),
        Err(Refused::Failed)
    );
}

#[test]
fn ticks_changed_after_an_incomplete_try_are_the_ones_sent() {
    let mut chosen = std::collections::HashMap::from([((7, 0), "One".to_string())]);
    let ticked = |tick: &'static str| move |n: u8| if n == 1 { tick.to_string() } else { String::new() };
    let first = super::answers_now(3, 7, &chosen, ticked("A"));
    assert_eq!(first, None, "the third question has no answer yet");
    chosen.insert((7, 2), "Three".to_string());
    let sent = super::answers_now(3, 7, &chosen, ticked("B"));
    assert_eq!(
        sent,
        Some(vec!["One".to_string(), "B".to_string(), "Three".to_string()])
    );
}
