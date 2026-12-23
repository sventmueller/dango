//! What the demo's Macs answer to a fetch, so every screen of the app can be looked at without a Mac.

use super::Demo;
use crate::{
    Change, Changes, Checkpoint, CiEnd, CiJob, CiRun, CiView, Detail, Entry, FileChange, FileDiff, FileText, GitView,
    Listing, OrderAction, OrderCheck, OrderRequest, OrderView, Status, TextTail, Want,
};

const HEAD: &str = "3f9c2a1e8b7d4c6f0a5e9d2b1c8f7e6a5d4c3b2a";

const LOGIN_DIFF: &str = "@@ -12,9 +12,12 @@ pub struct Login {

 fn validate(form: &Login) -> Result<(), Error> {
     if form.email.is_empty() {
         return Err(Error::MissingEmail);
     }
-    Ok(())
+    if form.password.trim().is_empty() {
+        return Err(Error::MissingPassword);
+    }
+    Ok(())
 }

 #[cfg(test)]
";

const README: &str = "# App

The app behind the login form.

## Build

```sh
cargo build --release
```

Run the tests with `cargo test`.
";

/// The time `minutes` ago in milliseconds since 1970, so the demo's times read as recent.
fn ago(minutes: u64) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
    now.saturating_sub(minutes * 60_000)
}

fn change(path: &str, change: Change, added: u32, removed: u32) -> FileChange {
    FileChange {
        path: path.into(),
        change,
        added: Some(added),
        removed: Some(removed),
    }
}

fn job(id: &str, name: &str, status: Status) -> CiJob {
    CiJob {
        id: id.into(),
        name: name.into(),
        status,
        end: CiEnd::Success,
    }
}

fn entry(name: &str, folder: bool, size: u64) -> Entry {
    Entry {
        name: name.into(),
        folder,
        size: (!folder).then_some(size),
    }
}

impl Demo {
    /// What the demo's Mac answers to `want`, `None` where it has nothing.
    pub fn detail(&self, want: &Want) -> Option<Detail> {
        Some(match want {
            Want::Changes { .. } => Detail::Changes(changes()),
            Want::CheckpointDiff { file, .. } | Want::WorkingDiff { file, .. } | Want::OrderDiff { file, .. } => {
                Detail::Diff(FileDiff::parse(file, LOGIN_DIFF))
            }
            Want::Git { workspace } => Detail::Git(git(workspace)),
            Want::Ci { .. } => Detail::Ci(ci()),
            Want::JobLog { .. } => Detail::Text(TextTail::of("test", log(), crate::MAX_LINES)),
            Want::Terminal { .. } => Detail::Text(terminal()),
            Want::Folder { path, .. } => Detail::Folder(folder(path)),
            Want::File { path, .. } => Detail::File(FileText {
                path: path.clone(),
                text: README.into(),
                truncated: false,
                reason: None,
                revision: Some("demo".into()),
            }),
            Want::Order { session } => Detail::Order(order(session)),
            Want::Picture { index, .. } => Detail::Picture(crate::Picture {
                media_type: "image/png".into(),
                data: (*PICTURES.get(*index)?).to_owned(),
            }),
            Want::Preview { .. } => return None,
            Want::Folders { folder, .. } => Detail::Folders(folders(folder.as_deref())),
        })
    }
}

/// The pictures one of the demo thread's tools returned, PNG files in base64.
pub(super) const PICTURES: [&str; 2] = [include_str!("picture-0.txt"), include_str!("picture-1.txt")];

/// The demo server's home folder.
const HOME: &str = "/home/demo";

/// The folders the demo's server lists inside `folder`, its home folder when `None`.
fn folders(folder: Option<&str>) -> crate::FolderList {
    let folder = folder.unwrap_or(HOME).trim_end_matches('/').to_owned();
    let inside: &[&str] = match folder.strip_prefix(HOME) {
        Some("") => &["Documents", "Projects", "Repos"],
        Some("/Repos") => &["app", "site", "tools"],
        Some("/Projects") => &["shop"],
        _ => &[],
    };
    crate::FolderList {
        shown: folder.replacen(HOME, "~", 1),
        parent: (folder != HOME).then(|| {
            folder
                .rsplit_once('/')
                .map_or_else(|| HOME.to_owned(), |(up, _)| up.to_owned())
        }),
        folders: inside.iter().map(|name| (*name).to_owned()).collect(),
        folder,
    }
}

