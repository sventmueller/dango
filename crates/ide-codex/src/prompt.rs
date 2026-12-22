//! A user message as the `input` of `turn/start`: the text, images as data URLs where the model takes them, and
//! files and selections as text, since the protocol's `mention` input is for apps and plugins, not files.

use std::path::Path;

use ide_agent_core::attach::{data_uri, fenced, file};
use ide_thread::{Attachment, UserMessage};
use serde_json::{Value, json};

use crate::launch::Launch;

fn text(text: String) -> Value {
    json!({"type": "text", "text": text, "text_elements": []})
}

/// The `input` items for `message`; `images` says whether the model takes them.
pub(crate) fn input(message: &UserMessage, images: bool, launch: &Launch) -> Vec<Value> {
    let named = |path: &Path| match &launch.there {
        Some(map) => map.named(path),
        None => path.to_path_buf(),
    };
    let mut out = vec![text(message.text.clone())];
    for attachment in &message.attachments {
        match attachment {
            Attachment::Image { media_type, data, .. } if images => {
                out.push(json!({"type": "image", "url": data_uri(media_type, data)}));
            }
            Attachment::Image { .. } | Attachment::Unknown(_) => {}
            Attachment::File { path, lines } => {
                let full = launch.cwd.join(path);
                out.push(text(file(&named(path), &full, &named(&full), *lines)));
            }
            Attachment::Selection {
                path,
                lines,
                text: selected,
            } => out.push(text(fenced(
                &format!("{}:{}-{}", named(path).display(), lines.0, lines.1),
                selected,
            ))),
            Attachment::External {
                source, text: content, ..
            } => {
                out.push(text(ide_thread::external_text(source, content)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn attachments_become_text_and_images_data_urls() {
        let dir = std::env::temp_dir().join(format!("ide-codex-prompt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "one\ntwo\nthree\n").unwrap();
        let message = UserMessage {
            text: "Look".into(),
            attachments: vec![
                Attachment::Image {
                    name: None,
                    media_type: "image/png".into(),
                    data: Arc::from(&b"abc"[..]),
                },
                Attachment::File {
                    path: "a.rs".into(),
                    lines: Some((2, 3)),
                },
                Attachment::File {
                    path: "missing.rs".into(),
                    lines: None,
                },
                Attachment::Selection {
                    path: "b.rs".into(),
                    lines: (4, 4),
                    text: "let x = 1;".into(),
                },
            ],
            message_id: None,
            actor: None,
        };
        let launch = Launch::new("codex", Vec::new(), dir.to_path_buf());
        let items = input(&message, true, &launch);
        assert_eq!(items[0], json!({"type": "text", "text": "Look", "text_elements": []}));
        assert_eq!(items[1], json!({"type": "image", "url": "data:image/png;base64,YWJj"}));
        assert_eq!(items[2]["text"], "a.rs:2-3\n```\ntwo\nthree\n```");
        assert_eq!(items[3]["text"], format!("See {}.", dir.join("missing.rs").display()));
        assert_eq!(items[4]["text"], "b.rs:4-4\n```\nlet x = 1;\n```");
        assert_eq!(input(&message, false, &launch).len(), 4);
        let remote = Launch {
            there: Some(ide_remote::path_map::PathMap::new(dir.to_path_buf(), "/srv/app")),
            ..launch
        };
        let items = input(&message, true, &remote);
        assert_eq!(items[2]["text"], "a.rs:2-3\n```\ntwo\nthree\n```");
        assert_eq!(items[3]["text"], "See /srv/app/missing.rs.");
        assert_eq!(
            remote.open_params(crate::TESTED, remote.resume.as_deref())["cwd"],
            "/srv/app"
        );
    }
}
