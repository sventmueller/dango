//! The js-debug release the app installs and where it lies in the tools folder.

use std::path::{Path, PathBuf};

/// A pinned release of an adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pinned {
    pub(crate) version: &'static str,
    /// Where its archive is downloaded from.
    pub(crate) url: &'static str,
    /// The SHA-256 of the archive, in lowercase hex.
    pub(crate) sha256: &'static str,
}

/// The js-debug release the app installs; a new one is pinned by hand after checking its digest.
pub(crate) const JS_DEBUG: Pinned = Pinned {
    version: "1.140.1",
    url: "https://github.com/microsoft/vscode-js-debug/releases/download/v1.140.1/js-debug-dap-v1.140.1.tar.gz",
    sha256: "c72fab31bcbfdce6ad1f42adfd28eff8d4681dd3b03b5e2e6f9e72e6f9927faf",
};

/// Where the pinned js-debug's DAP server lives in the tools folder.
pub(crate) fn js_debug_server(tools: &Path) -> PathBuf {
    server_in(&js_debug_dir(tools, &JS_DEBUG))
}

pub(crate) fn js_debug_dir(tools: &Path, release: &Pinned) -> PathBuf {
    tools.join(format!("js-debug-{}", release.version))
}

pub(crate) fn server_in(dir: &Path) -> PathBuf {
    dir.join("js-debug/src/dapDebugServer.js")
}