fn changes() -> Changes {
    Changes {
        checkpoints: vec![
            Checkpoint {
                id: "2".into(),
                title: "Also reject passwords of only spaces".into(),
                at: Some(ago(6)),
                files: vec![change("src/login.rs", Change::Modified, 3, 1)],
            },
            Checkpoint {
                id: "1".into(),
                title: "The login form accepts an empty password. Fix it and add a test.".into(),
                at: Some(ago(18)),
                files: vec![
                    change("src/login.rs", Change::Modified, 3, 1),
                    change("tests/login.rs", Change::Added, 24, 0),
                ],
            },
        ],
        head: HEAD.into(),
        reason: None,
    }
}

fn git(workspace: &str) -> GitView {
    let files = match workspace {
        "app" => vec![
            change("src/login.rs", Change::Modified, 3, 1),
            change("tests/login.rs", Change::Untracked, 24, 0),
            change("docs/old-login.md", Change::Deleted, 0, 40),
        ],
        "site" => vec![change("pricing.html", Change::Modified, 58, 12)],
        _ => Vec::new(),
    };
    GitView {
        repository: None,
        branch: Some(if workspace == "api" { "rate-limits" } else { "main" }.into()),
        head: HEAD.into(),
        upstream: Some("origin/main".into()),
        ahead: u32::from(workspace == "app") * 2,
        behind: 0,
        files,
        trusted: true,
        reason: None,
    }
}

fn ci() -> CiView {
    CiView {
        branch: "rate-limits".into(),
        runs: vec![
            CiRun {
                id: "812".into(),
                title: "Limit requests per token".into(),
                status: Status::Failed,
                end: CiEnd::Success,
                commit: "3f9c2a1".into(),
                at: Some(ago(12)),
                jobs: vec![
                    job("4401", "lint", Status::Idle),
                    job("4402", "build", Status::Idle),
                    job("4403", "test", Status::Failed),
                ],
                jobs_reason: None,
            },
            CiRun {
                id: "809".into(),
                title: "Count requests in Redis".into(),
                status: Status::Idle,
                end: CiEnd::Success,
                commit: "9a8b7c6".into(),
                at: Some(ago(95)),
                jobs: vec![job("4390", "lint", Status::Idle), job("4391", "build", Status::Idle)],
                jobs_reason: None,
            },
        ],
        reason: None,
    }
}

fn log() -> Vec<String> {
    [
        "running 14 tests",
        "test limits::allows_under_the_limit ... ok",
        "test limits::resets_after_a_minute ... ok",
        "test limits::refuses_over_the_limit ... FAILED",
        "",
        "failures:",
        "",
        "---- limits::refuses_over_the_limit stdout ----",
        "thread 'limits::refuses_over_the_limit' panicked at src/limits.rs:88:9:",
        "assertion `left == right` failed",
        "  left: 200",
        " right: 429",
        "",
        "test result: FAILED. 13 passed; 1 failed; 0 ignored",
        "error: test failed, to rerun pass `--lib`",
    ]
    .into_iter()
    .map(Into::into)
    .collect()
}

fn terminal() -> TextTail {
    let mut tail = TextTail::of(
        "zsh",
        [
            "$ cargo test",
            "   Compiling app v0.4.0 (/Users/me/Repos/app)",
            "    Finished `test` profile [unoptimized + debuginfo] target(s) in 4.21s",
            "     Running unittests src/lib.rs (target/debug/deps/app-1c2d3e)",
            "",
            "running 38 tests",
            "test login::rejects_an_empty_password ... ok",
            "test login::rejects_spaces ... ok",
            "test session::expires ... ok",
        ]
        .into_iter()
        .map(Into::into)
        .collect(),
        crate::TERMINAL_LINES,
    );
    tail.running = Some("cargo test".into());
    tail
}

