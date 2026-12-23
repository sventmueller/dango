//! Why a call was refused, told by an open code beside the user's words (docs/phase-32.md, E481): the code and
//! [`Refusal::passing`] decide what a client does next, the words are only shown.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// The client and the server share no protocol; with [`BAD_HELLO`] the only refusals that mean another version.
pub const NO_COMMON_PROTOCOL: &str = "no_common_protocol";
/// The server cannot read the client's hello.
pub const BAD_HELLO: &str = "bad_hello";
/// The call came before the handshake, or a second hello after it.
pub const OUT_OF_TURN: &str = "out_of_turn";
/// The frame holds no message of the protocol.
pub const INVALID: &str = "invalid";
/// The frame holds no JSON.
pub const NO_JSON: &str = "no_json";
/// The server does not know the call, the session command or the add-on.
pub const UNKNOWN: &str = "unknown";
/// The server knows the call but could not read what it carries.
pub const MALFORMED: &str = "malformed";
/// The call may not come over the network.
pub const LOCAL_ONLY: &str = "local_only";
/// The call or its answer is larger than the connection carries.
pub const TOO_LARGE: &str = "too_large";

/// The call of that client's id still runs; asking again under the same id gets its answer once it has one.
pub const RUNNING: &str = "running";
/// The server does not know the id [`crate::Call::After`] asked for: the call did not reach it, or did not run and may
/// be sent.
pub const UNHEARD: &str = "unheard";
/// Whether the call took effect is unknown.
pub const UNCLEAR: &str = "unclear";

/// What the call names is not there, or no more.
pub const GONE: &str = "gone";
/// The user took the access of the device after the call was allowed.
pub const REVOKED: &str = "revoked";
/// The list moved past the revision the call saw, so nothing changed; [`REVISION`] says where it is now.
pub const OUTDATED: &str = "outdated";
/// Work runs that the call would end; [`WORK`] names it.
pub const IN_USE: &str = "in_use";
/// The user did not trust the folder, so nothing starts in it.
pub const UNTRUSTED: &str = "untrusted";
/// The agent or the program did not start.
pub const NOT_STARTED: &str = "not_started";
/// The call did not succeed, for a reason only its words tell; where an agent said no, its own error stands beside them
/// as the detail [`crate::stored_reply::WHY`].
pub const FAILED: &str = "failed";
/// The folder is not there, or not one the server opens.
pub const NO_FOLDER: &str = "no_folder";

/// The queue of the server's agents is full.
pub const BUSY: &str = "busy";
/// The server's agents stopped before the call ran.
pub const NOT_RUN: &str = "not_run";
/// The server's agents could not start.
pub const NO_WORKER: &str = "no_worker";
/// The released session did not start again.
pub const NOT_WOKEN: &str = "not_woken";
/// The server remembers as many calls as it may.
pub const CALLS_FULL: &str = "calls_full";
/// The server could not note the call on its disk.
pub const CALLS_UNKEPT: &str = "calls_unkept";
/// As many prompts wait on the server as it keeps.
pub const PROMPTS_FULL: &str = "prompts_full";
/// The server could not keep the prompt on its disk.
pub const PROMPTS_UNKEPT: &str = "prompts_unkept";

/// The detail of a [`NO_COMMON_PROTOCOL`] refusal: the `oldest` and the `newest` the server speaks.
pub const PROTOCOLS: &str = "protocols";
/// The detail of an [`OUTDATED`] refusal: the list's revision now.
pub const REVISION: &str = "revision";
/// The detail of an [`IN_USE`] refusal: the names of what runs.
pub const WORK: &str = "work";

/// The detail of an [`IN_USE`] refusal: whether more may run than [`WORK`] names.
pub const UNSURE: &str = "unsure";

/// The codes of calls that may get another answer when they come again under the same id.
const PASSING: [&str; 9] = [
    RUNNING,
    BUSY,
    NOT_RUN,
    NO_WORKER,
    NOT_WOKEN,
    CALLS_FULL,
    CALLS_UNKEPT,
    PROMPTS_FULL,
    PROMPTS_UNKEPT,
];

