//! The commands no approval lets through (E358): deleting the root, the home folder or the project recursively,
//! making a file system, writing onto a device with `dd` or a redirection and changing permissions or owners recursively from the root or the home
//! folder. Targets the shell decides only when the command runs, as through a variable or a command substitution,
//! count as dangerous. This is a layer on top of the sandbox and the approvals, no full reading of shell programs.

use std::path::{Path, PathBuf};

use ide_thread::shell::syntax::{Redirect, RedirectKind};
use ide_thread::shell::{Call, Reading, Step};
use serde::{Deserialize, Serialize};

/// Why a command is refused whatever the approvals say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Forbidden {
    /// It deletes this folder recursively, which is the root, the home folder or the project, or holds one of them.
    Delete(String),
    /// It makes a file system or erases a disk.
    Format,
    /// It writes onto this device.
    Device(String),
    /// It changes the permissions or owners of everything below this folder, the root or the home folder or one
    /// holding it.
    Permissions(String),
    /// This program would delete, write or change something the shell names only when the command runs.
    Unresolved(String),
}

impl Forbidden {
    /// What the model reads.
    pub(crate) fn for_model(&self) -> String {
        match self {
            Forbidden::Delete(path) => format!(
                "deleting {path} recursively is never allowed, as it is or holds the root, the home folder or the \
                 project folder"
            ),
            Forbidden::Format => "making a file system or erasing a disk is never allowed".into(),
            Forbidden::Device(device) => format!("writing onto the device {device} is never allowed"),
            Forbidden::Permissions(path) => format!(
                "changing permissions or owners recursively on {path} is never allowed, as it is or holds the root \
                 or the home folder"
            ),
            Forbidden::Unresolved(program) => format!(
                "{program} here acts on a path the shell decides only when the command runs, such as a variable or \
                 a command substitution; name the path literally"
            ),
        }
    }
}

/// The folders a command may never delete: the home folder and the project, each as named and resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Places {
    pub(crate) home: Vec<PathBuf>,
    pub(crate) project: Vec<PathBuf>,
    /// The folder commands start in.
    pub(crate) cwd: PathBuf,
}

impl Places {
    /// The places of a project at `project` for the user whose home folder is `home`.
    pub(crate) fn new(project: &Path, home: &Path) -> Places {
        let both = |path: &Path| {
            let mut paths = vec![lexical(path)];
            paths.extend(path.canonicalize().ok().filter(|real| *real != paths[0]));
            paths
        };
        Places {
            home: both(home),
            project: both(project),
            cwd: project.to_path_buf(),
        }
    }

    /// Whether `path` is the home folder or holds it.
    fn holds_home(&self, path: &Path) -> bool {
        self.home.iter().any(|home| home.starts_with(path))
    }

    /// Whether `path` is the home folder or the project, or holds one of them.
    fn holds_any(&self, path: &Path) -> bool {
        self.holds_home(path) || self.project.iter().any(|project| project.starts_with(path))
    }
}

/// Why `command`, started in the project, may never run; `None` when nothing in it is refused for good.
pub(crate) fn forbidden(command: &str, places: &Places) -> Option<Forbidden> {
    let mut dir = Some(places.cwd.clone());
    let mut outer = Vec::new();
    for step in Reading::of(command).steps() {
        if let Step::Call(Call { redirects, .. }) | Step::Redirect { redirects, .. } = step
            && let Some(found) = redirected(redirects, dir.as_deref(), places)
        {
            return Some(found);
        }
        let call = match step {
            Step::Enter => {
                outer.push(dir.clone());
                continue;
            }
            Step::Leave => {
                dir = outer.pop().flatten();
                continue;
            }
            Step::Call(call) => call.program(),
            Step::Redirect { .. } | Step::Function | Step::NotUnderstood => continue,
        };
        let Some((name, args)) = call.split_first() else {
            continue;
        };
        let name = name.rsplit('/').next().unwrap_or(name);
        if matches!(name, "cd" | "pushd") {
            dir = match args.first() {
                None => places.home.first().cloned(),
                Some(to) if to.starts_with('-') => None,
                Some(to) => target(to, dir.as_deref(), places).ok(),
            };
        } else if let Some(found) = check(name, args, dir.as_deref(), places) {
            return Some(found);
        }
    }
    None
}

