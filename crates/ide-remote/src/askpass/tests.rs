use super::*;

#[test]
fn the_wording_tells_what_is_asked_for() {
    assert_eq!(kind("sven@box's password: "), Kind::Secret);
    assert_eq!(
        kind("Enter passphrase for key '/Users/x/.ssh/id_ed25519': "),
        Kind::Secret
    );
    assert_eq!(
        kind("Are you sure you want to continue connecting (yes/no/[fingerprint])? "),
        Kind::HostKey
    );
    assert_eq!(kind("Verification code: "), Kind::Text);
    assert_eq!(kind("Password for 'https://ada@example.com': "), Kind::Secret);
    assert_eq!(kind("Username for 'https://example.com': "), Kind::Text);
    assert_eq!(token().len(), 32);
    assert_ne!(token(), token());
    assert_eq!(try_token().unwrap().len(), 32);
}

#[test]
fn a_question_reaches_the_app_and_its_answer_the_helper() {
    let dir = ide_core::testing::scratch("askpass");
    let path = dir.join("a.sock");
    let listener = Listener::start(path.clone(), |question| {
        let answer = (question.token == "t1").then(|| format!("answer to {}", question.prompt));
        question.answer(answer);
    })
    .unwrap();
    assert_eq!(
        ask(listener.path(), "t1", "password?").unwrap().as_deref(),
        Some("answer to password?")
    );
    assert_eq!(ask(listener.path(), "other", "password?").unwrap(), None);
    let silent = Listener::start(dir.join("b.sock"), drop).unwrap();
    assert_eq!(ask(silent.path(), "t1", "x").unwrap(), None, "dropped means no answer");
    drop(listener);
    assert!(!path.exists());
}

#[test]
fn each_instance_has_a_socket_of_its_own_that_fits_a_socket_path() {
    let own = format!("askpass-{}", std::process::id());
    assert_eq!(socket_path(Path::new("/c")), Path::new("/c").join(&own));
    let deep = Path::new("/Users").join("a".repeat(120));
    let short = socket_path(&deep);
    assert!(short.as_os_str().len() <= MAX_SOCKET_PATH, "{}", short.display());
    assert!(short.ends_with(&own));
    let other = socket_path(&Path::new("/Users").join("b".repeat(120)));
    assert_ne!(short, other, "two folders keep apart where they move to");
}

#[test]
fn only_the_sockets_of_processes_that_are_gone_are_removed() {
    let dir = ide_core::testing::scratch("askpass-stale");
    let own = Listener::start(socket_path(&dir), |question| question.answer(Some("own".into()))).unwrap();
    let gone = dir.join(format!("{SOCKET_PREFIX}{}", i32::MAX));
    drop(UnixListener::bind(&gone).unwrap());
    let running = dir.join(format!("{SOCKET_PREFIX}1"));
    drop(UnixListener::bind(&running).unwrap());
    let not_a_socket = dir.join(format!("{SOCKET_PREFIX}{}", i32::MAX - 1));
    std::fs::write(&not_a_socket, "").unwrap();
    remove_stale(&dir);
    assert!(!gone.exists());
    assert!(running.exists() && not_a_socket.exists());
    assert_eq!(ask(own.path(), "t", "x").unwrap().as_deref(), Some("own"));
}

#[test]
fn a_client_that_says_nothing_does_not_hold_up_the_next_question() {
    let dir = ide_core::testing::scratch("askpass-silent");
    let listener = Listener::start(dir.join("s.sock"), |question| question.answer(Some("yes".into()))).unwrap();
    let _silent = UnixStream::connect(listener.path()).unwrap();
    let path = listener.path().to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(ask(&path, "t", "password?").ok().flatten()));
    let answer = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the next question is answered");
    assert_eq!(answer.as_deref(), Some("yes"));
}

/// A listener that answers only what `operations` admits, as the app's is.
fn admitting(dir: &Path, operations: &Operations) -> Listener {
    let operations = operations.clone();
    Listener::start(dir.join("git.sock"), move |question| {
        let answer = operations
            .admit(&question.token)
            .ok()
            .map(|admitted| format!("secret for {}", admitted.target));
        question.answer(answer);
    })
    .unwrap()
}

