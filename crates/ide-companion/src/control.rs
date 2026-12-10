//! An agent thread as the iPhone shows it, and the commands the iPhone and its voice assistant send the Mac about
//! threads, workspaces and orders (E241, E245, E248). Both travel as JSON in records of the shared CloudKit container.

use serde::{Deserialize, Serialize};

use crate::{OrderAct, Status, Want};

/// The record type of an agent thread; one record per agent tab, named [`thread_record`].
pub const THREAD_TYPE: &str = "Thread";
/// The field holding the [`ThreadView`] as JSON.
pub const THREAD_FIELD: &str = "thread";
/// The record type of a command for a Mac; one record per command, named `cmd-<id>`.
pub const COMMAND_TYPE: &str = "Command";
/// The field holding the [`Command`] as JSON.
pub const COMMAND_FIELD: &str = "command";
/// What starts the name of the record among the commands that says when the iPhone app was last in front.
pub const HERE_PREFIX: &str = "here-";
/// That record's number field, in milliseconds since 1970.
pub const SEEN_FIELD: &str = "seen";
/// How long after the app was last seen in front the Macs read the commands every few seconds, in milliseconds.
pub const HERE_LIFETIME_MS: f64 = 2.0 * 60.0 * 1000.0;
/// What starts the name of the record among the commands that says when the app on a Mac last answered, followed by the
/// Mac's prefix; its [`SEEN_FIELD`] holds the time (E261).
pub const ALIVE_PREFIX: &str = "alive-";
/// How often the Mac app writes that record while the iPhone app is in front, in milliseconds.
pub const ALIVE_EVERY_MS: f64 = 10.0 * 1000.0;
/// How old that record may be for the iPhone to count the Mac reachable, in milliseconds.
pub const ALIVE_FRESH_MS: f64 = 25.0 * 1000.0;

/// The prefix of the Mac that workspace or session id `id` belongs to.
pub fn mac_prefix(id: &str) -> &str {
    id.split('-').next().unwrap_or(id)
}
/// How many images a prompt carries at most.
pub const MAX_IMAGES: usize = 4;

/// The asset field of a command's record that holds its image `index`.
pub fn image_field(index: usize) -> String {
    format!("image{index}")
}

/// What starts the last line of a user's message that names its images, such as `📷 2 images`.
pub const IMAGES_MARK: &str = "📷 ";

/// `text` with `note`, which names its images, as the last line of the user's message.
pub fn with_images(text: &str, note: &str) -> String {
    let text = text.trim_end();
    let sep = if text.is_empty() { "" } else { "\n" };
    format!("{text}{sep}{IMAGES_MARK}{note}")
}

/// The text of a user's message without the line [`with_images`] added.
pub fn without_images(text: &str) -> &str {
    match text.rsplit_once('\n') {
        Some((before, last)) if last.starts_with(IMAGES_MARK) => before,
        None if text.starts_with(IMAGES_MARK) => "",
        _ => text,
    }
}

/// How much of a thread's history a record carries, newest entries first kept.
pub const THREAD_BYTES: usize = 200_000;
/// How long a command waits for its Mac before it no longer counts, in milliseconds.
pub const COMMAND_LIFETIME_MS: f64 = 10.0 * 60.0 * 1000.0;
/// The record type that tells the iPhone an agent waits for an answer; created once per request, named
/// [`wait_record`], its creation shows a notification.
pub const WAIT_TYPE: &str = "Wait";
/// The string field with the notification's title, the workspace and thread.
pub const WAIT_TITLE: &str = "title";
/// The string field with the notification's text, what the agent asks.
pub const WAIT_TEXT: &str = "text";
/// The string field with the session the request belongs to, for opening its thread.
pub const WAIT_SESSION: &str = "session";

/// The record type of a notice that an agent asks for permission, which the iPhone shows with the buttons of
/// [`ASK_CATEGORY`] (E251); named [`wait_record`] like a `Wait`, with its fields and those below.
pub const ASK_TYPE: &str = "Ask";
/// The notification category whose buttons allow or refuse an `Ask` once.
pub const ASK_CATEGORY: &str = "ask";
/// The number field with the request's entry id.
pub const ASK_ENTRY: &str = "entry";
/// The string field with the id of the choice that allows once.
pub const ASK_ALLOW: &str = "allow";
/// The string field with the id of the choice that refuses.
pub const ASK_DENY: &str = "deny";

