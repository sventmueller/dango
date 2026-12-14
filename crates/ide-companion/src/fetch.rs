//! What the iPhone fetches from a Mac on demand and how the Mac acknowledges a command (E248, E249): a `Fetch`
//! command names a [`Want`], the Mac answers with a `Detail` record holding a [`Detail`], and for every command it
//! writes a `Receipt` record holding a [`Receipt`]. A terminal the iPhone watches also gets a `Detail` record of its
//! own, [`live_record`], which the Mac writes again while the terminal's lines change.

use serde::{Deserialize, Serialize};

use crate::{CiEnd, Status};

/// The record type of what a Mac fetched for a `Fetch` command; one record per command, named [`detail_record`].
pub const DETAIL_TYPE: &str = "Detail";
/// The field holding the [`Detail`] as JSON, when it is small enough.
pub const DETAIL_FIELD: &str = "detail";
/// The asset field holding the [`Detail`] as a JSON file, when it is too large for [`DETAIL_FIELD`].
pub const DETAIL_ASSET: &str = "file";
/// From how many bytes of JSON a detail goes as an asset; CloudKit takes at most 1 MB per record.
pub const DETAIL_INLINE_BYTES: usize = 700_000;
/// The record type of a command's acknowledgement; one record per command, named [`receipt_record`].
pub const RECEIPT_TYPE: &str = "Receipt";
/// The field holding the [`Receipt`] as JSON.
pub const RECEIPT_FIELD: &str = "receipt";
/// The number field of details and receipts with when the Mac wrote them, in milliseconds since 1970.
pub const DETAIL_AT: &str = "at";
/// How long a terminal stays watched after the iPhone last fetched it, in milliseconds; the iPhone fetches it again
/// before, while its screen shows.
pub const LIVE_WATCH_MS: f64 = 20_000.0;
/// How long details and receipts stay before the Mac removes them, in milliseconds.
pub const DETAIL_LIFETIME_MS: f64 = 10.0 * 60.0 * 1000.0;
/// How many lines of a terminal, a log or a diff a detail carries at most.
pub const MAX_LINES: usize = 2_000;
/// How many lines of a terminal a [`Want::Terminal`] gets.
pub const TERMINAL_LINES: usize = 200;
/// How large a file a [`Want::File`] shows, in bytes.
pub const MAX_FILE_BYTES: usize = 256 * 1024;

/// The record name of the detail fetched for command `command`.
pub fn detail_record(command: &str) -> String {
    format!("detail-{command}")
}

/// The record name of the receipt for command `command`.
pub fn receipt_record(command: &str) -> String {
    format!("receipt-{command}")
}

/// The record name of the `Detail` the Mac keeps writing with the last lines of terminal `session` while the iPhone
/// watches it; [`DETAIL_FIELD`] holds a [`Detail::Text`] and [`DETAIL_AT`] when it was written.
pub fn live_record(session: &str) -> String {
    format!("live-{session}")
}

/// What a `Fetch` command asks a Mac for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Want {
    /// The checkpoints of agent thread `session` with the files each changed.
    Changes {
        /// The thread's session id.
        session: String,
    },
    /// The diff of `file` in checkpoint `checkpoint` of agent thread `session`.
    CheckpointDiff {
        /// The thread's session id.
        session: String,
        /// The [`Checkpoint::id`].
        checkpoint: String,
        /// The file's path in the project.
        file: String,
    },
    /// Workspace `workspace`'s branch and the files changed in its working copy.
    Git {
        /// The workspace's id.
        workspace: String,
    },
    /// The diff of `file` in workspace `workspace`'s working copy.
    WorkingDiff {
        /// The workspace's id.
        workspace: String,
        /// The file's path in the project.
        file: String,
    },
    /// The CI runs of workspace `workspace`'s branch with their jobs.
    Ci {
        /// The workspace's id.
        workspace: String,
    },
    /// The end of the log of job `job` in workspace `workspace`'s CI.
    JobLog {
        /// The workspace's id.
        workspace: String,
        /// The [`CiJob::id`].
        job: String,
    },
    /// The last [`TERMINAL_LINES`] lines of terminal `session`.
    Terminal {
        /// The terminal's session id.
        session: String,
    },
    /// The entries of folder `path` of workspace `workspace`, `""` for the project's folder.
    Folder {
        /// The workspace's id.
        workspace: String,
        /// The folder's path in the project.
        path: String,
    },
    /// The text of file `path` of workspace `workspace`.
    File {
        /// The workspace's id.
        workspace: String,
        /// The file's path in the project.
        path: String,
    },
    /// File `path` of workspace `workspace` to preview, with its content (E264).
    Preview {
        /// The workspace's id.
        workspace: String,
        /// The file's path in the project.
        path: String,
    },
    /// Order `session` of the Software Factory.
    Order {
        /// The order's session id.
        session: String,
    },
    /// The diff of `file` in order `session`'s branch against its base.
    OrderDiff {
        /// The order's session id.
        session: String,
        /// The file's path in the project.
        file: String,
    },
}

