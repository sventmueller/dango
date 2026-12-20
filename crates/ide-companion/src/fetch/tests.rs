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
        unclear: false,
    };
    assert!(
        !to_json(&receipt).contains("unclear"),
        "an older iPhone reads it as before"
    );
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
