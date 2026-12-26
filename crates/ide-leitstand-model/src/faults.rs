//! The faults of an order's steps (E519): what the log keeps of an error of git, the disk or the service, untranslated
//! and with its kind, and the words of the user's language made of it when it shows. A fault says the same as the
//! error it was made of, and one without a known code its detail.

use std::io;

use ide_core::explain::Explain;
use ide_factory::fault::{Fault, FaultKind, NO_BASE, NOT_FROZEN, UNEXPECTED_RESULT};
use splat_i18n::{t, tf};

/// The code of git stopped at its time limit, which is tried again less often than the others.
pub const GIT_TIMED_OUT: &str = "git.timed_out";

/// What stops a step besides an error of git, the disk or the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    /// The work was lost before it answered.
    Lost,
    /// There is no snapshot of the refs from before the turn.
    NoRefsBefore,
    NoBranch(String),
    BranchTaken(String),
    /// The worktree is on another commit than the step expects.
    OtherCommit,
    NoWorktree,
    /// The order has no branch with a commit to start from.
    NoBase,
    /// The order's frozen agent configuration is missing.
    NotFrozen,
    /// A step came back with the result of another one.
    UnexpectedResult,
    NotACommit,
    /// The order's branch is no longer at the accepted commit.
    BranchMoved,
    Untrusted,
    /// The login shell's environment is missing.
    NoLogin,
    /// The secrets scan of what is to go out failed.
    OutgoingScan(Box<Fault>),
    /// The kept account of the day's spending could not be read.
    DayAccount(Box<Fault>),
    /// The project's prompt template at `place` could not be read.
    Template {
        place: String,
        of: Box<Fault>,
    },
}

impl Stopped {
    pub fn fault(self) -> Fault {
        use FaultKind::{NeedsUser, Permanent, Transient};
        let plain = |kind, code, detail: &str| Fault::new(kind, code, detail);
        match self {
            Stopped::Lost => plain(Transient, "step.lost", "the work was lost before it answered"),
            Stopped::NoRefsBefore => plain(
                Permanent,
                "step.no_refs_before",
                "no snapshot of the refs before the turn",
            ),
            Stopped::NoBranch(branch) => {
                Fault::new(NeedsUser, "step.no_branch", format!("no branch {branch}")).with([branch])
            }
            Stopped::BranchTaken(branch) => {
                let detail = format!("the branch {branch} exists already");
                Fault::new(NeedsUser, "step.branch_taken", detail).with([branch])
            }
            Stopped::OtherCommit => plain(
                NeedsUser,
                "step.other_commit",
                "the worktree is not at the expected commit",
            ),
            Stopped::NoWorktree => plain(Permanent, "step.no_worktree", "the order's worktree is gone"),
            Stopped::NoBase => plain(
                NeedsUser,
                NO_BASE,
                "the order has no branch with a commit to start from",
            ),
            Stopped::NotFrozen => plain(NeedsUser, NOT_FROZEN, "the order's agent configuration is not frozen"),
            Stopped::UnexpectedResult => plain(Permanent, UNEXPECTED_RESULT, "a step came back with another's result"),
            Stopped::NotACommit => plain(Permanent, "step.not_a_commit", "the accepted state is no commit"),
            Stopped::BranchMoved => plain(
                NeedsUser,
                "step.branch_moved",
                "the order's branch is not at the accepted commit",
            ),
            Stopped::Untrusted => plain(NeedsUser, "step.untrusted", "the folder is not trusted"),
            Stopped::NoLogin => plain(Transient, "step.no_login", "no environment of the login shell"),
            Stopped::OutgoingScan(of) => from(*of, "step.outgoing_scan", "the secrets scan failed"),
            Stopped::DayAccount(of) => from(*of, "step.day_account", "the day's account cannot be read"),
            Stopped::Template { place, of } => from(*of, "step.template", &place).with([place]),
        }
    }

    fn read(fault: &Fault) -> Option<Stopped> {
        let first = || fault.args().first().cloned();
        let of = || fault.of().cloned().map(Box::new);
        Some(match fault.code().strip_prefix("step.")? {
            "lost" => Stopped::Lost,
            "no_refs_before" => Stopped::NoRefsBefore,
            "no_branch" => Stopped::NoBranch(first()?),
            "branch_taken" => Stopped::BranchTaken(first()?),
            "other_commit" => Stopped::OtherCommit,
            "no_worktree" => Stopped::NoWorktree,
            "no_base" => Stopped::NoBase,
            "not_frozen" => Stopped::NotFrozen,
            "unexpected_result" => Stopped::UnexpectedResult,
            "not_a_commit" => Stopped::NotACommit,
            "branch_moved" => Stopped::BranchMoved,
            "untrusted" => Stopped::Untrusted,
            "no_login" => Stopped::NoLogin,
            "outgoing_scan" => Stopped::OutgoingScan(of()?),
            "day_account" => Stopped::DayAccount(of()?),
            "template" => Stopped::Template {
                place: first()?,
                of: of()?,
            },
            _ => return None,
        })
    }

