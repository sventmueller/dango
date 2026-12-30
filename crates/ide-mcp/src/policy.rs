//! What an agent may do without the user. The app asks itself rather than leave it to the agent, whose own mode may
//! allow everything; only changes through the language servers are left to the agent, whose mode covers file edits.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::Group;

/// Who calls a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// The agent of one of the app's own threads.
    Thread,
    /// An agent the app did not start, such as one in another terminal.
    Outside,
}

/// Whether the user is asked before a call runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Never,
    /// Unless the user allowed it for the project before.
    Once(Permit),
    EveryTime,
}

/// What the user can allow an agent for good, in one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permit {
    /// Reading and showing from outside the project.
    Read,
    /// Starting, instructing and stopping agents.
    Agents,
    /// Running tests and programs, also in the debugger.
    Run,
}

/// Whether the user is asked before `caller` uses a tool of `group`, in the project it works in when `own`.
pub fn ask(group: Group, caller: Caller, own: bool) -> Ask {
    let at_home = caller == Caller::Thread && own;
    match group {
        Group::Read | Group::Show | Group::Notify | Group::Code if at_home => Ask::Never,
        Group::Read | Group::Show | Group::Notify | Group::Code => Ask::Once(Permit::Read),
        Group::Agents => Ask::Once(Permit::Agents),
        Group::Running => Ask::Once(Permit::Run),
        // Each site is asked for by itself.
        Group::Browser if caller == Caller::Thread => Ask::Never,
        Group::Browser => Ask::Once(Permit::Read),
        // Its own table decides, by what an action does and who gets the text.
        Group::Connectors => Ask::Never,
        // Each app is asked for by itself, and each step in it.
        Group::Mac => Ask::Never,
        Group::CodeChanges if at_home => Ask::Never,
        Group::CodeChanges | Group::Effects => Ask::EveryTime,
    }
}

/// What the user allowed for good, by project folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Permits {
    projects: Vec<(PathBuf, Permit)>,
    sites: Vec<(PathBuf, String)>,
}

/// How many entries of each kind are kept, the oldest leaving first.
const MOST: usize = 500;

impl Permits {
    pub fn allows(&self, project: &Path, permit: Permit) -> bool {
        self.projects
            .iter()
            .any(|(folder, given)| folder == project && *given == permit)
    }

    pub fn allow(&mut self, project: &Path, permit: Permit) {
        if !self.allows(project, permit) {
            self.projects.push((project.to_path_buf(), permit));
            self.projects.drain(..self.projects.len().saturating_sub(MOST));
        }
    }

    /// Whether the agent's browser may open pages of `origin` for `project`.
    pub fn allows_site(&self, project: &Path, origin: &str) -> bool {
        is_this_mac(origin)
            || self
                .sites
                .iter()
                .any(|(folder, given)| folder == project && given == origin)
    }

