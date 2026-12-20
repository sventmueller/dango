//! Replies on the server's disk: written as [`Reply`] itself is, and read also as 1.0.48 wrote them, under the tag
//! `reply` with what a session answered as JSON text.

use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

use crate::{Content, Refusal, Reply, TabEntry, refusal};

/// The detail of a [`refusal::NOT_STARTED`] refusal with the agent's own error.
pub const WHY: &str = "why";

/// The replies 1.0.48 kept.
#[derive(Deserialize)]
#[serde(tag = "reply", content = "with", rename_all = "snake_case")]
enum Older {
    Done,
    Refused { reason: String },
    Unclear { reason: String },
    Answer(Option<String>),
    Tab(Box<TabEntry>),
}

impl Older {
    fn into_reply(self) -> serde_json::Result<Reply> {
        /// How a start was answered.
        #[derive(Deserialize)]
        enum Started {
            Ok(u64),
            Err(serde_json::Value),
        }
        Ok(match self {
            Older::Done => Reply::Done,
            Older::Refused { reason } => Reply::refused(reason),
            Older::Unclear { reason } => Reply::refused_as(refusal::UNCLEAR, reason),
            Older::Tab(tab) => Reply::Tab(*tab),
            Older::Answer(None) => Reply::refused_as(refusal::GONE, "the session is gone"),
            Older::Answer(Some(text)) => match serde_json::from_str(&text) {
                Ok(Started::Ok(session)) => Reply::Started { session },
                Ok(Started::Err(why)) => {
                    let refusal = Refusal::coded(refusal::NOT_STARTED, "the session did not start");
                    Reply::Refused(refusal.with(WHY, why))
                }
                Err(_) => Reply::Answer(Some(Content::from_text(text)?)),
            },
        })
    }
}

/// Reads a kept reply, `None` for that of a call that still ran.
pub fn reply<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Reply>, D::Error> {
    let Some(json) = Option::<Box<RawValue>>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let read =
        serde_json::from_str::<Reply>(json.get()).or_else(|error| match serde_json::from_str::<Older>(json.get()) {
            Ok(older) => older.into_reply(),
            Err(_) => Err(error),
        });
    read.map(Some).map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use serde_json::json;

    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Entry {
        #[serde(deserialize_with = "reply")]
        reply: Option<Reply>,
    }

    fn read(json: &serde_json::Value) -> Option<Reply> {
        serde_json::from_str::<Entry>(&json.to_string()).unwrap().reply
    }

    #[test]
    fn a_reply_is_kept_as_it_is() {
        for kept in [
            Reply::Done,
            Reply::Started { session: 4 },
            Reply::Terminal(crate::OpenedTerminal { id: 3, pid: 9 }),
            Reply::Answer(Content::of(&json!({"a": 1})).ok()),
            Reply::Answer(Content::of("{\"Ok\":4}").ok()),
            Reply::Refused(Refusal::outdated(3)),
        ] {
            let entry = serde_json::to_value(Entry {
                reply: Some(kept.clone()),
            });
            assert_eq!(read(&entry.unwrap()), Some(kept));
        }
        assert_eq!(read(&json!({"reply": null})), None);
    }

    #[test]
    fn what_1_0_48_kept_reads_as_what_it_means_now() {
        let older = |reply: serde_json::Value| read(&json!({"reply": reply})).unwrap();
        assert_eq!(older(json!({"reply": "done"})), Reply::Done);
        assert_eq!(
            older(json!({"reply": "answer", "with": "{\"sent\":{\"Ok\":3}}"})),
            Reply::Answer(Content::of(&json!({"sent": {"Ok": 3}})).ok())
        );
        assert_eq!(
            older(json!({"reply": "answer", "with": "{\"Ok\":281474976710657}"})),
            Reply::Started {
                session: crate::SERVER_SESSIONS + 1
            }
        );
        let failed = older(json!({"reply": "answer", "with": "{\"Err\":{\"NotFound\":\"/bin/claude\"}}"}));
        let Reply::Refused(why) = &failed else {
            panic!("a start that failed is refused: {failed:?}");
        };
        assert!(why.is(refusal::NOT_STARTED));
        assert_eq!(why.details[WHY], json!({"NotFound": "/bin/claude"}));
        assert!(older(json!({"reply": "unclear", "with": {"reason": "r"}})).is_refused_as(refusal::UNCLEAR));
        let tab = older(json!({"reply": "tab", "with": {
            "id": "t", "kind": "agent", "title": "T", "trusted": true, "key": "k"}}));
        assert!(matches!(tab, Reply::Tab(tab) if tab.id == "t" && tab.once.as_deref() == Some("k")));
    }
}