impl Want {
    /// The workspace or session it is about, whose id starts with its Mac's prefix.
    pub fn target(&self) -> &str {
        match self {
            Want::Changes { session }
            | Want::CheckpointDiff { session, .. }
            | Want::Terminal { session }
            | Want::Order { session }
            | Want::OrderDiff { session, .. } => session,
            Want::Git { workspace }
            | Want::WorkingDiff { workspace, .. }
            | Want::Ci { workspace }
            | Want::JobLog { workspace, .. }
            | Want::Folder { workspace, .. }
            | Want::File { workspace, .. }
            | Want::Preview { workspace, .. } => workspace,
        }
    }

    /// The id [`Want::target`] reads, to readdress the fetch.
    pub fn target_mut(&mut self) -> &mut String {
        match self {
            Want::Changes { session }
            | Want::CheckpointDiff { session, .. }
            | Want::Terminal { session }
            | Want::Order { session }
            | Want::OrderDiff { session, .. } => session,
            Want::Git { workspace }
            | Want::WorkingDiff { workspace, .. }
            | Want::Ci { workspace }
            | Want::JobLog { workspace, .. }
            | Want::Folder { workspace, .. }
            | Want::File { workspace, .. }
            | Want::Preview { workspace, .. } => workspace,
        }
    }
}

/// What a Mac fetched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Detail {
    /// For [`Want::Changes`].
    Changes(Changes),
    /// For [`Want::CheckpointDiff`], [`Want::WorkingDiff`] and [`Want::OrderDiff`].
    Diff(FileDiff),
    /// For [`Want::Git`].
    Git(GitView),
    /// For [`Want::Ci`].
    Ci(CiView),
    /// For [`Want::JobLog`] and [`Want::Terminal`].
    Text(TextTail),
    /// For [`Want::Folder`].
    Folder(Listing),
    /// For [`Want::File`].
    File(FileText),
    /// For [`Want::Preview`].
    Preview(crate::FilePreview),
    /// For [`Want::Order`].
    Order(OrderView),
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    /// It is new.
    Added,
    /// Its content changed.
    Modified,
    /// It is gone.
    Deleted,
    /// It moved, maybe changing too.
    Renamed,
    /// Git does not track it yet.
    Untracked,
}

/// A changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    /// Its path in the project.
    pub path: String,
    /// How it changed.
    pub change: Change,
    /// Lines added, `None` when not counted, as for a binary file.
    pub added: Option<u32>,
    /// Lines removed.
    pub removed: Option<u32>,
}

/// A checkpoint of an agent thread: the project as it was before a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    /// What a [`Want::CheckpointDiff`] and an [`crate::Action::Restore`] name.
    pub id: String,
    /// The prompt it was taken before, shortened.
    pub title: String,
    /// When it was taken, in milliseconds since 1970.
    pub at: Option<u64>,
    /// The files changed since.
    pub files: Vec<FileChange>,
}