    pub fn allow_site(&mut self, project: &Path, origin: &str) {
        if !self.allows_site(project, origin) {
            self.sites.push((project.to_path_buf(), origin.to_owned()));
            self.sites.drain(..self.sites.len().saturating_sub(MOST));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.projects.is_empty() && self.sites.is_empty()
    }
}

/// Whether `origin`, such as `http://localhost:5173`, is a server on this Mac, however its address is written.
pub fn is_this_mac(origin: &str) -> bool {
    let Some((_, authority)) = origin.split_once("://") else {
        return false;
    };
    // What stands before an `@` is a user's name, not the host.
    if authority.contains('@') {
        return false;
    }
    let is_here = |v4: Ipv4Addr| v4.is_loopback() || v4.is_unspecified();
    if let Some(rest) = authority.strip_prefix('[') {
        let host = rest.split(']').next().unwrap_or_default();
        return (host.parse::<Ipv6Addr>())
            .is_ok_and(|v6| v6.is_loopback() || v6.is_unspecified() || v6.to_ipv4().is_some_and(is_here));
    }
    let host = (authority.split(':').next()).unwrap_or_default().to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    host == "localhost" || host.ends_with(".localhost") || ipv4(host).is_some_and(is_here)
}

/// The address `host` stands for as browsers read it: one to four parts, each decimal, octal or hexadecimal, the last
/// of which fills what is left.
fn ipv4(host: &str) -> Option<Ipv4Addr> {
    let number = |part: &str| match part.strip_prefix("0x") {
        Some("") => Some(0),
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None if part.len() > 1 && part.starts_with('0') => u64::from_str_radix(part, 8).ok(),
        None => part.parse().ok(),
    };
    let parts: Vec<u64> = host.split('.').map(number).collect::<Option<_>>()?;
    let (last, first) = parts.split_last()?;
    if first.len() > 3 || first.iter().any(|part| *part > 255) || *last >= 1 << (8 * (4 - first.len())) {
        return None;
    }
    let high = (first.iter().zip([24, 16, 8]))
        .map(|(part, shift)| part << shift)
        .sum::<u64>();
    u32::try_from(high + last).ok().map(Ipv4Addr::from)
}

/// How many threads started by agents may run at once.
pub const RUNNING_AT_ONCE: usize = 3;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_reads_its_own_project_unasked_and_others_once_allowed() {
        for group in [Group::Read, Group::Show, Group::Notify, Group::Code] {
            assert_eq!(ask(group, Caller::Thread, true), Ask::Never);
            assert_eq!(ask(group, Caller::Thread, false), Ask::Once(Permit::Read));
            assert_eq!(ask(group, Caller::Outside, true), Ask::Once(Permit::Read));
        }
        assert_eq!(ask(Group::Agents, Caller::Thread, true), Ask::Once(Permit::Agents));
        assert_eq!(ask(Group::Running, Caller::Thread, true), Ask::Once(Permit::Run));
    }

    #[test]
    fn effects_are_asked_for_every_time_and_so_are_changes_from_outside() {
        assert_eq!(ask(Group::Effects, Caller::Thread, true), Ask::EveryTime);
        assert_eq!(ask(Group::CodeChanges, Caller::Outside, true), Ask::EveryTime);
        assert_eq!(ask(Group::CodeChanges, Caller::Thread, false), Ask::EveryTime);
        assert_eq!(ask(Group::CodeChanges, Caller::Thread, true), Ask::Never);
    }

    #[test]
    fn a_permit_holds_for_its_project_alone() {
        let mut permits = Permits::default();
        permits.allow(Path::new("/a"), Permit::Agents);
        assert!(permits.allows(Path::new("/a"), Permit::Agents));
        assert!(!permits.allows(Path::new("/a"), Permit::Read));
        assert!(!permits.allows(Path::new("/a/b"), Permit::Agents));
        permits.allow_site(Path::new("/a"), "https://example.org");
        assert!(permits.allows_site(Path::new("/a"), "https://example.org"));
        assert!(!permits.allows_site(Path::new("/a"), "http://example.org"));
        assert!(!permits.allows_site(Path::new("/b"), "https://example.org"));
        let kept = serde_json::to_string(&permits).unwrap();
        assert_eq!(serde_json::from_str::<Permits>(&kept).unwrap(), permits);
    }

    #[test]
    fn only_servers_on_this_mac_need_no_permit() {
        for here in [
            "http://localhost:5173",
            "https://app.localhost",
            "http://127.0.0.1",
            "http://[::1]:80",
            "http://127.1",
            "http://127.9.9.9:80",
            "http://2130706433",
            "http://0x7f.0.0.1",
            "http://0177.0.0.1",
            "http://0.0.0.0:3000",
            "http://0",
            "http://localhost.",
            "http://LOCALHOST",
            "http://a.localhost.:80",
            "http://[::1]",
            "http://[::]",
            "http://[::ffff:127.0.0.1]",
            "http://[::ffff:7f00:1]",
        ] {
            assert!(is_this_mac(here), "{here}");
        }
        for away in [
            "http://localhost.example.org",
            "https://127.0.0.1.nip.io",
            "http://10.0.0.2",
            "http://192.168.1.4",
            "http://[::ffff:10.0.0.2]",
            "http://127.0.0.1.nip.io",
            "http://127.0.0.256",
            "http://localhost:80@example.org",
            "localhost",
        ] {
            assert!(!is_this_mac(away), "{away}");
        }
    }
}