/// An operation of owner 7 to ada@example.com.
fn opened(operations: &Operations, lifetime: Duration, cancel: Cancel) -> Grant {
    let grant = operations.open(7, lifetime, cancel).unwrap();
    grant.aim(Target {
        host: "example.com".into(),
        user: Some("ada".into()),
    });
    grant
}

#[test]
fn only_the_token_of_a_running_operation_is_answered() {
    let dir = ide_core::testing::scratch("askpass-operations");
    let operations = Operations::default();
    let listener = admitting(&dir, &operations);
    let grant = opened(&operations, Duration::from_secs(60), Cancel::new());
    assert_eq!(
        ask(listener.path(), grant.token(), "Password: ").unwrap().as_deref(),
        Some("secret for ada@example.com")
    );
    assert_eq!(ask(listener.path(), "wrong", "Password: ").unwrap(), None);
    assert_eq!(operations.admit("wrong").unwrap_err(), Refusal::Unknown);
    let token = grant.token().to_string();
    drop(grant);
    assert_eq!(
        ask(listener.path(), &token, "Password: ").unwrap(),
        None,
        "the operation ended"
    );
    assert_eq!(operations.admit(&token).unwrap_err(), Refusal::Unknown);
}

#[test]
fn an_expired_token_is_refused() {
    let dir = ide_core::testing::scratch("askpass-expired");
    let operations = Operations::default();
    let listener = admitting(&dir, &operations);
    let grant = opened(&operations, Duration::ZERO, Cancel::new());
    assert_eq!(operations.admit(grant.token()).unwrap_err(), Refusal::Expired);
    assert_eq!(ask(listener.path(), grant.token(), "Password: ").unwrap(), None);
}

#[test]
fn a_cancelled_operation_asks_no_more_and_its_cancel_reaches_the_operation() {
    let dir = ide_core::testing::scratch("askpass-cancelled");
    let operations = Operations::default();
    let listener = admitting(&dir, &operations);
    let cancel = Cancel::new();
    let grant = opened(&operations, Duration::from_secs(60), cancel.clone());
    let admitted = operations.admit(grant.token()).unwrap();
    assert_eq!(admitted.owner, 7);
    admitted.cancel.cancel();
    assert!(cancel.is_cancelled());
    assert_eq!(operations.admit(grant.token()).unwrap_err(), Refusal::Cancelled);
    assert_eq!(ask(listener.path(), grant.token(), "Password: ").unwrap(), None);
    let other = opened(&operations, Duration::from_secs(60), Cancel::new());
    other.cancel();
    assert_eq!(operations.admit(other.token()).unwrap_err(), Refusal::Cancelled);
}

#[test]
fn a_url_names_its_host_and_user() {
    let of = |url: &str| Target::of_url(url).map(|target| target.to_string());
    assert_eq!(of("https://github.com/acme/widget.git").as_deref(), Some("github.com"));
    assert_eq!(
        of("https://ada:secret@git.example.com:8443/x.git").as_deref(),
        Some("ada@git.example.com")
    );
    assert_eq!(of("git@github.com:acme/widget.git").as_deref(), Some("git@github.com"));
    assert_eq!(of("ssh://ada@[::1]:2222/srv/repo.git").as_deref(), Some("ada@::1"));
    assert_eq!(of("file:///srv/repo.git"), None);
    assert_eq!(of("/srv/repo.git"), None);
    assert_eq!(of("../repo"), None);
}

#[test]
fn git_asks_through_the_same_helper_as_ssh() {
    let variables = git_environment(Path::new("/A.app/a"), Path::new("/s"), "t");
    let value = |name: &str| variables.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    assert_eq!(value("GIT_ASKPASS"), Some("/A.app/a"));
    assert_eq!(value("SSH_ASKPASS"), Some("/A.app/a"));
    assert_eq!(value("SSH_ASKPASS_REQUIRE"), Some("force"));
    assert_eq!(value(TOKEN_VAR), Some("t"));
    assert_eq!(value(SOCKET_VAR), Some("/s"));
}
