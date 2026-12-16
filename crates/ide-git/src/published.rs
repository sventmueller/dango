//! Whether a commit is on the remote a link to it would point into (E364): for a link to a commit the remote of the
//! current branch's upstream, else `origin`; for a link to lines the upstream branch itself, without a fallback.
#![deny(clippy::indexing_slicing)]

use crate::error::Result;
use crate::id::CommitId;
use crate::remote::word;
use crate::repo::Repository;

/// Where a commit stands for a link into its remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Published {
    /// A branch of the remote holds the commit, as last fetched; `url` is the remote's address.
    Yes { remote: String, url: String },
    /// No upstream and no `origin`, or a remote without an address.
    NoRemote,
    /// The current branch has no upstream, which a link to lines needs.
    NoUpstream,
    /// No branch of the remote holds the commit.
    NotPushed { remote: String },
}

/// Whether `commit` is on the remote a link points into: the upstream's remote, else `origin`.
pub fn published(repo: &Repository, commit: &CommitId) -> Result<Published> {
    let Some(remote) = link_remote(repo)? else {
        return Ok(Published::NoRemote);
    };
    let refs = format!("refs/remotes/{}/", word(&remote)?);
    held_by(repo, commit, remote, &refs)
}

/// Whether `commit` is on the current branch's upstream branch, as last fetched, for a link to lines.
pub fn on_upstream(repo: &Repository, commit: &CommitId) -> Result<Published> {
    let Some(branch) = repo.current_branch()? else {
        return Ok(Published::NoUpstream);
    };
    let head = format!("refs/heads/{branch}");
    let output = repo.git().ok(repo.call([
        "for-each-ref",
        "--format=%(upstream:remotename)%00%(upstream)",
        head.as_str(),
    ]))?;
    let text = output.text();
    let Some((remote, upstream)) = text.split_once('\0') else {
        return Ok(Published::NoUpstream);
    };
    if remote.is_empty() || !upstream.starts_with("refs/remotes/") {
        return Ok(Published::NoUpstream);
    }
    held_by(repo, commit, remote.to_string(), upstream)
}

/// Whether a ref matching `refs` holds `commit`, which is on `remote` then.
fn held_by(repo: &Repository, commit: &CommitId, remote: String, refs: &str) -> Result<Published> {
    let url = repo
        .remotes()?
        .into_iter()
        .find(|r| r.name == remote)
        .and_then(|r| r.fetch_url);
    let Some(url) = url else {
        return Ok(Published::NoRemote);
    };
    let output = repo.git().ok(repo.call([
        "for-each-ref",
        "--count=1",
        "--format=%(refname)",
        "--contains",
        commit.as_str(),
        refs,
    ]))?;
    Ok(if output.text().is_empty() {
        Published::NotPushed { remote }
    } else {
        Published::Yes { remote, url }
    })
}

/// The remote of the current branch's upstream, else `origin` where there is one.
fn link_remote(repo: &Repository) -> Result<Option<String>> {
    if let Some(branch) = repo.current_branch()? {
        let head = format!("refs/heads/{branch}");
        let output = repo
            .git()
            .ok(repo.call(["for-each-ref", "--format=%(upstream:remotename)", head.as_str()]))?;
        let remote = output.text();
        if !remote.is_empty() {
            return Ok(Some(remote));
        }
    }
    Ok(repo
        .remotes()?
        .into_iter()
        .any(|r| r.name == "origin")
        .then(|| "origin".to_string()))
}
