//! The files around checkpoints that git does not write itself: the scratch index of a snapshot, the sizes of
//! untracked files, files a restore removes and a folder's own store. On this Mac they are files; for a remote
//! workspace (phase 16 stage 7a) each is a short script on the server, where the working tree and its git folder are.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::{Error, Result};
use crate::files::{sh, there};
use crate::on_server::Server;
use crate::path::{bytes, from_bytes};

/// The exit code of the store script when the store belongs to another folder.
const OTHER_FOLDER: i32 = 46;

/// Where a checkpoint's working tree is.
#[derive(Clone)]
pub(super) enum Disk {
    Here,
    There(Arc<dyn Server>),
}

impl std::fmt::Debug for Disk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Disk::Here => "Here",
            Disk::There(_) => "There",
        })
    }
}

/// What is at a path of the working tree, without following a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Link,
    File(u64),
    Other,
}

/// An index file of one snapshot's own: in a private folder on this Mac, or beside the git folder's index there,
/// removed with its lock file when dropped.
pub(super) enum TemporaryIndex {
    Here {
        path: PathBuf,
        _dir: ide_process::private_dir::PrivateDir,
    },
    There {
        path: PathBuf,
        server: Arc<dyn Server>,
    },
}

impl TemporaryIndex {
    pub(super) fn path(&self) -> &Path {
        match self {
            TemporaryIndex::Here { path, .. } | TemporaryIndex::There { path, .. } => path,
        }
    }
}

impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        if let TemporaryIndex::There { path, server } = self {
            let _ = sh(
                server.as_ref(),
                Path::new("/"),
                r#"rm -f "$1" "$1.lock""#,
                vec![there(server.as_ref(), path)],
                None,
            );
        }
    }
}

impl Disk {
    /// A new scratch index beside `index`, holding what `index` holds when `from_index` and it exists.
    pub(super) fn temporary_index(&self, index: &Path, from_index: bool) -> Result<TemporaryIndex> {
        match self {
            Disk::Here => {
                let dir = ide_process::private_dir::PrivateDir::new("ide-git-index")?;
                let path = dir.path().join("index");
                if from_index && index.exists() {
                    std::fs::copy(index, &path)?;
                }
                Ok(TemporaryIndex::Here { path, _dir: dir })
            }
            Disk::There(server) => {
                let dir = index.parent().unwrap_or(index);
                // git refuses an empty file as an index, so the new name stays free unless the index is copied there.
                let body = r#"umask 077;t=$(mktemp "$1/ide-checkpoint-index.XXXXXX")||exit 1
if [ "$3" = copy ]&&[ -f "$2" ];then cp "$2" "$t"||{ rm -f "$t";exit 1;};else rm -f "$t";fi;printf %s "$t""#;
                let args = vec![
                    there(server.as_ref(), dir),
                    there(server.as_ref(), index),
                    OsString::from(if from_index { "copy" } else { "empty" }),
                ];
                let ran = sh(server.as_ref(), Path::new("/"), body, args, None)?;
                if ran.code != 0 || ran.stdout.is_empty() {
                    return Err(failed("making a scratch index", &ran));
                }
                Ok(TemporaryIndex::There {
                    path: from_bytes(&ran.stdout),
                    server: server.clone(),
                })
            }
        }
    }

    /// Makes `temporary` the index at `index`, replacing it in one step.
    pub(super) fn replace_index(&self, temporary: &TemporaryIndex, index: &Path) -> Result<()> {
        match self {
            Disk::Here => {
                let replacement = index.with_extension("next");
                std::fs::copy(temporary.path(), &replacement)?;
                std::fs::rename(&replacement, index)?;
            }
            Disk::There(server) => {
                let body = r#"cp "$1" "$2.next"&&mv -f "$2.next" "$2""#;
                let args = vec![there(server.as_ref(), temporary.path()), there(server.as_ref(), index)];
                let ran = sh(server.as_ref(), Path::new("/"), body, args, None)?;
                if ran.code != 0 {
                    return Err(failed("replacing the store's index", &ran));
                }
            }
        }
        Ok(())
    }

    /// What is at each of `paths` below `root`, in their order; `None` where nothing is.
    pub(super) fn entries(&self, root: &Path, paths: &[PathBuf]) -> Result<Vec<Option<Entry>>> {
        match self {
            Disk::Here => paths
                .iter()
                .map(|path| match std::fs::symlink_metadata(root.join(path)) {
                    Ok(meta) if meta.file_type().is_symlink() => Ok(Some(Entry::Link)),
                    Ok(meta) if meta.is_file() => Ok(Some(Entry::File(meta.len()))),
                    Ok(_) => Ok(Some(Entry::Other)),
                    Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
                    Err(error) => Err(error.into()),
                })
                .collect(),
            Disk::There(server) => {
                if paths.is_empty() {
                    return Ok(Vec::new());
                }
                let body = r#"xargs -0 sh -c 'for f do f="./$f";if [ -h "$f" ];then echo l;elif [ -f "$f" ];then echo "f $(wc -c <"$f")";elif [ -e "$f" ];then echo o;else echo x;fi;done' sh"#;
                let ran = sh(server.as_ref(), root, body, Vec::new(), Some(&nul_list(paths)))?;
                let text = String::from_utf8_lossy(&ran.stdout);
                let entries: Vec<Option<Entry>> = text.lines().map(entry).collect();
                if ran.code != 0 || entries.len() != paths.len() {
                    return Err(failed("looking at untracked files", &ran));
                }
                Ok(entries)
            }
        }
    }

