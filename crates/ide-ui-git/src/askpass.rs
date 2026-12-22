//! git's questions during a fetch, pull or push the user started (E362): a password for an https remote, a user name,
//! a key's passphrase or an unknown host key of an ssh remote. Each operation asks with a token of its own through the
//! helper of `ide_remote::askpass`; the answer comes from the keychain once, else from a sheet at the panel's window.
//! Only https passwords and their user names are kept in the keychain, and those that still fail to sign in are
//! forgotten. A git on a remote workspace's server never asks here (E212).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dispatch2::MainThreadBound;

use ide_core::Cancel;
use ide_git::Repository;
use ide_remote::askpass::{Admitted, Grant, Kind, Listener, Operations, Question, Target};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::util::{main_soon, ns};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAlert, NSButton, NSControlStateValueOn, NSSecureTextField, NSTextField, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::host::host;
use crate::panel::with_panel;

/// How long after its start an operation may still ask; questions come while it connects.
const LIFETIME: Duration = Duration::from_secs(15 * 60);
const FIELD_WIDTH: f64 = 300.0;
const FIELD_HEIGHT: f64 = 24.0;

/// The Git panels' end of git's questions.
#[derive(Default)]
pub(crate) struct Prompts {
    operations: Operations,
    listener: RefCell<Option<Listener>>,
    asked: AskedBy,
}

/// What each running operation asked so far, by its token.
type AskedBy = Rc<RefCell<HashMap<String, Asked>>>;

/// What one operation asked so far.
#[derive(Default)]
struct Asked {
    /// The keychain accounts asked once already, so a kept password git refused is not given again.
    tried: HashSet<String>,
    /// The accounts whose kept answers went to git.
    from_keychain: Vec<String>,
    /// The user names typed, by the address git asked them for, to keep beside their password.
    user_names: Vec<(String, String)>,
    /// The sheet that asks now, and the window it is on.
    sheet: Option<(Retained<NSAlert>, Retained<NSWindow>)>,
}

/// One operation's leave to ask, handed to the thread that runs git.
pub(crate) struct Asking {
    grant: Grant,
    environment: Vec<(String, String)>,
}

impl Asking {
    pub(crate) fn token(&self) -> String {
        self.grant.token().to_string()
    }

    /// `repo` asking through this operation, whose questions name where `url` points.
    pub(crate) fn repository(&self, repo: &Repository, url: Option<&str>) -> Repository {
        if let Some(target) = url.and_then(Target::of_url) {
            self.grant.aim(target);
        }
        ide_git::asking(repo, self.environment.clone())
    }
}

/// Lets an operation of the panel `owner` ask through the prompts of `state` until it ends or `cancel` is requested;
/// `None` where the app has no helper to ask through.
pub(crate) fn open(state: &crate::State, owner: u64, cancel: &Cancel) -> Option<Asking> {
    let program = host().askpass_program()?;
    let socket = state.prompts.socket()?;
    let grant = match state.prompts.operations.open(owner, LIFETIME, cancel.clone()) {
        Ok(grant) => grant,
        Err(error) => {
            ide_core::diag::report("opening git's questions", error);
            return None;
        }
    };
    let environment = ide_remote::askpass::git_environment(&program, &socket, grant.token());
    state
        .prompts
        .asked
        .borrow_mut()
        .insert(grant.token().to_string(), Asked::default());
    Some(Asking { grant, environment })
}

impl Prompts {
    /// Where git's helper asks, listening there from the first operation on.
    fn socket(&self) -> Option<PathBuf> {
        if let Some(listener) = self.listener.borrow().as_ref() {
            return Some(listener.path().to_path_buf());
        }
        let path = ide_remote::askpass::socket_path(&ide_core::cache_dir().join("git-askpass"));
        if let Some(dir) = path.parent() {
            ide_remote::askpass::remove_stale(dir);
        }
        let operations = self.operations.clone();
        let all = Arc::new(MainThreadBound::new(self.asked.clone(), MainThreadMarker::new()?));
        let started = Listener::start(path, move |question| match operations.admit(&question.token) {
            Ok(admitted) => {
                let all = all.clone();
                let operations = operations.clone();
                main_soon(move || {
                    if let Some(mtm) = MainThreadMarker::new() {
                        let asking = Asker {
                            all: all.get(mtm).clone(),
                            operations,
                        };
                        asked(&asking, question, admitted);
                    }
                });
            }
            Err(_) => question.answer(None),
        });
        match started {
            Ok(listener) => {
                let path = listener.path().to_path_buf();
                *self.listener.borrow_mut() = Some(listener);
                Some(path)
            }
            Err(error) => {
                ide_core::diag::report("listening for git's questions", error);
                None
            }
        }
    }
}

