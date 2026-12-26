//! The few files this crate reads or writes itself rather than through git: the state of an operation in the git
//! folder, the record of a stash apply, and a file of the working tree a stash apply brought. On this Mac they are
//! files; for a remote workspace each is a short script on the server (E212), as the copy has no `.git` and the
//! truth is there.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::small_file::{self, Links};

use crate::on_server::{Job, Server, there_or_as_is};
use crate::path::{bytes, from_bytes, nul_fields};

/// The exit code of a script whose file is not there.
const MISSING: i32 = 44;
/// The exit code of a script whose file is a link it refuses or larger than it reads.
const REFUSED: i32 = 45;

/// Where the files are.
pub(crate) enum Files<'a> {
    Here,
    There(&'a Arc<dyn Server>),
}

impl Files<'_> {
    /// Whether `path` is a folder, following links; an error where that cannot be told.
    pub(crate) fn is_dir(&self, path: &Path) -> io::Result<bool> {
        match self {
            Files::Here => match std::fs::metadata(path) {
                Ok(meta) => Ok(meta.is_dir()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error),
            },
            Files::There(server) => answered(script(server, r#"test -d "$1""#, path, None)?.0),
        }
    }

    /// Whether anything is at `path`, following links; an error where that cannot be told.
    pub(crate) fn exists(&self, path: &Path) -> io::Result<bool> {
        match self {
            Files::Here => path.try_exists(),
            Files::There(server) => answered(script(server, r#"test -e "$1""#, path, None)?.0),
        }
    }

    /// The text of the regular file `path` of at most `max` bytes; a link is refused.
    pub(crate) fn read_small(&self, path: &Path, max: u64) -> io::Result<String> {
        match self {
            Files::Here => small_file::read_to_string(path, max, Links::Refuse),
            Files::There(server) => {
                let read = format!(
                    r#"[ -h "$1" ]&&exit {REFUSED};[ -f "$1" ]||exit {MISSING};[ "$(wc -c <"$1")" -gt {max} ]&&exit {REFUSED};cat "$1""#
                );
                let (code, out) = script(server, &read, path, None)?;
                checked(code)?;
                String::from_utf8(out).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            }
        }
    }

    /// Replaces the file `path` by `bytes`, whole or not at all.
    pub(crate) fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        match self {
            Files::Here => ide_core::atomic_write::write(path, bytes),
            Files::There(server) => {
                // A connection that breaks ends the input like its last byte, so only the length tells the whole.
                let write = format!(
                    r#"n="$1.$$.tmp";cat >"$n"&&[ "$(wc -c <"$n")" -eq {} ]&&mv -f -- "$n" "$1"||{{ rm -f -- "$n";exit 1; }}"#,
                    bytes.len()
                );
                checked(script(server, &write, path, Some(bytes))?.0)
            }
        }
    }

    /// Those of `paths` below `root` that no file can be made at without replacing something: a file, folder or link is
    /// there, or a file or link takes the place of one of its folders.
    pub(crate) fn taken(&self, root: &Path, paths: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        match self {
            Files::Here => {
                let mut taken = Vec::new();
                for path in paths {
                    if is_taken(root, path)? {
                        taken.push(path.clone());
                    }
                }
                Ok(taken)
            }
            Files::There(server) => {
                let mut list = Vec::new();
                for path in paths {
                    list.extend_from_slice(bytes(path));
                    list.push(0);
                }
                let body = r#"xargs -0 sh -c 'for f do d="./$f";if [ -e "$d" ]||[ -h "$d" ];then printf "%s\0" "$f";continue;fi
d=${d%/*};while [ "$d" != . ];do if [ -h "$d" ]||{ [ -e "$d" ]&&[ ! -d "$d" ];};then printf "%s\0" "$f";break;fi;d=${d%/*};done;done' sh"#;
                let ran = sh(server.as_ref(), root, body, Vec::new(), Some(&list))?;
                checked(ran.code)?;
                Ok(nul_fields(&ran.stdout).map(from_bytes).collect())
            }
        }
    }

    /// Removes the file `path`, a link as a link; `io::ErrorKind::NotFound` where nothing is there.
    pub(crate) fn remove_file(&self, path: &Path) -> io::Result<()> {
        match self {
            Files::Here => std::fs::remove_file(path),
            Files::There(server) => {
                let remove = format!(
                    r#"[ -e "$1" ]||[ -h "$1" ]||exit {MISSING};[ -d "$1" ]&&[ ! -h "$1" ]&&exit {REFUSED};rm -f -- "$1""#
                );
                checked(script(server, &remove, path, None)?.0)
            }
        }
    }
}

/// Whether something stands at `path` below `root` or in the place of one of its folders.
fn is_taken(root: &Path, path: &Path) -> io::Result<bool> {
    let mut at = root.to_path_buf();
    for part in path {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

/// What the exit `code` of a script that ends with `test` says.
fn answered(code: i32) -> io::Result<bool> {
    match code {
        1 => Ok(false),
        code => checked(code).map(|()| true),
    }
}

/// The error for a script's exit `code`, none for 0.
fn checked(code: i32) -> io::Result<()> {
    match code {
        0 => Ok(()),
        MISSING => Err(io::Error::from(io::ErrorKind::NotFound)),
        REFUSED => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a regular file of the expected size",
        )),
        code => Err(io::Error::other(format!("the script there ended with {code}"))),
    }
}

/// Runs `body` there in `/bin/sh` with `path` there as `$1`; its exit code and standard output.
fn script(server: &Arc<dyn Server>, body: &str, path: &Path, input: Option<&[u8]>) -> io::Result<(i32, Vec<u8>)> {
    let ran = sh(
        server.as_ref(),
        Path::new("/"),
        body,
        vec![there(server.as_ref(), path)],
        input,
    )?;
    Ok((ran.code, ran.stdout))
}

/// `path` as a script there takes it as an argument: one of the copy as the path there, any other as it is.
pub(crate) fn there(server: &dyn Server, path: &Path) -> OsString {
    there_or_as_is(server, path).into_os_string()
}

/// Runs `body` there in `/bin/sh` in the folder `dir` (of the copy or there) with `args` as `$1`, `$2` and so on; a
/// short job of at most 30 s.
pub(crate) fn sh(
    server: &dyn Server,
    dir: &Path,
    body: &str,
    args: Vec<OsString>,
    input: Option<&[u8]>,
) -> io::Result<crate::on_server::Ran> {
    let mut all = vec![OsString::from("-c"), OsString::from(body), OsString::from("sh")];
    all.extend(args);
    server.run(&Job {
        dir: &there_or_as_is(server, dir),
        program: "/bin/sh",
        args: &all,
        env: &[],
        input,
        limit: Some(std::time::Duration::from_secs(30)),
        cancel: None,
        long: false,
        trace: false,
        forward_agent: false,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use ide_core::testing::scratch;

    use super::*;
    use crate::on_server::Ran;

    /// A server that is this machine, whose input breaks off after `reaches` bytes, or that ssh does not reach.
    struct Near {
        reaches: usize,
        lost: bool,
        /// Where its jobs run; this process's folder for none.
        dir: Option<PathBuf>,
    }

    impl Server for Near {
        fn there(&self, _path: &Path) -> Option<PathBuf> {
            None
        }

        fn here(&self, _path: &Path) -> Option<PathBuf> {
            None
        }

        fn run(&self, job: &Job<'_>) -> io::Result<Ran> {
            if self.lost {
                return Ok(Ran {
                    code: 255,
                    ..Ran::default()
                });
            }
            let mut command = Command::new(job.program);
            if let Some(dir) = &self.dir {
                command.current_dir(dir);
            }
            let mut child = command
                .args(job.args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            if let (Some(mut stdin), Some(input)) = (child.stdin.take(), job.input) {
                stdin.write_all(&input[..input.len().min(self.reaches)])?;
            }
            let output = child.wait_with_output()?;
            Ok(Ran {
                code: output.status.code().unwrap_or(-1),
                stdout: output.stdout,
                ..Ran::default()
            })
        }

        fn changed(&self) {}
    }

    fn near(reaches: usize, lost: bool) -> Arc<dyn Server> {
        Arc::new(Near {
            reaches,
            lost,
            dir: None,
        })
    }

    #[test]
    fn a_write_there_that_breaks_off_leaves_the_file_as_it_was() {
        let dir = scratch("git-files-there");
        let file = dir.join("state.json");
        Files::There(&near(100, false)).write(&file, b"whole").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"whole");
        assert!(Files::There(&near(3, false)).write(&file, b"another").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"whole");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing stays beside it");
    }

    #[test]
    fn a_place_is_taken_by_whatever_stands_there_or_in_the_way_of_its_folders() {
        let dir = scratch("git-files-taken");
        std::fs::create_dir_all(dir.join("folder/inner")).unwrap();
        std::fs::write(dir.join("a file"), "").unwrap();
        std::os::unix::fs::symlink("gone", dir.join("dangling")).unwrap();
        std::os::unix::fs::symlink("folder", dir.join("link")).unwrap();
        let paths = [
            "a file",
            "a file/below",
            "dangling",
            "folder/inner",
            "link/new",
            "folder/new",
            "new/deep/file",
        ]
        .map(PathBuf::from);
        let server: Arc<dyn Server> = Arc::new(Near {
            reaches: usize::MAX,
            lost: false,
            dir: Some(dir.to_path_buf()),
        });
        for files in [Files::Here, Files::There(&server)] {
            assert_eq!(files.taken(&dir, &paths).unwrap(), paths[..5]);
        }
        assert!(Files::There(&near(0, true)).taken(&dir, &paths).is_err());
    }

    #[test]
    fn a_lost_connection_is_no_answer() {
        let dir = scratch("git-files-asked");
        let server = near(0, false);
        for files in [Files::Here, Files::There(&server)] {
            assert!(files.is_dir(&dir).unwrap() && files.exists(&dir).unwrap());
            assert!(!files.is_dir(&dir.join("none")).unwrap() && !files.exists(&dir.join("none")).unwrap());
        }
        let lost = near(0, true);
        assert!(Files::There(&lost).is_dir(&dir).is_err());
        assert!(Files::There(&lost).exists(&dir).is_err());
    }
}