    fn words(&self) -> String {
        match self {
            Stopped::Lost => t("Der Schritt konnte nicht laufen; versuch es noch einmal.").into(),
            Stopped::NoRefsBefore => t("Der Stand der Branches vor dem Zug ist nicht bekannt.").into(),
            Stopped::NoBranch(branch) => tf("Den Branch „{}“ gibt es nicht.", &[branch]),
            Stopped::BranchTaken(branch) => tf("Der Branch „{}“ ist schon vergeben.", &[branch]),
            Stopped::OtherCommit => t("Der Worktree steht nicht mehr auf dem erwarteten Commit.").into(),
            Stopped::NoWorktree => t("Der Worktree des Auftrags ist nicht mehr da.").into(),
            Stopped::NoBase => t("Der Auftrag hat keinen Branch mit einem Commit, von dem er ausgehen kann.").into(),
            Stopped::NotFrozen => t("Die eingefrorene Agenten-Konfiguration des Auftrags fehlt.").into(),
            Stopped::UnexpectedResult => t("Der Schritt meldete ein Ergebnis, das nicht zu ihm passt.").into(),
            Stopped::NotACommit => t("Der abgenommene Stand ist kein Commit.").into(),
            Stopped::BranchMoved => t("Der Branch des Auftrags steht nicht mehr auf dem abgenommenen Stand.").into(),
            Stopped::Untrusted => t("Der Ordner ist nicht vertraut; nichts wurde gesendet.").into(),
            Stopped::NoLogin => t("Die Umgebung der Login-Shell fehlt.").into(),
            Stopped::OutgoingScan(of) => tf("Die Secrets-Prüfung ist gescheitert: {}", &[&words(of)]),
            Stopped::DayAccount(of) => tf(
                "Was heute ausgegeben wurde, ist nicht lesbar ({}). Sobald es wieder lesbar ist, geht es von selbst weiter; „Weiter“ legt die Datei beiseite und zählt den Tag von vorn.",
                &[&words(of)],
            ),
            Stopped::Template { place, of } => format!("{place}: {}", words(of)),
        }
    }
}

/// The fault `code` that comes from `of` and helps against the same way.
fn from(of: Fault, code: &str, what: &str) -> Fault {
    let kind = of.kind().unwrap_or(FaultKind::Permanent);
    let detail = format!("{what}: {}", of.detail());
    Fault::new(kind, code, detail).from_fault(of)
}

/// What `fault` says to the user, in the language the app shows now.
pub fn words(fault: &Fault) -> String {
    let known = Stopped::read(fault)
        .map(|stopped| stopped.words())
        .or_else(|| git_error(fault).map(|error| error.explain()))
        .or_else(|| io_kind(fault).map(|kind| io::Error::from(kind).explain()))
        .or_else(|| ci_words(fault));
    known.unwrap_or_else(|| fault.detail().to_string())
}

/// Whether git failed as another git holds a lock, such as `index.lock`, which goes away once that one is done.
fn locked(output: &str) -> bool {
    output.contains(".lock'") && output.contains("File exists") || output.contains("could not lock config file")
}

