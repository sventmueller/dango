//! ssh's questions while a remote workspace connects (Tapa's E25): a password from the keychain the first time, else a
//! sheet at the workspace's window; an unknown host key is shown and only taken on the user's word, never silently. The
//! keychain is read and written on its lane, as it may ask the user first; a refusal stays for the session.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_core::lane::{Answer, Lane};
use ide_remote::askpass::{Kind, Question};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::build;
use ide_ui_common::ui_size::scaled;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSSecureTextField, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::host::{Passwords, Read, remotes_host, secrets_host, windows_host};
use crate::workspace::{Remote, Shared};
use ide_remote::Target;

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

const FIELD_WIDTH: f64 = 300.0;
const FIELD_HEIGHT: f64 = 24.0;
/// How long the kept password may take before the user is asked instead, as while the keychain asks for access.
const KEPT_WAIT: Duration = Duration::from_secs(5);
/// How long keeping a password holds up the main thread before the keychain's lane goes on with it alone.
pub(crate) const KEEP_WAIT: Duration = Duration::from_millis(500);

#[cfg(feature = "selftest")]
pub(crate) type Asking = (Retained<objc2_app_kit::NSAlert>, Option<Retained<NSTextField>>);

/// Answers `question`: the kept password once per opening, else whatever the user says.
pub(crate) fn answer(question: Question) {
    let Some(remote) = remotes_host().by_token(&question.token) else {
        answer_for_server(question);
        return;
    };
    let kind = ide_remote::askpass::kind(&question.prompt);
    if kind == Kind::Secret && !remote.tried_password.replace(true) {
        let account = account(&remote.target());
        if !remote.shared.refused.borrow().contains(&account) {
            let reading = account.clone();
            let passwords = secrets_host().passwords();
            first_of(
                secrets_host().keychain_lane(),
                move || passwords.get(&reading),
                KEPT_WAIT,
                move |read| {
                    ide_core::main_soon(move || kept(question, &account, read));
                },
            );
            return;
        }
    }
    ask_user(&remote, kind, question);
}

/// Answers `question` of a server connection without a workspace once with the password kept for its machine, else not:
/// such a connection has no window to ask in, so an unknown host key is never taken.
fn answer_for_server(question: Question) {
    let secret = ide_remote::askpass::kind(&question.prompt) == Kind::Secret;
    let target = secret.then(|| remotes_host().take_server(&question.token));
    let Some(target) = target.flatten() else {
        question.answer(None);
        return;
    };
    let reading = account(&target);
    let passwords = secrets_host().passwords();
    first_of(
        secrets_host().keychain_lane(),
        move || passwords.get(&reading),
        KEPT_WAIT,
        move |read| {
            let kept = read.transpose().unwrap_or_else(|error| {
                ide_core::diag::report("reading a server's password", error);
                None
            });
            question.answer(kept.flatten());
        },
    );
}

/// Hands what `read` gives on the keychain's lane to `then`, or `None` once `limit` passed without it, whichever comes
/// first, on the lane's thread or the timer's.
fn first_of(
    lane: &'static Lane,
    read: impl FnOnce() -> Read + Send + 'static,
    limit: Duration,
    then: impl FnOnce(Option<Read>) + Send + 'static,
) {
    let then = Arc::new(Mutex::new(Some(then)));
    let late = Arc::clone(&then);
    let queued = lane.try_run(move || {
        let read = read();
        if let Some(then) = then.lock_ignoring_poison().take() {
            then(Some(read));
        }
    });
    let queued = queued.is_ok();
    let delay = if queued { limit } else { Duration::ZERO };
    ide_core::timer::after(delay, move || {
        if let Some(then) = late.lock_ignoring_poison().take() {
            then(None);
        }
    });
}

/// Answers `question` with the password the keychain gave for `account`, or has the user answer it.
fn kept(question: Question, account: &str, read: Option<Read>) {
    let Some(remote) = remotes_host().by_token(&question.token) else {
        question.answer(None);
        return;
    };
    let known = password(read, account, &mut remote.shared.refused.borrow_mut());
    match known {
        Some(password) => question.answer(Some(password)),
        None => ask_user(&remote, Kind::Secret, question),
    }
}

/// The keychain account of the password for `target`.
fn account(target: &Target) -> String {
    format!("ssh:{}", target.account())
}