/// The checkpoints of an agent thread, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    /// The checkpoints.
    pub checkpoints: Vec<Checkpoint>,
    /// The HEAD commit when they were read, which a restore names.
    pub head: String,
    /// Why there are none, such as a folder without Git.
    pub reason: Option<String>,
}

/// What a diff line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffKind {
    /// A hunk's header, such as `@@ -1,3 +1,4 @@`.
    Hunk,
    /// Unchanged.
    Context,
    /// Added.
    Added,
    /// Removed.
    Removed,
}

/// A line of a diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    /// What it is.
    pub kind: DiffKind,
    /// Its text without the leading `+`, `-` or space.
    pub text: String,
}

/// The diff of one file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    /// Its path in the project.
    pub path: String,
    /// Its lines, at most [`MAX_LINES`].
    pub lines: Vec<DiffLine>,
    /// Lines were left out.
    pub truncated: bool,
    /// Why there are no lines, such as a binary file or a file left out for its secrets.
    pub reason: Option<String>,
}

impl FileDiff {
    /// The diff of `path` read from unified diff `text`, headers before the first hunk left out.
    pub fn parse(path: &str, text: &str) -> FileDiff {
        let mut lines = Vec::new();
        let mut truncated = false;
        let mut in_hunk = false;
        for raw in text.lines() {
            let (kind, rest) = if raw.starts_with("@@") {
                in_hunk = true;
                (DiffKind::Hunk, raw)
            } else if !in_hunk {
                continue;
            } else if let Some(rest) = raw.strip_prefix('+') {
                (DiffKind::Added, rest)
            } else if let Some(rest) = raw.strip_prefix('-') {
                (DiffKind::Removed, rest)
            } else if let Some(rest) = raw.strip_prefix(' ') {
                (DiffKind::Context, rest)
            } else if raw.starts_with('\\') {
                continue;
            } else {
                (DiffKind::Context, raw)
            };
            if lines.len() == MAX_LINES {
                truncated = true;
                break;
            }
            lines.push(DiffLine {
                kind,
                text: rest.to_owned(),
            });
        }
        FileDiff {
            path: path.to_owned(),
            lines,
            truncated,
            reason: None,
        }
    }
}

/// A workspace's branch and working copy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitView {
    /// The top of the working tree, on the host that owns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The branch checked out, `None` for a detached HEAD.
    pub branch: Option<String>,
    /// The HEAD commit, which a commit and a push name.
    pub head: String,
    /// The upstream branch, such as `origin/main`.
    pub upstream: Option<String>,
    /// Commits the branch has that its upstream lacks.
    pub ahead: u32,
    /// Commits its upstream has that the branch lacks.
    pub behind: u32,
    /// The files changed in the working copy.
    pub files: Vec<FileChange>,
    /// Commit and push are allowed: the folder is trusted.
    pub trusted: bool,
    /// Why there is nothing, such as a folder without Git.
    pub reason: Option<String>,
}

/// A CI job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiJob {
    /// What a [`Want::JobLog`] and an [`crate::Action::FixCi`] name.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub status: Status,
    /// How it ended, when it is [`Status::Idle`].
    #[serde(default)]
    pub end: CiEnd,
}

/// A CI run of the workspace's branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiRun {
    /// What an [`crate::Action::RerunCi`] names.
    pub id: String,
    /// Its title, such as the commit message or the workflow.
    pub title: String,
    /// Where it stands.
    pub status: Status,
    /// How it ended, when it is [`Status::Idle`].
    #[serde(default)]
    pub end: CiEnd,
    /// The commit it ran on, shortened.
    pub commit: String,
    /// When it started, in milliseconds since 1970.
    pub at: Option<u64>,
    /// Its jobs.
    pub jobs: Vec<CiJob>,
}

/// The CI of a workspace's branch, newest run first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiView {
    /// The branch.
    pub branch: String,
    /// The runs.
    pub runs: Vec<CiRun>,
    /// Why there are none, such as no CI signed in.
    pub reason: Option<String>,
}

