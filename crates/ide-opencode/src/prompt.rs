//! A user message as the body of `POST /api/session/{id}/prompt`: the text, images as `data:` URIs where the model
//! takes them, and files and selections as text after the message. OpenCode turns a `data:` URI into an inline
//! attachment itself; a `file://` one would be read by the server, which a file outside the project must not be.

use std::path::Path;

use ide_agent_core::attach::{data_uri, fenced, file};
use ide_thread::{Attachment, UserMessage};
use serde_json::{Value, json};

/// The prompt body for `message`; `images` says whether the model takes them, `steer` adds it to the running turn.
pub(crate) fn body(message: &UserMessage, images: bool, cwd: &Path, steer: bool) -> Value {
    let mut parts = vec![message.text.clone()];
    let mut files = Vec::new();
    for attachment in &message.attachments {
        match attachment {
            Attachment::Image { name, media_type, data } if images => {
                let mut file = json!({"uri": data_uri(media_type, data)});
                if let Some(name) = name {
                    file["name"] = json!(name);
                }
                files.push(file);
            }
            Attachment::Image { .. } | Attachment::Unknown(_) => {}
            Attachment::File { path, lines } => parts.push(file(path, &cwd.join(path), &cwd.join(path), *lines)),
            Attachment::Selection {
                path,
                lines,
                text: selected,
            } => parts.push(fenced(&format!("{}:{}-{}", path.display(), lines.0, lines.1), selected)),
            Attachment::External {
                source, text: content, ..
            } => parts.push(ide_thread::external_text(source, content)),
        }
    }
    let mut body = json!({"text": parts.join("\n\n")});
    if !files.is_empty() {
        body["files"] = Value::Array(files);
    }
    if steer {
        body["delivery"] = json!("steer");
    }
    body
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn attachments_become_text_and_images_data_uris() {
        let dir = std::env::temp_dir().join(format!("ide-opencode-prompt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "one\ntwo\nthree\n").unwrap();
        let message = UserMessage {
            text: "Look".into(),
            attachments: vec![
                Attachment::Image {
                    name: Some("shot.png".into()),
                    media_type: "image/png".into(),
                    data: Arc::from(&b"abc"[..]),
                },
                Attachment::File {
                    path: "a.rs".into(),
                    lines: Some((2, 3)),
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
        let sent = body(&message, true, &dir, false);
        assert_eq!(
            sent["text"],
            "Look\n\na.rs:2-3\n```\ntwo\nthree\n```\n\nb.rs:4-4\n```\nlet x = 1;\n```"
        );
        assert_eq!(
            sent["files"],
            json!([{"uri": "data:image/png;base64,YWJj", "name": "shot.png"}])
        );
        assert!(sent.get("delivery").is_none());
        let steered = body(&message, false, &dir, true);
        assert!(steered.get("files").is_none());
        assert_eq!(steered["delivery"], "steer");
    }
}
