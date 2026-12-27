use std::time::{Duration, SystemTime};

use ide_factory::event::TurnOutcome;
use ide_factory::quota::QuotaKey;
use ide_factory::{PromptId, SessionEvent};
use ide_thread::{EntryKind, ErrorKind, Lane, LimitStatus, Notice, Update};

use super::*;
use crate::session_account::Refused;
use crate::sessions::tests::Harness as Scripted;

fn limit() -> RateLimit {
    RateLimit {
        window: "five_hour".into(),
        status: LimitStatus::Rejected,
        utilization: None,
        resets_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(4_102_444_800)),
    }
}

fn observed(status: QuotaStatus) -> QuotaObservation {
    QuotaObservation {
        key: QuotaKey {
            account: "claude".into(),
            service: "claude-subscription".into(),
            window: "five_hour".into(),
        },
        utilization: None,
        status,
        resets_at: None,
        observed_at: 1,
        window_seconds: 5 * 3600,
    }
}

/// A session whose agent runs with the account `first`, playing no turn.
fn session() -> Scripted {
    let mut scripted = Scripted::new(Vec::new());
    scripted.link.account = Some(RunsWith {
        harness: Harness::Claude,
        account: "first".into(),
        before: Vec::new(),
    });
    scripted
}

fn turn() -> ide_session::TurnId {
    serde_json::from_str("1").expect("a turn is a number")
}

fn ended(outcome: ide_session::Outcome) -> TurnEnd {
    TurnEnd {
        turn: turn(),
        outcome,
        checkpoint: None,
        running_work: 0,
    }
}

#[test]
fn only_a_failed_turn_of_an_agent_with_accounts_was_refused_by_its_plan() {
    let mut scripted = session();
    let mut thread = Thread::new(ide_thread::ThreadId::from("t"), "claude", "/w");
    thread.apply(Update::RateLimit(limit()));
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("e".into()),
        at: SystemTime::UNIX_EPOCH,
        entry: EntryKind::Notice(Notice::Error {
            kind: ErrorKind::Turn,
            message: "limit".into(),
        }),
    });
    let failed = ended(ide_session::Outcome::Failed("limit".into()));
    assert_eq!(refused(&scripted.link, &failed, &thread), Some(limit()));
    let stopped = ended(ide_session::Outcome::Cancelled);
    assert_eq!(refused(&scripted.link, &stopped, &thread), None);
    if let Some(runs) = &mut scripted.link.account {
        runs.before = vec![limit()];
    }
    assert_eq!(refused(&scripted.link, &failed, &thread), None, "of the account before");
    scripted.link.account = None;
    assert_eq!(refused(&scripted.link, &failed, &thread), None);
}

#[test]
fn an_order_hears_of_a_used_up_window_only_after_the_turn_it_ends() {
    let mut scripted = session();
    scripted.link.prompts.insert(turn(), PromptId(1));
    let news = vec![observed(QuotaStatus::Rejected), observed(QuotaStatus::Allowed)];
    let told = held_back(&mut scripted.link, news.clone());
    assert_eq!(told, [observed(QuotaStatus::Allowed)]);
    scripted.link.prompts.clear();
    assert_eq!(
        held_back(&mut scripted.link, Vec::new()),
        [observed(QuotaStatus::Rejected)]
    );
    scripted.link.account = None;
    assert_eq!(
        held_back(&mut scripted.link, news.clone()),
        news,
        "nobody could take over"
    );
}

#[test]
fn an_order_hears_the_refusal_where_no_other_account_takes_over() {
    let mut scripted = session();
    let failed = SessionEvent::TurnEnded {
        prompt: Some(PromptId(1)),
        outcome: TurnOutcome::Failed("limit".into()),
        answer: None,
    };
    scripted.link.refused = Some(Refused::new(Some(PromptId(1)), failed, limit()));
    scripted.link.withheld = vec![observed(QuotaStatus::Rejected)];
    let id = scripted.session;
    let mut sessions = Sessions {
        registry: Some(scripted.registry),
        ..Sessions::default()
    };
    sessions.links.insert(id, scripted.link);
    let Some(GoneOn::Not { withheld, ended, .. }) = sessions.go_on(id, None) else {
        panic!("nobody took over");
    };
    assert_eq!(withheld, [observed(QuotaStatus::Rejected)]);
    assert!(matches!(
        *ended,
        InputKind::Session(
            _,
            _,
            SessionEvent::TurnEnded {
                prompt: Some(PromptId(1)),
                ..
            }
        )
    ));
    assert!(sessions.go_on(id, None).is_none(), "told once");
}