/// What an order's log keeps of `error`.
pub fn of_git(error: &ide_git::Error) -> Fault {
    use FaultKind::{NeedsUser, Permanent, Transient};
    use ide_git::Error;
    let path = |path: &std::path::Path| vec![path.display().to_string()];
    let (kind, code, args) = match error {
        Error::GitMissing => (NeedsUser, "git.missing", Vec::new()),
        Error::NotARepository { path: at } => (NeedsUser, "git.not_a_repository", path(at)),
        Error::BareRepository { path: at } => (Permanent, "git.bare", path(at)),
        Error::UnsafeRepository { path: at, .. } => (NeedsUser, "git.unsafe", path(at)),
        Error::AuthFailed { .. } => (NeedsUser, "git.auth_failed", Vec::new()),
        Error::NoCredentialsThere { .. } => (NeedsUser, "git.no_credentials_there", Vec::new()),
        Error::Network { .. } => (Transient, "git.network", Vec::new()),
        Error::Conflicts { paths, .. } => (NeedsUser, "git.conflicts", vec![paths.len().to_string()]),
        Error::LocalChanges { paths, .. } => (NeedsUser, "git.local_changes", shown(paths)),
        Error::NothingToCommit => (Permanent, "git.nothing_to_commit", Vec::new()),
        Error::EmptyMessage => (Permanent, "git.empty_message", Vec::new()),
        Error::HookFailed { hook, .. } => (NeedsUser, "git.hook_failed", vec![hook.clone()]),
        Error::NotFastForward { .. } => (NeedsUser, "git.not_fast_forward", Vec::new()),
        Error::NoUpstream { .. } => (NeedsUser, "git.no_upstream", Vec::new()),
        Error::PushRejected { .. } => (NeedsUser, "git.push_rejected", Vec::new()),
        Error::OffBranch { branch } => (NeedsUser, "git.off_branch", vec![branch.clone()]),
        Error::NotMerged { branch, .. } => (NeedsUser, "git.not_merged", vec![branch.clone()]),
        Error::PatchDoesNotApply { .. } => (Permanent, "git.patch_does_not_apply", Vec::new()),
        Error::Binary { path: at } => (Permanent, "git.binary", path(at)),
        Error::Untracked { paths } => (Permanent, "git.untracked", shown(paths)),
        Error::InvalidName { name } => (Permanent, "git.invalid_name", vec![name.clone()]),
        Error::OutsideFolder { path: at } => (Permanent, "git.outside_folder", path(at)),
        Error::StashMoved => (Permanent, "git.stash_moved", Vec::new()),
        Error::Cancelled => (Permanent, "git.cancelled", Vec::new()),
        Error::TimedOut => (Transient, GIT_TIMED_OUT, Vec::new()),
        Error::OutputTooLarge => (Permanent, "git.output_too_large", Vec::new()),
        Error::Failed { output, .. } if locked(output) => (Transient, "git.failed", Vec::new()),
        Error::Failed { .. } | Error::Unexpected { .. } => (Permanent, "git.failed", Vec::new()),
        Error::UncheckedConfig { .. } => (NeedsUser, "git.failed", Vec::new()),
        Error::Io(error) => (io_fault_kind(error.kind()), "git.io", Vec::new()),
    };
    Fault::new(kind, code, error.to_string()).with(args)
}

fn shown(paths: &[std::path::PathBuf]) -> Vec<String> {
    /// One more than the sentence names, which then says that there are more.
    const NAMED: usize = 4;
    paths
        .iter()
        .take(NAMED)
        .map(|path| path.display().to_string())
        .collect()
}

/// The error of git `fault` was made of, as far as its sentence needs it.
fn git_error(fault: &Fault) -> Option<ide_git::Error> {
    use ide_git::Error;
    let output = String::new;
    let first = || fault.args().first().cloned();
    let path = || Some(std::path::PathBuf::from(first()?));
    let paths = || fault.args().iter().map(std::path::PathBuf::from).collect();
    Some(match fault.code().strip_prefix("git.")? {
        "missing" => Error::GitMissing,
        "not_a_repository" => Error::NotARepository { path: path()? },
        "bare" => Error::BareRepository { path: path()? },
        "unsafe" => Error::UnsafeRepository {
            path: path()?,
            output: output(),
        },
        "auth_failed" => Error::AuthFailed { output: output() },
        "no_credentials_there" => Error::NoCredentialsThere { output: output() },
        "network" => Error::Network { output: output() },
        "conflicts" => Error::Conflicts {
            paths: vec![Default::default(); first()?.parse().ok()?],
            output: output(),
        },
        "local_changes" => Error::LocalChanges {
            paths: paths(),
            output: output(),
        },
        "nothing_to_commit" => Error::NothingToCommit,
        "empty_message" => Error::EmptyMessage,
        "hook_failed" => Error::HookFailed {
            hook: first()?,
            output: output(),
        },
        "not_fast_forward" => Error::NotFastForward { output: output() },
        "no_upstream" => Error::NoUpstream { output: output() },
        "push_rejected" => Error::PushRejected {
            refs: Vec::new(),
            output: output(),
        },
        "off_branch" => Error::OffBranch { branch: first()? },
        "not_merged" => Error::NotMerged {
            branch: first()?,
            output: output(),
        },
        "patch_does_not_apply" => Error::PatchDoesNotApply { output: output() },
        "binary" => Error::Binary { path: path()? },
        "untracked" => Error::Untracked { paths: paths() },
        "invalid_name" => Error::InvalidName { name: first()? },
        "outside_folder" => Error::OutsideFolder { path: path()? },
        "stash_moved" => Error::StashMoved,
        "cancelled" => Error::Cancelled,
        "timed_out" => Error::TimedOut,
        "output_too_large" => Error::OutputTooLarge,
        "failed" => Error::Unexpected {
            what: fault.detail().to_string(),
        },
        "io" => Error::Io(io::Error::other(fault.detail().to_string())),
        _ => return None,
    })
}

