//! Which release of an agent is installed: `<program> --version`, read through the supervisor, and the `x.y.z` it
//! names. A path compares it with the oldest release it was tested against.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use ide_process::{Kind, Supervisor};

use crate::core::StartError;

/// How long `--version` may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The most of `--version`'s output kept; the rest is read and dropped.
const OUTPUT_LIMIT: u64 = 64 * 1024;

/// A release of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    /// The major number.
    pub major: u32,
    /// The minor number.
    pub minor: u32,
    /// The patch number.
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

/// The first `limit` bytes of `stream` as text, empty when they are not UTF-8; the rest is read to its end, so the
/// writer never blocks on a full pipe.
fn read_capped(stream: &mut impl Read, limit: u64) -> String {
    let mut bytes = Vec::new();
    let _ = stream.by_ref().take(limit).read_to_end(&mut bytes);
    let _ = std::io::copy(stream, &mut std::io::sink());
    String::from_utf8(bytes).unwrap_or_default()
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
    if !program.is_file() {
        return Err(StartError::NotFound(program.to_path_buf()));
    }
    let mut command = Command::new(program);
    command
        .arg("--version")
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let spawned = supervisor
        .spawn(command, Kind::Agent, label)
        .map_err(|e| StartError::Start(e.to_string()))?;
    let Some(mut stdout) = spawned.stdout else {
        supervisor.stop(spawned.id, Duration::ZERO);
        return Err(StartError::Start("the pipes are missing".into()));
    };
    let output = std::thread::scope(|scope| {
        let reader = scope.spawn(move || read_capped(&mut stdout, OUTPUT_LIMIT));
        if supervisor.wait(spawned.id, PROBE_TIMEOUT).is_none() {
            supervisor.stop(spawned.id, Duration::ZERO);
        }
        reader.join().unwrap_or_default()
    });
    Ok(Version::parse(&output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_keeps_only_the_start_of_its_output() {
        let mut long = std::io::Cursor::new(format!("opencode v2.2.6\n{}", "x".repeat(100)).into_bytes());
        assert_eq!(read_capped(&mut long, 16), "opencode v2.2.6\n");
        assert_eq!(long.position(), 116, "the rest is drained");
        assert_eq!(read_capped(&mut std::io::Cursor::new(vec![0xff, b'1']), 16), "");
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
