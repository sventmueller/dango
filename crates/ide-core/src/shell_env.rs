//! The environment of the user's login shell. An app started from the Finder inherits launchd's, whose PATH lacks
//! Homebrew, rustup, go and npm's folders, so shells started without it would not find them.

use std::ffi::{CStr, CString, OsString};
use std::io::Read;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Marks the start and end of the environment in the shell's output, which may also hold what its startup files print.
pub const MARK: &str = "__IDE_ENV_7f3a__";

/// The most the shell may print, startup files included, before it is given up on; the system caps a process's
/// arguments and environment together far below this.
pub const MOST_PRINTED: usize = 64 * 1024 * 1024;

/// Variables that describe the capturing shell itself, not the user's environment.
const SESSION_ONLY: [&str; 4] = ["SHLVL", "PWD", "OLDPWD", "_"];

/// Why the environment could not be read.
#[derive(Debug)]
pub enum CaptureError {
    Start(std::io::Error),
    /// The shell did not finish in time, for example because a startup file waits for input.
    Timeout,
    NoEnvironment,
}

/// The user's login shell from the user database, else `/bin/zsh`.
pub fn user_shell() -> PathBuf {
    login_shell()
        .filter(|s| !s.is_empty())
        .map_or_else(|| PathBuf::from("/bin/zsh"), PathBuf::from)
}

/// The shell the user database names for the user.
fn login_shell() -> Option<String> {
    let field = own_entry(|entry| entry.pw_shell)?;
    Some(String::from_utf8_lossy(&field).into_owned())
}

/// The home folder the user database names for the user, whatever `HOME` says.
pub fn account_home() -> Option<PathBuf> {
    own_entry(|entry| entry.pw_dir).map(|field| PathBuf::from(OsString::from_vec(field)))
}

/// The string `field` names in the user's own entry of the user database.
fn own_entry(field: impl Fn(&libc::passwd) -> *mut libc::c_char) -> Option<Vec<u8>> {
    let uid = crate::system::user_id();
    user_entry(
        // SAFETY: `user_entry` hands over live pointers and the length of the buffer; getpwuid_r writes the entry's
        // strings into that buffer and nowhere else.
        |entry, buffer, space, found| unsafe { libc::getpwuid_r(uid, entry, buffer, space, found) },
        field,
    )
}

/// The home folder the user database names for the user `name`, as `~name` stands for it.
pub fn home_of(name: &[u8]) -> Option<PathBuf> {
    let name = CString::new(name).ok()?;
    let field = user_entry(
        // SAFETY: As in `own_entry`; `name` is a string ending in a zero byte that outlives the call.
        |entry, buffer, space, found| unsafe { libc::getpwnam_r(name.as_ptr(), entry, buffer, space, found) },
        |entry| entry.pw_dir,
    )?;
    Some(PathBuf::from(OsString::from_vec(field)))
}

/// The string `field` names in the entry of the user database that `read`, one of the functions any thread may call,
/// finds.
fn user_entry(
    read: impl Fn(*mut libc::passwd, *mut libc::c_char, usize, *mut *mut libc::passwd) -> libc::c_int,
    field: impl Fn(&libc::passwd) -> *mut libc::c_char,
) -> Option<Vec<u8>> {
    let mut space = 1024;
    loop {
        let mut buffer = vec![0 as libc::c_char; space];
        // SAFETY: passwd is plain data for which all zero bytes are a valid value.
        let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let status = read(&raw mut entry, buffer.as_mut_ptr(), space, &raw mut found);
        if status == libc::ERANGE && space < 1 << 20 {
            space *= 4;
            continue;
        }
        let text = field(&entry);
        if status != 0 || found.is_null() || text.is_null() {
            return None;
        }
        // SAFETY: On success the entry's strings end in a zero byte within `buffer`, which is still alive.
        return Some(unsafe { CStr::from_ptr(text) }.to_bytes().to_vec());
    }
}

