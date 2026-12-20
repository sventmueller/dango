//! Whether a server and the app fit together, and which side the user has to update where they do not.

use std::io;

use ide_wire_net::dial::{Refusal, refusal};
use serde::Deserialize;
use splat_i18n::t;

use super::rounds::Routes;
use super::{OLDEST_PROTOCOL, PROTOCOL, Refused, Server, routes};

/// What the ids of a server without the add-on for the iPhone start with, whose terminals are only listed.
pub(super) const LISTED: &str = "direct:";

/// The code of a refusal where the two speak no common protocol, as `ide_wire::refusal` has it.
pub(super) const NO_COMMON_PROTOCOL: &str = "no_common_protocol";

/// Why such a server takes nothing.
pub(super) fn no_phone() -> &'static str {
    t("Der Server nimmt vom iPhone nichts an. Aktualisiere den Server.")
}

/// What a server that does not know this iPhone, as after it was revoked, means for the user.
pub(super) fn unpaired() -> &'static str {
    t("Der Server kennt dieses iPhone nicht. Kopple es in den Einstellungen unter „Server direkt“.")
}

/// Why a server could not be reached or paired with, in the user's words.
pub(super) fn words(error: &io::Error) -> String {
    if Refused::of(error).is_some() || error.kind() == io::ErrorKind::InvalidData {
        return error.to_string();
    }
    let words = match refusal(error) {
        Some(Refusal::Unpaired) => unpaired(),
        Some(Refusal::WrongCode) => t("Der Code stimmt nicht. Vergleiche ihn mit dem, den der Server zeigt."),
        Some(Refusal::NoCode) => t("Auf dem Server ist kein Kopplungscode offen. Lass dir dort einen neuen zeigen."),
        Some(Refusal::OtherCertificate) => t(
            "Der Server zeigt ein anderes Zertifikat als bei der Kopplung. Kopple ihn neu, wenn du ihn neu eingerichtet hast.",
        ),
        Some(Refusal::TooOld) => older_server(),
        None => t("Unter dieser Adresse antwortet kein Server. Prüfe Adresse, Port und Verbindung, etwa Tailscale."),
    };
    words.to_owned()
}

/// The protocols a server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(super) struct Protocols {
    oldest: u32,
    newest: u32,
}

fn older_server() -> &'static str {
    t("Der Server ist älter als diese App. Aktualisiere den Server.")
}

/// Which side has to be updated, where the server `refused` the app's version.
fn side(refused: &Refused) -> Option<&'static str> {
    match (refused.code.as_deref()?, refused.protocols) {
        (NO_COMMON_PROTOCOL, Some(server)) if server.oldest > PROTOCOL => {
            Some(t("Der Server ist neuer als diese App. Aktualisiere die App."))
        }
        (NO_COMMON_PROTOCOL, Some(server)) if server.newest < OLDEST_PROTOCOL => Some(older_server()),
        (NO_COMMON_PROTOCOL | "bad_hello", _) => {
            Some(t("Der Server spricht eine andere Protokollversion als diese App."))
        }
        _ => None,
    }
}

/// Why `server` did not welcome the app, noted in `routes` in the user's words where one of the two sides has to be
/// updated. A server of before protocol 6 hangs up on the greeting, and so does one that ends at this moment; only the
/// second time in a row tells them apart.
pub(super) fn greeted(routes: &mut Routes, server: &Server, error: io::Error) -> io::Error {
    let words = match Refused::of(&error) {
        Some(refused) => side(refused),
        None => (error.kind() == io::ErrorKind::UnexpectedEof && routes.hung_up_before(server)).then(older_server),
    };
    let Some(words) = words else { return error };
    routes.mismatched(server, words);
    let refused = Refused {
        reason: words.to_owned(),
        code: Some(NO_COMMON_PROTOCOL.to_owned()),
        // A hang-up is no answer, so what was to be sent may be tried again.
        passing: Refused::of(&error).is_none(),
        ..Refused::default()
    };
    refused.error()
}

/// Why the paired server with the ids `prefix` does not answer, as far as the app knows.
pub(crate) fn why_silent(prefix: &str) -> &'static str {
    (routes().turned_away(prefix)).unwrap_or_else(|| t("Der Server antwortet nicht."))
}

