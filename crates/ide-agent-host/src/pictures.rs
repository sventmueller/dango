//! The pictures of an agent's tools and of the user's messages for the iPhone, which fetches one by one what a thread's lines only count.

use ide_companion::{Detail, MAX_PREVIEW_BYTES, Pictured};
use ide_core::explain::Explained;
use ide_thread::{EntryKind, Thread};
use splat_i18n::t;

/// How many of a subagent's newest pictures show under its call.
const BELOW: usize = 12;

/// Picture `index` of entry `entry` of `thread`, a tool call or a message of the user.
pub fn detail(thread: &Thread, entry: u64, index: usize) -> Result<Detail, Explained> {
    let (media_type, data) = thread
        .image(entry, index)
        .filter(|(_, data)| data.len() as u64 <= MAX_PREVIEW_BYTES)
        .ok_or_else(|| Explained(t("Nichts zu zeigen.").to_owned()))?;
    Ok(Detail::Picture(ide_companion::Picture {
        media_type: media_type.to_owned(),
        data: ide_base::image_text::encode(data),
    }))
}

/// The calls with the newest pictures of the subagent that call `kind` of `thread` started, oldest first.
pub fn below(thread: &Thread, kind: &EntryKind) -> Vec<Pictured> {
    let mut left = BELOW;
    let mut newest: Vec<Pictured> = (thread.pictured_below(kind).into_iter().rev())
        .map_while(|id| {
            let pictures = thread.entry(id)?.kind.images().len().min(left);
            left -= pictures;
            (pictures > 0).then_some(Pictured {
                entry: id.get(),
                pictures,
            })
        })
        .collect();
    newest.reverse();
    newest
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use ide_thread::{Attachment, Lane, Picture, ThreadId, ToolCall, ToolKind, Update, UserMessage};

    use super::*;

    fn put(thread: &mut Thread, lane: Lane, entry: EntryKind) {
        thread.apply(Update::Put {
            lane,
            key: None,
            at: SystemTime::UNIX_EPOCH,
            entry,
        });
    }

    #[test]
    fn a_picture_the_user_attached_goes_too() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        let message = UserMessage {
            text: "look".into(),
            attachments: vec![Attachment::Image {
                name: None,
                media_type: "image/jpeg".into(),
                data: b"\xff\xd8\xff"[..].into(),
            }],
            ..UserMessage::default()
        };
        put(&mut thread, Lane::Main, EntryKind::UserMessage(message));
        let entry = thread.entries(&Lane::Main)[0].id.get();
        let Ok(Detail::Picture(picture)) = detail(&thread, entry, 0) else {
            panic!("the picture");
        };
        assert_eq!(
            (picture.media_type.as_str(), picture.data.as_str()),
            ("image/jpeg", "/9j/")
        );
    }

    #[test]
    fn a_subagents_newest_pictures_stand_below_its_call() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        let call = |id: &str, pictures: usize| {
            let mut call = ToolCall::new(id, "Read", ToolKind::Read);
            call.set_pictures(vec![Picture::of(&b"\x89PNG\r\n"[..]).unwrap(); pictures]);
            EntryKind::ToolCall(call)
        };
        put(&mut thread, Lane::Main, call("agent", 0));
        let lane = Lane::Subagent("agent".into());
        for n in 0..4 {
            put(&mut thread, lane.clone(), call(&n.to_string(), 5));
        }
        let shown: Vec<usize> = (below(&thread, &thread.entries(&Lane::Main)[0].kind).iter())
            .map(|pictured| pictured.pictures)
            .collect();
        assert_eq!(shown, [2, 5, 5]);
    }

    #[test]
    fn a_picture_goes_by_its_calls_entry_and_its_place_there() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        let mut call = ToolCall::new("c", "Read", ToolKind::Read);
        call.set_pictures(vec![Picture::of(&b"\x89PNG\r\n"[..]).unwrap()]);
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: None,
            at: SystemTime::UNIX_EPOCH,
            entry: EntryKind::ToolCall(call),
        });
        let entry = thread.entries(&Lane::Main)[0].id.get();
        let Ok(Detail::Picture(picture)) = detail(&thread, entry, 0) else {
            panic!("the picture");
        };
        assert_eq!(
            (picture.media_type.as_str(), picture.data.as_str()),
            ("image/png", "iVBORw0K")
        );
        assert!(detail(&thread, entry, 1).is_err());
        assert!(detail(&thread, entry + 1, 0).is_err());
    }
}