/// What a notice opens when tapped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The thread of agent session `0`, which waits for the user.
    Waits(String),
    /// The thread of agent session `0`, which finished.
    Done(String),
    /// Order session `0`, which waits for the user.
    Order(String),
    /// The CI of workspace `0`, whose pipeline failed.
    Ci(String),
}

impl Notice {
    /// The record name of the notice; `n` tells notices of the same session apart.
    pub fn record(&self, n: u64) -> String {
        match self {
            Notice::Waits(session) => wait_record(session, n),
            Notice::Done(session) => format!("done-{session}-{n}"),
            Notice::Order(session) => format!("order-{session}-{n}"),
            Notice::Ci(workspace) => format!("ci-{workspace}-{n}"),
        }
    }

    /// The notice record `record` is, `None` for a name of another kind.
    pub fn of_record(record: &str) -> Option<Notice> {
        let (kind, rest) = record.split_once('-')?;
        let (target, n) = rest.rsplit_once('-')?;
        if target.is_empty() || n.parse::<u64>().is_err() {
            return None;
        }
        let target = target.to_owned();
        match kind {
            "wait" => Some(Notice::Waits(target)),
            "done" => Some(Notice::Done(target)),
            "order" => Some(Notice::Order(target)),
            "ci" => Some(Notice::Ci(target)),
            _ => None,
        }
    }
}

/// The record name of the notice that request `entry` of session `session` waits.
pub fn wait_record(session: &str, entry: u64) -> String {
    format!("wait-{session}-{entry}")
}

/// The record name of the thread that is session `session` of the Macs' snapshots.
pub fn thread_record(session: &str) -> String {
    format!("thread-{session}")
}

/// An agent thread: its history and the requests that wait for the user.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadView {
    /// The session id of the Macs' snapshots.
    pub session: String,
    /// The workspace it belongs to.
    pub workspace: String,
    /// The tab's title.
    pub title: String,
    /// The agent's id, such as `claude` or `codex`.
    pub agent: String,
    /// Where the thread stands.
    pub status: Status,
    /// The newest entries in order, as many as fit [`THREAD_BYTES`].
    pub lines: Vec<Line>,
    /// What waits for the user's answer.
    pub requests: Vec<Request>,
    /// The model the agent runs with.
    #[serde(default)]
    pub model: Option<Setting>,
    /// The reasoning effort it runs with.
    #[serde(default)]
    pub effort: Option<Setting>,
    /// The models an [`Action::Configure`] can choose.
    #[serde(default)]
    pub models: Vec<Setting>,
    /// The efforts an [`Action::Configure`] can choose.
    #[serde(default)]
    pub efforts: Vec<Setting>,
    /// The work the agent keeps running beside its turn, then the latest that ended.
    #[serde(default)]
    pub tasks: Vec<Task>,
}

/// Work an agent keeps running beside its turn, such as a shell command or a subagent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// The agent's task id, which an [`Action::StopTask`] names.
    pub id: String,
    /// What sort of work it is.
    pub kind: TaskKind,
    /// What the user reads, such as the command.
    pub label: String,
    /// Where it stands.
    pub state: TaskState,
    /// When it started, in milliseconds since 1970.
    pub started: Option<u64>,
    /// When it ended, in milliseconds since 1970.
    pub ended: Option<u64>,
}

/// What sort of work a [`Task`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskKind {
    /// A shell command.
    Shell,
    /// A command watched for output.
    Monitor,
    /// A subagent.
    Subagent,
    /// A workflow.
    Workflow,
    /// Something else.
    Other,
}

/// Where a [`Task`] stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    /// Not yet running.
    Pending,
    /// Running.
    Running,
    /// Paused.
    Paused,
    /// Finished.
    Completed,
    /// Failed.
    Failed,
    /// Stopped before it finished.
    Stopped,
}

impl TaskState {
    /// Whether it has ended.
    pub fn ended(self) -> bool {
        matches!(self, TaskState::Completed | TaskState::Failed | TaskState::Stopped)
    }
}