/// Why nothing for `target` is taken, where it belongs to a server without the add-on for the iPhone.
pub(crate) fn only_listed(target: &str) -> Option<&'static str> {
    target.starts_with(LISTED).then(no_phone)
}

/// Which side has to be updated before the newly paired `server` and the app at `version` can talk; `None` where they
/// can, or nobody can say now.
#[cfg(target_os = "ios")]
pub(crate) fn unfit(server: &Server, version: &str) -> Option<String> {
    match super::Connection::open(server, version) {
        Ok(connection) if connection.can.can(super::PHONE) => None,
        Ok(_) => Some(no_phone().to_owned()),
        Err(error) => Refused::of(&error)
            .filter(|refused| refused.code.as_deref() == Some(NO_COMMON_PROTOCOL))
            .map(|refused| refused.reason.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::refused_for_good;
    use super::*;

    fn server() -> Server {
        super::super::tests::server("box", 1)
    }

    fn refused(code: &str, protocols: Option<(u32, u32)>) -> io::Error {
        let refused = Refused {
            code: Some(code.to_owned()),
            protocols: protocols.map(|(oldest, newest)| Protocols { oldest, newest }),
            ..Refused::default()
        };
        refused.error()
    }

    #[test]
    fn the_side_to_update_is_the_one_whose_protocols_end_first() {
        let words = |error| greeted(&mut Routes::new(), &server(), error).to_string();
        let newer = words(refused("no_common_protocol", Some((PROTOCOL + 1, PROTOCOL + 2))));
        let older = words(refused("no_common_protocol", Some((1, OLDEST_PROTOCOL - 1))));
        assert!(newer.contains("Aktualisiere die App"), "{newer}");
        assert!(older.contains("Aktualisiere den Server"), "{older}");
        assert_ne!(words(refused("bad_hello", None)), "");
        assert_eq!(words(refused("busy", None)), "", "any other refusal stays as it came");
    }

    #[test]
    fn every_failure_to_reach_a_server_is_told_in_the_user_s_words() {
        let refusals = [
            Refusal::Unpaired,
            Refusal::WrongCode,
            Refusal::NoCode,
            Refusal::OtherCertificate,
            Refusal::TooOld,
        ];
        let mut told: Vec<String> = refusals
            .map(|refusal| words(&io::Error::new(io::ErrorKind::PermissionDenied, refusal)))
            .into();
        told.push(words(&io::ErrorKind::ConnectionRefused.into()));
        assert!(
            told.iter()
                .all(|words| words.contains("Server") && !words.contains("the ")),
            "{told:?}"
        );
        let refused = Refused {
            reason: "Der Server ist beschäftigt.".into(),
            ..Refused::default()
        };
        assert_eq!(words(&refused.error()), "Der Server ist beschäftigt.");
        told.sort();
        told.dedup();
        assert_eq!(told.len(), refusals.len() + 1, "each says something else");
    }

    #[test]
    fn a_server_that_hangs_up_once_may_just_be_ending() {
        let mut routes = Routes::new();
        let hung_up = || io::Error::new(io::ErrorKind::UnexpectedEof, "the server hung up");
        assert_eq!(
            greeted(&mut routes, &server(), hung_up()).to_string(),
            "the server hung up"
        );
        let again = greeted(&mut routes, &server(), hung_up());
        assert_eq!(again.to_string(), older_server());
        assert_eq!(refused_for_good(&again), None, "a prompt is tried again");
        let said = greeted(
            &mut Routes::new(),
            &server(),
            refused("no_common_protocol", Some((1, 1))),
        );
        assert_eq!(refused_for_good(&said), Some(older_server()));
        routes.answered("srv.1".into(), &server());
        assert_eq!(routes.turned_away("srv.1"), Some(older_server()));
        routes.reached(&server(), "box:7");
        assert_eq!(routes.turned_away("srv.1"), None, "it answered");
        assert_eq!(
            greeted(&mut routes, &server(), hung_up()).to_string(),
            "the server hung up"
        );
    }

    #[test]
    fn what_a_server_only_lists_is_told_apart_from_what_it_serves() {
        assert!(only_listed("direct:5f1c:t3").is_some());
        assert!(only_listed("srv.1-a3").is_none());
    }
}