/// The refusal of the first of `redirects` that writes onto a device. A target the shell decides only when it runs is
/// refused where it lies below `/dev`; anywhere else it is an ordinary file.
fn redirected(redirects: &[Redirect], dir: Option<&Path>, places: &Places) -> Option<Forbidden> {
    redirects.iter().find_map(|redirect| {
        let (word, names_file) = match &redirect.kind {
            RedirectKind::Output(word) | RedirectKind::Both(word) | RedirectKind::ReadWrite(word) => (word, true),
            RedirectKind::Duplicate(word) => (word, false),
            RedirectKind::Input(_) | RedirectKind::HereString(_) | RedirectKind::HereDocument(_) => return None,
        };
        let text = word.text();
        // `/dev/stdout` and its like are links to wherever the app's own streams lead.
        let path = if Path::new(&text).starts_with("/dev") {
            lexical(Path::new(&text))
        } else if names_file {
            target(&text, dir, places).ok()?
        } else {
            return None;
        };
        device(&path).then(|| Forbidden::Device(path.display().to_string()))
    })
}

fn check(name: &str, args: &[String], dir: Option<&Path>, places: &Places) -> Option<Forbidden> {
    if name.starts_with("mkfs") || name.starts_with("newfs") || name == "wipefs" {
        return Some(Forbidden::Format);
    }
    match name {
        "rm" if recursive(args, true) => targets(name, args, dir, places, 0, |path| {
            places
                .holds_any(path)
                .then(|| Forbidden::Delete(path.display().to_string()))
        }),
        "chmod" | "chown" | "chgrp" if recursive(args, false) => targets(name, args, dir, places, 1, |path| {
            places
                .holds_home(path)
                .then(|| Forbidden::Permissions(path.display().to_string()))
        }),
        "dd" => args.iter().find_map(|arg| {
            let to = arg.strip_prefix("of=")?;
            match target(to, dir, places) {
                Err(()) => Some(Forbidden::Unresolved(name.to_string())),
                Ok(path) => device(&path).then(|| Forbidden::Device(path.display().to_string())),
            }
        }),
        "diskutil" => args
            .iter()
            .find(|arg| !arg.starts_with('-'))
            .filter(|verb| {
                let verb = verb.to_ascii_lowercase();
                verb.starts_with("erase")
                    || verb.starts_with("partition")
                    || matches!(verb.as_str(), "zerodisk" | "randomdisk" | "secureerase" | "reformat")
            })
            .map(|_| Forbidden::Format),
        _ => None,
    }
}

/// Whether the options among `args` ask for recursion: `-r`, `-R` or `--recursive`, which GNU also takes shortened,
/// where `lower` allows `-r` too.
fn recursive(args: &[String], lower: bool) -> bool {
    args.iter().take_while(|arg| *arg != "--").any(|arg| {
        arg.len() >= 3 && "--recursive".starts_with(arg.as_str())
            || arg.starts_with('-')
                && !arg.starts_with("--")
                && arg[1..].chars().all(|c| c.is_ascii_alphabetic())
                && arg[1..].chars().any(|c| c == 'R' || lower && c == 'r')
    })
}

/// The first refusal `judge` finds among the paths `args` name, after `skip` leading operands such as a mode; a path
/// the shell decides only when it runs, or none at all, is refused as unresolved.
fn targets(
    name: &str,
    args: &[String],
    dir: Option<&Path>,
    places: &Places,
    skip: usize,
    judge: impl Fn(&Path) -> Option<Forbidden>,
) -> Option<Forbidden> {
    let mut options = true;
    let mut operands = Vec::new();
    for arg in args {
        if options && arg == "--" {
            options = false;
        } else if !(options && arg.starts_with('-') && arg.len() > 1 && is_option(arg)) {
            operands.push(arg);
        }
    }
    // `xargs` appends the operands only when it runs.
    if operands.len() <= skip {
        return Some(Forbidden::Unresolved(name.to_string()));
    }
    operands.into_iter().skip(skip).find_map(|operand| {
        // `rm -rf ~/*/` deletes what `rm -rf ~/*` does.
        let trimmed = operand.trim_end_matches('/');
        let operand = if trimmed.is_empty() && !operand.is_empty() {
            "/"
        } else {
            trimmed
        };
        let Some(at) = operand.find(['*', '?', '[']) else {
            return match target(operand, dir, places) {
                Err(()) => Some(Forbidden::Unresolved(name.to_string())),
                Ok(path) => judge(&path),
            };
        };
        let split = operand[..at].rfind('/').map_or(0, |s| s + 1);
        let (base, pattern) = operand.split_at(split);
        let folder = match target(if base.is_empty() { "." } else { base }, dir, places) {
            Err(()) => return Some(Forbidden::Unresolved(name.to_string())),
            Ok(folder) => folder,
        };
        // A pattern in the last part names everything in the folder before it.
        if !pattern.contains('/') {
            return judge(&folder);
        }
        let parts: Vec<&str> = pattern
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();
        if parts.contains(&"..") {
            return Some(Forbidden::Unresolved(name.to_string()));
        }
        matched(&folder, &parts, places)
            .into_iter()
            .find_map(|path| judge(&path))
    })
}

