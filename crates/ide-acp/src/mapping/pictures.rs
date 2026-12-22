//! The pictures a tool call returned.

use agent_client_protocol::v1::schema as acp;
use ide_thread::Picture;

pub(super) fn of(content: &[acp::ToolCallContent]) -> Vec<Picture> {
    let blocks = content.iter().filter_map(|item| match item {
        acp::ToolCallContent::Content(content) => Some(&content.content),
        _ => None,
    });
    blocks
        .filter_map(|block| match block {
            acp::ContentBlock::Image(image) => Picture::decoded(&image.data),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn image_blocks_become_pictures_and_other_content_does_not() {
        let content: Vec<acp::ToolCallContent> = serde_json::from_value(json!([
            {"type": "content", "content": {"type": "text", "text": "done"}},
            {"type": "content", "content": {"type": "image", "data": "iVBORw0K", "mimeType": "image/png"}},
            {"type": "content", "content": {"type": "image", "data": "PHN2Zz4=", "mimeType": "image/svg+xml"}},
            {"type": "diff", "path": "/w/a.rs", "oldText": "", "newText": "a"},
        ]))
        .unwrap();
        assert_eq!(of(&content).len(), 1);
    }
}
