//! Why the server could not be reached, or gave no usable answer.

use ide_wire::{Behind, Refusal, Status, refusal};
use splat_i18n::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// The connection ended first.
    Closed,
    /// The deadline passed first.
    Expired,
    /// The server refused.
    Refused(Refusal),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::Closed => f.write_str("the server closed the connection"),
            CallError::Expired => f.write_str("the server did not answer in time"),
            CallError::Refused(why) => write!(f, "the server refused: {why}"),
        }
    }
}

impl std::error::Error for CallError {}

/// Why a call of [`crate::Client::ask`] got no answer it can use, told apart further than [`CallError`] (E428, E434).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskError {
    /// The call did not go out, so it did not reach the server: the connection was closed, or it still waited for
    /// earlier ones as its deadline passed and was taken back.
    NotSent,
    /// The connection ended after the call went out; whether it took effect is unknown.
    Closed,
    /// The deadline passed first; whether it took effect is unknown.
    Expired,
    /// The server refused.
    Refused(Refusal),
    /// The server does not take the call, as one of another version: [`refusal::UNKNOWN`] where it does not offer or
    /// know it, which says nothing of other calls, [`refusal::MALFORMED`] where it could not read it.
    Unsupported(Refusal),
    /// The server's answer could not be read here, as one of a newer server's.
    Unreadable(String),
}

impl std::fmt::Display for AskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AskError::NotSent => f.write_str("the connection to the server is closed"),
            AskError::Closed => CallError::Closed.fmt(f),
            AskError::Expired => CallError::Expired.fmt(f),
            AskError::Refused(why) => write!(f, "the server refused: {why}"),
            AskError::Unsupported(why) => write!(f, "the server does not take the call: {why}"),
            AskError::Unreadable(reason) => write!(f, "the server's answer cannot be read: {reason}"),
        }
    }
}

impl std::error::Error for AskError {}

impl From<AskError> for CallError {
    /// The error as a caller of [`crate::Client::call`] knows it: an answer that cannot be read counts as none in time.
    fn from(error: AskError) -> CallError {
        match error {
            AskError::NotSent | AskError::Closed => CallError::Closed,
            AskError::Expired | AskError::Unreadable(_) => CallError::Expired,
            AskError::Refused(why) => CallError::Refused(why),
            AskError::Unsupported(why) => CallError::Refused(why),
        }
    }
}

#[derive(Debug)]
pub enum ConnectError {
    /// The server's socket or address could not be reached, or the connection to it not be set up.
    Unreachable(std::io::Error),
    /// The server refused the handshake; [`ConnectError::is_of_another_version`] tells whether as another version.
    Refused(Refusal),
    /// The server is one of 1.0.48 that still runs after an update and has to restart, with what it says of itself;
    /// [`crate::handover`] asks it to.
    Older(Box<Status>),
    /// The connection ended, or stayed silent, before the handshake was done.
    Handshake(CallError),
    /// The server answered the handshake with something other than a welcome.
    NoWelcome,
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::Unreachable(error) => error.fmt(f),
            ConnectError::Refused(why) if self.is_of_another_version() => match self.behind() {
                Some(Behind::Client) => write!(f, "this program is older than the server, update it ({why})"),
                Some(Behind::Server) => write!(f, "the server is older than this program, update it there ({why})"),
                None => write!(f, "the server is of another version, update the older side ({why})"),
            },
            ConnectError::Refused(why) => write!(f, "the server refused: {why}"),
            ConnectError::Older(status) => write!(f, "the server still runs {} and has to restart", status.version),
            ConnectError::Handshake(error) => error.fmt(f),
            ConnectError::NoWelcome => f.write_str("no welcome"),
        }
    }
}

impl ConnectError {
    /// Whether the server runs and cannot talk to this client for its version, so that trying again changes nothing.
    pub fn is_of_another_version(&self) -> bool {
        match self {
            ConnectError::Refused(why) => why.is(refusal::NO_COMMON_PROTOCOL) || why.is(refusal::BAD_HELLO),
            ConnectError::Older(_) => true,
            ConnectError::Unreachable(_) | ConnectError::Handshake(_) | ConnectError::NoWelcome => false,
        }
    }

    /// The side that has to be updated; `None` where the two do not differ in their version or nobody said.
    pub fn behind(&self) -> Option<Behind> {
        match self {
            ConnectError::Refused(why) if self.is_of_another_version() => ide_wire::behind(why),
            ConnectError::Older(_) => Some(Behind::Server),
            _ => None,
        }
    }
}

impl std::error::Error for ConnectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConnectError::Unreachable(error) => Some(error),
            ConnectError::Handshake(error) => Some(error),
            ConnectError::Refused(_) | ConnectError::Older(_) | ConnectError::NoWelcome => None,
        }
    }
}

impl ide_core::explain::Explain for ConnectError {
    fn explain(&self) -> String {
        let text = match self {
            ConnectError::Unreachable(_) => t("Der Server ist nicht erreichbar."),
            ConnectError::Refused(_) if self.is_of_another_version() => match self.behind() {
                Some(Behind::Client) => t("Der Server ist neuer als diese App. Aktualisiere die App."),
                Some(Behind::Server) => t("Der Server ist älter als diese App. Aktualisiere den Server."),
                None => t("Der Server spricht eine andere Protokollversion als diese App."),
            },
            ConnectError::Refused(why) => return why.reason.clone(),
            ConnectError::Older(_) => {
                t("Das Update ist installiert, der Server läuft aber noch mit der alten Version.")
            }
            ConnectError::Handshake(CallError::Expired) => t("Der Server hat zu lange nicht geantwortet."),
            ConnectError::Handshake(_) | ConnectError::NoWelcome => t("Der Server antwortet nicht."),
        };
        text.to_string()
    }
}

impl From<std::io::Error> for ConnectError {
    fn from(error: std::io::Error) -> ConnectError {
        ConnectError::Unreachable(error)
    }
}
