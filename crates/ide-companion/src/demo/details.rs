//! What the demo's Macs answer to a fetch, so every screen of the app can be looked at without a Mac.

use super::Demo;
use crate::{
    Change, Changes, Checkpoint, CiJob, CiRun, CiView, Detail, Entry, FileChange, FileDiff, FileText, GitView, Listing,
    OrderAction, OrderCheck, OrderRequest, OrderView, Status, TextTail, Want,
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
            Want::Preview { .. } => return None,
        })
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
                commit: "3f9c2a1".into(),
                at: Some(ago(12)),
                jobs: vec![
                    job("4401", "lint", Status::Idle),
                    job("4402", "build", Status::Idle),
                    job("4403", "test", Status::Failed),
                ],
            },
            CiRun {
                id: "809".into(),
                title: "Count requests in Redis".into(),
                status: Status::Idle,
                commit: "9a8b7c6".into(),
                at: Some(ago(95)),
                jobs: vec![job("4390", "lint", Status::Idle), job("4391", "build", Status::Idle)],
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
}
