//! The release of an issue by a maintainer (E600): who released which state of its title and text for work, and why a
//! label did not count as one.

use serde::{Deserialize, Serialize};

/// How a release was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseHow {
    /// In the app, with the text on screen.
    Click,
    /// By setting the intake's label at the service.
    Label,
}

/// A maintainer's word that an issue may be carried out as it read then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRelease {
    /// The account at the service; `None` where the app does not know the user's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Wall clock in milliseconds.
    pub at: u64,
    pub how: ReleaseHow,
    /// The [`state_hash`] of the title and text it covers.
    pub hash: String,
}

impl IssueRelease {
    pub fn new(by: Option<&str>, at: u64, how: ReleaseHow, title: &str, body: &str) -> IssueRelease {
        IssueRelease {
            by: by.map(str::to_string),
            at,
            how,
            hash: state_hash(title, body),
        }
    }

    /// Whether the issue still reads as it did when it was released.
    pub fn covers(&self, title: &str, body: &str) -> bool {
        self.hash == state_hash(title, body)
    }
}

/// The SHA-256 of an issue's title and text; a title never holds the NUL between them.
pub fn state_hash(title: &str, body: &str) -> String {
    crate::hash::sha256_hex(format!("{title}\0{body}").as_bytes())
}

/// Why an issue waits for the user's click although it may carry the label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotReleased {
    /// The project does not take a label for a release.
    LabelsOff,
    NoLabel,
    /// The service does not say who set the label last.
    UnknownPerson,
    /// The service does not say what that person may do in the project now.
    UnknownRole,
    BelowMaintainer,
    /// Title or text changed after the label was set.
    TextChanged,
    /// The service does not say when title or text last changed.
    UnknownEdits,
    /// The service could not be asked.
    NotAsked,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intake::IssueOrigin;

    #[test]
    fn a_release_covers_only_the_title_and_text_it_was_given_for() {
        let release = IssueRelease::new(Some("maya"), 5, ReleaseHow::Click, "Crash", "Fix it.");
        assert!(release.covers("Crash", "Fix it."));
        for (title, body) in [("Crash!", "Fix it."), ("Crash", "Fix it"), ("Cras", "hFix it.")] {
            assert!(!release.covers(title, body), "{title} {body}");
        }
    }

    #[test]
    fn an_origin_names_its_release_only_while_it_covers_the_frozen_text() {
        let origin = IssueOrigin::freeze("https://x/issues/3", 3, Some("octo"), "Fix it.").titled("Crash");
        let fits = IssueRelease::new(None, 5, ReleaseHow::Label, "Crash", "Fix it.");
        let other = IssueRelease::new(None, 5, ReleaseHow::Label, "Crash", "Delete it.");
        assert_eq!(origin.clone().released(fits.clone()).release(), Some(&fits));
        assert_eq!(origin.clone().released(other).release(), None);
        assert_eq!(origin.release(), None);
    }

    #[test]
    fn an_origin_of_an_older_build_reads_without_title_and_release() {
        let old = r#"{"url":"u","number":3,"author":null,"body":"b","hash":"h"}"#;
        let origin: IssueOrigin = serde_json::from_str(old).unwrap();
        assert_eq!((origin.title.as_str(), origin.release()), ("", None));
        assert_eq!(serde_json::to_string(&origin).unwrap(), old);
    }
}