/// The last lines of a log or a terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextTail {
    /// What it is, such as the job's or the terminal's name.
    pub title: String,
    /// The lines, oldest first, secrets masked.
    pub lines: Vec<String>,
    /// Earlier lines were left out.
    pub truncated: bool,
    /// The command a terminal runs, which an [`crate::Action::Interrupt`] stops.
    pub running: Option<String>,
    /// Why there are no lines.
    pub reason: Option<String>,
    /// The terminal's session id, set in the answer to an [`crate::Action::NewTerminal`].
    #[serde(default)]
    pub session: Option<String>,
}

impl TextTail {
    /// The last `max` of `lines`, with [`TextTail::truncated`] set when some were left out.
    pub fn of(title: &str, lines: Vec<String>, max: usize) -> TextTail {
        let skip = lines.len().saturating_sub(max);
        TextTail {
            title: title.to_owned(),
            truncated: skip > 0,
            lines: lines.into_iter().skip(skip).collect(),
            running: None,
            reason: None,
            session: None,
        }
    }
}

/// An entry of a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Its name.
    pub name: String,
    /// It is a folder.
    pub folder: bool,
    /// Its size in bytes, for a file.
    pub size: Option<u64>,
}

/// A folder's entries, folders first, each group by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// The folder's path in the project, `""` for the project's folder.
    pub path: String,
    /// Its entries, without those `.gitignore` excludes.
    pub entries: Vec<Entry>,
    /// Why there are none.
    pub reason: Option<String>,
}

/// A file's text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileText {
    /// Its path in the project.
    pub path: String,
    /// Its text, secrets masked, at most [`MAX_FILE_BYTES`].
    pub text: String,
    /// Its end was left out.
    pub truncated: bool,
    /// Why there is no text, such as a binary file or a file left out for its secrets.
    pub reason: Option<String>,
    /// The fingerprint of the file's content when the iPhone may change it (E263): whole, nothing masked, in a
    /// trusted local workspace; [`crate::Action::SaveFile`] names it.
    #[serde(default)]
    pub revision: Option<String>,
}

/// What an order asks of the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderRequest {
    /// What an [`OrderAct::Answer`] or [`OrderAct::Decide`] names.
    pub id: String,
    /// It asks to allow something, as opposed to a question answered in words.
    pub permission: bool,
    /// What it asks.
    pub text: String,
}

/// A check of an order's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderCheck {
    /// Its name, such as the gate's command.
    pub name: String,
    /// It passed.
    pub passed: bool,
}

/// What the user can do with an order in the state it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OrderAction {
    /// Approve the specification (G1).
    Approve,
    /// Comment on the specification.
    Comment,
    /// Send it back to the builder with a text.
    Back,
    /// Accept the result (G2).
    Accept,
    /// Go on after a pause.
    Continue,
    /// Resume after a failure.
    Resume,
    /// Abort it.
    Abort,
}

/// An order of the Software Factory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderView {
    /// Its title.
    pub title: String,
    /// Where it stands.
    pub status: Status,
    /// Its station and state in words, such as „Bau · läuft“.
    pub state: String,
    /// What the order asks for, as markdown.
    pub description: String,
    /// The acceptance criteria.
    pub criteria: Vec<String>,
    /// What waits for the user.
    pub requests: Vec<OrderRequest>,
    /// The checks of its result.
    pub checks: Vec<OrderCheck>,
    /// The files its branch changes.
    pub files: Vec<FileChange>,
    /// The fingerprint of the result an [`OrderAct::Accept`] names.
    pub fingerprint: Option<String>,
    /// The diff must be opened before it can be accepted.
    pub needs_diff: bool,
    /// What the user can do now.
    pub actions: Vec<OrderAction>,
    /// What the user may still change, while it is a draft that has not started (E219); `None` for an order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<OrderDraft>,
}

