//! Reading what a newer version wrote: a list leaves out the entries this one cannot read, and a value it cannot read is
//! the field's default, so neither makes the rest unreadable (E482).

use serde::de::{Deserialize, DeserializeOwned, Deserializer};
use serde_json::Value;

/// The entries of a list that can be read.
pub(crate) fn entries<'de, D: Deserializer<'de>, T: DeserializeOwned>(deserializer: D) -> Result<Vec<T>, D::Error> {
    let entries = Vec::<Value>::deserialize(deserializer)?;
    Ok((entries.into_iter())
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect())
}

/// A value, or its default where it cannot be read.
pub(crate) fn or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).unwrap_or_default())
}

/// JSON kept as text that travels as the value it is; a string of it reads too, as older versions sent it.
pub(crate) mod text {
    use serde::de::{Deserialize, Deserializer};
    use serde::ser::{Serialize, Serializer};
    use serde_json::Value;

    pub(crate) fn serialize<S: Serializer>(text: &Option<String>, serializer: S) -> Result<S::Ok, S::Error> {
        let value = text
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        value.serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::Null => None,
            Value::String(text) => Some(text),
            value => Some(value.to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{
        Answered, Detail, Forwarded, GitView, Outcome, Report, Snapshot, Status, ThreadCopy, ThreadRead, ThreadView,
        from_json,
    };

    /// `value` read after `at`, a JSON pointer, became something newer.
    fn read<T: serde::de::DeserializeOwned>(mut value: serde_json::Value, at: &str) -> T {
        *value.pointer_mut(at).expect("the place") = json!({"holographic": 3});
        from_json(&value.to_string()).expect("the rest stays readable")
    }

    fn snapshot() -> serde_json::Value {
        let session = |id: &str| {
            json!({"id": id, "workspace": "m-w1", "kind": "Agent", "title": "t", "detail": "",
            "status": "Running", "agent": "claude"})
        };
        json!({
            "workspaces": [{"id": "m-w1", "name": "app", "path": "/w", "mac": "m", "remote": null,
                "ci": {"status": "Idle", "text": "ok"}, "agents": [{"id": "claude", "name": "Claude"}]}],
            "sessions": [session("m-a1"), session("m-a2")],
            "device": "Mac",
        })
    }

    #[test]
    fn a_newer_value_in_a_snapshot_takes_only_its_own_entry_along() {
        let newer: Snapshot = read(snapshot(), "/sessions/0/kind");
        assert_eq!(newer.sessions.len(), 1);
        assert_eq!(newer.sessions[0].id, "m-a2");
        let newer: Snapshot = read(snapshot(), "/sessions/0/status");
        assert_eq!(newer.sessions[0].status, Status::Idle, "still listed");
        let newer: Snapshot = read(snapshot(), "/workspaces/0/ci/status");
        assert!(newer.workspaces[0].ci.is_none(), "rather than a run that passed");
        let newer: Snapshot = read(snapshot(), "/device");
        assert_eq!(newer.sessions.len(), 2);
    }

    #[test]
    fn a_newer_value_in_a_thread_takes_only_its_own_line_along() {
        let line = |id: u64| json!({"id": id, "role": "Agent", "text": "x", "tool": null, "streaming": false});
        let request = json!({"entry": 2, "kind": "Plan", "title": "t", "detail": "", "choices": []});
        let thread = json!({"revision": 7, "session": "m-a1", "workspace": "m-w1", "title": "t", "agent": "claude",
            "status": "Running", "lines": [line(1), line(2)], "requests": [request],
            "tasks": [{"id": "b", "kind": "Shell", "label": "ls", "state": "Running", "started": null, "ended": null}]});
        let newer: ThreadView = read(thread.clone(), "/lines/0/role");
        assert_eq!(newer.lines.iter().map(|line| line.id).collect::<Vec<_>>(), [2]);
        assert!(
            read::<ThreadView>(thread.clone(), "/requests/0/kind")
                .requests
                .is_empty()
        );
        assert!(read::<ThreadView>(thread.clone(), "/tasks/0/state").tasks.is_empty());
        let mut record = thread;
        record["status"] = json!("Dreaming");
        let read = ThreadRead {
            tail: None,
            thread: Some(record.to_string()),
            whole: true,
        };
        let taken = ThreadCopy::default().take(&read);
        assert!(matches!(taken, crate::Taken::Changed(view) if view.lines.len() == 2 && view.status == Status::Idle));
    }

    #[test]
    fn a_newer_value_in_a_report_or_an_answer_takes_only_its_own_entry_along() {
        let tab = |client: &str| {
            json!({"client": client, "kind": "Agent", "title": "t", "detail": "",
            "status": "Idle", "agent": null, "finished": 0, "backing": {"agent": "s"}})
        };
        let report = json!({"workspaces": [{"client": "c", "folder": "/w", "name": "w", "path": "/w", "remote": null,
            "trusted": true, "runs_untrusted": false, "orders": false, "agents": [], "git": null, "ci": null,
            "tabs": [tab("t1"), tab("t2")], "unsaved": []}]});
        let newer: Report = read(report, "/workspaces/0/tabs/0/backing");
        assert_eq!(newer.workspaces[0].tabs.len(), 1);
        let git = json!({"Git": {"branch": "main", "head": "a", "upstream": null, "ahead": 0, "behind": 0,
            "files": [{"path": "a", "change": "Added", "added": 1, "removed": 0}], "trusted": true, "reason": null}});
        let newer: Detail = read(git.clone(), "/Git/files/0/change");
        assert!(matches!(newer, Detail::Git(GitView { trusted: true, files, .. }) if files.is_empty()));
        let newer: Answered = read(json!({"outcome": "Done", "detail": git}), "/detail");
        assert_eq!((newer.outcome, newer.detail), (Outcome::Done, None));
    }

    #[test]
    fn a_forwarded_detail_reads_as_text_and_as_a_value() {
        let detail = json!({"Busy": ["npm"]});
        for came in [json!(detail.to_string()), detail.clone()] {
            let came = json!({"outcome": "Done", "detail": came, "asset": null});
            let read: Forwarded = from_json(&came.to_string()).unwrap();
            assert_eq!(read.detail, Some(detail.to_string()));
            assert_eq!(serde_json::to_value(&read).unwrap()["detail"], detail);
        }
    }
}