/// A model or reasoning effort a thread offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    /// What [`Action::Configure`] sends back.
    pub id: String,
    /// What the Mac's picker calls it.
    pub label: String,
}

/// One entry of a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// The entry's id in the thread, stable while the entry changes.
    pub id: u64,
    /// What the entry is.
    pub role: Role,
    /// The message, the thought, a tool's title, a to-do list or a notice as plain text or markdown.
    pub text: String,
    /// Where a tool call stands; `None` for other entries.
    pub tool: Option<Step>,
    /// The agent still writes it.
    pub streaming: bool,
}

/// What an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// The user's message.
    User,
    /// The agent's answer.
    Agent,
    /// The agent's reasoning.
    Thought,
    /// A tool the agent calls.
    Tool,
    /// The agent's to-do list.
    Todos,
    /// A status line: an error, a retry, a limit.
    Notice,
    /// A request, answered or open; open ones are also in [`ThreadView::requests`].
    Request,
}

/// Where a tool call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Not started.
    Pending,
    /// Runs.
    Running,
    /// Finished.
    Done,
    /// Ended with an error.
    Failed,
}

/// A request that waits for the user: a permission, questions or a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// The entry's id, which an [`Action::Answer`] names.
    pub entry: u64,
    /// What kind of request it is.
    pub kind: RequestKind,
    /// What is asked, in one line.
    pub title: String,
    /// More about it: the command, the file, the question or the plan.
    pub detail: String,
    /// The answers, in the order the Mac shows them.
    pub choices: Vec<Choice>,
}

/// What kind of request it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestKind {
    /// The agent asks to use a tool.
    Permission,
    /// The agent asks questions with options.
    Question,
    /// The agent asks to carry out its plan.
    Plan,
}

/// One answer to a request; its id is what [`Action::Answer`] sends back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// What the Mac maps back to the answer.
    pub id: String,
    /// What the button says.
    pub label: String,
    /// Allows something, as opposed to refusing or rejecting it.
    pub allows: bool,
    /// Allows it for good, beyond this one request; voice never gives such an answer.
    #[serde(default)]
    pub always: bool,
}

/// A command for the Mac whose workspace or thread it names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Command {
    /// Unique; the record is `cmd-<id>`.
    pub id: String,
    /// When it was sent, in milliseconds since 1970.
    pub sent: f64,
    /// What it asks.
    pub action: Action,
}

/// An image attached to a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    /// Its file name, if it had one.
    pub name: Option<String>,
    /// Its type, such as `image/jpeg`.
    pub media_type: String,
    /// The asset field of the command's record that holds it, one of [`image_field`].
    pub field: String,
}

