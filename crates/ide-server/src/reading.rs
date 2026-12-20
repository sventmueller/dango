//! Which calls only read, so that an answer the connection has no room for now becomes a refusal the client asks again
//! after (E471, E473); one of a call that changed something ends the connection, as a refusal would say it did not run.

use ide_session::{Command, HandleCall};
use ide_wire::Call;

/// The longest command or handle call looked into; those that only read carry no payload.
const SHORT: usize = 16 * 1024;

/// Whether asking `call` again instead of reading its answer loses nothing.
pub(crate) fn may_come_again(call: &Call) -> bool {
    match call {
        Call::SessionList => true,
        Call::Session { command, .. } => {
            command.text().len() <= SHORT && command.read::<Command>().is_ok_and(|command| command.reads())
        }
        Call::SessionHandle { call, .. } => {
            call.text().len() <= SHORT && call.read::<HandleCall>().is_ok_and(|call| call.reads())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use ide_session::Command;
    use ide_wire::Content;
    use ide_wire::capability::ORDERS;

    use super::*;

    fn session(command: &Command) -> Call {
        Call::Session {
            id: 7,
            command: Content::of(command).unwrap(),
            once: None,
        }
    }

    fn factory(call: &ide_leitstand::wire::Call) -> Call {
        Call::Addon {
            addon: ORDERS.to_owned(),
            call: Content::of(call).unwrap(),
        }
    }

    #[test]
    fn only_what_reads_may_be_refused_for_want_of_room() {
        use ide_leitstand::wire::Call as FactoryCall;
        let open = Command::Open("feed".into());
        for call in [
            session(&open),
            session(&Command::Read(Vec::new())),
            session(&Command::Thread),
            Call::SessionList,
        ] {
            assert!(may_come_again(&call), "{call:?}");
        }
        let prompt = Command::Send(ide_session::Prompt::new("x"));
        for call in [
            session(&prompt),
            session(&Command::StopTurn),
            factory(&FactoryCall::Running),
            Call::EndSession { id: 7 },
            Call::Addon {
                addon: ide_wire::capability::PHONE.to_owned(),
                call: Content::of(&ide_companion::wire::PhoneCall::Snapshot).expect("serializes"),
            },
        ] {
            assert!(!may_come_again(&call), "{call:?}");
        }
    }
}