/// The folders below `folder` that the pattern `parts`, one per path part, can name and that are or hold the home
/// folder or the project.
fn matched(folder: &Path, parts: &[&str], places: &Places) -> Vec<PathBuf> {
    places
        .home
        .iter()
        .chain(&places.project)
        .filter_map(|place| {
            let names: Vec<String> = place
                .strip_prefix(folder)
                .ok()?
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            let fits = names.len() >= parts.len() && parts.iter().zip(&names).all(|(part, name)| fits(part, name));
            fits.then(|| folder.join(names[..parts.len()].join("/")))
        })
        .collect()
}

/// Whether the shell pattern `pattern` with `*`, `?` and `[…]` matches the file name `name`, a leading dot alike.
fn fits(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    fits_from(&pattern, &name)
}

fn fits_from(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|skip| fits_from(rest, &name[skip..])),
        Some(('?', rest)) => name.split_first().is_some_and(|(_, more)| fits_from(rest, more)),
        Some((c, rest)) => match (*c, class(rest)) {
            ('[', Some((inside, after))) => name
                .split_first()
                .is_some_and(|(n, more)| in_class(inside, *n) && fits_from(after, more)),
            _ => name
                .split_first()
                .is_some_and(|(n, more)| n == c && fits_from(rest, more)),
        },
    }
}

/// The inside of a bracket expression that starts `pattern` after its `[`, and the pattern after its `]`.
fn class(pattern: &[char]) -> Option<(&[char], &[char])> {
    let negated = usize::from(matches!(pattern.first(), Some('!' | '^')));
    let end = negated + 1 + pattern.get(negated + 1..)?.iter().position(|c| *c == ']')?;
    Some((&pattern[..end], &pattern[end + 1..]))
}

/// Whether the bracket expression `inside`, such as `a-z` or `!.`, matches `c`.
fn in_class(inside: &[char], c: char) -> bool {
    let (negated, set) = match inside.split_first() {
        Some(('!' | '^', set)) => (true, set),
        _ => (false, inside),
    };
    let mut found = false;
    let mut at = 0;
    while at < set.len() {
        if at + 2 < set.len() && set[at + 1] == '-' {
            found |= (set[at]..=set[at + 2]).contains(&c);
            at += 3;
        } else {
            found |= set[at] == c;
            at += 1;
        }
    }
    found != negated
}

/// Whether `arg` reads as options rather than a mode such as `-w`, which `chmod` takes as an operand.
fn is_option(arg: &str) -> bool {
    arg.starts_with("--") || arg[1..].chars().all(|c| "rRfivdIPHLhc".contains(c))
}

/// Where the shell word `word` leads from folder `dir`, with `.` and `..` resolved and links resolved as far as the
/// path exists; `Err` when the shell decides it only when the command runs.
fn target(word: &str, dir: Option<&Path>, places: &Places) -> Result<PathBuf, ()> {
    let home = places.home.first().ok_or(())?;
    let word = ["$HOME", "${HOME}"]
        .iter()
        .find_map(|name| {
            word.strip_prefix(name)
                .filter(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .map_or_else(|| word.to_string(), |rest| format!("~{rest}"));
    if word.is_empty() || word.contains(['$', '`', '{', '}']) {
        return Err(());
    }
    let joined = match word.strip_prefix('~') {
        Some("") => home.clone(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        Some(_) => return Err(()),
        None if word.starts_with('/') => PathBuf::from(&word),
        None => dir.ok_or(())?.join(&word),
    };
    Ok(crate::real_path::real(&joined))
}

/// Whether `path` is a device a write onto destroys data, not one of the streams, the files in memory or the names of
/// network connections below `/dev`.
fn device(path: &Path) -> bool {
    let Ok(rest) = path.strip_prefix("/dev") else {
        return false;
    };
    let name = rest.to_string_lossy();
    !name.is_empty()
        && !matches!(
            name.as_ref(),
            "null" | "zero" | "full" | "stdin" | "stdout" | "stderr" | "random" | "urandom"
        )
        && !["fd/", "tty", "pts/", "shm/", "tcp/", "udp/"]
            .iter()
            .any(|harmless| name.starts_with(harmless))
}

/// `path` with `.` and `..` resolved by name.
fn lexical(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                plain.pop();
            }
            std::path::Component::CurDir => {}
            other => plain.push(other),
        }
    }
    plain
}

#[cfg(test)]
mod tests;
