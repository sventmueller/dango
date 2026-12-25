//! The forge of a folder as this machine reaches it: the remote its branch tracks and the tokens of this machine for
//! the service, which the factory's services and the iPhone's CI view share (E302).

use std::sync::Arc;
use std::time::Duration;

use ide_ci::{Auth, Supervised, Unsaved};
use ide_git::{Repository, StatusOptions, Untracked};

/// How long `gh` or `glab` may take to name a token.
const ASK_TOKEN: Duration = Duration::from_secs(10);

/// The tokens of this machine for a service, with `login`, the login shell's environment: the app's own, `gh` and
/// `glab`, and the environment's variables (E302); `unsaved` are this process's renewed tokens the keychain did not take.
pub fn auth(login: Vec<(String, String)>, unsaved: Unsaved) -> Auth {
    let commands = Supervised::new(ide_process::Supervisor::global(), login.clone(), ASK_TOKEN);
    let store = ide_secrets::debug_store().unwrap_or_else(|| Arc::new(ide_secrets::Keychain::of_app()));
    Auth::new(store, Arc::new(commands), login).sharing(unsaved)
}

/// The remote the branch tracks, else `origin`, else the first, with its fetch URL, as the CI panel picks it. A status git
/// cannot tell fails, as another remote would then stand in for the tracked one.
pub fn remote(repo: &Repository) -> ide_git::Result<Option<(String, String)>> {
    let remotes = repo.remotes()?;
    let status = repo.status(StatusOptions {
        untracked: Untracked::No,
        ignored: false,
    })?;
    let tracked =
        (status.branch.upstream).and_then(|upstream| upstream.split_once('/').map(|(remote, _)| remote.to_owned()));
    let remote = tracked
        .and_then(|name| remotes.iter().find(|r| r.name == name))
        .or_else(|| remotes.iter().find(|r| r.name == "origin"))
        .or_else(|| remotes.first());
    Ok(remote.and_then(|remote| Some((remote.name.clone(), remote.fetch_url.clone()?))))
}

#[cfg(test)]
pub(crate) mod tests;
