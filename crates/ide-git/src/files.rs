//! The few files this crate reads or writes itself rather than through git: the state of an operation in the git
//! folder, the record of a stash apply, and a file of the working tree a stash apply brought. On this Mac they are
//! files; for a remote workspace each is a short script on the server (E212), as the copy has no `.git` and the
//! truth is there.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::Arc;

use ide_core::small_file::{self, Links};

use crate::there::{Job, Server, there_or_as_is};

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
    /// Whether `path` is a folder, following links.
    pub(crate) fn is_dir(&self, path: &Path) -> bool {
        match self {
            Files::Here => path.is_dir(),
            Files::There(server) => script(server, r#"test -d "$1""#, path, None).is_ok_and(|ran| ran.0 == 0),
        }
    }

    /// Whether anything is at `path`, following links.
    pub(crate) fn exists(&self, path: &Path) -> bool {
        match self {
            Files::Here => path.exists(),
            Files::There(server) => script(server, r#"test -e "$1""#, path, None).is_ok_and(|ran| ran.0 == 0),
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

    /// Writes `bytes` as the file `path`.
    pub(crate) fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        match self {
            Files::Here => std::fs::write(path, bytes),
            Files::There(server) => checked(script(server, r#"cat >"$1""#, path, Some(bytes))?.0),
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
) -> io::Result<crate::there::Ran> {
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
