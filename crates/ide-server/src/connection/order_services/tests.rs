use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Duration;

use ide_factory::OrderId;
use ide_factory::options::{Flow, NewOrder};
use ide_factory::services::ServiceUse;
use ide_server_factory::{Answer, Factory};

use super::*;

const APP: By = By {
    knows: true,
    proven: true,
};
const OTHER: By = By {
    knows: true,
    proven: false,
};
const OLD: By = By {
    knows: false,
    proven: true,
};

fn services() -> OrderServices {
    OrderServices {
        agent: "claude".into(),
        model: "m".into(),
        uses: vec![ServiceUse {
            connection: "c".into(),
            action: "list".into(),
        }],
        agreed: "made up".into(),
    }
}

fn draft(reads: bool) -> Draft {
    let mut draft = Draft::new("d-1", 1);
    draft.set_flow(Flow::Single);
    if reads {
        draft.set_services(Some(services()));
    }
    draft.agreed("made up")
}

fn save(reads: bool) -> Call {
    Call::SaveDraft {
        root: "/w".into(),
        draft: draft(reads),
    }
}

fn starts(reads: bool) -> Call {
    Call::StartDraft {
        root: "/w".into(),
        draft: draft(reads),
        once: "o".into(),
    }
}

fn new() -> Box<NewOrder> {
    Box::new(NewOrder {
        flow: Flow::Single,
        services: Some(Box::new(services())),
        ..NewOrder::default()
    })
}

fn command(command: Command) -> Call {
    Call::Command {
        root: "/w".into(),
        command,
        once: "o".into(),
    }
}

fn order() -> OrderId {
    OrderId("o-1".into())
}

/// What the draft of `call` says the user agreed to.
fn agreed(call: &Call) -> Option<&str> {
    match call {
        Call::New { order, .. } => order.services.as_deref(),
        Call::SaveDraft { draft, .. } | Call::StartDraft { draft, .. } => draft.services(),
        _ => None,
    }
    .map(|services| services.agreed.as_str())
}

#[test]
fn no_client_says_itself_that_the_user_agreed() {
    for by in [APP, OTHER] {
        let mut saved = save(true);
        assert!(matches!(first(&mut saved, by), First::Nothing));
        assert_eq!(agreed(&saved), Some(""));
    }
    let mut call = starts(true);
    assert!(matches!(first(&mut call, APP), First::Agree));
    assert!(matches!(mark(&mut call, |_, _| Err(Unfit::Ending)), Err(Unfit::Ending)));
    mark(&mut call, |_, _| Ok("the server's".into())).unwrap();
    assert_eq!(agreed(&call), Some("the server's"));
}

#[test]
fn only_the_users_own_app_starts_an_order_with_services() {
    let made = || Call::New {
        root: "/w".into(),
        order: new(),
        once: "o".into(),
    };
    assert!(matches!(first(&mut made(), APP), First::Agree));
    for mut call in [made(), starts(true)] {
        assert!(matches!(first(&mut call, OTHER), First::Refuse(_)));
    }
    let mut hidden = command(Command::New(*new()));
    assert!(matches!(first(&mut hidden, APP), First::Refuse(_)), "past the mark");
    assert!(matches!(first(&mut starts(false), OTHER), First::Nothing));
}

#[test]
fn a_draft_on_another_course_starts_without_a_word_about_its_services() {
    let mut draft = draft(true);
    draft.set_flow(Flow::Direct);
    let mut call = Call::StartDraft {
        root: "/w".into(),
        draft,
        once: "o".into(),
    };
    assert!(matches!(first(&mut call, OTHER), First::Nothing));
    assert_eq!(agreed(&call), Some(""));
}

#[test]
fn an_older_client_is_looked_after_where_it_changes_an_order() {
    let on_order = Call::Detail {
        root: "/w".into(),
        order: order(),
    };
    let cases = [
        (save(false), Some(Call::Drafts("/w".into()))),
        (starts(false), Some(Call::Drafts("/w".into()))),
        (command(Command::Continue(order())), Some(on_order)),
        (command(Command::Abort(order())), None),
        (command(Command::Delete(order())), None),
        (command(Command::Resume(None)), None),
        (Call::Running, None),
    ];
    for (mut call, look) in cases {
        let expected = look.map_or(First::Nothing, |look| First::Look(Box::new(look)));
        assert_eq!(format!("{:?}", first(&mut call, OLD)), format!("{expected:?}"));
    }
    assert!(matches!(first(&mut save(true), OLD), First::Refuse(_)));
}

/// A factory that keeps one draft and remembers which calls came.
struct Kept {
    draft: Draft,
    calls: Mutex<Vec<String>>,
}

impl Factory for Kept {
    fn call(&self, call: Call, answer: Answer) {
        self.calls.lock().unwrap().push(call.name());
        answer(match call {
            Call::Drafts(_) => Content::of(&Some(vec![self.draft.clone()])).ok(),
            _ => Content::of(&()).ok(),
        });
    }

    fn client_left(&self, _client: u64) {}
}

fn answered(kept: Draft, sent: Call) -> (Reply, usize) {
    let hub = Hub::new("0", |_| {});
    let factory = Arc::new(Kept {
        draft: kept,
        calls: Mutex::default(),
    });
    hub.set_factory(factory.clone());
    let (tell, told) = mpsc::channel();
    let answer = Box::new(move |reply| tell.send(reply).unwrap());
    call(&hub, &Seats::new(1), sent, OLD, answer);
    let reply = told.recv_timeout(Duration::from_secs(10)).unwrap();
    let calls = factory.calls.lock().unwrap().len();
    (reply, calls)
}

#[test]
fn an_older_client_neither_changes_nor_starts_a_draft_with_services() {
    for call in [save(false), starts(false)] {
        let (reply, calls) = answered(draft(true), call.clone());
        assert!(matches!(reply, Reply::Refused(_)));
        assert_eq!(calls, 1, "only the question for the drafts");
        let (reply, calls) = answered(draft(false), call);
        assert!(matches!(reply, Reply::Answer(_)));
        assert_eq!(calls, 2);
    }
}
