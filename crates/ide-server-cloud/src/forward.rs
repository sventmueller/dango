//! What only a Mac client can do for the iPhone, handed to that client.

use std::sync::mpsc;
use std::time::Duration;

use ide_companion::wire::PhoneEvent;
use ide_companion::{Action, Detail, Forwarded, Outcome, from_json};
use ide_server_agents::sessions;
use ide_wire::Content;
use ide_wire::capability::PHONE;
use splat_i18n::t;

use super::commands::{self, Handled};
use super::companion::Identity;
use super::{Host, snapshot};

/// How long a Mac client may take for a command handed to it, as long as a push may.
pub(super) const FORWARD_WAIT: Duration = Duration::from_secs(120);

/// Hands `action` of the iPhone's command `command`, addressed with the client's ids, to the Mac client of hub
/// connection `connection` and waits for its answer; a terminal it opened is named back as the iPhone knows it.
pub(crate) fn forward(hub: &dyn Host, identity: &Identity, connection: u64, action: Action, command: &str) -> Handled {
    let Some(client) = hub.connected().get(connection) else {
        return commands::refused(t("Dafür muss Dango auf dem Mac geöffnet sein."));
    };
    let asked = Content::of(&PhoneEvent::Carry {
        action,
        command: Some(command.to_owned()),
    });
    let Ok(asked) = asked else {
        return commands::refused(t("Dafür muss Dango auf dem Mac geöffnet sein."));
    };
    let (tell, heard) = mpsc::channel();
    let answered = Box::new(move |answer| {
        let _ = tell.send(answer);
    });
    client.ask(PHONE, asked, FORWARD_WAIT, answered);
    let answer: Option<Content> = heard.recv().ok().flatten();
    let Some(forwarded) = answer.and_then(|answer| answer.read::<Forwarded>().ok()) else {
        // The Mac may have carried the command out before its answer was lost.
        return Handled::Unclear(t("Der Mac hat nicht rechtzeitig geantwortet.").to_owned());
    };
    let detail = forwarded.detail.as_deref().and_then(from_json::<Detail>);
    match (forwarded.outcome, detail) {
        (Outcome::Refused(why), _) if forwarded.unclear => Handled::Unclear(why),
        (Outcome::Refused(why), _) => Handled::Refused(why),
        (Outcome::Done, None) if forwarded.detail.is_some() => {
            commands::refused(t("Die Antwort des Macs ließ sich nicht lesen."))
        }
        (Outcome::Done, None) => Handled::Done,
        (Outcome::Done, Some(mut detail)) => {
            if let Detail::Text(tail) = &mut detail
                && let Some(session) = &tail.session
            {
                // Without an answer the tab goes by its client's id, which resolves to its session once one comes.
                let agents = sessions::running(hub.agents()).unwrap_or_default();
                tail.session = snapshot::shown_id(hub, &agents, &identity.ids(), session);
            }
            match forwarded.asset {
                Some(file) => Handled::DetailAsset(detail, file),
                None => Handled::Detail(detail),
            }
        }
    }
}
