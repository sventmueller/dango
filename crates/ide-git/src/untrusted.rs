//! git in a workspace the user has not trusted. git runs programs a repository names: hooks,
//! `core.fsmonitor`, clean and smudge filters, diff and merge drivers, `core.sshCommand`, credential helpers, pagers
//! and more. Under [`Policy::Untrusted`] every command gets settings of the command-line scope, which win over the
//! repository's own:
//!
//! - always: no hooks (`core.hooksPath=/dev/null` and those of [`crate::config_hooks`]), no fsmonitor, no `ext::` or local-path remotes, editors that
//!   accept at once, no signing or signature checks, no automatic `gc` or maintenance, no bare repository found by
//!   walking up (`safe.bareRepository=explicit`), and `GIT_ATTR_NOSYSTEM=1`;
//! - for every key that names a program in the repository's `config`, `config.worktree`, the configuration of every
//!   submodule its index records at any depth (listed by `git ls-files`, which runs nothing) and every file these
//!   include (`include.path`, `includeIf.*.path`), read here without git: the user's own system or global value of
//!   that key, or a value that runs nothing. Credential helpers are reset and the user's system and global ones added
//!   back. A conditional include counts whatever its condition says, as a checkout or a submodule may turn it true for
//!   a git started meanwhile; one whose path cannot be resolved as git resolves it stops the command.
//!
//! The settings go to git through `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_<n>` and `GIT_CONFIG_VALUE_<n>` rather than
//! `-c`, which cannot name a subsection holding `=`; git hands them on to the git processes it starts itself.
//! [`Policy::Trusted`] adds nothing: git runs as the user's own git would, hooks included.
#![deny(clippy::indexing_slicing)]

use std::ffi::{OsStr, OsString};
use std::io::{ErrorKind, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use ide_git_files::config::{self, Entry};
use ide_git_files::{self as git_files, Found};

use crate::config_hooks::{self, Setting};
use crate::error::{Error, Result};

/// How git may treat a workspace's repositories; the caller decides per workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Policy {
    /// The user trusts the workspace: git runs its hooks, filters and helpers.
    Trusted,
    /// The workspace is not trusted: git runs nothing the repository names.
    Untrusted,
}

/// The settings every command gets under [`Policy::Untrusted`] besides those against hooks, keyed as git keys them.
const FIXED: [(&str, &str); 12] = [
    ("core.fsmonitor", "false"),
    ("protocol.ext.allow", "never"),
    // A local repository as remote runs its own hooks on a push, and git clears these settings for it.
    ("protocol.file.allow", "never"),
    ("core.editor", "true"),
    ("sequence.editor", "true"),
    ("commit.gpgsign", "false"),
    ("tag.gpgsign", "false"),
    ("push.gpgsign", "false"),
    ("log.showsignature", "false"),
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
    ("safe.barerepository", "explicit"),
];

/// Why no command runs in an untrusted folder with a git before 2.31, which ignores `GIT_CONFIG_COUNT`.
pub(crate) const IGNORES_SETTINGS: &str =
    "git is older than 2.31 and ignores the settings that keep it from running a repository's programs";

/// How deep includes and nested submodules are followed; git itself stops including at 10.
const MAX_DEPTH: usize = 10;

/// More configuration files than any repository has a reason for.
const MAX_FILES: usize = 512;

/// The longest configuration file read.
const MAX_FILE: u64 = git_files::MAX_FILE;

/// The most bytes of configuration read for one git command, all files and includes together.
const MAX_TOTAL: u64 = 32 << 20;

/// The most configuration entries read for one git command; each kept one costs a few allocations, so a file of
/// empty keys cannot make the app hold gigabytes.
const MAX_ENTRIES: usize = 100_000;