/// Keeps `password` for `target`, or forgets the one kept for an empty one; a refusal kept for it goes, as the user
/// gave one.
pub(crate) fn keep_for(shared: &Shared, target: &Target, password: &str) {
    let account = account(target);
    shared.refused.borrow_mut().remove(&account);
    keep(
        secrets_host().keychain_lane(),
        secrets_host().passwords(),
        account,
        password,
        KEEP_WAIT,
    );
}

/// Keeps `password` for `account` in `store` on the keychain's `lane`, or forgets the one kept for an empty one,
/// waiting at most `limit`; a refusal, a later one too, is reported.
fn keep(
    lane: &'static Lane,
    store: &'static dyn Passwords,
    account: String,
    password: &str,
    limit: Duration,
) -> Option<Result<(), Explained>> {
    let password = password.to_string();
    let write = move || {
        if password.is_empty() {
            store.delete(&account)
        } else {
            store.set(&account, &password)
        }
    };
    let report = |written: &Result<(), Explained>| {
        if let Err(error) = written {
            ide_core::diag::report("keeping an ssh password", error);
        }
    };
    match lane.ask_within(limit, write) {
        Ok(Answer::Now(written)) => {
            written.iter().for_each(report);
            written
        }
        Ok(Answer::Later(pending)) => {
            pending.then(move |late| late.iter().for_each(report));
            None
        }
        Err(refused) => {
            ide_core::diag::report(
                "keeping an ssh password",
                format!("the keychain's lane refused: {refused:?}"),
            );
            None
        }
    }
}

/// The password `read` gave for `account`, a refusal noted in `refused`; `None` leaves the question to the user.
fn password(read: Option<Read>, account: &str, refused: &mut HashSet<String>) -> Option<String> {
    match read {
        Some(Ok(password)) => password,
        Some(Err(error)) => {
            ide_core::diag::report(
                "reading an ssh password",
                format!("{error}; not asked again until the app starts anew"),
            );
            refused.insert(account.to_string());
            None
        }
        None => {
            ide_core::diag::report(
                "reading an ssh password",
                format!("the keychain did not answer within {KEPT_WAIT:?}; the user is asked"),
            );
            None
        }
    }
}

fn ask_user(remote: &Rc<Remote>, kind: Kind, question: Question) {
    let Some(window) = windows_host().window_of(&remote.base) else {
        question.answer(None);
        return;
    };
    let mtm = window.mtm();
    let target = remote.target();
    let place = target.account();
    let (message, field, keep) = match kind {
        Kind::Secret => {
            let field: Retained<NSTextField> =
                NSSecureTextField::initWithFrame(NSSecureTextField::alloc(mtm), frame()).into_super();
            let keep = build::checkbox(mtm, t("Im Schlüsselbund sichern"));
            (tf("Passwort für {}", &[&place]), Some(field), Some(keep))
        }
        Kind::HostKey => (tf("Unbekannter Host-Schlüssel bei {}", &[&place]), None, None),
        Kind::Text => (
            tf("Frage von {}", &[&place]),
            Some(NSTextField::initWithFrame(NSTextField::alloc(mtm), frame())),
            None,
        ),
    };
    let mut alert = Alert::new(mtm, &message)
        .informative(question.prompt.trim())
        .button(t("Verbinden"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape);
    if kind == Kind::HostKey {
        alert = alert.warning();
    }
    if let Some(field) = &field {
        let height = scaled(FIELD_HEIGHT + if keep.is_some() { FIELD_HEIGHT + 6.0 } else { 0.0 });
        let stack = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(scaled(FIELD_WIDTH), height)),
        );
        field.setFrameOrigin(NSPoint::new(0.0, height - scaled(FIELD_HEIGHT)));
        stack.addSubview(field);
        if let Some(keep) = &keep {
            keep.setFrame(frame());
            stack.addSubview(keep);
        }
        ide_ui_common::scale::follow(&stack);
        alert = alert.accessory(&stack);
        alert.ns().layout();
        alert = alert.focus(field);
    }
    let shared = remote.shared.clone();
    #[cfg(feature = "selftest")]
    {
        *shared.asking.borrow_mut() = Some((objc2::Message::retain(alert.ns()), field.clone()));
    }
    alert.sheet(&window, move |response| {
        #[cfg(feature = "selftest")]
        shared.asking.borrow_mut().take();
        if !ide_ui_common::alert::first(response) {
            question.answer((kind == Kind::HostKey).then(|| "no".to_string()));
            return;
        }
        let answer = match &field {
            Some(field) => field.stringValue().to_string(),
            None => "yes".to_string(),
        };
        if keep.is_some_and(|keep| keep.state() == objc2_app_kit::NSControlStateValueOn) {
            keep_for(&shared, &target, &answer);
        }
        question.answer(Some(answer));
    });
}

