//! What a session asks before its agent starts again in its folder (E22).

use std::path::PathBuf;
use std::sync::Weak;

use ide_core::explain::Explained;
use ide_server_tabs::place::{not_trusted, trusted};

use super::Host;

/// What a session asks before its agent starts again in `folder`, which a client on this machine `vouched` for or not:
/// the user may have taken the trust back since.
pub(super) fn gate(host: Weak<dyn Host>, folder: PathBuf, vouched: bool) -> ide_session::TrustGate {
    Box::new(move || match host.upgrade() {
        Some(host) => trusted(host.tabs(), &folder, vouched).map_err(|why| Explained(why.to_owned())),
        None => Err(Explained(not_trusted().to_owned())),
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use super::*;
    use crate::testing::{Server, client};

    #[test]
    fn an_agent_that_starts_again_has_the_trust_its_folder_has_by_then() {
        let dir = ide_core::testing::Scratch::new("agents-trust");
        let root = std::fs::canonicalize(dir.path()).expect("resolves");
        let (listed, other) = (root.join("listed"), root.join("other"));
        std::fs::create_dir(&listed).expect("made");
        std::fs::create_dir(&other).expect("made");
        let hub = Server::new();
        hub.tabs().list_for_test(&listed, true);
        let asks = |folder: &Path, vouched| {
            let host: Weak<dyn Host> = Arc::downgrade(&hub) as Weak<dyn Host>;
            gate(host, folder.to_path_buf(), vouched)()
        };
        assert_eq!(asks(&listed, false), Ok(true));
        let id = hub.tabs().kept().workspaces[0].id.clone();
        hub.tabs().set_trusted(&id, false, &client()).expect("taken back");
        assert!(asks(&listed, false).is_err() && asks(&listed, true).is_err());
        hub.tabs().let_run_for_test(&listed);
        assert_eq!(asks(&listed, false), Ok(false));
        assert_eq!(asks(&other, true), Ok(true), "its client's word still counts");
        assert!(asks(&other, false).is_err());
    }
}
