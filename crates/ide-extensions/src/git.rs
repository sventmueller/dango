//! The package in a git repository (E534): one revision fetched without its history, and its files as an archive, so that
//! nothing is checked out and no hook, filter or submodule of the repository plays a part.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_core::Cancel;
use ide_process::Supervisor;
use ide_process::tool::{self, Helper, Output, RunError};

use crate::error::Error;

/// How long one git command may take.
const TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Settings before every command: only the two safe ways to a server, nothing the user's own configuration would run,
/// and no maintenance that stays behind.
const SETTINGS: [&str; 7] = [
    "protocol.allow=never",
    "protocol.https.allow=always",
    "protocol.ssh.allow=always",
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "gc.auto=0",
    "maintenance.auto=false",
];

/// The variables of git's own that reach it: how the user's ssh and certificates are set up. The others, as `GIT_DIR`,
/// would point it at another repository.
const KEPT_VARIABLES: [&str; 5] = [
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_SSH_VARIANT",
    "GIT_SSL_CAINFO",
    "GIT_SSL_CAPATH",
];

/// The address of a git repository, by HTTPS or SSH.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitAddress(String);

impl GitAddress {
    /// The address the user typed as `text`: `https://host/path`, the same without `https://`, `ssh://user@host/path`
    /// or `user@host:path`; none for anything else. One with a password or token in it is none either, since the
    /// address is kept where the other app reads it.
    pub fn parse(text: &str) -> Option<GitAddress> {
        let text = text.trim();
        if text.is_empty() || text.starts_with('-') || text.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let (scheme, rest) = match text.split_once("://") {
            Some((scheme, rest)) => (scheme, rest),
            None if text
                .split('/')
                .next()
                .is_some_and(|host| host.contains('@') && host.contains(':')) =>
            {
                let (login, path) = text.split_once(':')?;
                return (is_login(login) && !path.is_empty() && !path.starts_with('-'))
                    .then(|| GitAddress(text.to_string()));
            }
            None => ("https", text),
        };
        let (authority, path) = rest.split_once('/')?;
        let authority_fits = match scheme {
            "https" => is_host(authority),
            "ssh" => is_host(authority) || is_login(authority),
            _ => false,
        };
        (authority_fits && !path.is_empty()).then(|| GitAddress(format!("{scheme}://{rest}")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// A repository on this Mac, for tests alone.
    #[cfg(test)]
    pub(crate) fn local(path: &Path) -> GitAddress {
        GitAddress(format!("file://{}", path.display()))
    }
}

/// Whether `text` is a host with a dot, maybe with a port.
fn is_host(text: &str) -> bool {
    let (host, port) = text.split_once(':').unwrap_or((text, "0"));
    let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
    host.contains('.')
        && !host.starts_with(['-', '.'])
        && host.chars().all(safe)
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `text` is a user at a host, without a password.
fn is_login(text: &str) -> bool {
    let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    text.split_once('@').is_some_and(|(user, host)| {
        !user.is_empty() && !user.starts_with('-') && user.chars().all(safe) && is_host(host)
    })
}

/// Whether `text` can name a branch, a tag or a commit, and nothing else to git.
fn is_revision(text: &str) -> bool {
    let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '/');
    text.starts_with(|c: char| c.is_ascii_alphanumeric()) && !text.contains("..") && text.chars().all(safe)
}

/// What runs git: the supervisor every process goes through and the login shell's environment.
#[derive(Clone, Copy)]
pub(crate) struct Runner<'a> {
    pub(crate) supervisor: &'a Supervisor,
    pub(crate) env: &'a [(String, String)],
    pub(crate) cancel: &'a Cancel,
}

impl Runner<'_> {
    /// Fetches `revision` of the repository at `address`, or what its main branch is at, into the new folder
    /// `scratch` and writes its files as the tar archive `archive`; the full id of the commit.
    pub(crate) fn fetch(
        &self,
        address: &GitAddress,
        revision: Option<&str>,
        scratch: &Path,
        archive: &Path,
    ) -> Result<String, Error> {
        let revision = revision.unwrap_or("HEAD");
        if !is_revision(revision) {
            return Err(Error::Git(format!("{revision:?} is no branch, tag or commit")));
        }
        std::fs::create_dir(scratch)?;
        self.git(scratch, &["init", "--quiet", "--template="])?;
        let fetch = [
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
            "--",
            address.as_str(),
            revision,
        ];
        self.git(scratch, &fetch)?;
        let head = self.git(scratch, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"])?;
        let commit = head.stdout.trim().to_string();
        if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Git(format!("{commit:?} is no commit")));
        }
        let output = format!("--output={}", archive.display());
        self.git(scratch, &["archive", "--format=tar", &output, &commit])?;
        Ok(commit)
    }

