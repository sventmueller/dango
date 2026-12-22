//! `cargo xtask remote-testbed`: the folder on another machine that remote workspaces are measured and tested against
//! (E218). The machine and folder come from `IDE_REMOTE_TESTBED`; whatever the folder is, the scripts only touch one
//! directly in `/opt` that carries the testbed's own marker file.

use std::io::Write as _;
use std::process::{Command, Stdio};

use crate::{USAGE, flags};

const VARIABLE: &str = "IDE_REMOTE_TESTBED";
const GUARD: &str = include_str!("remote_testbed/guard.sh");
const UP: &str = include_str!("remote_testbed/up.sh");
const DOWN: &str = include_str!("remote_testbed/down.sh");

const GO_ARCHIVE: &str = "go1.27.4.linux-amd64.tar.gz";
const GO_SHA256: &str = "7226736c2339719cda28fbf3a54d71aa63bcefe376e98cef00034268dab24840";
const DELVE: &str = "v1.27.2";

/// Where the testbed is.
#[derive(Debug, PartialEq, Eq)]
struct Place {
    /// The destination for ssh.
    host: String,
    folder: String,
}

impl Place {
    /// `user@host:/opt/<name>`.
    fn parse(text: &str) -> Result<Place, String> {
        let wrong = || format!("{VARIABLE}={text:?} is not <host>:/opt/<name> with a name of a-z, 0-9 and -");
        let (host, folder) = text.split_once(':').ok_or_else(wrong)?;
        let name = folder.strip_prefix("/opt/").ok_or_else(wrong)?;
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if host.is_empty()
            || host.starts_with('-')
            || name.is_empty()
            || name.starts_with('-')
            || !name.chars().all(plain)
        {
            return Err(wrong());
        }
        Ok(Place {
            host: host.into(),
            folder: folder.into(),
        })
    }
}

/// The whole script of `task`, guarded.
fn script(task: &str) -> Option<String> {
    let body = match task {
        "up" => format!("go_archive={GO_ARCHIVE} go_sha256={GO_SHA256} delve={DELVE}\n{UP}"),
        "down" => DOWN.to_string(),
        _ => return None,
    };
    Some(format!("{GUARD}\n{body}"))
}

/// Makes (`up`) or removes (`down`) the testbed.
pub(crate) fn remote_testbed(args: &[String]) -> Result<(), String> {
    let (task, rest) = args.split_first().ok_or(USAGE)?;
    flags(rest, [])?;
    let script = script(task).ok_or(USAGE)?;
    let named =
        std::env::var(VARIABLE).map_err(|_| format!("{VARIABLE} names no testbed, such as me@host:/opt/name"))?;
    let place = Place::parse(&named)?;
    let mut child = Command::new("/usr/bin/ssh")
        .args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            "--",
            &place.host,
        ])
        .arg(format!("exec /bin/sh -s -- {}", place.folder))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ssh: {e}"))?;
    let sent = child.stdin.take().map(|mut stdin| stdin.write_all(script.as_bytes()));
    let status = child.wait().map_err(|e| format!("ssh: {e}"))?;
    match sent {
        Some(Err(e)) if status.success() => Err(format!("sending the script: {e}")),
        _ if status.success() => Ok(()),
        _ => Err(format!("remote-testbed {task} failed with {status}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_folder_directly_in_opt_is_a_testbed() {
        let place = Place::parse("me@box:/opt/bed-1").unwrap();
        assert_eq!((place.host.as_str(), place.folder.as_str()), ("me@box", "/opt/bed-1"));
        for wrong in [
            "box",
            ":/opt/bed",
            "box:/opt/",
            "box:/opt",
            "box:/",
            "box:/opt/a/b",
            "box:/opt/..",
            "box:/home/bed",
            "box:/opt/a b",
            "box:/opt/$(x)",
            "box:/opt/a;b",
            "-oProxyCommand=x:/opt/bed",
            "box:/opt/-rf",
        ] {
            assert!(Place::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn every_script_begins_with_the_guard() {
        for task in ["up", "down"] {
            assert!(script(task).unwrap().starts_with(GUARD));
        }
        assert_eq!(script("status"), None);
    }

    #[test]
    fn the_guard_refuses_every_folder_outside_opt() {
        for folder in ["/", "/opt", "/opt/", "/opt/a/b", "/opt/..", "/etc", "", "relative"] {
            let output = Command::new("/bin/sh")
                .args(["-c", &format!("{GUARD}\necho passed"), "sh", folder])
                .output()
                .unwrap();
            assert!(!output.status.success(), "{folder}");
            assert!(output.stdout.is_empty(), "{folder}");
        }
    }

    #[test]
    fn a_folder_without_the_marker_stays_as_it_is() {
        let dir = crate::shell::fake::scratch("testbed-marker");
        std::fs::write(dir.join("kept"), "x").unwrap();
        for body in [UP, DOWN] {
            let script = format!("set -eu\nroot=$1\nmarker=$root/.remote-testbed\nfail() {{ exit 7; }}\n{body}");
            let status = Command::new("/bin/sh")
                .args(["-c", &script, "sh"])
                .arg(&dir)
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(7));
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }
}
