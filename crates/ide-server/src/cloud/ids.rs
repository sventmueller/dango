//! The ids the iPhone knows the server's workspaces and sessions by, and the name and prefix of this machine.

use std::path::Path;

use ide_server_cloud::stable_hash;

/// The ids the iPhone knows the server's things by, all starting with the server's prefix (`mac_prefix`).
#[derive(Debug, Clone)]
pub(crate) struct Ids {
    pub(crate) prefix: String,
}

impl Ids {
    pub(crate) fn workspace(&self, folder: &Path) -> String {
        format!("{}-w{:016x}", self.prefix, stable_hash::of_path(folder))
    }

    pub(crate) fn terminal(&self, id: u64) -> String {
        format!("{}-t{id}", self.prefix)
    }

    pub(crate) fn agent(&self, id: u64) -> String {
        format!("{}-a{id}", self.prefix)
    }

    /// The session id of a tab the server keeps while nothing of it runs, by the server's id of the tab.
    pub(crate) fn tab(&self, id: &str) -> String {
        format!("{}-x{id}", self.prefix)
    }

    /// The server's tab `session` names, if it is one of this server's.
    pub(crate) fn tab_of<'a>(&self, session: &'a str) -> Option<&'a str> {
        session
            .strip_prefix(&self.prefix)?
            .strip_prefix("-x")
            .filter(|id| !id.is_empty())
    }

    /// The session id of a tab only the client that shows it has, by the client's id of it.
    pub(crate) fn client(&self, client: &str) -> String {
        format!("{}-c{:016x}", self.prefix, stable_hash::of_str(client))
    }

    /// Whether `session` names the tab the client knows as `client`.
    pub(crate) fn is_client(&self, session: &str, client: &str) -> bool {
        session == self.client(client)
    }

    /// The terminal session `session` names, if it is one of this server's.
    pub(crate) fn terminal_of(&self, session: &str) -> Option<u64> {
        session.strip_prefix(&self.prefix)?.strip_prefix("-t")?.parse().ok()
    }

    /// The agent session `session` names, if it is one of this server's.
    pub(crate) fn agent_of(&self, session: &str) -> Option<u64> {
        session.strip_prefix(&self.prefix)?.strip_prefix("-a")?.parse().ok()
    }
}

/// This machine's name, as the iPhone lists it.
pub(crate) fn host_name() -> String {
    ["/proc/sys/kernel/hostname", "/etc/hostname"]
        .iter()
        .find_map(|file| {
            let name = std::fs::read_to_string(file).ok()?;
            let name = name.trim();
            (!name.is_empty()).then(|| name.to_owned())
        })
        .unwrap_or_else(|| "Linux".to_owned())
}

/// What the server's ids start with: the machine's id and the bundle id in hex, without a `-`, which ends a prefix.
pub(crate) fn prefix() -> String {
    let machine = std::fs::read_to_string("/etc/machine-id")
        .ok()
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_else(|| format!("{:016x}", stable_hash::of_str(&host_name())));
    let bundle: String = (ide_core::identity::identity().bundle_id.bytes())
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{machine}.{bundle}.0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_ids_carry_the_prefix_and_read_back() {
        let ids = Ids {
            prefix: "abc.def.0".into(),
        };
        assert_eq!(ids.terminal_of(&ids.terminal(42)), Some(42));
        assert_eq!(ids.agent_of(&ids.agent(7)), Some(7));
        assert_eq!(ids.agent_of(&ids.terminal(7)), None);
        assert_eq!(ids.terminal_of("other.0-t1"), None);
        let workspace = ids.workspace(Path::new("/home/dev/app"));
        assert_eq!(ide_companion::mac_prefix(&workspace), "abc.def.0");
        assert_eq!(ide_companion::mac_prefix(&ids.agent(1)), "abc.def.0");
    }

    #[test]
    fn client_tabs_have_ids_of_their_own() {
        let ids = Ids {
            prefix: "abc.def.0".into(),
        };
        let tab = ids.client("local-7.1-2");
        assert!(tab.starts_with("abc.def.0-c"));
        assert!(ids.is_client(&tab, "local-7.1-2"));
        assert!(!ids.is_client(&tab, "local-7.1-3"));
        assert_eq!(ids.terminal(3), "abc.def.0-t3");
        assert_eq!(ids.workspace(Path::new("/a")), ids.workspace(Path::new("/a")));
        assert_ne!(ids.workspace(Path::new("/a")), ids.workspace(Path::new("/b")));
        assert_eq!(ids.terminal_of("abc.def.0-tx"), None);
    }

    #[test]
    fn folders_are_named_and_shown_with_the_home_folder_short() {
        assert_eq!(crate::tabs::folder_name(Path::new("/w/app")), "app");
        assert_eq!(crate::tabs::folder_name(Path::new("/")), "/");
        let home = ide_core::paths::home();
        assert_eq!(crate::tabs::workspace_list::shown(&home), "~");
        assert_eq!(
            crate::tabs::workspace_list::shown(&home.join("code").join("app")),
            "~/code/app"
        );
        assert_eq!(
            crate::tabs::workspace_list::shown(Path::new("/nowhere-at-all/app")),
            "/nowhere-at-all/app"
        );
    }

    #[test]
    fn this_machine_has_a_name_and_a_prefix_without_a_dash() {
        assert!(!host_name().is_empty());
        let prefix = prefix();
        assert!(prefix.ends_with(".0"), "{prefix}");
        assert!(!prefix.contains('-'), "{prefix}");
        assert_eq!(prefix.split('.').count(), 3, "{prefix}");
        assert_eq!(prefix, super::prefix(), "the same machine, the same prefix");
    }
}
