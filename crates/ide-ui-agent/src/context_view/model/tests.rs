use std::time::{Duration, UNIX_EPOCH};

use ide_session::UsageWindow;
use ide_thread::{
    LimitStatus, ModelCost, RateLimit, ReportedCost, Thread, ThreadId, TokenReport, Tokens, TurnUsage, Update, Usage,
    UsagePatch,
};

use super::*;
use crate::context_view::{amount, cost_text, spend_text, token_text};
use crate::format::percent;
use crate::usage::Usage as PlanUsage;

fn row(id: Option<&str>, tokens: u64, kind: ContextKind) -> ContextRow {
    ContextRow {
        id: id.map(str::to_string),
        name: id.unwrap_or("row").to_string(),
        tokens,
        kind,
    }
}

fn part(group: ContextGroup, name: &str, tokens: u64) -> ContextPart {
    ContextPart {
        group,
        name: name.to_string(),
        tokens,
    }
}

fn breakdown(size: u64, rows: Vec<ContextRow>, parts: Vec<ContextPart>) -> ContextBreakdown {
    ContextBreakdown {
        rows,
        used: 0,
        size,
        auto_compact_at: None,
        model: "m".to_string(),
        exact: true,
        at: UNIX_EPOCH,
        parts,
    }
}

#[test]
fn free_reserve_and_deferred_rows_are_shaded_by_kind_whatever_their_id() {
    assert_eq!(shade(&row(Some("messages"), 1, ContextKind::Free)), Shade::Free);
    assert_eq!(shade(&row(Some("messages"), 1, ContextKind::Buffer)), Shade::Buffer);
    assert_eq!(
        shade(&row(Some("mcp_tools"), 1, ContextKind::Deferred)),
        Shade::Deferred
    );
}

#[test]
fn content_rows_are_shaded_by_id_with_mcp_instructions_beside_mcp_tools() {
    assert_eq!(shade(&row(Some("mcp_instructions"), 1, ContextKind::Used)), Shade::Mcp);
    assert_eq!(shade(&row(Some("mcp_tools"), 1, ContextKind::Used)), Shade::Mcp);
    assert_eq!(shade(&row(Some("skills"), 1, ContextKind::Used)), Shade::Skills);
    assert_eq!(shade(&row(Some("new_kind"), 1, ContextKind::Used)), Shade::Other);
    assert_eq!(shade(&row(None, 1, ContextKind::Used)), Shade::Other);
}

#[test]
fn the_bar_leaves_out_deferred_and_empty_rows_and_keeps_the_order() {
    let rows = vec![
        row(Some("system_prompt"), 250, ContextKind::Used),
        row(Some("mcp_tools_deferred"), 500, ContextKind::Deferred),
        row(Some("skills"), 0, ContextKind::Used),
        row(Some("free_space"), 750, ContextKind::Free),
    ];
    let whole = breakdown(1000, rows, Vec::new());
    let shares: Vec<(f64, Option<&str>)> = segments(&whole)
        .into_iter()
        .map(|(share, row)| (share, row.id.as_deref()))
        .collect();
    assert_eq!(shares, [(0.25, Some("system_prompt")), (0.75, Some("free_space"))]);
}

#[test]
fn a_window_without_a_size_counts_as_one_token() {
    let empty = breakdown(0, Vec::new(), Vec::new());
    assert!((share(&empty, 3) - 3.0).abs() < f64::EPSILON);
}

#[test]
fn the_compaction_mark_is_a_share_of_the_window() {
    let mut whole = breakdown(200_000, Vec::new(), Vec::new());
    assert_eq!(compact_mark(&whole), None);
    whole.auto_compact_at = Some(150_000);
    assert_eq!(compact_mark(&whole), Some(0.75));
}

#[test]
fn segments_lie_side_by_side_from_the_bar_start() {
    assert_eq!(
        spans([0.25, 0.5, -0.1, 0.25], 10.0, 100.0),
        [(10.0, 25.0), (35.0, 50.0), (85.0, 0.0), (85.0, 25.0)]
    );
}

#[test]
fn the_mark_is_drawn_centred_on_its_share_and_not_at_all_outside_the_bar() {
    assert_eq!(mark_start(Some(0.5), 10.0, 100.0), Some(59.5));
    assert_eq!(mark_start(Some(0.0), 0.0, 100.0), Some(-0.5));
    assert_eq!(mark_start(Some(1.2), 0.0, 100.0), None);
    assert_eq!(mark_start(None, 0.0, 100.0), None);
}

#[test]
fn groups_follow_their_fixed_order_and_skip_those_without_parts() {
    let parts = vec![
        part(ContextGroup::Message, "tool_results", 5),
        part(ContextGroup::MemoryFile, "CLAUDE.md", 7),
        part(ContextGroup::Skill, "pdf", 1),
    ];
    let whole = breakdown(10, Vec::new(), parts);
    let order: Vec<ContextGroup> = groups(&whole).into_iter().map(|(group, ..)| group).collect();
    assert_eq!(
        order,
        [ContextGroup::MemoryFile, ContextGroup::Skill, ContextGroup::Message]
    );
}

#[test]
fn a_group_lists_its_largest_parts_first_and_counts_the_rest() {
    let parts: Vec<ContextPart> = (1..=8)
        .map(|n| part(ContextGroup::McpTool, &format!("tool{n}"), n))
        .collect();
    let whole = breakdown(100, Vec::new(), parts);
    let [(_, shown, rest)] = groups(&whole).try_into().unwrap_or_else(|_| panic!("one group"));
    let names: Vec<&str> = shown.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["tool8", "tool7", "tool6", "tool5", "tool4", "tool3"]);
    assert_eq!(rest, 2);
}