/// The operation `token` of `state` is over: its sheet goes, and where it still could not sign in, the passwords the
/// keychain gave it are forgotten.
pub(crate) fn finished(state: &crate::State, token: &str, signed_in: bool) {
    let Some(asked) = state.prompts.asked.borrow_mut().remove(token) else {
        return;
    };
    if let Some((alert, window)) = asked.sheet {
        window.endSheet(&alert.window());
    }
    if !signed_in {
        for account in asked.from_keychain {
            host().keep_password(&account, None);
        }
    }
}

/// Runs `f` on what operation `token` asked so far in `all`, while it runs.
fn with_asked<T>(all: &AskedBy, token: &str, f: impl FnOnce(&mut Asked) -> T) -> Option<T> {
    all.borrow_mut().get_mut(token).map(f)
}

/// What answers a question: the operations' questions so far, and the operations that may still be answered.
#[derive(Clone)]
struct Asker {
    all: AskedBy,
    operations: Operations,
}

impl Asker {
    /// Whether the operation of `question` may still be answered: it runs, was not cancelled and has not expired.
    fn still_asks(&self, question: &Question) -> bool {
        self.operations.admit(&question.token).is_ok()
    }
}

/// Answers a question of a running operation: from the keychain the first time, if it asks for where the operation
/// goes, else through the user.
fn asked(asker: &Asker, question: Question, admitted: Admitted) {
    let account = account(&question.prompt).filter(|_| asks_for_target(&question.prompt, &admitted.target));
    let first = account.clone().and_then(|account| {
        with_asked(&asker.all, &question.token, |asked| asked.tried.insert(account)).filter(|first| *first)
    });
    let Some(account) = account.filter(|_| first.is_some()) else {
        return ask_user(asker, question, admitted);
    };
    let reading = account.clone();
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let asker = Arc::new(MainThreadBound::new(asker.clone(), mtm));
    host().kept_password(
        &reading,
        Box::new(move |kept| {
            main_soon(move || {
                if let Some(mtm) = MainThreadMarker::new() {
                    answer_kept(asker.get(mtm), question, admitted, account, kept);
                }
            });
        }),
    );
}

fn answer_kept(asker: &Asker, question: Question, admitted: Admitted, account: String, kept: Option<String>) {
    if !asker.still_asks(&question) {
        return question.answer(None);
    }
    let Some(kept) = kept else {
        return ask_user(asker, question, admitted);
    };
    let running = with_asked(&asker.all, &question.token, |asked| asked.from_keychain.push(account));
    question.answer(running.map(|()| kept));
}

/// Whether `prompt` asks for the address the operation said it goes to: the same host, and the same user where both
/// name one; an operation that said nothing yet matches no address.
fn asks_for_target(prompt: &str, target: &Target) -> bool {
    let Some(asked) = quoted_url(prompt).and_then(Target::of_url) else {
        return false;
    };
    let users_agree = match (&asked.user, &target.user) {
        (Some(asked), Some(target)) => asked == target,
        _ => true,
    };
    !target.host.is_empty() && asked.host.eq_ignore_ascii_case(&target.host) && users_agree
}

/// The keychain account of what git asks with `prompt`: an https password or the user name for one.
fn account(prompt: &str) -> Option<String> {
    let url = quoted_url(prompt)?;
    if !url.starts_with("https://") {
        return None;
    }
    let trimmed = prompt.trim_start();
    if trimmed.starts_with("Password for ") {
        Some(format!("git:{url}"))
    } else if trimmed.starts_with("Username for ") {
        Some(format!("git-user:{url}"))
    } else {
        None
    }
}

/// The address in git's `Password for 'https://user@host': `.
fn quoted_url(prompt: &str) -> Option<&str> {
    let (_, rest) = prompt.split_once('\'')?;
    let (url, _) = rest.split_once('\'')?;
    url.contains("://").then_some(url)
}

