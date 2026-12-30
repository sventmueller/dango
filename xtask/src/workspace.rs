//! Where the workspace lies and builds, and the package and program of the app in it.

use std::path::PathBuf;

pub(crate) const PACKAGE: &str = "ide-app";

/// The package of the service that runs extensions, which is built apart from the app.
pub(crate) const EXTENSION_SERVICE: &str = "ide-extension-service";

/// The package of the program that reads the Mac's sources.
pub(crate) const SOURCES_APP: &str = "ide-mac-sources-app";

/// The package of the program that uses other apps for the agents.
pub(crate) const CONTROL_APP: &str = "ide-mac-control-app";

/// The program the package builds, which the bundle carries under the product's name.
pub(crate) const PROGRAM: &str = "ide";

pub(crate) fn root() -> PathBuf {
    // `cargo run` sets the variable for the run as well; the compiled-in path is wrong for a binary built in another
    // checkout whose target folder was copied here.
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    #[expect(clippy::expect_used, reason = "xtask is a member one level below the workspace root")]
    let workspace = manifest.parent().expect("xtask lives in the workspace");
    workspace.to_path_buf()
}

/// Where cargo builds: `CARGO_TARGET_DIR` if set, else `target/`.
pub(crate) fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root().join("target"), |dir| root().join(dir))
}