#[test]
fn only_amounts_between_nothing_and_a_tenth_of_a_cent_are_too_small_to_show() {
    assert!(!below_smallest(0.0));
    assert!(below_smallest(0.0004));
    assert!(!below_smallest(SMALLEST));
    assert!(!below_smallest(1.0));
}

#[test]
fn the_token_report_tooltip_lists_only_the_counts_the_agent_sent() {
    assert_eq!(token_text(&Usage::default()), None);
    let mut report = TokenReport {
        total: 30,
        input: 10,
        output: 20,
        cache_read: None,
        cache_write: None,
        thought: None,
    };
    let usage = |report: &TokenReport| {
        let mut usage = Usage::default();
        usage.reported_tokens = Some(report.clone());
        usage
    };
    let tip_lines = |usage: &Usage| token_text(usage).map(|(_, tip)| tip.lines().count());
    assert_eq!(tip_lines(&usage(&report)), Some(3));
    report.cache_read = Some(5);
    report.thought = Some(2);
    assert_eq!(tip_lines(&usage(&report)), Some(5));
}

#[test]
fn the_token_report_shows_its_total_with_input_and_output_in_the_tooltip() {
    let mut usage = Usage::default();
    usage.reported_tokens = Some(TokenReport {
        total: 1_000,
        input: 700,
        output: 300,
        cache_read: None,
        cache_write: None,
        thought: None,
    });
    assert_eq!(
        token_text(&usage),
        Some((
            "1 k Tokens".into(),
            "Zuletzt gemeldet: 1 k Tokens\nEingabe: 700\nAusgabe: 300".into()
        ))
    );
}

#[test]
fn without_a_cost_the_status_line_says_nothing_about_it() {
    assert_eq!(cost_text(&Usage::default()), (String::new(), None));
}

#[test]
fn a_cost_in_another_currency_shows_alone_without_turns_or_models() {
    let mut usage = Usage::default();
    usage.cost_usd = Some(2.0);
    usage.reported_cost = Some(ReportedCost {
        amount: 3.0,
        currency: "EUR".to_string(),
    });
    usage.turns = vec![TurnUsage::default()];
    let (_, tip) = cost_text(&usage);
    assert_eq!(tip.map(|t| t.lines().count()), Some(1));
}

#[test]
fn the_cost_tooltip_adds_the_last_turn_and_each_model_when_there_are_several() {
    let model = |name: &str| ModelCost {
        model: name.to_string(),
        cost_usd: 1.0,
        ..ModelCost::default()
    };
    let mut usage = Usage::default();
    usage.cost_usd = Some(2.0);
    usage.turns = vec![TurnUsage {
        cost_usd: Some(0.5),
        tokens: Some(Tokens::default()),
        duration: Some(Duration::from_secs(3)),
        ..TurnUsage::default()
    }];
    usage.models = vec![model("a")];
    let lines = |usage: &Usage| cost_text(usage).1.map(|t| t.lines().count());
    assert_eq!(lines(&usage), Some(2));
    usage.models.push(model("b"));
    assert_eq!(lines(&usage), Some(4));
    let tip = cost_text(&usage).1.unwrap_or_default();
    assert!(tip.lines().any(|line| line.starts_with("a: ")), "{tip}");
}

/// A Claude session that cost two dollars, half a dollar of it in its last turn, and used most of its week.
fn spending(subscription: bool) -> Thread {
    let mut thread = Thread::new(ThreadId::from("t"), ide_session::agents::CLAUDE, "/work");
    thread.apply(Update::Usage(UsagePatch {
        cost_usd: Some(2.0),
        turn: Some(TurnUsage {
            cost_usd: Some(0.5),
            ..TurnUsage::default()
        }),
        subscription: Some(subscription),
        ..UsagePatch::default()
    }));
    for (window, used) in [("five_hour", 0.42), ("seven_day", 0.79)] {
        thread.apply(Update::RateLimit(RateLimit {
            window: window.into(),
            status: LimitStatus::Allowed,
            utilization: Some(used),
            resets_at: None,
        }));
    }
    thread
}

#[test]
fn without_a_subscription_the_status_line_shows_what_the_session_and_its_last_turn_cost() {
    let (text, _) = spend_text(&PlanUsage::default(), &spending(false), "own");
    assert_eq!(text, format!("Sitzung {} · Zug {}", amount(2.0), amount(0.5)));
}

#[test]
fn on_a_subscription_the_status_line_shows_the_plans_week_and_five_hours_instead_of_the_cost() {
    let plan = PlanUsage::default();
    let limits = |week: f64, hours: f64| {
        let (week, hours) = (percent(week), percent(hours));
        format!("Abo · Wochenlimit {week} · 5-Stundenlimit {hours}")
    };
    let thread = spending(true);
    assert_eq!(spend_text(&plan, &thread, "own").0, limits(0.79, 0.42));
    let window = |name: &str, used: f64| UsageWindow {
        name: name.into(),
        utilization: Some(used),
        ..UsageWindow::default()
    };
    plan.learn("own", Some(vec![window("five_hour", 10.0), window("seven_day", 20.0)]));
    assert_eq!(
        spend_text(&plan, &thread, "own").0,
        limits(0.2, 0.1),
        "the plan's own report wins"
    );
}
