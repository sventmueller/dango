use std::sync::mpsc;
use std::time::Duration;

use ide_secrets::{Memory, NotReady};

use super::*;

/// What `read` hands on for `account`.
fn kept(store: &Arc<dyn SecretStore>, account: &str) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    read(
        Arc::clone(store),
        account,
        Box::new(move |kept| {
            let _ = tx.send(kept);
        }),
    );
    rx.recv_timeout(Duration::from_secs(10))
        .expect("the keychain's lane answers")
}

#[test]
fn a_password_is_kept_read_and_forgotten_on_the_keychains_lane() {
    let store: Arc<dyn SecretStore> = Arc::new(Memory::default());
    assert_eq!(kept(&store, "git:https://example.com"), None);
    write(Arc::clone(&store), "git:https://example.com", Some("secret".into()));
    assert_eq!(kept(&store, "git:https://example.com").as_deref(), Some("secret"));
    assert_eq!(kept(&store, "git:https://other.example.com"), None);
    write(Arc::clone(&store), "git:https://example.com", None);
    assert_eq!(kept(&store, "git:https://example.com"), None);
}

#[test]
fn a_store_that_refuses_reads_as_none_and_takes_nothing() {
    let store: Arc<dyn SecretStore> = Arc::new(NotReady);
    write(Arc::clone(&store), "git:https://example.com", Some("secret".into()));
    write(Arc::clone(&store), "git:https://example.com", None);
    assert_eq!(kept(&store, "git:https://example.com"), None);
}

#[test]
fn a_commit_and_its_lines_link_into_the_remotes_pages() {
    let url = "https://github.com/owner/repo.git";
    assert_eq!(
        web_link(url, "abc123", None).as_deref(),
        Some("https://github.com/owner/repo/commit/abc123")
    );
    assert_eq!(
        web_link(url, "abc123", Some(("src/main.rs", 3, 5))).as_deref(),
        Some("https://github.com/owner/repo/blob/abc123/src/main.rs#L3-L5")
    );
    assert_eq!(
        web_link("git@gitlab.com:group/app.git", "abc123", Some(("README.md", 7, 7))).as_deref(),
        Some("https://gitlab.com/group/app/-/blob/abc123/README.md#L7")
    );
    assert_eq!(web_link("not a remote", "abc123", None), None);
}