fn frame() -> NSRect {
    NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(FIELD_WIDTH), scaled(FIELD_HEIGHT)),
    )
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Instant;

    use ide_core::testing::Scratch;
    use ide_remote::askpass::Listener;

    use super::*;
    use crate::testing::{Bench, KEYCHAIN};

    static LANE: Lane = Lane::new("keychain-test", 2, 8);

    /// A keychain that asks the user first leaves ssh's question to the user after `limit`, not to the main thread's
    /// wait; a password it gives in time answers.
    #[test]
    fn a_kept_password_the_keychain_holds_back_is_waited_for_only_so_long() {
        let (came, heard) = channel();
        let started = Instant::now();
        let slow = || {
            std::thread::sleep(Duration::from_secs(3));
            Ok(Some("late".to_string()))
        };
        first_of(&LANE, slow, Duration::from_millis(50), move |read| {
            came.send(read).unwrap()
        });
        assert_eq!(heard.recv_timeout(Duration::from_secs(10)).unwrap(), None);
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        let (came, heard) = channel();
        first_of(
            &LANE,
            || Ok(Some("pw".to_string())),
            Duration::from_secs(10),
            move |read| came.send(read).unwrap(),
        );
        assert_eq!(
            heard.recv_timeout(Duration::from_secs(10)).unwrap(),
            Some(Ok(Some("pw".to_string())))
        );
    }

    /// A password saved from a sheet holds up the main thread no longer than `limit`, while the keychain asks the user
    /// whether the app may change its item.
    #[test]
    fn keeping_a_password_waits_for_the_keychain_only_so_long() {
        struct Asking;
        impl Passwords for Asking {
            fn get(&self, _: &str) -> Read {
                Ok(None)
            }
            fn set(&self, _: &str, _: &str) -> Result<(), Explained> {
                std::thread::sleep(Duration::from_secs(3));
                Ok(())
            }
            fn delete(&self, _: &str) -> Result<(), Explained> {
                Ok(())
            }
        }
        static ASKING: Asking = Asking;
        let started = Instant::now();
        assert_eq!(
            keep(&LANE, &ASKING, "ssh:me@host".into(), "pw", Duration::from_millis(50)),
            None
        );
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        assert_eq!(
            keep(&LANE, &ASKING, "ssh:me@host".into(), "", Duration::from_secs(10)),
            Some(Ok(()))
        );
    }

    #[test]
    fn a_refusal_is_noted_and_a_missing_password_leaves_the_question_to_the_user() {
        let mut refused = HashSet::new();
        let denied = Err(Explained("SecItemCopyMatching: -128".to_string()));
        assert_eq!(password(Some(denied), "ssh:me@host", &mut refused), None);
        assert!(refused.contains("ssh:me@host"));
        assert_eq!(password(Some(Ok(None)), "ssh:you@host", &mut refused), None);
        assert_eq!(password(None, "ssh:you@host", &mut refused), None);
        assert_eq!(refused.len(), 1);
        assert_eq!(
            password(Some(Ok(Some("pw".into()))), "ssh:you@host", &mut refused).as_deref(),
            Some("pw")
        );
    }

    /// The app's end of ssh's questions, which hands each to the test.
    struct Ssh {
        socket: PathBuf,
        questions: Receiver<Question>,
        _listener: Listener,
        _dir: Scratch,
    }

    impl Ssh {
        fn new(name: &str) -> Ssh {
            let dir = ide_core::testing::scratch(name);
            let (heard, questions) = channel();
            let listener = Listener::start(dir.join("s"), move |question| {
                let _ = heard.send(question);
            })
            .unwrap();
            Ssh {
                socket: listener.path().to_path_buf(),
                questions,
                _listener: listener,
                _dir: dir,
            }
        }

        /// Asks `prompt` for the connection with `token` as ssh's helper does: the question, and where its answer
        /// comes.
        fn ask(&self, token: &str, prompt: &str) -> (Question, Receiver<Option<String>>) {
            let (came, answer) = channel();
            let mut stream = UnixStream::connect(&self.socket).unwrap();
            writeln!(stream, "{{\"token\":\"{token}\",\"prompt\":\"{prompt}\"}}").unwrap();
            std::thread::spawn(move || {
                let mut line = String::new();
                BufReader::new(stream).read_line(&mut line).unwrap();
                let said = line
                    .split_once("\"answer\":\"")
                    .map(|(_, rest)| rest.trim_end().trim_end_matches("\"}").to_string());
                came.send(said).unwrap();
            });
            let question = self.questions.recv_timeout(Duration::from_secs(10)).unwrap();
            (question, answer)
        }
    }

    fn said(answer: &Receiver<Option<String>>) -> Option<String> {
        answer.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    const PASSWORD: &str = "me@box's password: ";

    /// Without a window to ask in, and for a workspace that is gone, ssh hears no answer, whatever it asks; the
    /// password from the keychain is tried once per opening and not for an account whose keychain refused.
    #[test]
    fn a_question_without_a_window_or_a_workspace_goes_unanswered() {
        let bench = Bench::new("ask-unanswered", "box", "app");
        let token = bench.token();
        let ssh = Ssh::new("ask-unanswered-ssh");
        let (question, answer) = ssh.ask("gone", PASSWORD);
        super::answer(question);
        assert_eq!(said(&answer), None);
        bench.remote.tried_password.set(true);
        for prompt in [
            PASSWORD,
            "Verification code: ",
            "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
        ] {
            let (question, answer) = ssh.ask(&token, prompt);
            super::answer(question);
            assert_eq!(said(&answer), None, "{prompt}");
        }
        bench.remote.tried_password.set(false);
        bench
            .remote
            .shared
            .refused
            .borrow_mut()
            .insert("ssh:me@box".to_string());
        let (question, answer) = ssh.ask(&token, PASSWORD);
        super::answer(question);
        assert_eq!(said(&answer), None);
        assert!(bench.remote.tried_password.get(), "the opening tried its password");
    }

    #[test]
    fn a_server_without_a_workspace_gets_its_kept_password_once_and_no_other_answer() {
        let _bench = Bench::new("ask-server", "elsewhere", "app");
        let target = Target {
            host: "served".to_string(),
            user: Some("me".to_string()),
            ..Target::default()
        };
        KEYCHAIN.set(&account(&target), "kept").unwrap();
        let token = crate::testing::server_token(&target);
        let ssh = Ssh::new("ask-server-ssh");
        for (prompt, expected) in [
            (
                "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
                None,
            ),
            ("Verification code: ", None),
            ("me@served's password: ", Some("kept")),
            ("me@served's password: ", None),
        ] {
            let (question, answer) = ssh.ask(&token, prompt);
            super::answer(question);
            assert_eq!(said(&answer).as_deref(), expected, "{prompt}");
        }
    }

    #[test]
    fn the_kept_password_answers_and_a_refused_one_leaves_the_question_to_the_user() {
        let bench = Bench::new("ask-kept", "box", "app");
        let token = bench.token();
        let ssh = Ssh::new("ask-kept-ssh");
        let (question, answer) = ssh.ask(&token, PASSWORD);
        kept(question, "ssh:me@box", Some(Ok(Some("kept".to_string()))));
        assert_eq!(said(&answer).as_deref(), Some("kept"));
        let (question, answer) = ssh.ask(&token, PASSWORD);
        kept(question, "ssh:me@box", Some(Err(Explained("denied".to_string()))));
        assert_eq!(said(&answer), None);
        assert!(bench.remote.shared.refused.borrow().contains("ssh:me@box"));
        let (question, answer) = ssh.ask("gone", PASSWORD);
        kept(question, "ssh:me@box", Some(Ok(Some("kept".to_string()))));
        assert_eq!(said(&answer), None, "the workspace is gone");
    }

    #[test]
    fn a_password_given_is_kept_and_an_empty_one_forgets_it() {
        let bench = Bench::new("ask-keep", "keep", "app");
        let target = bench.remote.target();
        let shared = &bench.remote.shared;
        shared.refused.borrow_mut().insert("ssh:me@keep".to_string());
        keep_for(shared, &target, "secret");
        assert_eq!(KEYCHAIN.get("ssh:me@keep"), Ok(Some("secret".to_string())));
        assert!(shared.refused.borrow().is_empty(), "a password given ends the refusal");
        crate::Remotes::default().keep_password(&target, "");
        assert_eq!(KEYCHAIN.get("ssh:me@keep"), Ok(None));
    }
}
