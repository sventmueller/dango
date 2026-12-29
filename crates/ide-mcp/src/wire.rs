//! What a server and a client with windows say to each other in the add-on `tools`: the server hands on the calls only
//! the app can carry out, since the browser and the editor live there, and has it ask the user
//! where no thread shows a question.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What the server asks or tells the client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Errand {
    /// Carries a call out; answered with a [`crate::link::Outcome`].
    Carry(Carry),
    /// Asks the user; answered with a [`Verdict`].
    Ask(Ask),
    /// An event: nobody waits for errand `id` any more.
    Drop { id: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Carry {
    pub id: String,
    /// The key of the agent that calls, whose browser tab and code actions are its own.
    pub agent: String,
    pub tool: String,
    pub arguments: Value,
    /// The folder of the project the call is about.
    pub project: PathBuf,
    /// The folder the agent works in.
    pub cwd: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub id: String,
    /// The folder of the project it is about.
    pub project: PathBuf,
    pub title: String,
    pub detail: String,
    /// Whether the user can allow it for good.
    pub always: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Once,
    Always,
    No,
}

/// What the client asks the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// Whether the browser of `agent` may show pages of `origin`, for its errand `errand`; answered with a flag, once
    /// the user decided where `asks` and nothing says so yet.
    Site {
        agent: String,
        origin: String,
        errand: String,
        asks: bool,
    },
    /// Whether the browser of `agent` may give the page of `origin` the files it calls `files`, for its errand
    /// `errand`; the user is asked every time. Answered with a flag.
    Upload {
        agent: String,
        origin: String,
        files: Vec<String>,
        errand: String,
    },
    /// Whether the client runs language servers of its own for the project `folder`, by its path on the server's machine:
    /// once it is about to start the first and once the last ended. Before it is answered with a flag, the server has
    /// ended its own there, so that never two run at once.
    LanguageServers { folder: PathBuf, runs: bool },
    /// Takes back what the user allowed agents for good.
    Forget {},
}

/// How long the user has to answer a question a client shows.
pub const ANSWERING: std::time::Duration = std::time::Duration::from_secs(10 * 60);

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn errands_and_calls_keep_their_names_on_the_wire() {
        let ask = Errand::Ask(Ask {
            id: "1".into(),
            project: "/p".into(),
            title: "t".into(),
            detail: "d".into(),
            always: true,
        });
        let carry = Errand::Carry(Carry {
            id: "2".into(),
            agent: "a".into(),
            tool: "browser_open".into(),
            arguments: json!({}),
            project: "/p".into(),
            cwd: "/p".into(),
        });
        for (errand, wire) in [
            (
                ask,
                json!({"method": "ask", "params": {"id": "1", "project": "/p", "title": "t", "detail": "d", "always": true}}),
            ),
            (
                carry,
                json!({"method": "carry", "params": {"id": "2", "agent": "a", "tool": "browser_open", "arguments": {}, "project": "/p", "cwd": "/p"}}),
            ),
            (
                Errand::Drop { id: "3".into() },
                json!({"method": "drop", "params": {"id": "3"}}),
            ),
        ] {
            assert_eq!(serde_json::to_value(&errand).unwrap(), wire);
            assert_eq!(serde_json::from_value::<Errand>(wire).unwrap(), errand);
        }
        assert_eq!(
            serde_json::to_value(Call::Forget {}).unwrap(),
            json!({"method": "forget", "params": {}})
        );
        let upload = Call::Upload {
            agent: "a".into(),
            origin: "https://shop.example".into(),
            files: vec!["a.png".into()],
            errand: "2".into(),
        };
        assert_eq!(
            serde_json::to_value(upload).unwrap(),
            json!({"method": "upload", "params": {"agent": "a", "origin": "https://shop.example", "files": ["a.png"], "errand": "2"}})
        );
        let runs = Call::LanguageServers {
            folder: "/p".into(),
            runs: true,
        };
        assert_eq!(
            serde_json::to_value(runs).unwrap(),
            json!({"method": "language_servers", "params": {"folder": "/p", "runs": true}})
        );
        assert_eq!(serde_json::to_value(Verdict::Always).unwrap(), "always");
    }
}
