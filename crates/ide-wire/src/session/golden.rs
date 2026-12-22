//! The goldens of the methods on a session: each as a request whose params stand for what the session's call carries,
//! so a method that is renamed or whose params move is noticed.

use serde_json::{Value, json};

use super::{Kind, MANAGE, VERBS, Verb};
use crate::golden::Goldens;
use crate::{Call, Content, Incoming, Message};

/// The call of `verb` with the field `a` where it carries something.
fn nested(verb: &Verb) -> Value {
    let mut variants = verb.call.rsplit('.');
    let last = variants.next().unwrap_or_default();
    let first = if verb.alone {
        json!(last)
    } else {
        json!({last: {"a": 1}})
    };
    variants.fold(first, |call, outer| match outer {
        MANAGE => json!({outer: {"place": {"folder": "/home/ada/garden"}, "call": call}}),
        outer => json!({outer: call}),
    })
}

#[test]
fn every_method_on_a_session_keeps_its_form_on_the_wire() {
    let mut goldens = Goldens::new("verb");
    for verb in VERBS {
        let (kind, call) = (
            match verb.kind {
                Kind::Command => "command",
                Kind::Agent => "agent",
            },
            Content::of(&nested(verb)).unwrap(),
        );
        let (id, once) = (4001, Some("1797684033120-81c3".to_owned()));
        let call = match verb.kind {
            Kind::Command => Call::Session {
                id,
                command: call,
                once,
            },
            Kind::Agent => Call::SessionHandle { id, call, once },
        };
        let name = format!("{kind}.{}", verb.call);
        let Ok(body) = (Message::Call { id: 7, call }).to_body() else {
            goldens.fail(&name, "cannot be written");
            continue;
        };
        let golden = goldens.check(&name, &body);
        let again = match Incoming::read(&golden) {
            Incoming::Call { id: 7, call: Ok(read) } => (Message::Call { id: 7, call: read }).to_body().ok(),
            _ => None,
        };
        if again.as_ref() != Some(&golden) {
            goldens.fail(&name, "is written otherwise once read");
        }
    }
    goldens.finish();
}
