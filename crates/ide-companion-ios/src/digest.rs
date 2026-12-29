//! A thread as the voice reads it: the conversation without tool output, a page at a time.

use ide_companion::spoken::takes_answer;
use ide_companion::{Choice, Request, Role, ThreadView};
use serde_json::{Value, json};

/// How many messages one read returns.
const PAGE: usize = 4;
/// How much of a message a read shows; the newest answer gets `NEWEST_CHARS`, one asked for by index `FULL_CHARS`.
const MESSAGE_CHARS: usize = 300;
const NEWEST_CHARS: usize = 2_000;
const FULL_CHARS: usize = 4_000;

/// Which part of a thread a read returns.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Page {
    /// How many of the newest messages to skip.
    pub(crate) earlier: usize,
    /// One message to return whole.
    pub(crate) message: Option<usize>,
}

/// The thread as the voice needs it: prompts and answers without tool output, and what waits, with the
/// choices speech may give.
pub(crate) fn digest(view: Option<ThreadView>, page: Page) -> Value {
    let Some(view) = view else {
        return json!({"error": "no such thread, or iCloud could not be read"});
    };
    let messages: Vec<_> = view
        .lines
        .iter()
        .filter(|l| matches!(l.role, Role::User | Role::Agent))
        .collect();
    if let Some(index) = page.message {
        return match messages.get(index) {
            Some(l) => json!({
                "index": index,
                "role": format!("{:?}", l.role),
                "text": short(&l.text, FULL_CHARS),
                "chars": l.text.chars().count(),
            }),
            None => json!({"error": format!("no message {index}; there are {}", messages.len())}),
        };
    }
    let newest_answer = messages.iter().rposition(|l| l.role == Role::Agent);
    let end = messages.len().saturating_sub(page.earlier);
    let start = end.saturating_sub(PAGE);
    let lines: Vec<Value> = messages[start..end]
        .iter()
        .enumerate()
        .map(|(at, l)| {
            let index = start + at;
            let chars = if Some(index) == newest_answer {
                NEWEST_CHARS
            } else {
                MESSAGE_CHARS
            };
            json!({"index": index, "role": format!("{:?}", l.role), "text": short(&l.text, chars)})
        })
        .collect();
    let since_prompt = view
        .lines
        .iter()
        .rposition(|l| l.role == Role::User)
        .map_or(&view.lines[..], |at| &view.lines[at + 1..]);
    let steps: Vec<_> = since_prompt.iter().filter(|l| l.role == Role::Tool).collect();
    let requests: Vec<Value> = view
        .requests
        .iter()
        .map(|r| {
            let choices: Vec<Value> = r
                .choices
                .iter()
                .filter(|c| takes_answer(r, &c.id, &[]))
                .map(|c| json!({"id": c.id, "label": c.label, "allows": c.allows}))
                .chain(options(r).map(|label| json!({"id": label, "label": label, "allows": true})))
                .collect();
            json!({
                "entry": r.entry,
                "kind": format!("{:?}", r.kind),
                "title": r.title,
                "detail": short(&r.detail, 400),
                "choices": choices,
                "screen_only": screen_only(r).then_some("Allowing this happens on the screen, not by voice."),
            })
        })
        .collect();
    json!({
        "title": view.title,
        "agent": view.agent,
        "status": format!("{:?}", view.status),
        "model": view.model.as_ref().map(|s| &s.label),
        "effort": view.effort.as_ref().map(|s| &s.label),
        "messages": lines,
        "earlier_messages": start,
        "steps_since_prompt": steps.len(),
        "current_step": steps.last().map(|l| short(&l.text, 120)),
        "requests": requests,
    })
}

/// The options of a request that asks one question with one answer and offers them nowhere else, which are given by
/// their words.
pub(crate) fn options(request: &Request) -> impl Iterator<Item = &str> {
    let alone = match request.questions.as_slice() {
        [asked] if !asked.multi && request.choices.is_empty() => asked.options.as_slice(),
        _ => &[],
    };
    alone.iter().map(|option| option.label.as_str())
}

/// Whether the request offers something that speech may not give.
fn screen_only(request: &Request) -> bool {
    let barred = |choice: &Choice| choice.allows && !takes_answer(request, &choice.id, &[]);
    request.choices.iter().any(barred)
}

pub(crate) fn short(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::Line;

    use super::*;

    fn line(role: Role, text: &str) -> Line {
        Line {
            id: 0,
            role,
            text: text.into(),
            tool: None,
            streaming: false,
            command: None,
            pictures: 0,
            below: Vec::new(),
        }
    }

    fn thread() -> ThreadView {
        let mut lines = Vec::new();
        for n in 0..5 {
            lines.push(line(Role::User, &format!("ask {n}")));
            lines.push(line(Role::Tool, &format!("tool {n}")));
            lines.push(line(Role::Notice, "Hook failed"));
            lines.push(line(Role::Agent, &format!("{n}{}", "x".repeat(3_000))));
        }
        lines.push(line(Role::User, "and now?"));
        lines.push(line(Role::Tool, "Read a.rs"));
        lines.push(line(Role::Tool, "Edit a.rs"));
        ThreadView {
            lines,
            ..ThreadView::default()
        }
    }

    fn texts(read: &Value) -> Vec<(u64, usize)> {
        read["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["index"].as_u64().unwrap(),
                    m["text"].as_str().unwrap().chars().count(),
                )
            })
            .collect()
    }

    #[test]
    fn a_read_gives_the_conversation_without_tools_and_says_what_runs() {
        let read = digest(Some(thread()), Page::default());
        assert_eq!(texts(&read), [(7, 301), (8, 5), (9, 2_001), (10, 8)]);
        assert_eq!(read["earlier_messages"], 7);
        assert_eq!(read["steps_since_prompt"], 2);
        assert_eq!(read["current_step"], "Edit a.rs");
    }

    #[test]
    fn the_model_pages_back_and_reads_one_message_whole() {
        let earlier = digest(
            Some(thread()),
            Page {
                earlier: 7,
                message: None,
            },
        );
        assert_eq!(texts(&earlier).first(), Some(&(0, 5)));
        assert_eq!(earlier["earlier_messages"], 0);
        let whole = digest(
            Some(thread()),
            Page {
                earlier: 0,
                message: Some(1),
            },
        );
        assert_eq!(whole["text"].as_str().unwrap().chars().count(), 3_001);
        assert!(
            digest(
                Some(thread()),
                Page {
                    earlier: 0,
                    message: Some(99)
                }
            )["error"]
                .is_string()
        );
    }
}