/// What a command asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// Sends `text` with `images` to thread `session` as the user's message, queued while a turn runs.
    Prompt {
        /// The thread's session id.
        session: String,
        /// The message.
        text: String,
        /// The images attached, at most [`MAX_IMAGES`]; their files are assets of the command's record.
        #[serde(default)]
        images: Vec<Image>,
    },
    /// Answers request `entry` of thread `session` with choice `choice`.
    Answer {
        /// The thread's session id.
        session: String,
        /// The request's entry id.
        entry: u64,
        /// The id of the chosen [`Choice`].
        choice: String,
    },
    /// Stops the turn that runs in thread `session`.
    Stop {
        /// The thread's session id.
        session: String,
    },
    /// Stops background task `task` of thread `session`.
    StopTask {
        /// The thread's session id.
        session: String,
        /// The [`Task::id`].
        task: String,
    },
    /// Has thread `session` run with `model` and `effort`, ids of its [`ThreadView::models`] and
    /// [`ThreadView::efforts`]; `None` keeps what it runs with.
    Configure {
        /// The thread's session id.
        session: String,
        /// The model's id.
        model: Option<String>,
        /// The effort's id.
        effort: Option<String>,
    },
    /// Opens a thread of agent `agent` in workspace `workspace`, sending `prompt` if there is one.
    NewThread {
        /// The workspace's id.
        workspace: String,
        /// The agent's id, such as `claude` or `codex`.
        agent: String,
        /// The first message.
        prompt: Option<String>,
    },
    /// Has the Mac write what `want` names as the command's `Detail` record (E248).
    Fetch(Want),
    /// Restores the project of agent thread `session` to checkpoint `checkpoint`, refused when HEAD is no longer
    /// `head` (E249, E250).
    Restore {
        /// The thread's session id.
        session: String,
        /// The [`crate::Checkpoint::id`].
        checkpoint: String,
        /// The HEAD commit the iPhone saw.
        head: String,
    },
    /// Commits every change of workspace `workspace` with `message`, refused when HEAD is no longer `head` (E252).
    Commit {
        /// The workspace's id.
        workspace: String,
        /// The commit message.
        message: String,
        /// The HEAD commit the iPhone saw.
        head: String,
    },
    /// Pushes workspace `workspace`'s branch, refused when HEAD is no longer `head` (E252).
    Push {
        /// The workspace's id.
        workspace: String,
        /// The HEAD commit the iPhone saw.
        head: String,
    },
    /// Runs the failed jobs of CI run `run` of workspace `workspace` again.
    RerunCi {
        /// The workspace's id.
        workspace: String,
        /// The [`crate::CiRun::id`].
        run: String,
    },
    /// Opens an agent thread in workspace `workspace` with the end of CI job `job`'s log, as the Mac's CI panel does.
    FixCi {
        /// The workspace's id.
        workspace: String,
        /// The [`crate::CiJob::id`].
        job: String,
    },
    /// Stops what terminal `session` runs, as Ctrl-C does (E253).
    Interrupt {
        /// The terminal's session id.
        session: String,
    },
    /// Does `act` with order `session` of the Software Factory (E254).
    Order {
        /// The order's session id.
        session: String,
        /// What to do.
        act: OrderAct,
    },
    /// Starts an order in workspace `workspace` from `text`, its first line the title.
    NewOrder {
        /// The workspace's id.
        workspace: String,
        /// What the order asks for.
        text: String,
    },
    /// Creates file `path` of workspace `workspace` with `text`, refused when it exists (E258).
    CreateFile {
        /// The workspace's id.
        workspace: String,
        /// The file's path in the project.
        path: String,
        /// What the file holds.
        text: String,
    },
    /// Replaces the text of file `path` of workspace `workspace` with `text`, refused when the file no longer has the
    /// content `revision` names or an editor on the Mac holds unsaved changes of it (E263).
    SaveFile {
        /// The workspace's id.
        workspace: String,
        /// The file's path in the project.
        path: String,
        /// What the file holds from now on.
        text: String,
        /// The [`crate::FileText::revision`] the iPhone changed.
        revision: String,
    },
    /// Opens a terminal in workspace `workspace` that runs `command` if there is one; the Mac answers with the
    /// terminal's lines as a detail, whose [`crate::TextTail::session`] names it (E259).
    NewTerminal {
        /// The workspace's id.
        workspace: String,
        /// The command to run.
        command: Option<String>,
    },
    /// Types `text` and Enter into terminal `session` (E259): a command when `running` is `None` and the shell
    /// waits, else an answer to the program `running` names, refused when another one runs by then.
    TypeLine {
        /// The terminal's session id.
        session: String,
        /// The line.
        text: String,
        /// The program the iPhone saw running.
        running: Option<String>,
    },
}

impl Action {
    /// The workspace or session the command is about, whose id starts with its Mac's prefix.
    pub fn target(&self) -> &str {
        match self {
            Action::Prompt { session, .. }
            | Action::Answer { session, .. }
            | Action::Stop { session }
            | Action::StopTask { session, .. }
            | Action::Configure { session, .. }
            | Action::Restore { session, .. }
            | Action::Interrupt { session }
            | Action::TypeLine { session, .. }
            | Action::Order { session, .. } => session,
            Action::NewThread { workspace, .. }
            | Action::Commit { workspace, .. }
            | Action::Push { workspace, .. }
            | Action::RerunCi { workspace, .. }
            | Action::FixCi { workspace, .. }
            | Action::NewOrder { workspace, .. }
            | Action::CreateFile { workspace, .. }
            | Action::SaveFile { workspace, .. }
            | Action::NewTerminal { workspace, .. } => workspace,
            Action::Fetch(want) => want.target(),
        }
    }
}

