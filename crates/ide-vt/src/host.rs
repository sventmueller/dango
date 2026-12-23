//! This Mac's host name, which shells report in OSC 7.

use std::sync::OnceLock;

/// This Mac's host name, read once.
pub(crate) fn name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| rustix::system::uname().nodename().to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_directory_on_this_mac_is_local() {
        let at = |host: &str| crate::WorkingDirectory {
            host: host.into(),
            path: "/tmp".into(),
        };
        assert!(at("").is_local());
        assert!(at("localhost").is_local());
        assert!(at(super::name()).is_local());
        assert!(!at("build-server.example.com").is_local());
    }
}
