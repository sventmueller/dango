//! The updates of the thread every path's mapper writes alike.

use std::time::SystemTime;

use ide_thread::{EntryKind, Lane, Update};

/// Puts `entry` under `key` into the main lane, at `at`.
pub fn put(key: String, at: SystemTime, entry: EntryKind) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key),
        at,
        entry,
    }
}

/// Ends the streaming entries under `keys`, in their order, keeping the text they streamed.
pub fn finish_all(keys: impl IntoIterator<Item = String>, at: SystemTime) -> Vec<Update> {
    keys.into_iter()
        .map(|key| Update::Finish { key, text: None, at })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_end_in_the_order_given_and_entries_go_into_the_main_lane() {
        let at = SystemTime::UNIX_EPOCH;
        assert_eq!(
            finish_all(["b".to_string(), "a".to_string()], at),
            [
                Update::Finish {
                    key: "b".into(),
                    text: None,
                    at
                },
                Update::Finish {
                    key: "a".into(),
                    text: None,
                    at
                }
            ]
        );
        assert!(matches!(
            put("k".into(), at, EntryKind::Todos(Vec::new())),
            Update::Put { lane: Lane::Main, key: Some(key), .. } if key == "k"
        ));
    }
}