/// The words of the codes that mean the same wherever they are given.
const WORDS: [(&str, &str); 7] = [
    (BUSY, "the server's agents are busy; the call did not run"),
    (
        NOT_RUN,
        "the server's agents stopped before the call ran; it did not run",
    ),
    (NO_WORKER, "the server's agents could not start; the call did not run"),
    (NOT_WOKEN, "the released session did not start again"),
    (
        UNCLEAR,
        "the server's agents stopped while the call ran; whether it took effect is unknown, so it is not run again",
    ),
    (RUNNING, "the call still runs"),
    (UNHEARD, "the server does not know this call"),
];

/// The JSON-RPC number of a frame that holds no JSON.
const PARSE_ERROR: i64 = -32700;
/// The JSON-RPC number of a frame that holds no request.
const INVALID_REQUEST: i64 = -32600;
/// The JSON-RPC number of a method that is not there.
const METHOD_NOT_FOUND: i64 = -32601;
/// The JSON-RPC number of params that do not fit the method.
const INVALID_PARAMS: i64 = -32602;
/// The number of every refusal of the protocol's own, which its code tells apart.
const REFUSED: i64 = -32000;

/// Why a call was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    /// The reason in the user's words.
    pub reason: String,
    /// The reason's open name; a client that does not know it shows the words.
    #[serde(default = "failed")]
    pub code: String,
    /// The same call under the same id may get another answer later; every other refusal is final.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub passing: bool,
    /// What the code says more, by name, such as [`REVISION`].
    #[serde(flatten)]
    pub details: Box<Map<String, Value>>,
}

fn failed() -> String {
    FAILED.to_owned()
}

impl Refusal {
    /// A refusal of the code `code` for `reason`.
    pub fn coded(code: &str, reason: impl Into<String>) -> Refusal {
        Refusal {
            reason: reason.into(),
            code: code.to_owned(),
            passing: PASSING.contains(&code),
            details: Box::default(),
        }
    }

    /// A refusal of one of the codes that have words of their own.
    pub fn of(code: &str) -> Refusal {
        let words = WORDS.iter().find(|(known, _)| *known == code);
        Refusal::coded(code, words.map_or(code, |(_, words)| *words))
    }

    /// The refusal of a change that saw a list which is at `revision` now.
    pub fn outdated(revision: u64) -> Refusal {
        Refusal::coded(OUTDATED, "the list changed meanwhile").with(REVISION, revision)
    }

    /// The refusal of a call that would end `work`.
    pub fn in_use(work: Vec<String>) -> Refusal {
        let names = work.join(", ");
        Refusal::coded(IN_USE, format!("still running: {names}")).with(WORK, work)
    }

    /// This with the detail `name`.
    #[must_use]
    pub fn with(mut self, name: &str, value: impl Into<Value>) -> Refusal {
        self.details.insert(name.to_owned(), value.into());
        self
    }

    /// The detail `name`, where it is there and fits.
    pub fn detail<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        self.details.get(name).and_then(|value| T::deserialize(value).ok())
    }

    /// The refusal `error` stands for, where it is one.
    pub fn of_error(error: &std::io::Error) -> Option<&Refusal> {
        error.get_ref()?.downcast_ref()
    }

    /// Whether its code is `code`.
    pub fn is(&self, code: &str) -> bool {
        self.code == code
    }
}

impl From<String> for Refusal {
    /// The refusal of a reason no client acts on, as [`FAILED`].
    fn from(reason: String) -> Refusal {
        Refusal::coded(FAILED, reason)
    }
}

impl From<&str> for Refusal {
    fn from(reason: &str) -> Refusal {
        Refusal::from(reason.to_owned())
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Refusal {}

impl From<Refusal> for std::io::Error {
    /// The error of a call over a stream the server refused, which [`Refusal::of_error`] finds again.
    fn from(refusal: Refusal) -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::PermissionDenied, refusal)
    }
}

/// A refusal as the `error` of a JSON-RPC response.
#[derive(Serialize, Deserialize)]
pub(crate) struct RpcError {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    message: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "data_or_none")]
    data: Option<Data>,
}

/// The data of an error, `None` where another JSON-RPC side put something else there.
fn data_or_none<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Data>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).ok())
}

#[derive(Serialize, Deserialize)]
struct Data {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    passing: bool,
    #[serde(flatten)]
    details: Box<Map<String, Value>>,
}

