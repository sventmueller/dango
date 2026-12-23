//! Entry points for the fuzz targets in `fuzz/`.

use crate::askpass::{self, Reply, Request};
use crate::connection::Probe;
use crate::found::later;
use crate::script::quote;
use crate::server::{Setup, running_of};
use crate::transcript::{is_session_id, script};

/// The programs the probe asks about in the target.
const PROGRAMS: [&str; 3] = ["git", "claude", "codex"];

/// Reads `bytes` as the probe's output; what it found must stand on a line of its own there.
pub fn probe(bytes: &[u8]) {
    let output = String::from_utf8_lossy(bytes);
    let probe = Probe::read(&output, &PROGRAMS);
    let lines: Vec<&str> = output.lines().collect();
    if let Some(home) = &probe.home {
        assert!(home.starts_with('/'), "{home}");
        assert!(lines.contains(&format!("HOME={home}").as_str()), "{home}");
    }
    for program in &probe.installed {
        assert!(PROGRAMS.contains(&program.as_str()), "{program}");
        assert!(lines.contains(&program.as_str()), "{program}");
    }
    let found = &probe.server;
    assert!(matches!(found.arch, None | Some("x86_64" | "aarch64")), "{found:?}");
    if found.wants_install() {
        assert!(found.arch.is_some() && found.server.is_none(), "{found:?}");
    }
    if let Some(server) = &found.server {
        assert_eq!(server.version, server.version.trim(), "{found:?}");
        assert!(!found.wants_update(&server.version), "{found:?}");
    }
    let versions: Vec<&str> = lines.iter().take(4).copied().collect();
    for a in &versions {
        assert!(!later(a, a), "{a}");
        for b in &versions {
            assert!(!(later(a, b) && later(b, a)), "{a} {b}");
        }
    }
}

/// Reads `bytes` as what the server's `status` and `setup` print; both are one-way, so only their own promises hold.
pub fn status(bytes: &[u8]) {
    let printed = String::from_utf8_lossy(bytes);
    if let Some(running) = running_of(&printed) {
        let idle = !running.unknown && running.running.is_empty();
        assert_eq!(running.idle(), idle, "{running:?}");
    }
    if let Ok(setup) = serde_json::from_str::<Setup>(printed.trim()) {
        assert!(!setup.ends_at_logout() || setup.systemd, "{setup:?}");
    }
}

/// Reads `bytes` as a line between the helper and the app: one read back after being written again is itself and
/// stays on one line, and what ssh asks does not depend on the case of its ASCII letters.
pub fn askpass(bytes: &[u8]) {
    let line = String::from_utf8_lossy(bytes);
    if let Ok(request) = serde_json::from_str::<Request>(&line) {
        let written = serde_json::to_vec(&request).unwrap_or_default();
        assert!(!written.contains(&b'\n'), "{request:?}");
        let again = serde_json::from_slice::<Request>(&written).ok();
        let fields = again.as_ref().map(|again| (&again.token, &again.prompt));
        assert_eq!(fields, Some((&request.token, &request.prompt)));
    }
    if let Ok(reply) = serde_json::from_str::<Reply>(&line) {
        let written = serde_json::to_vec(&reply).unwrap_or_default();
        assert!(!written.contains(&b'\n'), "{reply:?}");
        let again = serde_json::from_slice::<Reply>(&written).ok();
        assert_eq!(again.map(|again| again.answer), Some(reply.answer));
    }
    assert_eq!(
        askpass::kind(&line),
        askpass::kind(&line.to_ascii_uppercase()),
        "{line}"
    );
}

/// Reads `bytes` as a session id: quoted for the shell there, any text reads back as itself, and only an id the shell
/// cannot read anything into reaches the script.
pub fn transcript(bytes: &[u8]) {
    let session = String::from_utf8_lossy(bytes);
    assert_eq!(unquote(&quote(&session)).as_deref(), Some(&*session), "{session}");
    if !is_session_id(&session) {
        return;
    }
    assert!(
        session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "{session}"
    );
    let script = script(&session);
    assert!(script.contains(&format!("-name '{session}.jsonl' ")), "{script}");
}

/// The word a POSIX shell reads from `word`, which consists of single-quoted parts and backslash-escaped characters;
/// `None` for anything else.
fn unquote(word: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => loop {
                match chars.next()? {
                    '\'' => break,
                    inner => out.push(inner),
                }
            },
            '\\' => out.push(chars.next()?),
            _ => return None,
        }
    }
    Some(out)
}