/// The record name of command `id`.
pub fn command_record(id: &str) -> String {
    format!("cmd-{id}")
}

impl Command {
    /// The record name of the command.
    pub fn record(&self) -> String {
        command_record(&self.id)
    }

    /// Whether the command is for the Mac whose ids start with `prefix`.
    pub fn is_for(&self, prefix: &str) -> bool {
        self.action.target().starts_with(&format!("{prefix}-"))
    }

    /// Whether the command waited too long to be carried out at `now`.
    pub fn expired(&self, now: f64) -> bool {
        now - self.sent > COMMAND_LIFETIME_MS
    }
}

/// How long an iPhone keeps a command in its presence record, in milliseconds, so that the Macs see each of several
/// commands sent at once within their next read of it instead of waiting for a query to find them.
pub const HINT_KEEP_MS: f64 = 15_000.0;
/// The most commands a presence record carries.
pub const HINT_KEEP: usize = 8;
/// The most bytes of JSON the commands in a presence record take; the oldest go first.
pub const HINT_BYTES: usize = 64 * 1024;

/// The presence record's command field for `recent`, oldest first: those sent within [`HINT_KEEP_MS`] of the last,
/// at most [`HINT_KEEP`] and [`HINT_BYTES`].
pub fn hint_json(recent: &[Command]) -> String {
    let last = recent.last().map_or(0.0, |command| command.sent);
    let mut kept: Vec<&Command> = recent
        .iter()
        .filter(|command| last - command.sent <= HINT_KEEP_MS)
        .collect();
    let excess = kept.len().saturating_sub(HINT_KEEP);
    kept.drain(..excess);
    let mut json = to_json(&kept);
    while json.len() > HINT_BYTES && kept.len() > 1 {
        kept.remove(0);
        json = to_json(&kept);
    }
    json
}

/// The commands a presence record's command field carries: a list, or the one command an older app wrote there.
pub fn hinted(text: &str) -> Vec<Command> {
    from_json::<Vec<Command>>(text)
        .or_else(|| from_json::<Command>(text).map(|command| vec![command]))
        .unwrap_or_default()
}

/// Serialises `value` as a record's field holds it.
pub fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// The value a record's field holds, `None` for one this version cannot read.
pub fn from_json<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    serde_json::from_str(text).ok()
}