/// What takes the place of a key the repository set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reset {
    To(&'static str),
    /// The user's own last value of the key, or this one.
    UserOr(&'static str),
    /// Nothing, then each of the user's own values; for lists such as credential helpers.
    UserList,
}

/// What replaces `section.subsection.key` from a repository, when it names a program.
pub(crate) fn reset(entry: &Entry) -> Option<Reset> {
    let sub = entry.subsection.is_some();
    Some(match (entry.section.as_slice(), sub, entry.key.as_slice()) {
        (b"filter", true, b"clean" | b"smudge" | b"process") => Reset::UserOr(""),
        // git runs a textconv of "" and fails, where `cat` changes nothing.
        (b"diff", true, b"textconv") => Reset::UserOr("cat"),
        (b"diff", true, b"command") | (b"diff", false, b"external") => Reset::UserOr(""),
        (b"merge", true, b"driver") => Reset::UserOr("false"),
        (b"core", false, b"sshcommand") => Reset::UserOr("ssh"),
        (b"core", false, b"askpass") => Reset::UserOr(""),
        (b"core", false, b"alternaterefscommand" | b"pager") => Reset::To(""),
        (b"pager", false, _) => Reset::To("false"),
        (b"credential", _, b"helper") => Reset::UserList,
        (b"gpg", _, b"program") | (b"gpg", true, b"defaultkeycommand") => Reset::UserOr(""),
        (b"remote", true, b"uploadpack") => Reset::UserOr("git-upload-pack"),
        (b"remote", true, b"receivepack") => Reset::UserOr("git-receive-pack"),
        (b"uploadpack", false, b"packobjectshook") => Reset::To(""),
        // An empty event clears those before it, and a hook without an event never runs.
        (b"hook", true, b"event") => Reset::To(""),
        _ => return None,
    })
}

/// The user's system and global configuration, as `git config -z --list` printed it, in git's order.
#[derive(Debug, Clone, Default)]
pub(crate) struct UserConfig {
    entries: Vec<(Vec<u8>, Vec<u8>)>,
}

impl UserConfig {
    /// The entries of each listing that could be read, system first.
    pub(crate) fn parse(listings: &[Option<Vec<u8>>]) -> UserConfig {
        let entries = listings
            .iter()
            .flatten()
            .flat_map(|listing| listing.split(|&byte| byte == 0))
            .filter(|record| !record.is_empty())
            .map(|record| match record.iter().position(|&byte| byte == b'\n') {
                Some(end) => {
                    let (key, value) = record.split_at(end);
                    (key.to_vec(), value.get(1..).unwrap_or_default().to_vec())
                }
                None => (record.to_vec(), b"true".to_vec()),
            })
            .collect();
        UserConfig { entries }
    }

    /// The settings that switch off the hooks configured here.
    fn hooks_off(&self) -> Vec<Setting> {
        self.entries
            .iter()
            .filter_map(|(key, _)| config_hooks::name_off(key))
            .collect()
    }

    fn values<'a>(&'a self, name: &'a [u8]) -> impl Iterator<Item = &'a [u8]> + 'a {
        self.entries
            .iter()
            .filter(move |(key, _)| key.as_slice() == name)
            .map(|(_, value)| value.as_slice())
    }
}

/// The settings that hold whatever the repository configures.
pub(crate) fn fixed_environment() -> Vec<(OsString, OsString)> {
    encoded(&fixed())
}

fn fixed() -> Vec<Setting> {
    let others = FIXED
        .iter()
        .map(|(key, value)| (key.as_bytes().to_vec(), value.as_bytes().to_vec()));
    config_hooks::off().chain(others).collect()
}

/// The environment for a git started in `dir` under [`Policy::Untrusted`]. `environment` is what the git gets
/// besides; `users` reads the user's own configuration in a folder, and is only asked when a reset needs it;
/// `gitlinks` lists the submodules the index of a repository records, as paths below its working tree.
pub(crate) fn environment(
    dir: &Path,
    environment: &[(OsString, OsString)],
    users: impl FnOnce(&Path) -> UserConfig,
    gitlinks: &dyn Fn(&Found) -> Result<Vec<PathBuf>>,
) -> Result<Vec<(OsString, OsString)>> {
    let home = environment
        .iter()
        .find(|(name, _)| name == "HOME")
        .map(|(_, value)| PathBuf::from(value));
    let found = repository_entries(dir, home.as_deref(), gitlinks)?;
    Ok(configured(&found, environment, || users(dir)))
}

