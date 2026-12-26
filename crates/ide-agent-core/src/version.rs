//! Which release of an agent is installed: `<program> --version`, read through the supervisor, and the `x.y.z` it
//! names. A path compares it with the oldest release it was tested against, gates what came later through a table of
//! [`Since`] entries and reports a release newer than the newest it was checked against (E239).

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use ide_process::{Kind, Supervisor};

use crate::session_error::{Cause, StartError};

/// How long `--version`, or another command run as briefly, may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The most of `--version`'s output kept; the rest is read and dropped.
const OUTPUT_LIMIT: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// The first `x.y.z` in `output`, such as the `codex-cli 0.167.0` or `opencode v2.2.6` that `--version` prints; a
    /// leading `v` and a pre-release suffix are dropped.
    pub fn parse(output: &str) -> Option<Version> {
        output.split_whitespace().find_map(|word| {
            let core = word.trim_start_matches('v').split(['-', '+']).next()?;
            let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
            let (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return None;
            };
            Some(Version { major, minor, patch })
        })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A feature of a path that needs a later release than the oldest the path speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Since<F> {
    pub feature: F,
    /// The first release that has it.
    pub release: Version,
}

/// Whether `found` offers `feature` by `table`; a feature the table does not name came with the oldest release.
pub fn offers<F: PartialEq>(table: &[Since<F>], feature: &F, found: Version) -> bool {
    table
        .iter()
        .filter(|since| since.feature == *feature)
        .all(|since| found >= since.release)
}

/// Whether `found` came out after `newest`, the newest release whose changes were read for a path.
pub fn unchecked(found: Version, newest: Version) -> bool {
    found > newest
}

/// Reports `found` of `agent` to the diagnostics when it is newer than `newest`; the session runs on either way.
pub fn note_unchecked(agent: &str, found: Version, newest: Version) {
    if unchecked(found, newest) {
        ide_core::diag::report(
            &format!("{agent} release"),
            format!("{found} is newer than {newest}, the newest release checked"),
        );
    }
}

/// The first `limit` bytes of `stream` as text, with replacement characters for what is not UTF-8; the rest is read to
/// its end, so the writer never blocks on a full pipe.
fn read_capped(stream: &mut impl Read, limit: u64) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    stream.by_ref().take(limit).read_to_end(&mut bytes)?;
    std::io::copy(stream, &mut std::io::sink())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The release `program --version` names, run with the environment `env` through `supervisor` as `label` and ended
/// after the probe's time limit; `None` when it names none. This waits for the process, so it runs off the main
/// thread.
pub fn probe(
    supervisor: &Supervisor,
    program: &Path,
    env: &[(String, String)],
    label: &str,
) -> Result<Option<Version>, StartError> {
    let output = run_capped(supervisor, program, env, &["--version"], label, OUTPUT_LIMIT)?;
    Ok(Version::parse(&output))
}

/// The first `limit` bytes of the standard output of `program args`, run with the environment `env` through
/// `supervisor` as `label` and ended after the probe's time limit. This waits for the process, so it runs off the
/// main thread.
pub fn run_capped(
    supervisor: &Supervisor,
    program: &Path,
    env: &[(String, String)],
    args: &[&str],
    label: &str,
    limit: u64,
) -> Result<String, StartError> {
    if !program.is_file() {
        return Err(StartError::NotFound(program.to_path_buf()));
    }
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let spawned = supervisor
        .spawn(command, Kind::Agent, label)
        .map_err(|e| StartError::Start(Cause::new(e)))?;
    let Some(mut stdout) = spawned.stdout else {
        supervisor.stop(spawned.id, Duration::ZERO);
        return Err(StartError::Start(Cause::said("the pipes are missing")));
    };
    let output = std::thread::scope(|scope| {
        let reader = scope.spawn(move || read_capped(&mut stdout, limit));
        if supervisor.wait(spawned.id, PROBE_TIMEOUT).is_none() {
            ide_core::diag::report(label, format_args!("not done within {} s", PROBE_TIMEOUT.as_secs()));
            supervisor.stop(spawned.id, Duration::ZERO);
        }
        let read = reader.join();
        read.unwrap_or_else(|panic| Err(std::io::Error::other(ide_core::panic::message(&*panic).to_string())))
    });
    output.map_err(|error| StartError::Start(Cause::new(error)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_keeps_only_the_start_of_its_output() {
        let mut long = std::io::Cursor::new(format!("opencode v2.2.6\n{}", "x".repeat(100)).into_bytes());
        assert_eq!(read_capped(&mut long, 16).unwrap(), "opencode v2.2.6\n");
        assert_eq!(long.position(), 116, "the rest is drained");
        let mut mixed = std::io::Cursor::new(b"\xffcodex 1.2.3".to_vec());
        assert_eq!(read_capped(&mut mixed, 16).unwrap(), "\u{fffd}codex 1.2.3");
    }

    #[test]
    fn the_first_release_number_in_the_output_reads() {
        let version = |major, minor, patch| Version { major, minor, patch };
        assert_eq!(Version::parse("codex-cli 0.167.0\n"), Some(version(0, 167, 0)));
        assert_eq!(Version::parse("opencode v2.2.6\n"), Some(version(2, 2, 6)));
        assert_eq!(
            Version::parse("codex-cli 0.170.1-alpha.3").map(|v| v.to_string()),
            Some("0.170.1".into())
        );
        assert_eq!(
            Version::parse("opencode v2.3.0-beta.1").map(|v| v.to_string()),
            Some("2.3.0".into())
        );
        assert_eq!(Version::parse("codex-cli"), None);
        assert_eq!(Version::parse("codex 1.2"), None);
        assert!(version(0, 167, 0) < version(1, 0, 0));
    }

    #[test]
    fn a_feature_needs_the_release_it_came_with() {
        let version = |minor| Version {
            major: 0,
            minor,
            patch: 0,
        };
        let table = [Since {
            feature: "reviewer",
            release: version(170),
        }];
        assert!(!offers(&table, &"reviewer", version(169)));
        assert!(offers(&table, &"reviewer", version(170)));
        assert!(
            offers(&table, &"other", version(1)),
            "unnamed features came with the oldest release"
        );
        assert!(unchecked(version(176), version(175)));
        assert!(!unchecked(version(175), version(175)));
    }

    #[test]
    fn a_program_that_is_not_there_is_not_probed() {
        let probed = probe(
            Supervisor::global(),
            Path::new("/nonexistent/agent"),
            &[],
            "agent --version",
        );
        assert!(matches!(probed, Err(StartError::NotFound(_))));
    }
}
