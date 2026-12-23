//! What the probe finds on a host: its processor and its Dango server, and whether the app should put its own there.

/// What the host is, as the probe found it: its processor where the app carries a server for it, and its server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The app's name of the processor (`x86_64`, `aarch64`) on a Linux host it carries a server for.
    pub arch: Option<&'static str>,
    pub server: Option<Server>,
}

/// The Dango server a host has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// Its version; empty for one too old to say.
    pub version: String,
    /// Whether it is the one the app installed, which it may replace.
    pub ours: bool,
}

impl Found {
    /// The probe's script lines for the server and the system.
    pub(crate) const PROBE: &str = concat!(
        r#"printf 'SYSTEM=%s\n' "$(uname -sm 2>/dev/null)";"#,
        r#"_ide_server=$(command -v ide-server 2>/dev/null)||{ _ide_server="$HOME/.local/bin/ide-server";[ -x "$_ide_server" ]||_ide_server=;};"#,
        r#"[ -n "$_ide_server" ]&&printf 'SERVER=%s\t%s\n' "$_ide_server" "$("$_ide_server" version 2>/dev/null)";"#,
    );

    /// Reads one line of the probe's output; whether it was one of these.
    pub(crate) fn read_line(&mut self, line: &str) -> bool {
        if let Some(system) = line.strip_prefix("SYSTEM=") {
            self.arch = arch_of(system);
        } else if let Some(server) = line.strip_prefix("SERVER=") {
            let (path, version) = server.split_once('\t').unwrap_or((server, ""));
            self.server = Some(Server {
                version: version.trim().to_string(),
                ours: path.ends_with("/.local/bin/ide-server"),
            });
        } else {
            return false;
        }
        true
    }

    /// Whether the app should offer to install its server: the host has none, and the app carries one for it.
    pub fn wants_install(&self) -> bool {
        self.arch.is_some() && self.server.is_none()
    }

    /// Whether the app should replace the server it installed with its own of `version`: only a later one, so two
    /// Macs of different versions do not swap it back and forth.
    pub fn wants_update(&self, version: &str) -> bool {
        self.arch.is_some()
            && self
                .server
                .as_ref()
                .is_some_and(|server| server.ours && later(version, &server.version))
    }
}

/// Whether version `a` is later than `b` by their dotted numbers; a version too old to be told counts as the earliest.
pub(crate) fn later(a: &str, b: &str) -> bool {
    let numbers = |version: &str| -> Vec<u64> {
        version
            .split('.')
            .map(|part| part.trim().parse().unwrap_or(0))
            .collect()
    };
    numbers(a) > numbers(b)
}

/// The processor in `uname -sm`'s answer, on a Linux host the app carries a server for.
fn arch_of(system: &str) -> Option<&'static str> {
    let mut words = system.split_whitespace();
    if words.next()? != "Linux" {
        return None;
    }
    match words.next()? {
        "x86_64" | "amd64" => Some("x86_64"),
        "aarch64" | "arm64" => Some("aarch64"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_linux_host_the_app_carries_a_server_for_is_offered_one() {
        let mut found = Found::default();
        assert!(found.read_line("SYSTEM=Linux x86_64"));
        assert_eq!(found.arch, Some("x86_64"));
        assert!(found.wants_install() && !found.wants_update("1.1"));
        found.read_line("SYSTEM=Linux arm64");
        assert_eq!(found.arch, Some("aarch64"));
        for other in [
            "SYSTEM=Darwin arm64",
            "SYSTEM=Linux armv7l",
            "SYSTEM=",
            "SYSTEM=FreeBSD amd64",
        ] {
            found.read_line(other);
            assert_eq!(found.arch, None, "{other}");
            assert!(!found.wants_install());
        }
        assert!(!found.read_line("HOME=/home/x"));
    }

    #[test]
    fn only_the_servers_the_app_installed_are_updated() {
        let mut found = Found::default();
        found.read_line("SYSTEM=Linux aarch64");
        found.read_line("SERVER=/home/x/.local/bin/ide-server\t1.0");
        assert!(!found.wants_install());
        assert!(found.wants_update("1.1") && !found.wants_update("1.0"));
        found.read_line("SERVER=/usr/local/bin/ide-server\t1.0");
        assert!(!found.wants_update("1.1"), "someone else's");
        found.read_line("SERVER=/home/x/.local/bin/ide-server");
        assert_eq!(found.server.as_ref().map(|server| server.version.as_str()), Some(""));
        assert!(found.wants_update("1.1"), "too old to say its version");
    }

    #[test]
    fn an_older_app_leaves_a_later_server_in_place() {
        let mut found = Found::default();
        found.read_line("SYSTEM=Linux x86_64");
        found.read_line("SERVER=/home/x/.local/bin/ide-server\t1.0.35");
        assert!(!found.wants_update("1.0.34"), "another Mac installed a later one");
        assert!(found.wants_update("1.0.100"), "numbers, not text, decide");
        assert!(!found.wants_update("1.0.35"));
    }
}
