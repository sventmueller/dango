//! The names that cross the boundary between the factory and the app: orders, side effects, prompts and sessions.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// A work order's id, unique within the app's data folder; also the name of its log file and branch.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OrderId(pub String);

impl OrderId {
    /// The order's branch, under its own prefix so it never mixes with worktree threads.
    pub fn branch(&self) -> BranchName {
        BranchName(format!("order/{}", self.0))
    }

    pub fn checkpoint_thread(&self, role: crate::role::Role) -> CheckpointThreadName {
        CheckpointThreadName(format!("{}-{}", self.0, role.key()))
    }
}

impl fmt::Display for OrderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A side effect's id: `begun` and `finished` carry it, and the target state names it, such as a commit trailer, so a
/// restart can tell whether the effect happened.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OperationId(pub String);

impl fmt::Display for OperationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The commit trailer that names the operation which made a commit.
pub const OPERATION_TRAILER: &str = "Dango-Operation";

/// One prompt the factory sent; the turn it starts ends with the same id, and an answer with an older id is stale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PromptId(pub u64);

/// The app's id of a running session, opaque to the factory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SessionKey(pub String);

/// An id of a request a session waits on, such as a free-text question.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RequestId(pub String);

/// A hunk of the order's diff as the diff view names it, for partial acceptance.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HunkId(pub String);

/// One run of a check the factory asked for: a gate command, a secrets scan, a diff or a comparison of diffs. Its
/// result names it again, so the result of a run the factory gave up, such as one still running from before a pause,
/// is told apart from the result of the run that replaced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct RunId(pub u64);

/// A text that names one thing only.
pub trait Name: Sized {
    fn named(text: String) -> Self;

    fn text(&self) -> &str;
}

/// Makes a text of one meaning a type of its own, so no other text takes its place unseen; written and read as the bare
/// text, as a log from before the type holds it.
macro_rules! names {
    ($($(#[$doc:meta])* $name:ident;)+) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(text: impl Into<String>) -> $name {
                $name(text.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Name for $name {
            fn named(text: String) -> $name {
                $name(text)
            }

            fn text(&self) -> &str {
                &self.0
            }
        }
    )+};
}

names! {
    /// A branch, below `refs/heads/`.
    BranchName;
    /// A commit's full hash.
    CommitHash;
    /// The hash of a commit's tree, which is the same for the same files whatever commit holds them.
    TreeHash;
    /// A branch or a commit, whichever an action brings into a branch.
    Revision;
    /// The folder of an order's worktree.
    WorktreePath;
    /// The folder an order's agent configuration is frozen in.
    FrozenDir;
    /// What the agent resumes a session by after its process ended; the running session has a [`SessionKey`].
    ResumeId;
    /// The checkpoint thread of a role's sessions in an order.
    CheckpointThreadName;
    /// What binds an evidence package to the state it was made of.
    Fingerprint;
    /// The hash of the rule set an order runs under.
    RulesHash;
    /// The hash the user confirms a set of gate commands or a loosening of the workflow file by.
    ConfirmationHash;
    /// The line that tells a merge request or a comment as the order's ([`crate::publish::marker`]).
    Marker;
}

impl From<BranchName> for Revision {
    fn from(branch: BranchName) -> Revision {
        Revision(branch.0)
    }
}

impl From<CommitHash> for Revision {
    fn from(commit: CommitHash) -> Revision {
        Revision(commit.0)
    }
}

impl CommitHash {
    /// Its first `length` characters, as a label shows it.
    pub fn short(&self, length: usize) -> &str {
        self.0.get(..length).unwrap_or(&self.0)
    }
}

impl Fingerprint {
    /// Its first `length` characters, as a label shows it.
    pub fn short(&self, length: usize) -> &str {
        self.0.get(..length).unwrap_or(&self.0)
    }
}

impl WorktreePath {
    pub fn as_path(&self) -> &Path {
        Path::new(&self.0)
    }
}

impl FrozenDir {
    pub fn as_path(&self) -> &Path {
        Path::new(&self.0)
    }
}

/// A name that may be missing, written as the empty text where the log has always held one.
pub mod empty_as_none {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::Name;

    pub fn serialize<S: Serializer, T: Name>(name: &Option<T>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(name.as_ref().map_or("", Name::text))
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Name>(deserializer: D) -> Result<Option<T>, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok((!text.is_empty()).then(|| T::named(text)))
    }
}

/// One start of a session the factory asked for: the place of the log entry that began waiting for it. The answer names
/// it again, so a start the order gave up and that fails late is told apart from the one that replaced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StartId(pub u64);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_written_as_its_bare_text() {
        let written = |json: serde_json::Result<String>| json.expect("a name serialises");
        assert_eq!(
            written(serde_json::to_string(&BranchName::new("order/o1"))),
            r#""order/o1""#
        );
        assert_eq!(written(serde_json::to_string(&CommitHash::new("c1"))), r#""c1""#);
        assert_eq!(written(serde_json::to_string(&TreeHash::new("t1"))), r#""t1""#);
        assert_eq!(
            written(serde_json::to_string(&WorktreePath::new("/w/o1"))),
            r#""/w/o1""#
        );
        assert_eq!(written(serde_json::to_string(&Fingerprint::new("f1"))), r#""f1""#);
        assert_eq!(
            written(serde_json::to_string(&Revision::from(CommitHash::new("c1")))),
            r#""c1""#
        );
        let read: ResumeId = serde_json::from_str(r#""resume-1""#).expect("a bare text reads as a name");
        assert_eq!(read, ResumeId::new("resume-1"));
    }

    #[test]
    fn a_missing_name_is_the_empty_text_of_the_log() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Held {
            #[serde(with = "empty_as_none")]
            branch: Option<BranchName>,
        }
        for (text, held) in [
            (r#"{"branch":""}"#, Held { branch: None }),
            (
                r#"{"branch":"main"}"#,
                Held {
                    branch: Some(BranchName::new("main")),
                },
            ),
        ] {
            assert_eq!(serde_json::from_str::<Held>(text).expect("the log's form reads"), held);
            assert_eq!(serde_json::to_string(&held).expect("it serialises"), text);
        }
    }
}