/// The account of the user name that goes with the password of `account`: its address without the user.
fn user_name_account(account: &str) -> Option<(String, String)> {
    let url = account.strip_prefix("git:")?;
    let (scheme, rest) = url.split_once("://")?;
    let (user, host) = rest.split_once('@')?;
    Some((format!("git-user:{scheme}://{host}"), user.to_string()))
}

/// What the sheet's title says is asked.
fn title(prompt: &str, target: &str) -> String {
    match ide_remote::askpass::kind(prompt) {
        Kind::Secret if prompt.to_lowercase().contains("passphrase") => tf("Passphrase für {}", &[target]),
        Kind::Secret => tf("Passwort für {}", &[target]),
        Kind::HostKey => tf("Unbekannter Host-Schlüssel bei {}", &[target]),
        Kind::Text if prompt.trim_start().starts_with("Username for ") => tf("Benutzername für {}", &[target]),
        Kind::Text => tf("Frage von {}", &[target]),
    }
}

/// Where the operation goes, as the sheet names it: the remote it said, else the address git asks for.
fn target_text(admitted: &Admitted, prompt: &str) -> String {
    if !admitted.target.host.is_empty() {
        return admitted.target.to_string();
    }
    quoted_url(prompt)
        .and_then(Target::of_url)
        .map_or_else(|| "Git".to_string(), |target| target.to_string())
}

fn ask_user(asker: &Asker, question: Question, admitted: Admitted) {
    let mut window = None;
    with_panel(admitted.owner, |panel| {
        window = panel.controller().and_then(|c| c.window());
    });
    let Some(window) = window else {
        question.answer(None);
        return;
    };
    let mtm = window.mtm();
    let kind = ide_remote::askpass::kind(&question.prompt);
    let account = account(&question.prompt);
    let field: Option<Retained<NSTextField>> = match kind {
        Kind::Secret => Some(NSSecureTextField::initWithFrame(NSSecureTextField::alloc(mtm), frame()).into_super()),
        Kind::Text => Some(NSTextField::initWithFrame(NSTextField::alloc(mtm), frame())),
        Kind::HostKey => None,
    };
    let keep = (kind == Kind::Secret && account.is_some()).then(|| {
        // SAFETY: Without a target and an action the checkbox only keeps its state, which the answer reads.
        unsafe { NSButton::checkboxWithTitle_target_action(&ns(t("Im Schlüsselbund sichern")), None, None, mtm) }
    });
    let target = target_text(&admitted, &question.prompt);
    let mut alert = Alert::new(mtm, &title(&question.prompt, &target))
        .informative(question.prompt.trim())
        .button(t("Weiter"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape);
    if kind == Kind::HostKey {
        alert = alert.warning();
    }
    if let Some(field) = &field {
        alert = alert.accessory(&accessory(mtm, field, keep.as_deref()));
        alert.ns().layout();
        alert = alert.focus(field);
    }
    let token = question.token.clone();
    let shown = objc2::Message::retain(alert.ns());
    with_asked(&asker.all, &token, |asked| asked.sheet = Some((shown, window.clone())));
    let asker = asker.clone();
    alert.sheet(&window, move |response| {
        let all = &asker.all;
        with_asked(all, &question.token, |asked| asked.sheet = None);
        if !asker.still_asks(&question) {
            return question.answer(None);
        }
        if !ide_ui_common::alert::first(response) {
            question.answer((kind == Kind::HostKey).then(|| "no".to_string()));
            admitted.cancel.cancel();
            return;
        }
        let answer = field.map_or_else(|| "yes".to_string(), |field| field.stringValue().to_string());
        remember(all, &question, account.as_deref(), &answer, keep.as_deref());
        question.answer(Some(answer));
    });
}

/// Notes a typed user name for its password, and keeps a password the user asked to keep, with its user name.
fn remember(all: &AskedBy, question: &Question, account: Option<&str>, answer: &str, keep: Option<&NSButton>) {
    let Some(account) = account else { return };
    if account.starts_with("git-user:") {
        let typed = (account.to_string(), answer.to_string());
        with_asked(all, &question.token, |asked| asked.user_names.push(typed));
        return;
    }
    if !keep.is_some_and(|keep| keep.state() == NSControlStateValueOn) || answer.is_empty() {
        return;
    }
    host().keep_password(account, Some(answer.to_string()));
    let Some((user_account, user)) = user_name_account(account) else {
        return;
    };
    let typed = with_asked(all, &question.token, |asked| {
        asked
            .user_names
            .iter()
            .any(|(typed_for, name)| *typed_for == user_account && *name == user)
    });
    if typed == Some(true) {
        host().keep_password(&user_account, Some(user));
    }
}

/// The field, with the checkbox that keeps its answer below it.
fn accessory(mtm: MainThreadMarker, field: &NSTextField, keep: Option<&NSButton>) -> Retained<NSView> {
    let height = FIELD_HEIGHT + if keep.is_some() { FIELD_HEIGHT + 6.0 } else { 0.0 };
    let stack = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(FIELD_WIDTH, height)),
    );
    field.setFrameOrigin(NSPoint::new(0.0, height - FIELD_HEIGHT));
    stack.addSubview(field);
    if let Some(keep) = keep {
        keep.setFrame(frame());
        stack.addSubview(keep);
    }
    stack
}

