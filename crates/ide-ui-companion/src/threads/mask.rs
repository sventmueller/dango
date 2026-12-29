//! Secrets masked in what an agent thread shows the iPhone and its notices (E17), each line again only once its text
//! changed, since a thread holds far more text than the other places [`ide_core::redact`] runs on.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use ide_companion::{Request, ThreadView};
use ide_core::redact::{redact, redact_lines};

/// Each line's text as last masked, by line id: the hash of the text as built and the masked text, `None` when it
/// held no secret.
#[derive(Default)]
pub(crate) struct Masks(HashMap<u64, (u64, Option<String>)>);

/// `view` with its secrets masked, its lines through `masks`, which keeps only the lines `view` has.
pub(crate) fn mask(view: &mut ThreadView, masks: &mut Masks) {
    for line in &mut view.lines {
        let hash = hash_of(&line.text);
        let masked = match masks.0.get(&line.id) {
            Some((known, masked)) if *known == hash => masked.clone(),
            _ => {
                let masked = masked(&line.text);
                masks.0.insert(line.id, (hash, masked.clone()));
                masked
            }
        };
        if let Some(masked) = masked {
            line.text = masked;
        }
    }
    let ids: std::collections::HashSet<u64> = view.lines.iter().map(|line| line.id).collect();
    masks.0.retain(|id, _| ids.contains(id));
    mask_in_place(&mut view.title);
    for task in &mut view.tasks {
        mask_in_place(&mut task.label);
    }
    for request in &mut view.requests {
        mask_request(request);
    }
}

/// `request` with its secrets masked, but not the labels of its questions' options, which come back as the answers.
fn mask_request(request: &mut Request) {
    mask_in_place(&mut request.title);
    mask_in_place(&mut request.detail);
    for choice in &mut request.choices {
        mask_in_place(&mut choice.label);
    }
    for asked in &mut request.questions {
        mask_in_place(&mut asked.question);
        for text in asked.header.iter_mut() {
            mask_in_place(text);
        }
        for text in asked
            .options
            .iter_mut()
            .filter_map(|option| option.description.as_mut())
        {
            mask_in_place(text);
        }
    }
}

fn mask_in_place(text: &mut String) {
    if let Some(masked) = masked(text) {
        *text = masked;
    }
}

/// `text` with its secrets masked, a private key block whole; `None` when it holds none.
fn masked(text: &str) -> Option<String> {
    if text.contains("PRIVATE KEY") {
        let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        redact_lines(&mut lines);
        let joined = lines.join("\n");
        return (joined != text).then_some(joined);
    }
    match redact(text) {
        Cow::Owned(masked) => Some(masked),
        Cow::Borrowed(_) => None,
    }
}

fn hash_of(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use ide_companion::{Asked, Choice, Line, Offered, RequestKind, Role, Task, TaskKind, TaskState};
    use ide_core::redact::MASK;

    use super::*;

    fn line(id: u64, text: &str) -> Line {
        Line {
            id,
            role: Role::Agent,
            text: text.into(),
            tool: None,
            streaming: false,
            command: None,
            pictures: 0,
            below: Vec::new(),
        }
    }

    #[test]
    fn lines_requests_tasks_and_title_are_masked_but_answers_stay() {
        let mut view = ThreadView {
            title: "deploy with TOKEN=abcd1234".into(),
            lines: vec![line(1, "PASSWORD=hunter22"), line(2, "nothing here")],
            requests: vec![Request {
                entry: 3,
                kind: RequestKind::Question,
                title: "curl -H 'Authorization: Bearer abcdefghijklmnop'".into(),
                detail: r#"{"command":"export API_KEY=abcd1234efgh"}"#.into(),
                choices: vec![Choice {
                    id: "p1".into(),
                    label: "Always: Bash(mysql -pPASSWORD=hunter22)".into(),
                    allows: true,
                    always: true,
                }],
                takes_text: true,
                questions: vec![Asked {
                    question: "Use secret: s3cr3tvalue?".into(),
                    header: None,
                    options: vec![Offered {
                        label: "token=keepme123".into(),
                        description: Some("token=hideme123".into()),
                    }],
                    multi: false,
                }],
                token: "t".into(),
                declinable: true,
                reads: false,
            }],
            tasks: vec![Task {
                id: "t".into(),
                kind: TaskKind::Shell,
                label: "psql postgres://me:topsecret@db/x".into(),
                state: TaskState::Running,
                started: None,
                ended: None,
            }],
            ..ThreadView::default()
        };
        mask(&mut view, &mut Masks::default());
        assert_eq!(view.lines[0].text, format!("PASSWORD={MASK}"));
        assert_eq!(view.lines[1].text, "nothing here");
        assert!(view.title.contains(MASK) && !view.title.contains("abcd1234"));
        let request = &view.requests[0];
        for text in [&request.title, &request.detail, &request.choices[0].label] {
            assert!(text.contains(MASK), "{text}");
        }
        let asked = &request.questions[0];
        assert!(asked.question.contains(MASK));
        assert_eq!(asked.options[0].label, "token=keepme123");
        assert_eq!(
            asked.options[0].description.as_deref(),
            Some(format!("token={MASK}").as_str())
        );
        assert!(view.tasks[0].label.contains(MASK) && !view.tasks[0].label.contains("topsecret"));
    }

    #[test]
    fn a_private_key_block_in_a_message_is_masked_whole() {
        let text = "Here:\n-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nAAAA\n-----END RSA PRIVATE KEY-----\nDone";
        let masked = masked(text).expect("masked");
        assert!(!masked.contains("MIIEow") && !masked.contains("AAAA"));
        assert!(masked.starts_with("Here:\n") && masked.ends_with("\nDone"));
    }

    #[test]
    fn a_line_is_masked_again_only_when_its_text_changed_and_gone_lines_are_forgotten() {
        let mut masks = Masks::default();
        masks.0.insert(1, (hash_of("PASSWORD=hunter22"), Some("cached".into())));
        masks.0.insert(9, (0, None));
        let mut view = ThreadView {
            lines: vec![line(1, "PASSWORD=hunter22"), line(2, "PASSWORD=other123")],
            ..ThreadView::default()
        };
        mask(&mut view, &mut masks);
        assert_eq!(view.lines[0].text, "cached");
        assert_eq!(view.lines[1].text, format!("PASSWORD={MASK}"));
        assert!(!masks.0.contains_key(&9));
        let mut grown = ThreadView {
            lines: vec![line(1, "PASSWORD=hunter22 and more")],
            ..ThreadView::default()
        };
        mask(&mut grown, &mut masks);
        assert_eq!(grown.lines[0].text, format!("PASSWORD={MASK} and more"));
        assert_eq!(masks.0.len(), 1);
    }
}
