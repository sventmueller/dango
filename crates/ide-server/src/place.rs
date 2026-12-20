//! Where a message stands among those that wait to be sent (E470): a sign of life, the server's status and what stops or
//! answers an agent go before large messages that wait, and everything about one session stays in its order, as reading
//! again relies on it: the answer of a read and the news of the session after it, and the session's commands.

use ide_rpc::Place;
use ide_session::Command;
use ide_wire::{Call, Event};

/// The longest command looked into; a longer one waits its turn, as it would hold up others itself.
const SHORT: usize = 16 * 1024;

/// The place of `call`, or of its answer, among the messages that otherwise go to `base`.
fn within(base: Place, call: &Call) -> Place {
    let (line, urgent) = match call {
        Call::Hello(_) | Call::Ping | Call::Status => (None, true),
        Call::EndSession { id } => (Some(*id), true),
        Call::Session { id, command, .. } => {
            let urgent =
                command.text().len() <= SHORT && command.read::<Command>().is_ok_and(|command| command.is_urgent());
            (Some(*id), urgent)
        }
        Call::SessionHandle { id, .. } => (Some(*id), false),
        _ => (None, false),
    };
    let place = if urgent { Place::control().urgent() } else { base };
    line.map_or(place, |line| place.in_line(line))
}

/// Where the client sends `call`; what ends or answers something has room of its own.
pub(crate) fn of_call(call: &Call) -> Place {
    match call {
        Call::CloseTerminal { .. } => Place::control(),
        call => within(Place::ordinary(), call),
    }
}

/// Where the server sends the answer to `call`.
pub(crate) fn of_answer(call: &Call) -> Place {
    within(Place::control(), call)
}

/// Where the server sends `event`.
pub(crate) fn of_event(event: &Event) -> Place {
    match event {
        Event::SessionFed { id } => Place::ordinary().in_line(*id),
        _ => Place::ordinary(),
    }
}

#[cfg(test)]
mod tests {
    use ide_wire::Content;

    use super::*;

    fn addon(addon: &str, call: Content) -> Call {
        let addon = addon.to_owned();
        Call::Addon { addon, call }
    }

    fn session(command: &Command) -> Call {
        Call::Session {
            id: 7,
            command: Content::of(command).unwrap(),
            once: Some("c".into()),
        }
    }

    #[test]
    fn stopping_answering_and_signs_of_life_are_urgent_and_a_session_keeps_its_line() {
        let urgent = Place::control().urgent();
        for call in [Call::Ping, Call::Status] {
            assert_eq!((of_call(&call), of_answer(&call)), (urgent, urgent));
        }
        let answer = Command::AnswerPermission {
            request: "r".into(),
            answer: ide_session::PermissionReply::allow(),
        };
        for command in [Command::StopTurn, Command::StopTask("t".into()), answer] {
            let call = session(&command);
            assert_eq!(
                (of_call(&call), of_answer(&call)),
                (urgent.in_line(7), urgent.in_line(7))
            );
        }
        let prompt = session(&Command::Send(ide_session::Prompt::new("x")));
        assert_eq!(of_call(&prompt), Place::ordinary().in_line(7));
        assert_eq!(of_answer(&prompt), Place::control().in_line(7));
        assert_eq!(
            of_answer(&session(&Command::Read(Vec::new()))),
            Place::control().in_line(7)
        );
        assert_eq!(of_event(&Event::SessionFed { id: 7 }), Place::ordinary().in_line(7));
    }

    #[test]
    fn what_tells_the_server_of_windows_keeps_its_order() {
        let report = of_call(&addon(
            "window",
            Content::of(&serde_json::json!({"method": "report", "params": {}})).unwrap(),
        ));
        assert_eq!(report, Place::ordinary());
        assert_eq!(of_event(&Event::Ending), Place::ordinary());
    }
}
