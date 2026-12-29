//! Publishing's service calls answered from recordings (E177): a merge request found again by its marker or opened, a
//! comment found again or made, the checks a restart makes (C66), the secrets scan as the factory takes it, and the
//! failures as the log keeps them.

use std::sync::Arc;

use ide_ci::{Client, Method, Recorded, candidates};
use ide_factory::ids::WorktreePath;

use super::*;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const GITHUB: &str = "https://api.github.com/repos/acme/widget";
const MARKER: &str = "<!-- dango-order: o-1 -->";
const OTHER: &str = "<!-- dango-order: o-9 -->";

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../ide-ci/tests/fixtures/github/", $name))
    };
}

/// The app's services as publishing's calls reach them: no folder is trusted.
struct Untrusting;

impl crate::LoginHost for Untrusting {
    fn login(&self) -> Option<&'static [(String, String)]> {
        None
    }

    fn wait_login(&self, _: std::time::Duration) -> Option<&'static [(String, String)]> {
        None
    }

    fn git(&self) -> Option<ide_git::Git> {
        None
    }

    fn agent_account(
        &self,
        _: ide_session::accounts::Harness,
    ) -> Result<Option<ide_session::accounts::Chosen>, ide_core::explain::Explained> {
        Ok(None)
    }
}

impl crate::TrustHost for Untrusting {
    fn is_trusted(&self, _: &Path) -> bool {
        false
    }
}

impl crate::ForgeHost for Untrusting {
    fn on_lane(&self, _: Box<dyn FnOnce() + Send>) -> bool {
        false
    }

    fn client(&self, _: &Path) -> Result<Client, ide_ci::Error> {
        Err(ide_ci::Error::NotFound { what: "remote".into() })
    }

    fn remote_client(&self, _: &Path) -> Result<(String, Client), ide_ci::Error> {
        Err(ide_ci::Error::NotFound { what: "remote".into() })
    }

    fn access(&self, _: &Path) -> ForgeAccess {
        ForgeAccess::Unknown
    }

    fn default_branch(&self, _: &Path) -> Option<BranchName> {
        None
    }
}

impl crate::LimitedHost for Untrusting {}

impl crate::OwnAgentHost for Untrusting {
    fn own_choice(&self) -> Option<(ide_agent::ModelChoice, ide_agent::Endpoint)> {
        None
    }

    fn own_config(
        &self,
        _: ide_thread::ThreadId,
        _: &Path,
        _: &ide_agent::ModelChoice,
        _: Arc<dyn ide_agent::Diagnostics>,
    ) -> Result<ide_agent::Config, ide_core::explain::Explained> {
        Err(ide_core::explain::Explained(String::new()))
    }
}

fn github(recorded: Recorded) -> (Client, Arc<Recorded>) {
    let recorded = Arc::new(recorded);
    let forge = candidates("git@github.com:acme/widget.git", &[]).remove(0);
    (Client::new(forge, Some("gho_x".into()), recorded.clone()), recorded)
}

/// A service whose pull requests of `order/o-1` and comments of issue 28 are those of the fixtures, and which opens a
/// pull request and takes a comment.
fn service() -> (Client, Arc<Recorded>) {
    github(
        Recorded::new()
            .answer(
                Method::Get,
                &format!("{GITHUB}/pulls?state=all&head=acme%3Aorder%2Fo-1&per_page=100"),
                200,
                fixture!("pulls-of-branch.json"),
                &[],
            )
            .answer(
                Method::Post,
                &format!("{GITHUB}/pulls"),
                201,
                fixture!("pull-created.json"),
                &[],
            )
            .answer(
                Method::Get,
                &format!("{GITHUB}/issues/28/comments?per_page=100"),
                200,
                fixture!("comments.json"),
                &[],
            )
            .answer(
                Method::Post,
                &format!("{GITHUB}/issues/28/comments"),
                201,
                fixture!("comment-created.json"),
                &[],
            )
            .answer(
                Method::Get,
                &format!("{GITHUB}/git/ref/heads/order/o-1"),
                200,
                &fixture!("ref.json").replace("{{SHA}}", SHA),
                &[],
            ),
    )
}

/// A service that refuses every call for want of a token it takes.
fn refusing() -> (Client, Arc<Recorded>) {
    let unauthorized = r#"{"message":"Bad credentials"}"#;
    github(
        Recorded::new()
            .answer(
                Method::Get,
                &format!("{GITHUB}/pulls?state=all&head=acme%3Aorder%2Fo-1&per_page=100"),
                401,
                unauthorized,
                &[],
            )
            .answer(
                Method::Get,
                &format!("{GITHUB}/issues/28/comments?per_page=100"),
                401,
                unauthorized,
                &[],
            ),
    )
}

fn posts(recorded: &Recorded) -> Vec<String> {
    recorded
        .asked()
        .into_iter()
        .filter(|r| r.method == Method::Post)
        .map(|r| r.url)
        .collect()
}

/// The merge request of the order's branch into `main`, with `title`, `body` and `marker`.
fn open(client: &Client, title: &str, body: &str, marker: &str) -> OpResult {
    let (branch, base) = (OrderId("o-1".into()).branch(), BranchName::new("main"));
    open_change(client, &branch, &base, title, body, &Marker::new(marker))
}

