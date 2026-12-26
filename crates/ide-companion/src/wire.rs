//! What a server and its clients say about the phone and about the windows of a desktop client, each as an add-on of
//! their protocol with a name of its own (`phone` and `window`, docs/phase-32.md, E483): the protocol's core carries
//! these methods, such as `phone/snapshot`, without knowing them.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{Action, Command, Report};

/// The code of the refusal of a [`PhoneCall::Command`] whose action the server does not know.
pub const UNKNOWN_COMMAND: &str = "unknown_command";

/// What a client asks the add-on `phone` of a server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum PhoneCall {
    /// What the server runs, as a [`crate::Snapshot`].
    Snapshot,
    /// The thread of agent session `session`, named as the snapshot names it, as a [`crate::ThreadView`].
    Thread { session: String },
    /// Carries out a command of the phone once; answered with [`crate::Answered`].
    Command(Command),
    /// Whether the server writes what it runs to the phone's cloud, by the prefix of its ids while it does.
    Bridge,
}

/// What a server tells or asks a client that can `phone`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum PhoneEvent {
    /// Whether the server writes to the phone's cloud changed.
    Bridge { on: bool },
    /// Asks the client to carry out the phone's `action`, sent as its command `command`, with a window only the client
    /// has; answered with [`crate::Forwarded`].
    Carry {
        action: Action,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
}

/// What a client tells the add-on `window` of a server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum WindowCall {
    /// The windows of the client as they are now.
    Report(Report),
}

/// What a server tells or asks a client that can `window`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum WindowEvent {
    /// The server lost what a client said of its windows, so each says it again with [`WindowCall::Report`].
    ReportAgain,
    /// Asks for the problems the client's editor knows in the folder `folder`, of the file `path` alone when it is
    /// given.
    Diagnostics {
        #[serde(rename = "folder")]
        root: PathBuf,
        path: Option<PathBuf>,
    },
    /// Asks whether an editor of the client shows the file at `path`, a resolved path, with changes not saved yet. A
    /// client that does not know the question gives no answer.
    Unsaved { path: PathBuf },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).unwrap()
    }

    #[test]
    fn the_addons_speak_as_methods_with_their_params() {
        assert_eq!(json(&PhoneCall::Snapshot), r#"{"method":"snapshot"}"#);
        let session = "mac-a1".to_owned();
        assert_eq!(
            json(&PhoneCall::Thread { session }),
            r#"{"method":"thread","params":{"session":"mac-a1"}}"#
        );
        assert_eq!(
            json(&PhoneEvent::Bridge { on: true }),
            r#"{"method":"bridge","params":{"on":true}}"#
        );
        assert_eq!(json(&WindowEvent::ReportAgain), r#"{"method":"report_again"}"#);
        let asked = WindowEvent::Diagnostics {
            root: "/w".into(),
            path: None,
        };
        assert_eq!(
            json(&asked),
            r#"{"method":"diagnostics","params":{"folder":"/w","path":null}}"#
        );
        let path = "/w/a.rs".into();
        assert_eq!(
            json(&WindowEvent::Unsaved { path }),
            r#"{"method":"unsaved","params":{"path":"/w/a.rs"}}"#
        );
    }
}
