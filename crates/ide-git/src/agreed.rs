//! What someone agrees to before a commit or a push: what the files hold, and where the push goes.

use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::error::Result;
use crate::repo::Repository;

/// Where `git push` without arguments sends the current branch.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PushDestination {
    /// The remote: the branch's own push remote, else `remote.pushDefault`, else the upstream's; `None` where none is
    /// configured.
    pub remote: Option<String>,
    /// The remote's branch, such as `main`; `None` where the settings leave it open.
    pub branch: Option<String>,
    /// The settings that have the push send something else or more than the branch, as `name=value`.
    pub settings: Vec<String>,
}

/// Where a push of the current branch of `repo` goes.
pub fn push_destination(repo: &Repository) -> Result<PushDestination> {
    let Some(branch) = repo.current_branch()? else {
        return Ok(PushDestination::default());
    };
    let named = format!("refs/heads/{branch}");
    let format = "--format=%(push:remotename)%00%(push:remoteref)";
    let output = repo.git().ok(repo.call(["for-each-ref", format, &named]))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let (remote, target) = text.trim_end().split_once('\0').unwrap_or_default();
    let filled = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
    let asked = r"^(push\.default|remote\..*\.(push|mirror))$";
    let settings = repo
        .git()
        .run(repo.call(["config", "--includes", "-z", "--get-regexp", asked]))?;
    Ok(PushDestination {
        remote: filled(remote),
        branch: filled(target.strip_prefix("refs/heads/").unwrap_or(target)),
        settings: unusual(&String::from_utf8_lossy(&settings.stdout), remote),
    })
}

/// A text that changes with what the files at `paths` below the root of `repo` hold and with what they are.
pub fn contents_mark<'p>(repo: &Repository, paths: impl Iterator<Item = &'p Path>) -> Result<String> {
    let mut mark = Vec::new();
    let mut files = Vec::new();
    for path in paths {
        let full = repo.root().join(path);
        let bytes = full.as_os_str().as_bytes();
        mark.extend_from_slice(bytes);
        match std::fs::symlink_metadata(&full) {
            Err(error) => mark.extend_from_slice(format!("\0{:?}\0", error.kind()).as_bytes()),
            Ok(meta) if meta.is_symlink() => {
                mark.extend_from_slice(b"\0link ");
                let target = std::fs::read_link(&full);
                mark.extend_from_slice(target.unwrap_or_default().as_os_str().as_bytes());
                mark.push(0);
            }
            Ok(meta) => {
                use std::os::unix::fs::MetadataExt;
                mark.extend_from_slice(format!("\0{:o}\0", meta.mode()).as_bytes());
                // Git takes one path on each line; a folder is a repository of its own, of which only its commit counts.
                if meta.is_file() && !bytes.contains(&b'\n') {
                    files.extend_from_slice(bytes);
                    files.push(b'\n');
                } else {
                    mark.extend_from_slice(format!("{} {}\0", meta.ctime(), meta.ctime_nsec()).as_bytes());
                }
            }
        }
    }
    if !files.is_empty() {
        let call = repo.call(["hash-object", "--no-filters", "--stdin-paths"]).input(files);
        mark.extend_from_slice(&repo.git().ok(call)?.stdout);
    }
    let call = repo.call(["hash-object", "--no-filters", "--stdin"]).input(mark);
    Ok(repo.git().ok(call)?.text())
}

/// Which settings of `listed`, as `git config -z` lists them, have a push to `remote` send more than its branch.
fn unusual(listed: &str, remote: &str) -> Vec<String> {
    let of_remote = |name: &str| {
        (name.strip_prefix("remote."))
            .and_then(|rest| rest.strip_prefix(remote))
            .map(str::to_owned)
    };
    let mut found = Vec::new();
    let mut default = None;
    for (name, value) in listed.split('\0').filter_map(|entry| entry.split_once('\n')) {
        match of_remote(name).as_deref() {
            _ if name == "push.default" => default = Some(value),
            Some(".push") => found.push(format!("{name}={value}")),
            Some(".mirror") if value != "false" => found.push(format!("{name}={value}")),
            _ => {}
        }
    }
    // The last one listed is the one that counts.
    found.extend(
        default
            .filter(|value| *value == "matching")
            .map(|value| format!("push.default={value}")),
    );
    found
}
