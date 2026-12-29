//! How the server ended a command of the iPhone, which its receipt tells, and on whose behalf it carried it out.

use ide_companion::{Action, Detail};
use ide_server_agents::sessions;
use ide_session::Reply as SessionReply;
use ide_thread::actor::Actor;
use ide_wire::refusal;
use splat_i18n::t;

/// How a command ended, which its receipt tells the iPhone.
#[derive(Debug, Clone, PartialEq)]
pub enum Handled {
    /// Carried out.
    Done,
    /// Carried out, with what it fetched.
    Detail(Detail),
    /// Carried out, with what it fetched and the file that goes with it as its asset.
    DetailAsset(Detail, std::path::PathBuf),
    /// Not carried out, with why in one sentence.
    Refused(String),
    /// Maybe carried out, with why that is open; the receipt is a refusal marked unclear, so the iPhone sends the
    /// command again only under its id.
    Unclear(String),
    /// Nothing to answer, as for what only says which sessions an iPhone shows.
    Silent,
    /// Not carried out for a passing reason, as the server could not keep a prompt; the receipt is a refusal, and the
    /// command's id is not kept, so it may come again under it.
    NotRun(String),
    /// For the Mac client of hub connection `connection`, with the action readdressed to its ids.
    Forward { connection: u64, action: Action },
}

/// Whose action the server carries out, and under which id.
pub struct By<'a> {
    /// The id of the iPhone's command, under which a new thread or terminal opens once and a prompt is kept.
    pub key: Option<&'a str>,
    pub actor: Actor,
    /// When the iPhone sent it, in milliseconds since 1970, where that is known.
    pub sent: Option<f64>,
    /// Whether it came by speech, which may do no more than [`ide_companion::spoken`] lets it.
    pub spoken: bool,
}

pub fn refused(why: &str) -> Handled {
    Handled::Refused(why.to_owned())
}

/// The answer to a command by speech that only a hand on the screen may give.
pub(crate) fn on_screen() -> Handled {
    refused(t("Das geht nur am Bildschirm."))
}

/// The answer to a command whose outcome is unknown, as when the agent's answer did not come in time; the command may
/// have taken effect, so the session is not called gone.
pub fn unknown() -> Handled {
    Handled::Unclear(t("Ob der Befehl ausgeführt wurde, ist unklar.").to_owned())
}

/// The answer to a command for a session or terminal that ended.
pub(crate) fn gone() -> Handled {
    refused(no_longer_there())
}

pub(crate) fn no_longer_there() -> &'static str {
    t("Die Sitzung gibt es auf dem Server nicht mehr.")
}

/// The answer to a prompt or another command as session `id` took it, `took` telling a reply that carried it out; a
/// session that ended or did not start again refuses, one whose answer did not come is unknown.
pub(crate) fn took_by(asked: sessions::Asked, took: impl FnOnce(&SessionReply) -> bool) -> Handled {
    match asked {
        sessions::Asked::Reply(reply) if took(&reply) => Handled::Done,
        sessions::Asked::Reply(reply) if matches!(*reply, SessionReply::Sent(Err(ide_session::SendError::Ended))) => {
            refused(t("Die Sitzung ist beendet."))
        }
        sessions::Asked::Reply(_) => refused(t("Der Agent hat den Befehl nicht angenommen.")),
        sessions::Asked::NotRun(why) if why.is(refusal::NOT_WOKEN) => {
            refused(t("Der Agent ist auf dem Server nicht gestartet."))
        }
        sessions::Asked::NotRun(why) if why.passing => Handled::NotRun(why.reason),
        sessions::Asked::NotRun(_) => refused(t("Der Agent hat den Befehl nicht angenommen.")),
        sessions::Asked::Gone => gone(),
        sessions::Asked::Unknown => unknown(),
    }
}
