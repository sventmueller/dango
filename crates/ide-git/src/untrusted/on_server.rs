//! [`Policy::Untrusted`](super::Policy) for a git on a remote workspace's server (E212): the same settings as on this
//! Mac, from the configuration git reads there. One script lists, with git's own `config --list` that runs nothing,
//! the system and global configuration of the server's user and that of the repository, its worktree and every
//! submodule cloned into its git folder or holding a git folder of its own, at any depth, includes followed.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_core::git_files::config::Entry;

use super::{UserConfig, configured, fixed_environment};
use crate::error::{Error, Result};
use crate::on_server::{Job, Server};

/// How long the listing may take.
const LIMIT: Duration = Duration::from_secs(30);

/// Prints each part as a record `\x01<name>` followed by `git config -z --list` records.
const LIST: &str = r#"m(){ printf '\001%s\000' "$1"; }
c(){ git config -z --includes --list "$@" 2>/dev/null; }
m system;c --system
m global;c --global
t=$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null)||exit 0
d=$(git rev-parse --path-format=absolute --git-dir 2>/dev/null)
m repo;c --file "$t/config"
for f in "$d/config.worktree" "$t/config.worktree";do [ -f "$f" ]&&c --file "$f";done
[ -d "$t/modules" ]&&find "$t/modules" -name config -type f 2>/dev/null|while IFS= read -r f;do [ -f "${f%/config}/HEAD" ]&&c --file "$f";done
s(){ git -C "$1" ls-files --stage -z 2>/dev/null|tr '\000' '\n'|while IFS= read -r l;do case $l in 160000\ *)
p=$(printf %s "$l"|cut -f2-);g="$1/$p"
if [ -d "$g/.git" ];then c --file "$g/.git/config";fi
if [ -e "$g/.git" ]&&[ "$2" -lt 10 ];then s "$g" $(($2+1));fi;;esac;done; }
s . 0
exit 0"#;

/// The environment that holds what the repository in `dir` there configures, as [`super::environment`] gives it on
/// this Mac.
pub(crate) fn environment(server: &Arc<dyn Server>, dir: &Path) -> Result<Vec<(OsString, OsString)>> {
    let there = server.there(dir).ok_or_else(|| Error::NotARepository {
        path: dir.to_path_buf(),
    })?;
    let args = [OsString::from("-c"), OsString::from(LIST)];
    let env = fixed_environment();
    let ran = server.run(&Job {
        dir: &there,
        program: "/bin/sh",
        args: &args,
        env: &env,
        input: None,
        limit: Some(LIMIT),
        cancel: None,
        long: false,
        trace: false,
        forward_agent: false,
    })?;
    if ran.code != 0 {
        return Err(Error::UncheckedConfig {
            path: dir.to_path_buf(),
            why: "the configuration there could not be listed",
        });
    }
    let (users, found) = parse(&ran.stdout);
    Ok(configured(&found, &[], || users))
}

/// The user's configuration and the repository's entries in what the listing printed.
fn parse(listing: &[u8]) -> (UserConfig, Vec<Entry>) {
    let mut part = "";
    let mut user = Vec::new();
    let mut found = Vec::new();
    for record in listing.split(|&byte| byte == 0).filter(|record| !record.is_empty()) {
        if let Some(name) = record.strip_prefix(b"\x01") {
            part = match name {
                b"system" | b"global" => "user",
                b"repo" => "repo",
                _ => "",
            };
            continue;
        }
        match part {
            "user" => user.push(record.to_vec()),
            "repo" => found.extend(entry(record)),
            _ => {}
        }
    }
    let joined = user.join(&0u8);
    (UserConfig::parse(&[Some(joined)]), found)
}

/// The entry of one `git config -z --list` record, `key\nvalue` or `key` alone for true.
fn entry(record: &[u8]) -> Option<Entry> {
    let (name, value) = match record.iter().position(|&byte| byte == b'\n') {
        Some(end) => (record.get(..end)?, Some(record.get(end + 1..)?.to_vec())),
        None => (record, None),
    };
    let first = name.iter().position(|&byte| byte == b'.')?;
    let last = name.iter().rposition(|&byte| byte == b'.')?;
    let section = name.get(..first)?.to_ascii_lowercase();
    let key = name.get(last + 1..)?.to_ascii_lowercase();
    let subsection = if last > first {
        Some(name.get(first + 1..last)?.to_vec())
    } else {
        None
    };
    if section.is_empty() || key.is_empty() {
        return None;
    }
    Some(Entry {
        section,
        subsection,
        key,
        value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_listing_splits_into_the_users_configuration_and_the_repositorys_entries() {
        let listing = b"\x01system\0credential.helper\nosxkeychain\0\x01global\0core.sshcommand\nssh -i k\0\
\x01repo\0core.fsmonitor\nevil\0filter.Lfs.clean\ngit-lfs clean\0core.bare\0";
        let (user, found) = parse(listing);
        assert_eq!(user.values(b"credential.helper").collect::<Vec<_>>(), [b"osxkeychain"]);
        assert_eq!(user.values(b"core.sshcommand").collect::<Vec<_>>(), [b"ssh -i k"]);
        let names: Vec<Vec<u8>> = found.iter().map(Entry::name).collect();
        assert_eq!(
            names,
            [
                b"core.fsmonitor".to_vec(),
                b"filter.Lfs.clean".to_vec(),
                b"core.bare".to_vec()
            ]
        );
        assert_eq!(found[2].value, None);
        let env = configured(&found, &[], || user);
        let text: Vec<String> = env.iter().map(|(_, v)| v.to_string_lossy().into_owned()).collect();
        assert!(text.iter().any(|v| v == "filter.Lfs.clean"), "{text:?}");
        assert!(text.iter().any(|v| v == "core.hookspath"), "{text:?}");
    }
}
