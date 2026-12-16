use std::path::PathBuf;

use super::*;

/// Adapters without a login shell's PATH whose tools folder cannot be made, so nothing is found or written.
fn nowhere() -> Adapters {
    Adapters::with_tools(&Supervisor::new(), Vec::new(), PathBuf::from("/none/tools"))
}

#[test]
fn the_offer_names_node_only_where_it_comes_along() {
    assert!(informative(true).contains("Node.js"));
    assert!(!informative(false).contains("Node.js"));
    assert!(informative(false).contains("vscode-js-debug"));
}

#[test]
fn an_installation_that_cannot_download_says_why() {
    let failed = tf("vscode-js-debug ließ sich nicht installieren: {}", &[""]);
    for node in [false, true] {
        let words = install(&nowhere(), &ide_net::Offline, node);
        assert!(words.starts_with(&failed), "node {node}: {words}");
        assert!(words.len() > failed.len(), "the words name the cause: {words}");
    }
}
