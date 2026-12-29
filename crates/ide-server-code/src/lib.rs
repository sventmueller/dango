//! The second host of the language servers (docs/phase-44.md, E643): Dango's server runs them for coding agents while
//! no app has the project open, on the Mac as on Linux. It has no window, no editor and so no unsaved text: every answer
//! is about the files on disk, and it only reads.
//!
//! 1. [`Host`] decides whether a server may run: in a trusted folder, within the limits of the machine ([`Memory`]) and
//!    while no app claims the project; it ends idle ones and gives way to an app that opens the project;
//! 2. `servers` starts one and hears what it reports, `disk` tells it what agents changed;
//! 3. [`Tools`] answers one call of an agent, on the call's own thread.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod disk;
mod host;
mod memory;
mod missing;
mod place;
mod problems;
mod project;
mod servers;
mod tools;

use std::path::{Path, PathBuf};

use ide_core::settings::Settings;

pub use host::{Claimed, Host};
pub use memory::Memory;
pub use tools::Tools;

/// What the host has to know of the server around it.
pub trait Surroundings: Send + Sync {
    /// Whether the user trusts `folder` on this server now.
    fn trusts(&self, folder: &Path) -> bool;
    /// Whether an app has the project `folder` open and serves its agents itself.
    fn app_has(&self, folder: &Path) -> bool;
    /// The login shell's environment, waiting for it where it is not known yet.
    fn environment(&self) -> Vec<(String, String)>;

    fn settings(&self) -> Settings {
        Settings::load_user()
    }

    /// Where the app installs language servers.
    fn installed(&self) -> PathBuf {
        ide_lsp::default_tools()
    }

    /// The machine's memory; none where it does not say.
    fn memory(&self) -> Option<Memory> {
        Memory::now()
    }
}