fn folder(path: &str) -> Listing {
    let entries = match path {
        "" => vec![
            entry("docs", true, 0),
            entry("src", true, 0),
            entry("tests", true, 0),
            entry("Cargo.toml", false, 812),
            entry("README.md", false, 2_104),
        ],
        "src" => vec![
            entry("login.rs", false, 4_310),
            entry("main.rs", false, 1_022),
            entry("session.rs", false, 2_870),
        ],
        _ => Vec::new(),
    };
    Listing {
        path: path.into(),
        entries,
        reason: None,
    }
}

fn order(session: &str) -> OrderView {
    if session.starts_with("site") {
        return specification();
    }
    if session.starts_with("api") {
        return failed_build();
    }
    OrderView {
        title: "Dark mode".into(),
        status: Status::Waiting,
        state: "Review · waits for acceptance".into(),
        description: "Give every screen a **dark appearance** that follows the system setting. Colours come from \
                      `theme.rs`, none are written into a view."
            .into(),
        criteria: vec![
            "Every screen follows the system's appearance".into(),
            "Text keeps a contrast of at least 4.5:1".into(),
        ],
        requests: Vec::new(),
        checks: vec![
            OrderCheck {
                name: "cargo test".into(),
                passed: true,
            },
            OrderCheck {
                name: "cargo clippy".into(),
                passed: true,
            },
        ],
        files: vec![
            change("src/theme.rs", Change::Modified, 41, 6),
            change("src/colors.rs", Change::Added, 88, 0),
        ],
        fingerprint: Some("e1f2a3".into()),
        needs_diff: true,
        actions: vec![OrderAction::Accept, OrderAction::Back, OrderAction::Abort],
        draft: None,
    }
}

fn specification() -> OrderView {
    OrderView {
        title: "Newsletter signup".into(),
        status: Status::Waiting,
        state: "Specification · waits for approval".into(),
        description: "Add a signup form for the newsletter to the footer. It asks only for the email address and \
                      confirms by mail before the address is stored."
            .into(),
        criteria: vec![
            "The footer shows the form on every page".into(),
            "An address is only stored after its owner confirmed it".into(),
            "A wrong address shows a message next to the field".into(),
        ],
        requests: vec![OrderRequest {
            id: "q1".into(),
            permission: false,
            text: "Which service sends the confirmation mail?".into(),
        }],
        checks: Vec::new(),
        files: Vec::new(),
        fingerprint: None,
        needs_diff: false,
        actions: vec![OrderAction::Approve, OrderAction::Comment, OrderAction::Abort],
        draft: None,
    }
}

