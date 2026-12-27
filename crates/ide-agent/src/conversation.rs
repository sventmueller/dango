//! The conversation as the agent keeps and stores it, the same for every provider; each wire module turns it into
//! its own request shape.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::provider::Wire;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The user, or the tool results the agent sends back.
    User,
    /// The model.
    Assistant,
}

/// One turn of the conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    /// What it holds, in order.
    pub content: Vec<Block>,
}

impl Message {
    pub fn user(text: &str) -> Message {
        Message {
            role: Role::User,
            content: vec![Block::text(text)],
        }
    }

    /// Its text blocks, joined.
    pub fn text(&self) -> String {
        self.content
            .iter()
            .filter_map(|block| match block {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    pub fn tool_uses(&self) -> impl Iterator<Item = (&str, &str, &Value)> {
        self.content.iter().filter_map(|block| match block {
            Block::ToolUse { id, name, input, .. } => Some((id.as_str(), name.as_str(), input)),
            _ => None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
        /// Gemini's signature of its reasoning, returned with the part it came on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    /// An image: one the user attached, or right after a tool result what the call returned beside its text.
    Image {
        /// Its type, such as `image/png`.
        media_type: String,
        /// Its bytes in base64.
        data: String,
    },
    /// The model's reasoning, as far as the provider shows it.
    Thinking {
        /// What the provider shows of it, which may be empty.
        text: String,
        /// Anthropic's signature, without which the block cannot be sent back.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
        /// The protocol it came over; only that one takes it back.
        wire: Wire,
    },
    /// Reasoning the provider returns only as opaque data, to be sent back unchanged.
    RedactedThinking { data: String },
    ToolUse {
        /// The provider's id for the call, which the result names.
        id: String,
        name: String,
        /// Its input, always an object.
        input: Value,
        /// Gemini's signature of the reasoning behind the call.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
        /// The input as it arrived when it was not a JSON object, which the call then answers with an error.
        #[serde(skip)]
        invalid: Option<String>,
    },
    ToolResult {
        tool_use_id: String,
        /// The tool, which Gemini's answer names.
        name: String,
        /// What the model reads.
        content: String,
        #[serde(default)]
        is_error: bool,
        /// What the call's card says, which the app words again when the thread is resumed; no provider sees it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<crate::notes::ToolNote>,
    },
}

impl Block {
    pub fn text(text: &str) -> Block {
        Block::Text {
            text: text.to_string(),
            signature: None,
        }
    }
}

/// Characters of a provider's id that go into another one made from it; OpenAI takes no id longer than 40.
const MAX_ID_START: usize = 32;

/// The id `id`, or one that starts with it where that one is `taken`, as some providers number the calls of each
/// answer anew.
pub(crate) fn free_id(id: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(id) {
        return id.to_owned();
    }
    let start: String = id.chars().take(MAX_ID_START).collect();
    let mut n = 2_u64;
    loop {
        let other = format!("{start}-{n}");
        if !taken(&other) {
            return other;
        }
        n += 1;
    }
}

/// `messages` with an id of its own for every call, which its result names; conversations stored before had ids that
/// name several calls.
pub(crate) fn distinct_calls(mut messages: Vec<Message>) -> Vec<Message> {
    let mut taken: HashSet<String> = HashSet::new();
    // The ids of the last answer's calls that no result named yet, as the provider gave them and as they are now.
    let mut open: Vec<(String, String)> = Vec::new();
    for message in &mut messages {
        if message.role == Role::Assistant {
            open.clear();
        }
        for block in &mut message.content {
            match block {
                Block::ToolUse { id, .. } => {
                    let own = free_id(id, |id| taken.contains(id));
                    taken.insert(own.clone());
                    open.push((std::mem::replace(id, own.clone()), own));
                }
                Block::ToolResult { tool_use_id, .. } => {
                    if let Some(at) = open.iter().position(|(given, _)| given == tool_use_id) {
                        *tool_use_id = open.remove(at).1;
                    }
                }
                _ => {}
            }
        }
    }
    messages
}

/// What the model reads of a call whose turn was ended while it ran.
const ENDED: &str = "The agent was ended while this call ran; it may have taken effect.";

/// The results of the calls the last of `messages` makes, which no turn will answer any more and without which no
/// provider takes the conversation again.
pub(crate) fn unanswered(messages: &[Message]) -> Option<Message> {
    let last = messages.last().filter(|last| last.role == Role::Assistant)?;
    let results: Vec<Block> = (last.content.iter())
        .filter_map(|block| match block {
            Block::ToolUse { id, name, .. } => Some(Block::ToolResult {
                tool_use_id: id.clone(),
                name: name.clone(),
                content: ENDED.into(),
                is_error: true,
                note: None,
            }),
            _ => None,
        })
        .collect();
    (!results.is_empty()).then_some(Message {
        role: Role::User,
        content: results,
    })
}

/// The most pictures of tool results a conversation holds, and how many stay once there are more.
const RESULT_PICTURES: (usize, usize) = (8, 2);

/// Whether each block of `content` is a picture a tool call returned.
pub(crate) fn of_results(content: &[Block]) -> Vec<bool> {
    let mut after_result = false;
    (content.iter())
        .map(|block| {
            let picture = matches!(block, Block::Image { .. });
            if !picture {
                after_result = matches!(block, Block::ToolResult { .. });
            }
            picture && after_result
        })
        .collect()
}

/// Drops the pictures tool calls returned but for the last `keep`, saying `why` in the results; whether any went.
pub(crate) fn drop_pictures(messages: &mut [Message], keep: usize, why: &str) -> bool {
    let all = (messages.iter()).flat_map(|message| of_results(&message.content));
    let mut left = all.filter(|of_result| *of_result).count().saturating_sub(keep);
    let any = left > 0;
    for message in messages {
        let pictures = of_results(&message.content);
        let mut kept: Vec<Block> = Vec::with_capacity(message.content.len());
        for (block, picture) in std::mem::take(&mut message.content).into_iter().zip(pictures) {
            if !picture || left == 0 {
                kept.push(block);
                continue;
            }
            left -= 1;
            if let Some(Block::ToolResult { content, .. }) = kept.last_mut() {
                content.push_str(why);
            }
        }
        message.content = kept;
    }
    any
}

/// Lets go of the older pictures once tool calls returned many, since every request carries them all.
pub(crate) fn bound_pictures(messages: &mut [Message]) {
    let (most, keep) = RESULT_PICTURES;
    let held = (messages.iter()).flat_map(|message| of_results(&message.content));
    if held.filter(|of_result| *of_result).count() > most {
        drop_pictures(
            messages,
            keep,
            "\n[The picture was dropped; take a new one if you need it.]",
        );
    }
}

/// Consecutive messages of the same role as one, which every protocol takes.
pub(crate) fn merged(messages: &[Message]) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::with_capacity(messages.len());
    for message in messages {
        match out.last_mut() {
            Some(last) if last.role == message.role => last.content.extend(message.content.iter().cloned()),
            _ => out.push(message.clone()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_no_turn_answers_any_more_get_a_failed_result_and_nothing_else_does() {
        let call = |id: &str| Block::ToolUse {
            id: id.into(),
            name: "bash".into(),
            input: serde_json::json!({}),
            signature: None,
            invalid: None,
        };
        let asked = Message {
            role: Role::Assistant,
            content: vec![call("t1"), call("t2")],
        };
        let answer = unanswered(&[Message::user("hi"), asked]).expect("two calls wait");
        assert_eq!(answer.role, Role::User);
        let failed: Vec<&str> = (answer.content.iter())
            .filter_map(|block| match block {
                Block::ToolResult {
                    tool_use_id,
                    is_error: true,
                    ..
                } => Some(tool_use_id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(failed, ["t1", "t2"]);
        assert!(unanswered(&[Message::user("hi")]).is_none());
        assert!(unanswered(&[]).is_none());
    }

    fn pictured(id: &str) -> [Block; 2] {
        let result = Block::ToolResult {
            tool_use_id: id.into(),
            name: "browser_screenshot".into(),
            content: "taken".into(),
            is_error: false,
            note: None,
        };
        let image = Block::Image {
            media_type: "image/png".into(),
            data: "AAAA".into(),
        };
        [result, image]
    }

    #[test]
    fn older_pictures_of_calls_go_once_there_are_many_and_the_users_stay() {
        let [_, attached] = pictured("");
        let user = Message {
            role: Role::User,
            content: vec![Block::text("look"), attached],
        };
        let mut messages = vec![user.clone()];
        messages.extend((0..8).map(|n| Message {
            role: Role::User,
            content: pictured(&n.to_string()).into(),
        }));
        let before = messages.clone();
        bound_pictures(&mut messages);
        assert_eq!(messages, before);
        messages.push(before[1].clone());
        bound_pictures(&mut messages);
        let pictures: Vec<usize> = messages.iter().map(|message| message.content.len() - 1).collect();
        assert_eq!(pictures, [1, 0, 0, 0, 0, 0, 0, 0, 1, 1]);
        assert_eq!(messages[0], user);
        assert!(matches!(&messages[1].content[0], Block::ToolResult { content, .. } if content.contains("dropped")));
    }

    #[test]
    fn a_conversation_survives_storage_but_an_invalid_input_does_not() {
        let messages = vec![
            Message::user("hi"),
            Message {
                role: Role::Assistant,
                content: vec![
                    Block::Thinking {
                        text: "hm".into(),
                        signature: Some("sig".into()),
                        wire: Wire::Anthropic,
                    },
                    Block::ToolUse {
                        id: "t1".into(),
                        name: "read_file".into(),
                        input: serde_json::json!({"path": "a"}),
                        signature: None,
                        invalid: Some("{bad".into()),
                    },
                ],
            },
        ];
        let stored = serde_json::to_string(&messages).unwrap();
        let read: Vec<Message> = serde_json::from_str(&stored).unwrap();
        let Block::ToolUse { invalid, .. } = &read[1].content[1] else {
            panic!()
        };
        assert_eq!(invalid, &None);
        assert_eq!(read[0], messages[0]);
        assert!(stored.contains("\"wire\":\"anthropic\""));
    }

    #[test]
    fn calls_that_share_an_id_get_their_own_and_keep_their_results() {
        let step = |answers: [&str; 2]| {
            let uses = answers.map(|_| Block::ToolUse {
                id: "call_0".into(),
                name: "grep".into(),
                input: serde_json::json!({}),
                signature: None,
                invalid: None,
            });
            let results = answers.map(|content| Block::ToolResult {
                tool_use_id: "call_0".into(),
                name: "grep".into(),
                content: content.into(),
                is_error: false,
                note: None,
            });
            [(Role::Assistant, uses), (Role::User, results)].map(|(role, content)| Message {
                role,
                content: content.into(),
            })
        };
        let messages = distinct_calls([step(["a", "b"]), step(["c", "d"])].concat());
        let calls: Vec<&str> = (messages.iter())
            .flat_map(Message::tool_uses)
            .map(|(id, _, _)| id)
            .collect();
        assert_eq!(calls, ["call_0", "call_0-2", "call_0-3", "call_0-4"]);
        let results: Vec<(&str, &str)> = (messages.iter().flat_map(|message| &message.content))
            .filter_map(|block| match block {
                Block::ToolResult {
                    tool_use_id, content, ..
                } => Some((tool_use_id.as_str(), content.as_str())),
                _ => None,
            })
            .collect();
        let expected: Vec<(&str, &str)> = calls.into_iter().zip(["a", "b", "c", "d"]).collect();
        assert_eq!(results, expected);
        assert!(free_id(&"x".repeat(80), |id| id.len() == 80).len() <= 40);
    }

    #[test]
    fn neighbours_of_one_role_merge() {
        let merged = merged(&[Message::user("a"), Message::user("b")]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].text(), "ab");
    }
}