/// The environment that holds what the repository's entries `found` configure, with `environment` what the git gets
/// besides; `users` reads the user's own configuration, and is only asked when a reset needs it.
pub(crate) fn configured(
    found: &[Entry],
    environment: &[(OsString, OsString)],
    users: impl FnOnce() -> UserConfig,
) -> Vec<(OsString, OsString)> {
    let mut settings = fixed();
    let mut resets: Vec<(Vec<u8>, Reset, &Entry)> = Vec::new();
    let mut seen: std::collections::HashSet<Vec<u8>> = std::collections::HashSet::new();
    for entry in found {
        let name = entry.name();
        if let Some(how) = reset(entry)
            && seen.insert(name.clone())
        {
            resets.push((name, how, entry));
        }
    }
    let needs_user = resets.iter().any(|(_, how, _)| !matches!(how, Reset::To(_)));
    let user = if needs_user { users() } else { UserConfig::default() };
    for (name, how, entry) in &resets {
        match how {
            Reset::To(value) => settings.push((name.clone(), value.as_bytes().to_vec())),
            Reset::UserOr(value) => {
                let own = user.values(name).last().unwrap_or(value.as_bytes());
                settings.push((name.clone(), own.to_vec()));
            }
            Reset::UserList => {
                settings.push((name.clone(), Vec::new()));
                settings.extend(user.values(name).map(|own| (name.clone(), own.to_vec())));
            }
        }
        if entry.section == b"filter" {
            let required = Entry {
                key: b"required".to_vec(),
                ..Entry::clone(entry)
            }
            .name();
            if !settings.iter().any(|(seen, _)| *seen == required) {
                let own = user.values(&required).last().unwrap_or(b"false").to_vec();
                settings.push((required, own));
            }
        }
    }
    let mut env = encoded(&settings);
    // `GIT_PROXY_COMMAND` wins over `core.gitProxy`, and an empty one means none; git takes the first match of that
    // key, so a later setting could not override the repository's.
    let proxied = found
        .iter()
        .any(|entry| entry.section == b"core" && entry.subsection.is_none() && entry.key == b"gitproxy");
    let users_proxy = environment
        .iter()
        .any(|(name, value)| name == "GIT_PROXY_COMMAND" && !value.is_empty());
    if proxied && !users_proxy {
        env.push(("GIT_PROXY_COMMAND".into(), OsString::new()));
    }
    env
}

/// `settings` as git's environment of command-line configuration.
fn encoded(settings: &[Setting]) -> Vec<(OsString, OsString)> {
    let mut env = vec![("GIT_ATTR_NOSYSTEM".into(), "1".into())];
    config_hooks::add_settings(&mut env, settings.iter().cloned());
    env
}

/// Every entry that names a program, or an include or proxy, in the configuration git reads for the repository found
/// from `dir` and for every submodule its index records, at any depth: git runs a submodule's filters and drivers
/// when it looks into the submodule's working tree, for `git add --all` as much as for `git status`, whether or not
/// `.gitmodules` names it.
fn repository_entries(
    dir: &Path,
    home: Option<&Path>,
    gitlinks: &dyn Fn(&Found) -> Result<Vec<PathBuf>>,
) -> Result<Vec<Entry>> {
    let dir = match dir.canonicalize() {
        Ok(real) => real,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut files = bare_configs(&dir)?;
    if let Some(found) = git_files::find(&dir).map_err(|error| unchecked(&dir.join(".git"), &error))? {
        repository_files(&found, gitlinks, 0, &mut files)?;
    }
    let mut reader = Files {
        home,
        read: Vec::new(),
        entries: Vec::new(),
        bytes: 0,
        counted: 0,
    };
    for file in files {
        reader.read(&file, 0)?;
    }
    Ok(reader.entries)
}

/// The configuration files of the bare repositories between `dir` and the nearest `.git`: git before 2.38 does not know
/// `safe.bareRepository` and uses the first it meets.
fn bare_configs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for root in dir.ancestors() {
        if std::fs::symlink_metadata(root.join(".git")).is_ok() {
            break;
        }
        if std::fs::symlink_metadata(root.join("HEAD")).is_err() {
            continue;
        }
        let commondir = root.join("commondir");
        let common = git_files::pointer(&commondir).map_err(|error| unchecked(&commondir, &error))?;
        let common = common.map_or_else(
            || root.to_path_buf(),
            |text| git_files::relative_to(root, git_files::git_path(&text)),
        );
        if common.join("objects").is_dir() && common.join("refs").is_dir() {
            files.extend([
                common.join("config"),
                root.join("config.worktree"),
                common.join("config.worktree"),
            ]);
        }
    }
    Ok(files)
}

