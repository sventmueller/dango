//! The self-test's hook of the dialog for rights, kept out of its production code.

use ide_extension_host::{Request, Right};
use ide_extensions::ExtensionId;

use crate::LspState;

/// As if `extension` waited for the right to load from `hosts` and, if `programs`, to start what it loaded.
pub fn ask_rights(state: &LspState, extension: &str, hosts: &[&str], programs: bool) {
    let Some(extension) = ExtensionId::new(extension) else {
        return;
    };
    let hosts = hosts.iter().map(|host| Right::Host((*host).to_owned()));
    let rights = hosts.chain(programs.then_some(Right::OwnPrograms)).collect();
    super::asked(state, Request { extension, rights });
}
