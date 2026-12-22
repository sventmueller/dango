use ide_session::Prompt;

use super::super::{Place, Stand};
use super::*;

fn turn(n: u64) -> TurnId {
    serde_json::from_str(&n.to_string()).expect("a turn")
}

fn place() -> Place {
    Place {
        conversation: Some("conv".into()),
        ..Place::default()
    }
}

/// Session 1, followed by client 5 under a key, ended while that client's prompt waited.
fn ended() -> Kept {
    let mut kept = Kept::default();
    kept.follows_as("feed", 5, 1);
    kept.add("c", place(), &Prompt::new("x"), (Some((1, turn(1))), Some(5)))
        .unwrap();
    kept.write("c").unwrap();
    kept.gone(1, |_| Stand::Waits, |client| client == 5);
    kept
}

fn is_due(kept: &Kept) -> bool {
    !kept.due(&place()).is_empty()
}

#[test]
fn a_sign_of_life_counts_only_well_after_the_answer() {
    let mut kept = ended();
    let now = Instant::now();
    assert!(
        kept.taken_back(5, None, now + THROUGH * 10).is_empty(),
        "it heard nothing yet"
    );
    kept.heard_end(6, 1, now);
    kept.heard_end(5, 2, now);
    assert!(
        kept.taken_back(5, Some(1), now).is_empty(),
        "another client and another session"
    );
    kept.heard_end(5, 1, now);
    kept.heard_end(5, 1, now + THROUGH);
    assert!(
        kept.taken_back(5, None, now).is_empty(),
        "sent before the answer arrived"
    );
    assert!(kept.taken_back(6, None, now + THROUGH).is_empty());
    let taken = kept.taken_back(5, None, now + THROUGH);
    assert!(matches!(taken.as_slice(), [back] if back.key == "c" && back.waited == (1, turn(1))));
    assert!(!kept.is_unclear("c") && !is_due(&kept));
}

#[test]
fn an_answer_that_did_not_go_out_told_nothing() {
    let mut kept = ended();
    let now = Instant::now();
    kept.heard_end(5, 1, now);
    kept.went_unheard(6);
    kept.went_unheard(5);
    assert!(kept.taken_back(5, None, now + THROUGH).is_empty());
    kept.heard_end(5, 1, now + THROUGH);
    assert_eq!(kept.taken_back(5, None, now + THROUGH * 2).len(), 1);
}

#[test]
fn a_client_that_connects_again_is_known_by_the_key_of_its_feed() {
    for noticed in [true, false] {
        let mut kept = ended();
        assert!(!is_due(&kept), "its client is about to take it back");
        if noticed {
            assert!(kept.disconnected(5));
            assert!(is_due(&kept));
        }
        kept.follows_as("another feed", 8, 1);
        kept.follows_as("feed", 7, 1);
        assert!(!is_due(&kept));
        if !noticed {
            assert!(!kept.disconnected(5), "the old connection's end changes nothing");
        }
        kept.heard_end(7, 1, Instant::now());
        assert_eq!(kept.taken_back(7, Some(1), Instant::now()).len(), 1);
    }
}

#[test]
fn a_session_that_ends_while_its_client_is_away_leaves_the_prompt_unclear() {
    let mut kept = Kept::default();
    kept.follows_as("feed", 5, 1);
    for (n, (key, client)) in (1..).zip([("followed", 5), ("left", 6)]) {
        kept.add(key, place(), &Prompt::new("x"), (Some((1, turn(n))), Some(client)))
            .unwrap();
        kept.write(key).unwrap();
    }
    assert!(!kept.disconnected(5) && !kept.disconnected(6), "the session runs on");
    kept.gone(1, |_| Stand::Waits, |_| false);
    assert!(
        kept.is_unclear("followed"),
        "its client may come back and hand it to the user"
    );
    assert!(kept.holds("left"), "a client without a feed left it to the server");
    assert_eq!(kept.due(&place()).len(), 2);
}

#[test]
fn a_client_that_leaves_without_hearing_the_end_leaves_the_prompt() {
    let mut kept = ended();
    assert!(!kept.left(5, 2) && !kept.left(6, 1));
    assert!(kept.left(5, 1));
    assert!(is_due(&kept) && kept.is_unclear("c"));
}