/// A pointer file that cannot be read the way git would read it, so what it points to cannot be checked.
fn unchecked(path: &Path, error: &std::io::Error) -> Error {
    let why = if error.kind() == std::io::ErrorKind::InvalidData {
        "not git's own pointer file"
    } else {
        "not a regular file of git's own size"
    };
    Error::UncheckedConfig {
        path: path.to_path_buf(),
        why,
    }
}

/// The configuration files of the repository `found`, of the submodules git cloned into its `modules` folder and of
/// every submodule its index records, into `files`.
fn repository_files(
    found: &Found,
    gitlinks: &dyn Fn(&Found) -> Result<Vec<PathBuf>>,
    depth: usize,
    files: &mut Vec<PathBuf>,
) -> Result<()> {
    if depth > MAX_DEPTH || files.len() > MAX_FILES {
        return Err(Error::UncheckedConfig {
            path: found.root.clone(),
            why: "submodules nested too deep or too many",
        });
    }
    for file in [
        found.common.join("config"),
        found.git_dir.join("config.worktree"),
        found.common.join("config.worktree"),
    ] {
        if !files.contains(&file) {
            files.push(file);
        }
    }
    submodule_configs(&found.common.join("modules"), 0, files)?;
    for link in gitlinks(found)? {
        let below = found.root.join(&link);
        let sub = git_files::at(&below).map_err(|error| unchecked(&below.join(".git"), &error))?;
        if let Some(sub) = sub {
            repository_files(&sub, gitlinks, depth + 1, files)?;
        }
    }
    Ok(())
}

/// The configuration of every git folder below `modules`, where git keeps the submodules it cloned.
fn submodule_configs(modules: &Path, depth: usize, files: &mut Vec<PathBuf>) -> Result<()> {
    let unlisted = |_| Error::UncheckedConfig {
        path: modules.to_path_buf(),
        why: "a folder of submodules that cannot be listed",
    };
    let listing = match std::fs::read_dir(modules) {
        Ok(listing) => listing,
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return Ok(()),
        Err(error) => return Err(unlisted(error)),
    };
    for entry in listing {
        let entry = entry.map_err(unlisted)?;
        if depth > MAX_DEPTH || files.len() > MAX_FILES {
            return Err(Error::UncheckedConfig {
                path: modules.to_path_buf(),
                why: "submodules nested too deep or too many",
            });
        }
        let path = entry.path();
        if !entry.file_type().map_err(unlisted)?.is_dir() {
            continue;
        }
        if path.join("HEAD").is_file() {
            let config = path.join("config");
            if !files.contains(&config) {
                files.push(config);
            }
            submodule_configs(&path.join("modules"), depth + 1, files)?;
        } else {
            // A submodule named `a/b` lies in `modules/a/b`.
            submodule_configs(&path, depth + 1, files)?;
        }
    }
    Ok(())
}

/// The paths of the submodules in `git ls-files --stage -z`'s `listing`, once each however many stages it has.
pub(crate) fn gitlinks(listing: &[u8]) -> Vec<PathBuf> {
    let mut links: Vec<PathBuf> = Vec::new();
    for record in listing.split(|&byte| byte == 0) {
        let Some(tab) = record.iter().position(|&byte| byte == b'\t') else {
            continue;
        };
        if record.starts_with(b"160000 ")
            && let Some(name) = record.get(tab + 1..)
        {
            let path = PathBuf::from(OsStr::from_bytes(name));
            if links.last() != Some(&path) {
                links.push(path);
            }
        }
    }
    links
}