/// Drops the oldest lines until the thread's JSON fits `bytes`.
pub fn fit(view: &mut ThreadView, bytes: usize) {
    let mut size = to_json(view).len();
    let mut drop = 0;
    while size > bytes && drop < view.lines.len() {
        size -= to_json(&view.lines[drop]).len() + 1;
        drop += 1;
    }
    view.lines.drain(..drop);
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_presence_record_carries_the_commands_of_the_last_seconds_and_reads_an_older_single_one() {
        let command = |n: u32, sent: f64| Command {
            id: format!("c{n}"),
            sent,
            action: Action::Stop { session: "s".into() },
        };
        let recent: Vec<Command> = (0..12).map(|n| command(n, 100_000.0 + f64::from(n))).collect();
        let kept = hinted(&hint_json(&recent));
        assert_eq!(kept.len(), HINT_KEEP);
        assert_eq!(kept.last().map(|c| c.id.as_str()), Some("c11"));
        let old = [command(0, 0.0), command(1, HINT_KEEP_MS + 1.0)];
        assert_eq!(hinted(&hint_json(&old)), vec![old[1].clone()]);
        assert_eq!(hinted(&to_json(&old[0])), vec![old[0].clone()]);
        assert!(hinted("{").is_empty());
    }
    use super::*;

    fn line(id: u64, text: &str) -> Line {
        Line {
            id,
            role: Role::Agent,
            text: text.into(),
            tool: None,
            streaming: false,
        }
    }

    #[test]
    fn commands_survive_their_record_and_know_their_mac() {
        let command = Command {
            id: "1".into(),
            sent: 1000.0,
            action: Action::Prompt {
                session: "abcd1234-7-3".into(),
                text: "run the tests".into(),
                images: vec![],
            },
        };
        let read: Command = from_json(&to_json(&command)).expect("reads back");
        assert_eq!(read, command);
        assert_eq!(read.record(), "cmd-1");
        assert!(read.is_for("abcd1234"));
        assert!(!read.is_for("abcd"));
        assert!(!read.expired(1000.0 + COMMAND_LIFETIME_MS));
        assert!(read.expired(1001.0 + COMMAND_LIFETIME_MS));
    }

    #[test]
    fn prompts_carry_their_images_and_older_ones_read_without() {
        let command = Command {
            id: "2".into(),
            sent: 1000.0,
            action: Action::Prompt {
                session: "abcd1234-7-3".into(),
                text: String::new(),
                images: (0..MAX_IMAGES)
                    .map(|n| Image {
                        name: (n == 0).then(|| "IMG_0001.jpg".into()),
                        media_type: "image/jpeg".into(),
                        field: image_field(n),
                    })
                    .collect(),
            },
        };
        let read: Command = from_json(&to_json(&command)).expect("reads back");
        assert_eq!(read, command);
        let old = r#"{"id":"3","sent":1.0,"action":{"Prompt":{"session":"a-1","text":"hi"}}}"#;
        let read: Command = from_json(old).expect("reads without images");
        assert_eq!(
            read.action,
            Action::Prompt {
                session: "a-1".into(),
                text: "hi".into(),
                images: vec![],
            }
        );
        assert_eq!(image_field(3), "image3");
    }

    #[test]
    fn threads_offer_settings_and_older_records_read_without() {
        let setting = |id: &str| Setting {
            id: id.into(),
            label: id.to_uppercase(),
        };
        let view = ThreadView {
            session: "a-1".into(),
            model: Some(setting("opus")),
            effort: Some(setting("high")),
            models: vec![setting("opus"), setting("sonnet")],
            efforts: vec![setting("low"), setting("high")],
            ..ThreadView::default()
        };
        assert_eq!(from_json::<ThreadView>(&to_json(&view)), Some(view));
        let old = r#"{"session":"a-1","workspace":"a","title":"t","agent":"claude","status":"Idle","lines":[],"requests":[]}"#;
        let read: ThreadView = from_json(old).expect("reads without settings");
        assert!(read.model.is_none() && read.models.is_empty() && read.efforts.is_empty());
        let configure = Action::Configure {
            session: "abcd1234-7-3".into(),
            model: None,
            effort: Some("high".into()),
        };
        assert_eq!(configure.target(), "abcd1234-7-3");
    }

    #[test]
    fn a_messages_image_line_comes_off_again() {
        let both = with_images("look at this ", "2 images");
        assert_eq!(both, "look at this\n📷 2 images");
        assert_eq!(without_images(&both), "look at this");
        assert_eq!(with_images("", "1 image"), "📷 1 image");
        assert_eq!(without_images(&with_images("", "1 image")), "");
        assert_eq!(without_images("a\nb"), "a\nb");
    }

    #[test]
    fn notices_name_what_a_tap_opens() {
        for notice in [
            Notice::Waits("abcd1234-7-3".into()),
            Notice::Done("abcd1234-7-3".into()),
            Notice::Order("abcd1234-7-order-o-17".into()),
            Notice::Ci("abcd1234-7".into()),
        ] {
            assert_eq!(Notice::of_record(&notice.record(42)), Some(notice));
        }
        assert_eq!(Notice::of_record("thread-a-1"), None);
        assert_eq!(Notice::of_record("wait-a-x"), None);
        assert_eq!(Notice::of_record("wait--1"), None);
    }

    #[test]
    fn a_long_thread_keeps_its_newest_lines() {
        let mut view = ThreadView {
            session: "s".into(),
            lines: (0..100).map(|n| line(n, &"x".repeat(100))).collect(),
            ..ThreadView::default()
        };
        fit(&mut view, 2_000);
        assert!(to_json(&view).len() <= 2_000);
        assert_eq!(view.lines.last().map(|l| l.id), Some(99));
        assert!(view.lines.len() < 100);
        assert_eq!(thread_record("a-1"), "thread-a-1");
    }
}