/// The kinds of file errors that have a sentence of their own, by their code.
const IO_KINDS: [(io::ErrorKind, &str); 14] = [
    (io::ErrorKind::NotFound, "io.not_found"),
    (io::ErrorKind::PermissionDenied, "io.permission_denied"),
    (io::ErrorKind::StorageFull, "io.storage_full"),
    (io::ErrorKind::QuotaExceeded, "io.quota_exceeded"),
    (io::ErrorKind::ReadOnlyFilesystem, "io.read_only"),
    (io::ErrorKind::AlreadyExists, "io.already_exists"),
    (io::ErrorKind::IsADirectory, "io.is_a_directory"),
    (io::ErrorKind::NotADirectory, "io.not_a_directory"),
    (io::ErrorKind::DirectoryNotEmpty, "io.directory_not_empty"),
    (io::ErrorKind::TimedOut, "io.timed_out"),
    (io::ErrorKind::ConnectionRefused, "io.connection_refused"),
    (io::ErrorKind::FileTooLarge, "io.file_too_large"),
    (io::ErrorKind::InvalidFilename, "io.invalid_filename"),
    (io::ErrorKind::ResourceBusy, "io.resource_busy"),
];

fn io_fault_kind(kind: io::ErrorKind) -> FaultKind {
    use io::ErrorKind;
    match kind {
        ErrorKind::TimedOut
        | ErrorKind::ResourceBusy
        | ErrorKind::Interrupted
        | ErrorKind::WouldBlock
        | ErrorKind::ConnectionRefused => FaultKind::Transient,
        ErrorKind::PermissionDenied
        | ErrorKind::StorageFull
        | ErrorKind::QuotaExceeded
        | ErrorKind::ReadOnlyFilesystem => FaultKind::NeedsUser,
        _ => FaultKind::Permanent,
    }
}

/// What an order's log keeps of `error`.
pub fn of_io(error: &io::Error) -> Fault {
    let code = IO_KINDS
        .iter()
        .find(|(kind, _)| *kind == error.kind())
        .map_or("", |(_, code)| code);
    Fault::new(io_fault_kind(error.kind()), code, error.to_string())
}

fn io_kind(fault: &Fault) -> Option<io::ErrorKind> {
    IO_KINDS
        .iter()
        .find(|(_, code)| *code == fault.code())
        .map(|(kind, _)| *kind)
}

/// What an order's log keeps of `error`.
pub fn of_ci(error: &ide_ci::Error) -> Fault {
    use FaultKind::{NeedsUser, Permanent, Transient};
    use ide_ci::Error;
    let (kind, code, args) = match error {
        Error::Unauthorized { host } => (NeedsUser, "ci.unauthorized", vec![host.clone()]),
        Error::Forbidden { message } => (NeedsUser, "ci.forbidden", vec![message.clone()]),
        Error::MissingScope { host, scope } => (NeedsUser, "ci.missing_scope", vec![host.clone(), scope.clone()]),
        Error::NotFound { .. } => (NeedsUser, "ci.not_found", Vec::new()),
        Error::RateLimited { .. } => (Transient, "ci.rate_limited", Vec::new()),
        Error::Http { status, message } => {
            let kind = if *status >= 500 { Transient } else { Permanent };
            (kind, "ci.http", vec![status.to_string(), message.clone()])
        }
        Error::Network(message) => (Transient, "ci.network", vec![message.clone()]),
        Error::Decode(message) => (Permanent, "ci.decode", vec![message.clone()]),
        Error::Git(reason) => (Permanent, "ci.git", vec![reason.clone()]),
    };
    Fault::new(kind, code, error.to_string()).with(args)
}

/// A service's refusal in the CI panel's words.
fn ci_words(fault: &Fault) -> Option<String> {
    let arg = |index: usize| fault.args().get(index).map(String::as_str);
    Some(match fault.code().strip_prefix("ci.")? {
        "unauthorized" => tf("{} nimmt den Token nicht an.", &[arg(0)?]),
        "forbidden" => tf("Der Token darf das nicht: {}", &[arg(0)?]),
        "missing_scope" if arg(1)?.is_empty() => tf(
            "Dem Token von {} fehlen Schreibrechte: bei GitHub für Pull Requests und Issues, bei GitLab der Bereich „api“.",
            &[arg(0)?],
        ),
        "missing_scope" => tf("Dem Token von {} fehlt das Recht „{}“.", &[arg(0)?, arg(1)?]),
        "not_found" => t("Das Repository gibt es dort nicht, oder der Token sieht es nicht.").into(),
        "rate_limited" => t("Zu viele Anfragen; versuch es gleich noch einmal.").into(),
        "http" => tf("Der Dienst meldet {}: {}", &[arg(0)?, arg(1)?]),
        "network" => tf("Der Dienst ist nicht erreichbar: {}", &[arg(0)?]),
        "decode" => tf("Unerwartete Antwort: {}", &[arg(0)?]),
        "git" => tf("Git konnte das Repository nicht lesen. {}", &[arg(0)?]),
        _ => return None,
    })
}

#[cfg(test)]
#[path = "faults_tests.rs"]
mod tests;
