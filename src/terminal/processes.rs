//! The programs the terminal's suggestions ask, such as `docker ps`, in the app's supervisor (E10, E23): from the login
//! shell's `PATH` with its environment and within their deadline. The shells themselves go to the supervisor as the
//! `ide_core::Spawner` it is.

use std::ffi::OsString;
use std::path::Path;
use std::time::Instant;

use ide_process::Supervisor;
use ide_process::tool::Helper;

/// The programs of the suggestions, run as the app runs its helpers.
pub(crate) struct Programs;

impl term_suggest::Programs for Programs {
    fn path(&self) -> Option<OsString> {
        path_in(crate::environment::get()?)
    }

    fn output(&self, program: &Path, args: &[&str], folder: &Path, deadline: Instant) -> Option<String> {
        output_in(crate::environment::get()?, program, args, folder, deadline)
    }
}

/// The `PATH` of the environment `env`.
fn path_in(env: &[(String, String)]) -> Option<OsString> {
    ide_process::tool::var(env, "PATH").map(OsString::from)
}

/// What `program args` prints in `folder` with the environment `env`, if it succeeds by `deadline`.
fn output_in(
    env: &[(String, String)],
    program: &Path,
    args: &[&str],
    folder: &Path,
    deadline: Instant,
) -> Option<String> {
    let helper = Helper {
        supervisor: Supervisor::global(),
        env,
        timeout: deadline.saturating_duration_since(Instant::now()),
        cancel: None,
    };
    let output = helper.run(program, args, folder, &mut |_| {}).ok()?;
    output.succeeded().then_some(output.stdout)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn env() -> Vec<(String, String)> {
        vec![
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("TAPA_WORD".into(), "suggested".into()),
        ]
    }

    #[test]
    fn the_programs_are_looked_up_on_the_path_of_the_login_shell() {
        assert_eq!(path_in(&env()), Some(OsString::from("/usr/bin:/bin")));
        assert_eq!(path_in(&[]), None);
    }

    #[test]
    fn a_program_answers_with_what_it_prints_in_the_folder_with_the_environment_given() {
        let folder = std::env::temp_dir().canonicalize().unwrap();
        let later = || Instant::now() + Duration::from_secs(10);
        let printed = output_in(
            &env(),
            Path::new("/bin/sh"),
            &["-c", "echo $TAPA_WORD; pwd -P"],
            &folder,
            later(),
        );
        assert_eq!(printed, Some(format!("suggested\n{}\n", folder.display())));
        assert_eq!(
            output_in(&env(), Path::new("/usr/bin/false"), &[], &folder, later()),
            None
        );
    }

    #[test]
    fn a_program_past_its_deadline_answers_nothing() {
        let folder = std::env::temp_dir();
        let soon = Instant::now() + Duration::from_millis(100);
        assert_eq!(output_in(&env(), Path::new("/bin/sleep"), &["5"], &folder, soon), None);
    }
}
