//! What the screen of an agent's changes says and offers for its checkpoints, without UIKit.

use ide_companion::{Action, Changes, Checkpoint, Want};
use splat_i18n::{t, tf};

/// Why `changes` lists no checkpoints, with what that means.
pub(crate) fn nothing(changes: &Changes) -> Option<(&str, Option<&'static str>)> {
    match &changes.reason {
        Some(reason) => Some((reason, None)),
        None if changes.checkpoints.is_empty() => Some((
            t("Keine Checkpoints"),
            Some(t("Vor jedem Prompt wird der Stand des Projekts festgehalten.")),
        )),
        None => None,
    }
}

/// How many files changed since `checkpoint`.
pub(crate) fn files(checkpoint: &Checkpoint) -> String {
    match checkpoint.files.len() {
        1 => t("1 Datei geändert").to_owned(),
        n => tf("{} Dateien geändert", &[&n.to_string()]),
    }
}

/// What `-open` asks to open of the newest checkpoint once the checkpoints are read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Then<'a> {
    /// Asks whether to go back to it.
    Restore(&'a Checkpoint),
    Diff(&'a Checkpoint, &'a str),
}

pub(crate) fn then<'a>(asked: &str, changes: &'a Changes) -> Option<Then<'a>> {
    let newest = changes.checkpoints.first()?;
    if asked == "restore" {
        return Some(Then::Restore(newest));
    }
    let file = newest.files.iter().find(|file| file.path == asked)?;
    Some(Then::Diff(newest, &file.path))
}

/// Reads the diff of `file` since `checkpoint` in thread `session`.
pub(crate) fn diff(session: &str, checkpoint: &Checkpoint, file: &str) -> Want {
    Want::CheckpointDiff {
        session: session.to_owned(),
        checkpoint: checkpoint.id.clone(),
        file: file.to_owned(),
    }
}

/// Goes back to `checkpoint`; the Mac refuses once its HEAD is no longer `head`, which the user saw.
pub(crate) fn restore(session: &str, checkpoint: &Checkpoint, head: &str) -> Action {
    Action::Restore {
        session: session.to_owned(),
        checkpoint: checkpoint.id.clone(),
        head: head.to_owned(),
    }
}

/// What the confirmation says before going back to `checkpoint`.
pub(crate) fn warning(checkpoint: &Checkpoint) -> String {
    tf(
        "Das Projekt kehrt zum Stand vor „{}“ zurück. Was danach geändert wurde, geht verloren.",
        &[&checkpoint.title],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::{Change, FileChange};

    fn checkpoint(id: &str, files: &[&str]) -> Checkpoint {
        let file = |path: &&str| FileChange {
            path: (*path).to_owned(),
            change: Change::Added,
            added: Some(1),
            removed: None,
        };
        Checkpoint {
            id: id.into(),
            title: format!("Prompt {id}"),
            at: None,
            files: files.iter().map(file).collect(),
        }
    }

    fn changes() -> Changes {
        Changes {
            checkpoints: vec![checkpoint("2", &["a.rs"]), checkpoint("1", &["a.rs", "b.rs"])],
            head: "abc".into(),
            reason: None,
        }
    }

    #[test]
    fn an_empty_list_says_why() {
        let mut empty = Changes::default();
        assert!(nothing(&empty).is_some_and(|(_, more)| more.is_some()));
        empty.reason = Some("no Git".into());
        assert_eq!(nothing(&empty), Some(("no Git", None)));
        assert_eq!(nothing(&changes()), None);
    }

    #[test]
    fn a_file_opens_only_from_the_newest_checkpoint() {
        let changes = changes();
        let newest = &changes.checkpoints[0];
        assert_eq!(then("a.rs", &changes), Some(Then::Diff(newest, "a.rs")));
        assert_eq!(then("b.rs", &changes), None);
        assert_eq!(then("restore", &changes), Some(Then::Restore(newest)));
        assert_eq!(then("restore", &Changes::default()), None);
        assert!(files(newest) != files(&changes.checkpoints[1]));
    }

    #[test]
    fn going_back_names_the_checkpoint_and_the_head_the_user_saw() {
        let point = checkpoint("2", &[]);
        assert!(warning(&point).contains("Prompt 2"));
        let action = restore("s", &point, "abc");
        assert!(matches!(action, Action::Restore { checkpoint, head, .. } if checkpoint == "2" && head == "abc"));
        let want = diff("s", &point, "a.rs");
        assert!(matches!(want, Want::CheckpointDiff { checkpoint, file, .. } if checkpoint == "2" && file == "a.rs"));
    }
}