fn frame() -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(FIELD_WIDTH, FIELD_HEIGHT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_passwords_and_their_user_names_have_a_keychain_account() {
        assert_eq!(
            account("Password for 'https://ada@github.com': ").as_deref(),
            Some("git:https://ada@github.com")
        );
        assert_eq!(
            account("Username for 'https://github.com': ").as_deref(),
            Some("git-user:https://github.com")
        );
        assert_eq!(account("Password for 'http://ada@example.com': "), None);
        assert_eq!(account("Enter passphrase for key '/Users/ada/.ssh/id_ed25519': "), None);
        assert_eq!(account("ada@example.com's password: "), None);
        assert_eq!(
            account("Are you sure you want to continue connecting (yes/no/[fingerprint])? "),
            None
        );
    }

    #[test]
    fn the_keychain_answers_only_for_where_the_operation_goes() {
        let target = |host: &str, user: Option<&str>| Target {
            host: host.into(),
            user: user.map(str::to_string),
        };
        let password = "Password for 'https://ada@github.com': ";
        assert!(asks_for_target(password, &target("github.com", None)));
        assert!(asks_for_target(password, &target("GitHub.com", Some("ada"))));
        assert!(!asks_for_target(password, &target("github.com", Some("bob"))));
        assert!(!asks_for_target(password, &target("evil.example", None)));
        assert!(!asks_for_target(password, &Target::default()), "not aimed yet");
        assert!(asks_for_target(
            "Username for 'https://github.com': ",
            &target("github.com", Some("ada"))
        ));
        assert!(!asks_for_target("Password: ", &target("github.com", None)));
    }

    #[test]
    fn a_kept_password_brings_its_user_name_along() {
        assert_eq!(
            user_name_account("git:https://ada@github.com"),
            Some(("git-user:https://github.com".to_string(), "ada".to_string()))
        );
        assert_eq!(user_name_account("git-user:https://github.com"), None);
        assert_eq!(user_name_account("git:https://github.com"), None);
    }

    #[test]
    fn the_title_says_what_is_asked_for() {
        assert_eq!(
            title("Password for 'https://ada@github.com': ", "github.com"),
            tf("Passwort für {}", &["github.com"])
        );
        assert_eq!(
            title("Enter passphrase for key '/k': ", "github.com"),
            tf("Passphrase für {}", &["github.com"])
        );
        assert_eq!(
            title("Username for 'https://github.com': ", "github.com"),
            tf("Benutzername für {}", &["github.com"])
        );
        assert_eq!(
            title("Are you sure you want to continue connecting (yes/no)? ", "h"),
            tf("Unbekannter Host-Schlüssel bei {}", &["h"])
        );
    }

    #[test]
    fn the_sheet_names_the_remote_or_else_the_address_git_asks_for() {
        let mut admitted = Admitted {
            owner: 1,
            target: Target::default(),
            cancel: Cancel::new(),
        };
        assert_eq!(
            target_text(&admitted, "Password for 'https://ada@example.com': "),
            "ada@example.com"
        );
        assert_eq!(target_text(&admitted, "Verification code: "), "Git");
        admitted.target = Target {
            host: "github.com".into(),
            user: Some("git".into()),
        };
        assert_eq!(
            target_text(&admitted, "Enter passphrase for key '/k': "),
            "git@github.com"
        );
    }
}
