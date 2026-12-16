//! What the Git panel asks of the app: the keychain for git's https passwords (E362), asked on its lane, as it may
//! ask the user first, and links into the web pages of a remote (E364).

use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;
use ide_secrets::SecretStore;

/// Hands the password kept for `account` in `store` to `then` on the keychain's lane; `None` for none, a refusal or a
/// lane that takes no more work.
pub(super) fn read(store: Arc<dyn SecretStore>, account: &str, then: Box<dyn FnOnce(Option<String>) + Send>) {
    let account = account.to_string();
    let then = Arc::new(Mutex::new(Some(then)));
    let theirs = then.clone();
    let queued = ide_secrets::keychain_lane().try_run(move || {
        let kept = store.get(&account).unwrap_or_else(|error| {
            ide_core::diag::report("reading a git password", error);
            None
        });
        if let Some(then) = theirs.lock_or_reset("git password answer").take() {
            then(kept);
        }
    });
    if queued.is_err()
        && let Some(then) = then.lock_or_reset("git password answer").take()
    {
        then(None);
    }
}

/// Keeps `password` for `account` in `store` on the keychain's lane, or forgets the one kept for `None`.
pub(super) fn write(store: Arc<dyn SecretStore>, account: &str, password: Option<String>) {
    let account = account.to_string();
    let queued = ide_secrets::keychain_lane().try_run(move || {
        let written = match &password {
            Some(password) => store.set(&account, password),
            None => store.delete(&account),
        };
        if let Err(error) = written {
            ide_core::diag::report("keeping a git password", error);
        }
    });
    if let Err(refused) = queued {
        ide_core::diag::report(
            "keeping a git password",
            format!("the keychain's lane refused: {refused:?}"),
        );
    }
}

/// The link to `commit`, or to lines of a file at it, on the pages of the remote at `url`, with the CI settings' host
/// rules for hosts whose name does not tell.
pub(super) fn web_link(url: &str, commit: &str, lines: Option<(&str, usize, usize)>) -> Option<String> {
    let rules: Vec<ide_ci::HostRule> = ide_core::settings::Settings::load_user()
        .get(&crate::ci_panel::CI_HOSTS)
        .iter()
        .filter_map(|rule| ide_ci::HostRule::parse(rule))
        .collect();
    let repo = ide_ci::permalink::WebRepo::of(url, &rules)?;
    Some(match lines {
        Some((path, first, last)) => repo.lines(commit, path, first, last),
        None => repo.commit(commit),
    })
}

#[cfg(test)]
mod tests;