/// An order's draft as the iPhone edits it: texts and criteria in [`OrderView`], the course and what holds it back here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderDraft {
    /// It runs with the planner first, else straight to the builder (E220).
    pub planned: bool,
    /// The folder can run the course with planning.
    pub can_plan: bool,
    /// It can start as it reads now.
    pub startable: bool,
    /// What holds it back first, then its notes, in words.
    pub messages: Vec<String>,
    /// The names of the files it brings along, which only the Mac changes.
    pub files: Vec<String>,
}

/// What a draft reads after the iPhone changed it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftEdit {
    /// Its title.
    pub title: String,
    /// What it asks for.
    pub description: String,
    /// Its acceptance criteria.
    pub criteria: Vec<String>,
    /// It runs with the planner first.
    pub planned: bool,
}

/// What an [`crate::Action::Order`] does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderAct {
    /// Approves the specification.
    Approve,
    /// Comments on the specification.
    Comment(String),
    /// Sends the order back to the builder.
    Back(String),
    /// Answers question `request` in words.
    Answer {
        /// The [`OrderRequest::id`].
        request: String,
        /// The answer.
        text: String,
    },
    /// Allows or refuses request `request`.
    Decide {
        /// The [`OrderRequest::id`].
        request: String,
        /// Allows it.
        allow: bool,
    },
    /// The user saw the diff.
    DiffOpened,
    /// Accepts the result with fingerprint `fingerprint`.
    Accept {
        /// The [`OrderView::fingerprint`] the user saw.
        fingerprint: String,
    },
    /// Goes on after a pause.
    Continue,
    /// Resumes after a failure.
    Resume,
    /// Aborts the order.
    Abort,
    /// Deletes the order once it finished, aborting it first while it is still open (E270); discards a draft.
    Delete,
    /// Keeps a draft as the edit reads.
    EditDraft(DraftEdit),
    /// Keeps a draft as the edit reads and starts it as an order.
    StartDraft(DraftEdit),
}

/// How a command ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// Carried out; for a `Fetch`, its detail is there.
    Done,
    /// Not carried out, with why in one sentence.
    Refused(String),
}

/// A Mac's acknowledgement of a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// The command's id.
    pub command: String,
    /// How it ended.
    pub outcome: Outcome,
    /// When, in milliseconds since 1970.
    pub at: u64,
}

/// Whether file `path` is one a Mac never hands out, as its name or a folder it lies in says it holds keys or
/// credentials (E248).
pub fn is_secret_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('/').filter(|part| !part.is_empty()).collect();
    let in_folder = |folder: &str, name: &str| parts.windows(2).any(|pair| pair == [folder, name]);
    parts.iter().any(|part| is_secret_name(part)) || in_folder(".kube", "config") || in_folder(".docker", "config.json")
}

/// Whether a file or folder named `name`, in lower case, holds keys or credentials.
fn is_secret_name(name: &str) -> bool {
    let extension = name.rsplit_once('.').map(|(_, e)| e);
    name.starts_with(".env")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
        || name.starts_with("credentials")
        || (name.starts_with("service-account") && name.ends_with(".json"))
        || name.ends_with(".tfvars")
        || name.ends_with(".tfvars.json")
        || name.contains(".tfstate")
        || matches!(
            name,
            ".netrc" | ".npmrc" | ".pypirc" | ".git-credentials" | ".pgpass" | ".ssh" | ".aws" | ".gnupg"
        )
        || matches!(
            extension,
            Some("pem" | "key" | "p12" | "pfx" | "keystore" | "jks" | "p8" | "keychain-db")
        )
}