    fn git(&self, dir: &Path, args: &[&str]) -> Result<Output, Error> {
        let program = tool::which("git", tool::var(self.env, "PATH"))
            .or_else(|| Some(PathBuf::from("/usr/bin/git")).filter(|git| tool::is_executable(git)))
            .ok_or(Error::GitMissing)?;
        let mut all: Vec<&str> = SETTINGS.iter().flat_map(|setting| ["-c", setting]).collect();
        if cfg!(test) {
            all.extend(["-c", "protocol.file.allow=always"]);
        }
        all.extend(args);
        let env = environment(self.env);
        let helper = Helper {
            supervisor: self.supervisor,
            env: &env,
            timeout: TIMEOUT,
            cancel: Some(self.cancel),
        };
        let output = helper
            .run(&program, &all, dir, &mut |_| {})
            .map_err(|error| match error {
                RunError::Cancelled => Error::Cancelled,
                RunError::Start(error) => Error::Io(error),
                RunError::Timeout => Error::Git(error.to_string()),
            })?;
        if output.succeeded() {
            Ok(output)
        } else {
            Err(Error::Git(output.stderr.trim().to_string()))
        }
    }
}

/// The login shell's environment `env` as git gets it: it never asks on a terminal and answers in English.
fn environment(env: &[(String, String)]) -> Vec<(String, String)> {
    let kept = |name: &str| !name.starts_with("GIT_") || KEPT_VARIABLES.contains(&name);
    let mut all: Vec<_> = env.iter().filter(|(name, _)| kept(name)).cloned().collect();
    all.extend([("GIT_TERMINAL_PROMPT", "0"), ("LC_ALL", "C")].map(|(name, value)| (name.into(), value.into())));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_by_https_and_ssh_are_taken_and_all_others_refused() {
        for (text, address) in [
            ("https://example.com/a/b.git", "https://example.com/a/b.git"),
            (" example.com/a/b ", "https://example.com/a/b"),
            ("ssh://git@example.com:22/a/b", "ssh://git@example.com:22/a/b"),
            ("git@example.com:a/b.git", "git@example.com:a/b.git"),
        ] {
            assert_eq!(GitAddress::parse(text).unwrap().as_str(), address);
        }
        for bad in [
            "",
            "--upload-pack=touch /tmp/x",
            "ext::sh -c true",
            "ext::sh",
            "file:///tmp/x",
            "/tmp/x",
            "../x",
            "http://example.com/a",
            "https://ada:secret@example.com/a",
            "https://token@example.com/a",
            "ssh://-oProxyCommand=x/a",
            "-x@example.com:a",
            "git@-oProxyCommand.x:a",
            "https://example.com",
            "https://example.com/a b",
        ] {
            assert_eq!(GitAddress::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_revision_is_one_name() {
        assert!(is_revision("main") && is_revision("v1.0") && is_revision("feature/x"));
        for bad in ["", "-x", "a..b", "a:b", "+a", "a b", "refs/heads/*"] {
            assert!(!is_revision(bad), "{bad}");
        }
    }

    #[test]
    fn no_variable_points_git_elsewhere() {
        let env = [("GIT_DIR", "/x"), ("GIT_SSH_COMMAND", "ssh -i k"), ("PATH", "/bin")];
        let env = environment(&env.map(|(name, value)| (name.to_string(), value.to_string())));
        let names: Vec<&str> = env.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["GIT_SSH_COMMAND", "PATH", "GIT_TERMINAL_PROMPT", "LC_ALL"]);
    }
}