    /// Removes `paths` below `root`, and the folders each leaves empty up to `root`.
    pub(super) fn remove(&self, root: &Path, paths: &[PathBuf]) -> Result<()> {
        match self {
            Disk::Here => paths.iter().try_for_each(|path| remove_here(root, path)),
            Disk::There(server) => {
                if paths.is_empty() {
                    return Ok(());
                }
                let body = r#"xargs -0 sh -c 'for f do f="./$f";if [ -e "$f" ]||[ -h "$f" ];then rm -f "$f"||exit 1;fi
d=$(dirname "$f");while [ "$d" != . ]&&rmdir "$d" 2>/dev/null;do d=$(dirname "$d");done;done' sh"#;
                let ran = sh(server.as_ref(), root, body, Vec::new(), Some(&nul_list(paths)))?;
                if ran.code != 0 {
                    return Err(failed("removing files", &ran));
                }
                Ok(())
            }
        }
    }

    /// The copy follows what a restore changed there before the editors read it; nothing on this Mac.
    pub(super) fn follow(&self) {
        if let Disk::There(server) = self {
            server.follow();
        }
    }
}

/// The git folder there of the store that keeps the checkpoints of `folder` there, which is in no repository: below
/// the server's state folder, made the first time with `excludes` as what it leaves out.
pub(super) fn store_there(server: &dyn Server, folder: &Path, name: &str, excludes: &str) -> Result<PathBuf> {
    let body = r#"set -e
b="${XDG_STATE_HOME:-$HOME/.local/state}/ide-checkpoints";d="$b/$2"
if [ ! -f "$d/HEAD" ];then
mkdir -p "$b";p="$d.$$.partial";rm -rf "$p"
git init --bare --quiet "$p";git --git-dir="$p" symbolic-ref HEAD refs/heads/main
for c in core.bare=false core.autocrlf=false core.fsmonitor=false core.hooksPath=/dev/null;do
git --git-dir="$p" config "${c%%=*}" "${c#*=}";done
git --git-dir="$p" config ide.folder "$1";mkdir -p "$p/info";printf %s "$3" >"$p/info/exclude"
if [ -f "$d/HEAD" ];then rm -rf "$p";else mv "$p" "$d";fi
fi
[ "$(git --git-dir="$d" config --get ide.folder)" = "$1" ]||exit 46
printf %s "$d""#;
    let folder = server.there(folder).ok_or_else(|| Error::OutsideFolder {
        path: folder.to_path_buf(),
    })?;
    let args = vec![folder.into_os_string(), OsString::from(name), OsString::from(excludes)];
    let ran = sh(server, Path::new("/"), body, args, None)?;
    match ran.code {
        0 if !ran.stdout.is_empty() => Ok(from_bytes(&ran.stdout)),
        OTHER_FOLDER => Err(Error::Unexpected {
            what: format!("the store {name} there belongs to another folder"),
        }),
        _ => Err(failed("making the store there", &ran)),
    }
}

fn remove_here(root: &Path, path: &Path) -> Result<()> {
    let full = root.join(path);
    match std::fs::remove_file(&full) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    let mut dir = full.parent();
    while let Some(current) = dir {
        if current == root || !current.starts_with(root) || std::fs::remove_dir(current).is_err() {
            break;
        }
        dir = current.parent();
    }
    Ok(())
}

/// `paths` as NUL-terminated bytes, as `xargs -0` reads them.
fn nul_list(paths: &[PathBuf]) -> Vec<u8> {
    let mut list = Vec::new();
    for path in paths {
        list.extend_from_slice(bytes(path));
        list.push(0);
    }
    list
}

/// One line of the script in [`Disk::entries`].
fn entry(line: &str) -> Option<Entry> {
    match line.split_once(' ') {
        Some(("f", size)) => size.trim().parse().ok().map(Entry::File),
        _ => match line {
            "l" => Some(Entry::Link),
            "o" => Some(Entry::Other),
            _ => None,
        },
    }
}

fn failed(what: &str, ran: &crate::on_server::Ran) -> Error {
    Error::Unexpected {
        what: format!(
            "{what} there ended with {}: {}",
            ran.code,
            String::from_utf8_lossy(&ran.stderr).trim()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_the_entries_script_are_read_in_order() {
        assert_eq!(entry("f 12"), Some(Entry::File(12)));
        assert_eq!(entry("f       7"), Some(Entry::File(7)), "macOS pads wc's count");
        assert_eq!(entry("l"), Some(Entry::Link));
        assert_eq!(entry("o"), Some(Entry::Other));
        assert_eq!(entry("x"), None);
    }

    #[test]
    fn an_entry_that_cannot_be_looked_at_is_an_error_and_one_that_is_not_there_is_none() {
        use std::os::unix::fs::PermissionsExt;
        let root = ide_core::testing::scratch("disk-entries");
        let closed = root.join("closed");
        std::fs::create_dir(&closed).unwrap();
        std::fs::write(root.join("file"), "x").unwrap();
        let gone = [PathBuf::from("none"), PathBuf::from("file/below")];
        assert_eq!(Disk::Here.entries(&root, &gone).unwrap(), [None, None]);
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
        let looked = Disk::Here.entries(&root, &[PathBuf::from("closed/a")]);
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(looked.is_err(), "it would count as not there and be overwritten");
    }

    #[test]
    fn paths_go_to_xargs_each_with_a_nul() {
        assert_eq!(
            nul_list(&[PathBuf::from("a b"), PathBuf::from("c\nd")]),
            b"a b\0c\nd\0".to_vec()
        );
    }
}