/// The command that prints the environment `shell` has as an interactive login shell in `dir` between two marks,
/// for [`parse`]; [`capture`] runs it on its own, `ide_process::shell_env` through the supervisor.
pub fn command(shell: &Path, dir: &Path) -> Command {
    // dash hands the last word of the command before on as `$_`; without the `:` that is the mark.
    let script = format!(
        "cd {} 2>/dev/null; printf '%s' '{MARK}'; :; /usr/bin/env -0; printf '%s' '{MARK}'",
        quoted(dir)
    );
    let mut command = Command::new(shell);
    command
        .args(["-l", "-i", "-c", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

/// The environment `shell` has as an interactive login shell in `dir`.
pub fn capture(shell: &Path, dir: &Path, timeout: Duration) -> Result<Vec<(String, String)>, CaptureError> {
    let mut command = command(shell, dir);
    command.process_group(0);
    let mut child = command.spawn().map_err(CaptureError::Start)?;
    let group = i32::try_from(child.id()).unwrap_or(0);
    let stop = |child: &mut std::process::Child| {
        crate::system::signal_group(group, libc::SIGKILL);
        let _ = child.wait();
    };
    let Some(mut stdout) = child.stdout.take() else {
        stop(&mut child);
        return Err(CaptureError::NoEnvironment);
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::Builder::new()
        .name("login-shell-env".into())
        .spawn(move || {
            let mut output = Vec::new();
            let mut buffer = [0u8; 64 * 1024];
            loop {
                let arrived = match stdout.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                output.extend_from_slice(&buffer[..arrived]);
                if completed(&output, arrived) {
                    break;
                }
                if output.len() > MOST_PRINTED {
                    let _ = tx.send(None);
                    return;
                }
            }
            let _ = tx.send(Some(output));
        });
    if let Err(error) = reader {
        stop(&mut child);
        return Err(CaptureError::Start(error));
    }
    let deadline = Instant::now() + timeout;
    let received = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    match received {
        Ok(Some(output)) => {
            while matches!(child.try_wait(), Ok(None)) {
                if Instant::now() >= deadline {
                    stop(&mut child);
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            parse(&output).ok_or(CaptureError::NoEnvironment)
        }
        Ok(None) => {
            stop(&mut child);
            Err(CaptureError::NoEnvironment)
        }
        Err(_) => {
            stop(&mut child);
            Err(CaptureError::Timeout)
        }
    }
}

/// `path` as one word for a POSIX shell.
fn quoted(path: &Path) -> String {
    crate::shell_quote::quote(&path.to_string_lossy())
}

/// Whether the last `arrived` bytes of `output`, what [`command`] printed so far, brought the second mark. Waiting for
/// the output's end instead would wait for every process a startup file left in the background, which holds it open.
pub fn completed(output: &[u8], arrived: usize) -> bool {
    let mark = MARK.as_bytes();
    let marks = |part: &[u8]| part.windows(mark.len()).filter(|at| *at == mark).count();
    let new = output.len().saturating_sub(arrived + mark.len() - 1);
    marks(&output[new..]) > 0 && marks(output) > 1
}

/// The variables between the marks in what [`command`] printed, without those of the shell session itself.
pub fn parse(output: &[u8]) -> Option<Vec<(String, String)>> {
    let text = String::from_utf8_lossy(output);
    let start = text.find(MARK)? + MARK.len();
    let end = text.rfind(MARK)?;
    if end < start {
        return None;
    }
    let variables: Vec<(String, String)> = text[start..end]
        .split('\0')
        .filter_map(|entry| entry.split_once('='))
        .filter(|(name, _)| !name.is_empty() && !SESSION_ONLY.contains(name))
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    (!variables.is_empty()).then_some(variables)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_users_home_folder_comes_from_the_user_database() {
        let root = if cfg!(target_vendor = "apple") {
            "/var/root"
        } else {
            "/root"
        };
        assert_eq!(home_of(b"root").as_deref(), Some(Path::new(root)));
        assert_eq!(home_of(b"no-such-user-here"), None);
        assert_eq!(home_of(b"a\0b"), None);
    }

    #[test]
    fn the_environment_is_read_between_the_marks_and_survives_noise() {
        let output = format!("motd\n{MARK}PATH=/a:/b\0MULTI=x\ny\0SHLVL=2\0EMPTY=\0junk\0{MARK}bye");
        let parsed = parse(output.as_bytes()).unwrap();
        assert_eq!(
            parsed,
            vec![
                ("PATH".into(), "/a:/b".into()),
                ("MULTI".into(), "x\ny".into()),
                ("EMPTY".into(), String::new()),
            ]
        );
        assert!(parse(b"no marks here").is_none());
    }

    #[test]
    fn the_output_is_complete_with_the_piece_that_ends_the_second_mark() {
        let output = format!("motd{MARK}A=1\0{MARK}bye");
        let end = output.len() - "bye".len();
        assert!(!completed(&output.as_bytes()[..end - 1], end - 1));
        assert!(completed(&output.as_bytes()[..end], 1));
        assert!(completed(output.as_bytes(), 4));
        assert!(!completed(MARK.as_bytes(), MARK.len()));
    }

    #[test]
    fn a_path_is_quoted_for_the_shell() {
        assert_eq!(quoted(Path::new("/a b/it's")), r"'/a b/it'\''s'");
    }

    #[test]
    fn the_login_shell_gives_a_path() {
        let env = capture(Path::new("/bin/sh"), &std::env::temp_dir(), Duration::from_secs(10)).unwrap();
        assert!(env.iter().any(|(name, value)| name == "PATH" && !value.is_empty()));
    }

    #[test]
    fn a_shell_that_hangs_is_given_up_on() {
        let script_dir = crate::testing::scratch("hang");
        let shell = script_dir.join("hang.sh");
        std::fs::write(&shell, "#!/bin/sh\nsleep 30\n").unwrap();
        std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let result = capture(&shell, &script_dir, Duration::from_millis(300));
        assert!(matches!(result, Err(CaptureError::Timeout)));
    }

    #[test]
    fn a_shell_that_prints_without_end_is_given_up_on_before_its_time() {
        let script_dir = crate::testing::scratch("flood");
        let shell = script_dir.join("flood.sh");
        let script = format!("#!/bin/sh\nhead -c {} /dev/zero\nsleep 30\n", MOST_PRINTED + 1024);
        std::fs::write(&shell, script).unwrap();
        std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let started = Instant::now();
        let result = capture(&shell, &script_dir, Duration::from_secs(60));
        assert!(matches!(result, Err(CaptureError::NoEnvironment)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn an_environment_printed_in_pieces_is_read_whole() {
        let script_dir = crate::testing::scratch("pieces");
        let shell = script_dir.join("slow.sh");
        let script = format!(
            "#!/bin/sh\nprintf '%s' '{MARK}'\nsleep 0.2\nprintf 'A=1\\000'\nsleep 0.2\nprintf 'B=2\\000{MARK}'\n"
        );
        std::fs::write(&shell, script).unwrap();
        std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let env = capture(&shell, &script_dir, Duration::from_secs(10)).unwrap();
        assert_eq!(
            env,
            [("A".to_string(), "1".to_string()), ("B".to_string(), "2".to_string())]
        );
    }

    #[test]
    fn a_background_process_of_a_startup_file_does_not_cost_the_environment() {
        let script_dir = crate::testing::scratch("background");
        let shell = script_dir.join("background.sh");
        let script = format!("#!/bin/sh\nsleep 30 &\nprintf '%s' '{MARK}'\nprintf 'A=1\\000'\nprintf '%s' '{MARK}'\n");
        std::fs::write(&shell, script).unwrap();
        std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let env = capture(&shell, &script_dir, Duration::from_secs(10)).unwrap();
        assert_eq!(env, [("A".to_string(), "1".to_string())]);
    }

    #[test]
    fn the_users_shell_is_a_path() {
        assert!(user_shell().is_absolute());
    }

    #[test]
    fn threads_reading_the_users_shell_at_once_all_read_the_same() {
        let first = login_shell().expect("the user database knows the user running the tests");
        let threads: Vec<_> = (0..16)
            .map(|_| std::thread::spawn(|| (0..200).map(|_| login_shell()).collect::<Vec<_>>()))
            .collect();
        for thread in threads {
            for shell in thread.join().unwrap() {
                assert_eq!(shell.as_ref(), Some(&first));
            }
        }
    }
}
