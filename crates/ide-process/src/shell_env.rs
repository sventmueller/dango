//! The login shell's environment read through the supervisor, so the shell is listed and ended like every other
//! child (E10); what the shell runs and how its output is read are `ide_core::shell_env`'s.

use std::path::Path;
use std::time::{Duration, Instant};

pub use ide_core::shell_env::{CaptureError, user_shell};
use ide_core::shell_env::{MOST_PRINTED, command, completed, parse};

use crate::pipes::Pipes;
use crate::supervisor::{Kind, Supervisor};

/// The environment `shell` has as an interactive login shell in `dir`.
pub fn capture(
    supervisor: &Supervisor,
    shell: &Path,
    dir: &Path,
    timeout: Duration,
) -> Result<Vec<(String, String)>, CaptureError> {
    let spawned = supervisor
        .spawn(command(shell, dir), Kind::Tool, "login shell")
        .map_err(CaptureError::Start)?;
    let stop = || supervisor.stop(spawned.id, Duration::from_millis(500));
    let Some(stdout) = spawned.stdout else {
        stop();
        return Err(CaptureError::NoEnvironment);
    };
    let mut pipes = Pipes::new(None, None, Some(stdout), None).map_err(|error| {
        stop();
        CaptureError::Start(error)
    })?;
    let deadline = Instant::now() + timeout;
    let mut output = Vec::new();
    while pipes.open() {
        let Some(left) = deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
        else {
            stop();
            return Err(CaptureError::Timeout);
        };
        let before = output.len();
        if pipes
            .step(Some(left), &mut |_, bytes| output.extend_from_slice(bytes))
            .is_err()
        {
            break;
        }
        let arrived = output.len() - before;
        if arrived > 0 && completed(&output, arrived) {
            break;
        }
        if output.len() > MOST_PRINTED {
            stop();
            return Err(CaptureError::NoEnvironment);
        }
    }
    parse(&output).ok_or(CaptureError::NoEnvironment)
}

#[cfg(test)]
mod tests {
    use ide_core::shell_env::MARK;

    use super::*;

    #[test]
    fn the_login_shell_gives_a_path() {
        let supervisor = Supervisor::new();
        let env = capture(
            &supervisor,
            Path::new("/bin/sh"),
            &std::env::temp_dir(),
            Duration::from_secs(10),
        )
        .unwrap();
        assert!(env.iter().any(|(name, value)| name == "PATH" && !value.is_empty()));
        assert!(supervisor.running().is_empty() || supervisor.running().len() == 1);
    }

    #[test]
    fn a_shell_that_hangs_is_given_up_on() {
        let supervisor = Supervisor::new();
        let script_dir = ide_core::testing::scratch("hang");
        let shell = script_dir.join("hang.sh");
        std::fs::write(&shell, "#!/bin/sh\nsleep 30\n").unwrap();
        std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let result = capture(&supervisor, &shell, &script_dir, Duration::from_millis(300));
        assert!(matches!(result, Err(CaptureError::Timeout)));
    }

    #[test]
    fn a_shell_that_prints_without_end_is_given_up_on_before_its_time() {
        let supervisor = Supervisor::new();
        let script_dir = ide_core::testing::scratch("flood");
        let shell = script_dir.join("flood.sh");
        let script = format!("#!/bin/sh\nhead -c {} /dev/zero\nsleep 30\n", MOST_PRINTED + 1024);
        std::fs::write(&shell, script).unwrap();
        std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let started = Instant::now();
        let result = capture(&supervisor, &shell, &script_dir, Duration::from_secs(60));
        assert!(matches!(result, Err(CaptureError::NoEnvironment)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn a_background_process_of_a_startup_file_does_not_cost_the_environment() {
        let supervisor = Supervisor::new();
        let script_dir = ide_core::testing::scratch("background");
        let shell = script_dir.join("background.sh");
        let script = format!("#!/bin/sh\nsleep 30 &\nprintf '%s' '{MARK}'\nprintf 'A=1\\000'\nprintf '%s' '{MARK}'\n");
        std::fs::write(&shell, script).unwrap();
        std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let env = capture(&supervisor, &shell, &script_dir, Duration::from_secs(10)).unwrap();
        assert_eq!(env, [("A".to_string(), "1".to_string())]);
    }

    #[test]
    fn an_environment_printed_in_pieces_is_read_whole() {
        let supervisor = Supervisor::new();
        let script_dir = ide_core::testing::scratch("pieces");
        let shell = script_dir.join("slow.sh");
        let script = format!(
            "#!/bin/sh\nprintf '%s' '{MARK}'\nsleep 0.2\nprintf 'A=1\\000'\nsleep 0.2\nprintf 'B=2\\000{MARK}'\n"
        );
        std::fs::write(&shell, script).unwrap();
        std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let env = capture(&supervisor, &shell, &script_dir, Duration::from_secs(10)).unwrap();
        assert_eq!(
            env,
            [("A".to_string(), "1".to_string()), ("B".to_string(), "2".to_string())]
        );
    }
}