impl From<&Refusal> for RpcError {
    fn from(refusal: &Refusal) -> RpcError {
        let number = match refusal.code.as_str() {
            NO_JSON => PARSE_ERROR,
            INVALID | OUT_OF_TURN => INVALID_REQUEST,
            UNKNOWN => METHOD_NOT_FOUND,
            MALFORMED | BAD_HELLO => INVALID_PARAMS,
            _ => REFUSED,
        };
        let data = Data {
            code: Some(refusal.code.clone()),
            passing: refusal.passing,
            details: refusal.details.clone(),
        };
        RpcError {
            code: number,
            message: refusal.reason.clone(),
            data: Some(data),
        }
    }
}

impl From<RpcError> for Refusal {
    /// The refusal a peer gave; one that says only the JSON-RPC number is known by it.
    fn from(error: RpcError) -> Refusal {
        let by_number = match error.code {
            PARSE_ERROR => NO_JSON,
            INVALID_REQUEST => INVALID,
            METHOD_NOT_FOUND => UNKNOWN,
            INVALID_PARAMS => MALFORMED,
            _ => FAILED,
        };
        let data = error.data.unwrap_or(Data {
            code: None,
            passing: false,
            details: Box::default(),
        });
        Refusal {
            reason: error.message,
            code: data.code.unwrap_or_else(|| by_number.to_owned()),
            passing: data.passing,
            details: data.details,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sent(refusal: &Refusal) -> Value {
        serde_json::to_value(RpcError::from(refusal)).unwrap()
    }

    fn came(error: Value) -> Refusal {
        serde_json::from_value::<RpcError>(error).unwrap().into()
    }

    #[test]
    fn a_refusal_is_a_json_rpc_error_whose_data_decides() {
        let busy = Refusal::coded(BUSY, "Der Server ist beschäftigt.");
        let error = json!({
            "code": -32000,
            "message": "Der Server ist beschäftigt.",
            "data": {"code": "busy", "passing": true},
        });
        assert_eq!(sent(&busy), error);
        assert_eq!(came(error), busy);
        for (code, number) in [
            (NO_JSON, -32700),
            (INVALID, -32600),
            (UNKNOWN, -32601),
            (MALFORMED, -32602),
            (GONE, -32000),
        ] {
            let refusal = Refusal::of(code);
            assert_eq!(sent(&refusal)["code"], number, "{code}");
            assert_eq!(came(sent(&refusal)), refusal, "{code}");
        }
    }

    #[test]
    fn details_stand_beside_the_code() {
        let outdated = Refusal::outdated(7);
        assert_eq!(sent(&outdated)["data"], json!({"code": "outdated", "revision": 7}));
        assert_eq!(came(sent(&outdated)).detail::<u64>(REVISION), Some(7));
        let used = Refusal::in_use(vec!["Build".into()]);
        assert_eq!(
            came(sent(&used)).detail::<Vec<String>>(WORK),
            Some(vec!["Build".into()])
        );
        assert_eq!(used.detail::<u64>(WORK), None, "of another form");
    }

    #[test]
    fn a_refusal_of_another_json_rpc_side_is_known_by_its_number() {
        let unknown = came(json!({"code": -32601, "message": "no such method"}));
        assert!(unknown.is(UNKNOWN));
        for other in [
            json!({"message": "no"}),
            json!({"code": 12, "message": "no", "data": "text"}),
        ] {
            assert_eq!(came(other), Refusal::from("no"));
        }
        let own = came(json!({"code": 12, "message": "no"}));
        assert!(own.is(FAILED) && !own.passing, "any other is final");
        assert_eq!(
            sent(&Refusal::from("x")),
            json!({"code": -32000, "message": "x", "data": {"code": "failed"}})
        );
    }

    #[test]
    fn a_code_this_build_does_not_know_is_final_unless_it_says_that_it_passes() {
        let newer = came(json!({"code": -32000, "message": "Morgen.", "data": {"code": "resting", "until_ms": 5}}));
        assert!(newer.is("resting") && !newer.passing);
        assert_eq!(newer.detail::<u64>("until_ms"), Some(5), "what it says more is kept");
        assert!(came(json!({"code": -32000, "message": "", "data": {"code": "resting", "passing": true}})).passing);
    }
}