#[test]
fn a_merge_request_with_the_orders_marker_is_taken_and_otherwise_opened() {
    let (client, recorded) = service();
    assert_eq!(
        open(&client, "Parse nested tables", "Summary", MARKER),
        OpResult::ChangeOpened {
            change: ChangeRef::new(32, "https://github.com/acme/widget/pull/32", true),
        }
    );
    assert!(posts(&recorded).is_empty());
    assert_eq!(
        open(&client, "Parse nested tables", "Summary", OTHER),
        OpResult::ChangeOpened {
            change: ChangeRef::new(32, "https://github.com/acme/widget/pull/32", false),
        }
    );
    assert_eq!(posts(&recorded), [format!("{GITHUB}/pulls")]);
}

#[test]
fn the_issue_is_commented_once_by_the_marker() {
    let (client, recorded) = service();
    let page = "https://github.com/acme/widget/issues/28#issuecomment-555";
    assert_eq!(
        comment(&client, 28, "Done in #32", &Marker::new(MARKER)),
        OpResult::Commented { url: page.into() }
    );
    assert!(posts(&recorded).is_empty());
    assert_eq!(
        comment(&client, 28, "Done in #32", &Marker::new(OTHER)),
        OpResult::Commented { url: page.into() }
    );
    assert_eq!(posts(&recorded), [format!("{GITHUB}/issues/28/comments")]);
}

#[test]
fn a_refusal_of_the_service_fails_the_step_and_is_kept_untranslated() {
    let (client, recorded) = refusing();
    let error = ide_ci::Error::Unauthorized {
        host: "github.com".into(),
    };
    let fault = faults::of_ci(&error);
    assert_eq!(fault.detail(), error.to_string());
    let refused = OpResult::Failed { fault };
    assert_eq!(open(&client, "t", "b", MARKER), refused);
    assert_eq!(comment(&client, 28, "b", &Marker::new(MARKER)), refused);
    assert!(posts(&recorded).is_empty());
    let (client, _) = github(Recorded::new().answer(
        Method::Get,
        &format!("{GITHUB}/pulls?state=all&head=acme%3Aorder%2Fo-1&per_page=100"),
        200,
        "[]",
        &[],
    ));
    assert!(matches!(open(&client, "t", "b", MARKER), OpResult::Failed { .. }));
}

#[test]
fn after_a_restart_the_service_tells_which_steps_happened() {
    let (client, _) = service();
    let branch = OrderId("o-1".into()).branch();
    let at = |commit: &str| TargetState::RemoteBranchAt {
        branch: branch.clone(),
        commit: CommitHash::new(commit),
    };
    assert_eq!(reached(&client, &at(SHA)), Ok(Some(OpResult::Pushed)));
    assert_eq!(reached(&client, &at("feedface")), Ok(None));
    assert_eq!(
        reached(
            &client,
            &TargetState::ChangeFor {
                branch: branch.clone(),
                marker: Marker::new(MARKER),
            }
        ),
        Ok(Some(OpResult::ChangeOpened {
            change: ChangeRef::new(32, "https://github.com/acme/widget/pull/32", true),
        }))
    );
    assert_eq!(
        reached(
            &client,
            &TargetState::IssueComment {
                issue: 28,
                marker: Marker::new(OTHER),
            }
        ),
        Ok(None)
    );
    let local = TargetState::WorktreeGone {
        path: WorktreePath::new("/w"),
    };
    assert_eq!(
        reached(&client, &local),
        Err(Stopped::Lost.fault()),
        "what only the repository can tell is not taken for undone"
    );
    let (refused, _) = refusing();
    assert!(
        reached(
            &refused,
            &TargetState::ChangeFor {
                branch: branch.clone(),
                marker: Marker::new(MARKER),
            }
        )
        .is_err()
    );
}

#[test]
fn a_scan_that_could_not_run_is_no_missing_gitleaks() {
    let finding = |line| ide_git::Finding {
        rule: "github-pat".into(),
        description: "GitHub token".into(),
        file: "out.md".into(),
        line,
        end_line: line,
        commit: None,
    };
    assert_eq!(scanned(Ok(ide_git::SecretScan::Clean)), Ok(SecretScan::Clean));
    assert_eq!(
        scanned(Ok(ide_git::SecretScan::Found(vec![finding(3), finding(7)]))),
        Ok(SecretScan::Found {
            count: 2,
            places: vec!["3".into(), "7".into()],
        })
    );
    assert_eq!(
        scanned(Ok(ide_git::SecretScan::NotInstalled)),
        Ok(SecretScan::NotInstalled)
    );
    let missing = ide_git::Error::GitMissing;
    let why = faults::words(&faults::of_git(&missing));
    assert!(scanned(Err(missing)).is_err_and(|said| faults::words(&said.fault()).contains(&why)));
}

#[test]
fn nothing_is_pushed_from_a_folder_that_is_not_trusted() {
    let folder = ide_core::testing::scratch("leitstand-publish-untrusted");
    let branch = OrderId("o-1".into()).branch();
    let pushed = pushed(&Untrusting, &folder, &branch, &CommitHash::new(SHA));
    assert_eq!(pushed, untrusted());
    assert!(matches!(untrusted(), OpResult::Failed { fault } if !faults::words(&fault).is_empty()));
    assert!(matches!(step_not_run(), OpResult::Failed { fault } if !faults::words(&fault).is_empty()));
    assert_ne!(untrusted(), step_not_run());
}
