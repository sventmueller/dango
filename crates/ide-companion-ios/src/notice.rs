//! What a visible notification stands for: the answer its buttons give to an agent's request (E251), and whether the
//! request it tells of still waits (E283).

use ide_cloud::Value;
use ide_companion::{ASK_ALLOW, ASK_DENY, ASK_ENTRY, ASK_TOKEN, Action, WAIT_SESSION};

/// The fields of an `Ask` record an answer needs, for one whose push does not carry them all.
pub(crate) const ANSWER_FIELDS: [&str; 5] = [WAIT_SESSION, ASK_ENTRY, ASK_ALLOW, ASK_DENY, ASK_TOKEN];

/// The answer that `fields` of `Ask` record `record` give, allowing when `allow`; `None` while one of them is missing.
/// A push carries no token, which the record's name holds as well.
pub(crate) fn answer(fields: &[(String, Value)], allow: bool, record: &str) -> Option<Action> {
    let text = |key: &str| {
        fields.iter().find_map(|(k, v)| match v {
            Value::Text(text) if k == key => Some(text.clone()),
            _ => None,
        })
    };
    let entry = fields.iter().find_map(|(k, v)| match v {
        Value::Number(n) if k == ASK_ENTRY && *n >= 0.0 => Some(entry_id(*n)),
        _ => None,
    })?;
    let session = text(WAIT_SESSION)?;
    let named = token_of(record, &session).map(str::to_owned);
    Some(Action::Answer {
        token: text(ASK_TOKEN).or(named).unwrap_or_default(),
        session,
        entry,
        choice: text(if allow { ASK_ALLOW } else { ASK_DENY })?,
        text: None,
        answers: Vec::new(),
    })
}

/// What follows from reading the record of a request the user answers, as its push did not carry all.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Send(Action),
    /// The Mac removed the record as the request no longer waits, so there is nothing to answer.
    Settled,
    /// The answer cannot go out, which the user has to learn.
    Failed,
}

impl Next {
    /// What `found` of `record` asks for, allowing when `allow`.
    pub(crate) fn of<E>(found: Result<Option<Vec<(String, Value)>>, E>, allow: bool, record: &str) -> Next {
        match found {
            Ok(None) => Next::Settled,
            Ok(Some(fields)) => answer(&fields, allow, record).map_or(Next::Failed, Next::Send),
            Err(_) => Next::Failed,
        }
    }
}

/// Whether `record` is the notice of a request of a session of `open` that is not among its open tokens.
pub(crate) fn stale(record: &str, open: &[(String, Vec<String>)]) -> bool {
    open.iter().any(|(session, tokens)| {
        token_of(record, session).is_some_and(|token| !token.contains('-') && !tokens.iter().any(|open| open == token))
    })
}

/// The token in the name of `record`, the notice of a request of `session`.
fn token_of<'a>(record: &'a str, session: &str) -> Option<&'a str> {
    record.strip_prefix("wait-")?.strip_prefix(session)?.strip_prefix('-')
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "CloudKit keeps the entry id, a whole number, as a double"
)]
fn entry_id(n: f64) -> u64 {
    n as u64
}

#[cfg(test)]
mod tests {
    use ide_companion::wait_record;

    use super::*;

    #[test]
    fn only_the_notices_of_requests_that_no_longer_wait_go() {
        let open = vec![
            ("m-1".to_owned(), vec!["11".to_owned()]),
            ("m-3".to_owned(), Vec::new()),
        ];
        assert!(!stale(&wait_record("m-1", "11"), &open));
        assert!(stale(&wait_record("m-1", "12"), &open));
        assert!(stale(&wait_record("m-3", "5"), &open));
        assert!(
            !stale(&wait_record("m-1-2", "5"), &open),
            "another session that starts alike"
        );
        assert!(!stale(&wait_record("m-2", "5"), &open), "a session nobody looked at");
        assert!(!stale("done-m-3-5", &open));
    }

    #[test]
    fn an_answer_from_a_push_takes_its_token_from_the_record_name() {
        let fields = vec![
            (WAIT_SESSION.to_owned(), Value::Text("m-1".into())),
            (ASK_ENTRY.to_owned(), Value::Number(4.0)),
            (ASK_ALLOW.to_owned(), Value::Text("p0".into())),
        ];
        let token = |action: Option<Action>| match action {
            Some(Action::Answer { token, .. }) => Some(token),
            _ => None,
        };
        assert_eq!(
            token(answer(&fields, true, &wait_record("m-1", "77"))).as_deref(),
            Some("77")
        );
        assert_eq!(
            token(answer(&fields, false, &wait_record("m-1", "77"))),
            None,
            "the refusal is read from the record"
        );
        let mut read = fields;
        read.push((ASK_TOKEN.to_owned(), Value::Text("88".into())));
        assert_eq!(token(answer(&read, true, "wait-m-1-77")).as_deref(), Some("88"));
    }

    #[test]
    fn the_fields_read_of_a_request_are_enough_to_refuse_it() {
        let read: Vec<(String, Value)> = (ANSWER_FIELDS.into_iter())
            .map(|key| match key {
                ASK_ENTRY => (key.to_owned(), Value::Number(4.0)),
                _ => (key.to_owned(), Value::Text(format!("the {key}"))),
            })
            .collect();
        let Some(Action::Answer { choice, entry, .. }) = answer(&read, false, "wait-m-1-77") else {
            panic!("an answer");
        };
        assert_eq!((choice, entry), (format!("the {ASK_DENY}"), 4));
    }

    #[test]
    fn an_answer_that_cannot_go_out_fails_and_one_nobody_waits_for_does_not() {
        type Found = Result<Option<Vec<(String, Value)>>, ()>;
        let record = wait_record("m-1", "77");
        let whole = vec![
            (WAIT_SESSION.to_owned(), Value::Text("m-1".into())),
            (ASK_ENTRY.to_owned(), Value::Number(4.0)),
            (ASK_DENY.to_owned(), Value::Text("n0".into())),
        ];
        let read: Found = Ok(Some(whole));
        assert_eq!(
            Next::of(read.clone(), true, &record),
            Next::Failed,
            "it names no way to allow"
        );
        assert!(matches!(Next::of(read, false, &record), Next::Send(Action::Answer { choice, .. }) if choice == "n0"));
        assert_eq!(Next::of(Found::Ok(None), false, &record), Next::Settled);
        assert_eq!(Next::of(Found::Err(()), false, &record), Next::Failed);
    }

    #[test]
    fn a_notice_without_its_entry_or_session_answers_nothing() {
        let session = (WAIT_SESSION.to_owned(), Value::Text("m-1".into()));
        let allow = (ASK_ALLOW.to_owned(), Value::Text("p0".into()));
        let entry = |n: f64| (ASK_ENTRY.to_owned(), Value::Number(n));
        let record = wait_record("m-1", "77");
        assert_eq!(answer(&[session.clone(), allow.clone()], true, &record), None);
        assert_eq!(answer(&[allow.clone(), entry(4.0)], true, &record), None);
        assert_eq!(answer(&[session, allow, entry(-1.0)], true, &record), None);
    }
}