/// Whether git's programs depend on `entry`, so the settings must hold it in check.
fn matters(entry: &Entry) -> bool {
    reset(entry).is_some() || (entry.section == b"core" && entry.subsection.is_none() && entry.key == b"gitproxy")
}

/// Configuration files with what they include.
struct Files<'a> {
    home: Option<&'a Path>,
    read: Vec<PathBuf>,
    /// The entries that matter, in the order git reads them.
    entries: Vec<Entry>,
    bytes: u64,
    /// The entries read so far, those that matter or not.
    counted: usize,
}

impl Files<'_> {
    fn read(&mut self, file: &Path, depth: usize) -> Result<()> {
        let refused = |why: &'static str| Error::UncheckedConfig {
            path: file.to_path_buf(),
            why,
        };
        if depth > MAX_DEPTH || self.read.len() >= MAX_FILES {
            return Err(refused("too many nested configuration files"));
        }
        // A named pipe would make an open without O_NONBLOCK wait for a writer.
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(file);
        let handle = match opened {
            Ok(handle) => handle,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let meta = handle.metadata()?;
        if !meta.is_file() {
            return Err(refused("not a regular file"));
        }
        let mut text = Vec::new();
        handle.take(MAX_FILE + 1).read_to_end(&mut text)?;
        if meta.len() > MAX_FILE || text.len() as u64 > MAX_FILE {
            return Err(refused("configuration too large"));
        }
        self.bytes += text.len() as u64;
        if self.bytes > MAX_TOTAL {
            return Err(refused("configuration too large"));
        }
        self.read.push(file.to_path_buf());
        let mut includes = Vec::new();
        let mut entries = Vec::new();
        let mut counted = self.counted;
        config::each_entry(&text, |entry| {
            counted += 1;
            if counted > MAX_ENTRIES {
                return;
            }
            let include = entry.key == b"path"
                && ((entry.section == b"include" && entry.subsection.is_none())
                    || (entry.section == b"includeif" && entry.subsection.is_some()));
            if include {
                includes.push((entries.len(), entry.value.clone()));
            } else if matters(&entry) {
                entries.push(entry);
            }
        })
        .map_err(|_| refused("unreadable configuration"))?;
        self.counted = counted;
        if counted > MAX_ENTRIES {
            return Err(refused("too many configuration entries"));
        }
        // An include takes the place of its line, so what it sets comes before the entries after it.
        let mut at = 0;
        for (before, path) in includes {
            self.entries.extend(entries.drain(..before - at));
            at = before;
            let target = path.as_deref().and_then(|path| self.resolved(file, path));
            let target = target.ok_or_else(|| refused("an include whose path cannot be resolved"))?;
            self.read(&target, depth + 1)?;
        }
        self.entries.append(&mut entries);
        Ok(())
    }

    /// Where an include of `path` in `file` points, as git's `interpolate_path` and `handle_path_include` have it: `~/`
    /// is the home folder, `~user/` that user's, and any other relative path starts beside `file`. `%(prefix)/` is the
    /// folder that git was installed in, which only git itself knows. `None` is a path git does not expand either.
    fn resolved(&self, file: &Path, path: &[u8]) -> Option<PathBuf> {
        if path.is_empty() || path.starts_with(b"%(prefix)/") {
            return None;
        }
        let Some(of_user) = path.strip_prefix(b"~") else {
            return Some(file.parent()?.join(OsStr::from_bytes(path)));
        };
        let end = of_user.iter().position(|&byte| byte == b'/').unwrap_or(of_user.len());
        let (user, below) = of_user.split_at(end);
        let home = if user.is_empty() {
            self.home?.to_path_buf()
        } else {
            ide_core::shell_env::home_of(user)?
        };
        let mut expanded = home.into_os_string();
        expanded.push(OsStr::from_bytes(below));
        // An empty HOME leaves the rest of the path, and git takes `~` alone then for a path beside `file`.
        Some(file.parent()?.join(expanded))
    }
}

pub(crate) mod on_server;

#[cfg(test)]
mod tests;