fn failed_build() -> OrderView {
    OrderView {
        title: "Rate limits".into(),
        status: Status::Failed,
        state: "Build · tests failed".into(),
        description: "Limit every API token to 100 requests a minute and answer 429 beyond.".into(),
        criteria: vec!["A token over the limit gets 429 with Retry-After".into()],
        requests: vec![OrderRequest {
            id: "p1".into(),
            permission: true,
            text: "Connect to the Redis test server on build-1:6379?".into(),
        }],
        checks: vec![
            OrderCheck {
                name: "cargo test".into(),
                passed: false,
            },
            OrderCheck {
                name: "cargo clippy".into(),
                passed: true,
            },
        ],
        files: vec![change("src/limits.rs", Change::Added, 96, 0)],
        fingerprint: None,
        needs_diff: false,
        actions: vec![OrderAction::Resume, OrderAction::Back, OrderAction::Abort],
        draft: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_answers_every_want() {
        let wants = [
            Want::Changes {
                session: "app-3".into(),
            },
            Want::Git {
                workspace: "app".into(),
            },
            Want::Ci {
                workspace: "api".into(),
            },
            Want::Terminal {
                session: "app-0".into(),
            },
            Want::Folder {
                workspace: "app".into(),
                path: String::new(),
            },
            Want::Order {
                session: "site-2".into(),
            },
        ];
        for want in wants {
            assert!(Demo.detail(&want).is_some(), "{want:?}");
        }
        let Some(Detail::Diff(diff)) = Demo.detail(&Want::WorkingDiff {
            workspace: "app".into(),
            file: "src/login.rs".into(),
        }) else {
            panic!("a diff");
        };
        assert!(diff.lines.iter().any(|l| l.kind == crate::DiffKind::Added));
    }

    #[test]
    fn each_demo_order_waits_for_what_its_stage_asks() {
        let order = |session: &str| match Demo.detail(&Want::Order {
            session: session.into(),
        }) {
            Some(Detail::Order(order)) => order,
            other => panic!("{other:?}"),
        };
        let review = order("app-1");
        assert_eq!(review.status, Status::Waiting);
        assert!(review.needs_diff);
        assert_eq!(
            review.actions,
            vec![OrderAction::Accept, OrderAction::Back, OrderAction::Abort]
        );
        assert!(review.checks.iter().all(|c| c.passed));
        let failed = order("api-1");
        assert_eq!(failed.status, Status::Failed);
        assert!(failed.requests[0].permission);
        assert!(failed.checks.iter().any(|c| !c.passed));
        assert_eq!(failed.actions[0], OrderAction::Resume);
        let specification = order("site-1");
        assert!(!specification.requests[0].permission);
        assert!(specification.files.is_empty());
        assert_eq!(specification.actions[0], OrderAction::Approve);
    }

    #[test]
    fn the_demo_workspaces_differ_in_branch_files_and_lead() {
        let git = |workspace: &str| match Demo.detail(&Want::Git {
            workspace: workspace.into(),
        }) {
            Some(Detail::Git(git)) => git,
            other => panic!("{other:?}"),
        };
        let app = git("app");
        assert_eq!(app.ahead, 2);
        assert_eq!(app.files.len(), 3);
        let site = git("site");
        assert_eq!(site.ahead, 0);
        assert_eq!(site.files[0].path, "pricing.html");
        let api = git("api");
        assert_eq!(api.branch.as_deref(), Some("rate-limits"));
        assert!(api.files.is_empty());
    }

    #[test]
    fn the_demo_lists_its_folders_and_shows_its_files_and_logs() {
        let listing = |path: &str| match Demo.detail(&Want::Folder {
            workspace: "app".into(),
            path: path.into(),
        }) {
            Some(Detail::Folder(listing)) => listing,
            other => panic!("{other:?}"),
        };
        let root = listing("");
        assert!(root.entries.iter().filter(|e| e.folder).all(|e| e.size.is_none()));
        assert_eq!(root.entries.len(), 5);
        let src = listing("src");
        assert_eq!(src.path, "src");
        assert!(src.entries.iter().all(|e| !e.folder && e.size.is_some()));
        assert!(listing("docs").entries.is_empty());
        let Some(Detail::File(file)) = Demo.detail(&Want::File {
            workspace: "app".into(),
            path: "README.md".into(),
        }) else {
            panic!("a file");
        };
        assert_eq!(file.path, "README.md");
        assert!(file.text.starts_with("# App"));
        assert!(!file.truncated);
        let Some(Detail::Text(log)) = Demo.detail(&Want::JobLog {
            workspace: "api".into(),
            job: "4403".into(),
        }) else {
            panic!("a log");
        };
        assert_eq!(log.title, "test");
        assert!(log.lines.iter().any(|l| l.contains("FAILED")));
        let Some(Detail::Text(terminal)) = Demo.detail(&Want::Terminal {
            session: "app-0".into(),
        }) else {
            panic!("a terminal");
        };
        assert_eq!(terminal.running.as_deref(), Some("cargo test"));
        assert!(
            Demo.detail(&Want::Preview {
                workspace: "app".into(),
                path: "index.html".into(),
            })
            .is_none()
        );
    }

    #[test]
    fn the_demo_checkpoints_are_recent_newest_first_and_its_ci_has_a_failed_run() {
        let Some(Detail::Changes(changes)) = Demo.detail(&Want::Changes {
            session: "app-3".into(),
        }) else {
            panic!("changes");
        };
        let times: Vec<u64> = changes.checkpoints.iter().filter_map(|c| c.at).collect();
        assert_eq!(times.len(), 2);
        assert!(times[0] > times[1]);
        assert_eq!(changes.head, HEAD);
        let Some(Detail::Ci(ci)) = Demo.detail(&Want::Ci {
            workspace: "api".into(),
        }) else {
            panic!("ci");
        };
        assert_eq!(ci.runs[0].status, Status::Failed);
        assert_eq!(ci.runs[0].jobs.len(), 3);
        assert!(ago(0) >= ago(1));
    }
}