/// Path `path` of a [`Want`] made safe to join to a project folder: relative, without `..`, `.` or empty parts;
/// `None` for one that would leave the folder.
pub fn relative_path(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    if path.starts_with('/') || parts.contains(&"..") || parts.iter().any(|p| p.contains('\0')) {
        return None;
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{from_json, to_json};

    #[test]
    fn a_unified_diff_becomes_lines_without_its_headers() {
        let text =
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n\\ No newline at end of file\n";
        let diff = FileDiff::parse("x", text);
        let kinds: Vec<DiffKind> = diff.lines.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [DiffKind::Hunk, DiffKind::Context, DiffKind::Removed, DiffKind::Added]
        );
        assert_eq!(diff.lines[2].text, "old");
        assert!(!diff.truncated);
        let long: String = std::iter::once("@@ -1 +1 @@\n".to_owned())
            .chain((0..MAX_LINES + 5).map(|n| format!("+{n}\n")))
            .collect();
        let diff = FileDiff::parse("y", &long);
        assert_eq!(diff.lines.len(), MAX_LINES);
        assert!(diff.truncated);
    }

    #[test]
    fn a_tail_keeps_the_newest_lines() {
        let lines: Vec<String> = (0..10).map(|n| n.to_string()).collect();
        let tail = TextTail::of("t", lines.clone(), 3);
        assert_eq!(tail.lines, ["7", "8", "9"]);
        assert!(tail.truncated);
        assert!(!TextTail::of("t", lines, 10).truncated);
    }

    #[test]
    fn key_files_are_never_handed_out() {
        for secret in [
            ".env",
            "app/.env.local",
            "id_rsa",
            "id_ed25519.pub",
            "certs/server.pem",
            "a.KEY",
            ".netrc",
            ".git-credentials",
            "AuthKey_ABC123.p8",
            ".pgpass",
            ".kube/config",
            "home/.docker/config.json",
            "prod.tfvars",
            "prod.tfvars.json",
            "terraform.tfstate",
            "terraform.tfstate.backup",
            "login.keychain-db",
            "service-account-prod.json",
            ".ssh/known_hosts",
            "backup/.aws/config",
            ".gnupg/pubring.kbx",
            ".env/settings.txt",
        ] {
            assert!(is_secret_file(secret), "{secret}");
        }
        for plain in [
            "src/main.rs",
            "README.md",
            "environment.rs",
            "keyboard.rs",
            "docs/keys.md",
            "config",
            "docker/config.json",
            "kube/config",
            "service-account.md",
            "src/ssh.rs",
        ] {
            assert!(!is_secret_file(plain), "{plain}");
        }
    }

    #[test]
    fn paths_stay_inside_the_project() {
        assert_eq!(relative_path("src//./main.rs").as_deref(), Some("src/main.rs"));
        assert_eq!(relative_path("").as_deref(), Some(""));
        assert_eq!(relative_path("../etc/passwd"), None);
        assert_eq!(relative_path("src/../../x"), None);
        assert_eq!(relative_path("/etc/passwd"), None);
    }

    #[test]
    fn details_and_receipts_survive_their_records() {
        let detail = Detail::Order(OrderView {
            title: "Login".into(),
            requests: vec![OrderRequest {
                id: "r1".into(),
                permission: false,
                text: "Which database?".into(),
            }],
            actions: vec![OrderAction::Approve, OrderAction::Abort],
            draft: None,
            ..OrderView::default()
        });
        assert_eq!(from_json::<Detail>(&to_json(&detail)), Some(detail));
        let receipt = Receipt {
            command: "c1".into(),
            outcome: Outcome::Refused("HEAD moved".into()),
            at: 1,
        };
        assert_eq!(from_json::<Receipt>(&to_json(&receipt)), Some(receipt));
        assert_eq!(detail_record("c1"), "detail-c1");
        assert_eq!(receipt_record("c1"), "receipt-c1");
        let want = Want::JobLog {
            workspace: "abcd1234-7".into(),
            job: "9".into(),
        };
        assert_eq!(want.target(), "abcd1234-7");
    }

    #[test]
    fn a_ci_job_says_it_was_skipped_and_one_from_an_older_mac_counts_as_success() {
        let job = CiJob {
            id: "5-51".into(),
            name: "contract".into(),
            status: Status::Idle,
            end: CiEnd::Skipped,
        };
        assert_eq!(from_json::<CiJob>(&to_json(&job)), Some(job));
        let older = r#"{"id":"5-51","name":"contract","status":"Idle"}"#;
        assert_eq!(from_json::<CiJob>(older).map(|job| job.end), Some(CiEnd::Success));
    }
}
