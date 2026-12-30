//! The program that uses other apps for the agents inside the bundle (docs/phase-45.md, E655). macOS asks for its rights
//! by its name alone, so it needs neither a reason of its own nor a profile nor an entitlement.

use ide_product::{CONTROL_BUNDLE_ID, CONTROL_NAME};

use std::path::Path;

use super::Build;
use super::helper_app::Helper;

pub(crate) const CONTROL: Helper = Helper {
    program: "ide-mac-control",
    id: CONTROL_BUNDLE_ID,
    name: CONTROL_NAME,
    uses: &[],
};

/// Has the app offer it where the bundle is signed with a certificate of Apple's: the program and the server answer each
/// other only then, and one signed on this Mac alone would show a switch that does nothing.
pub(crate) fn ready(app: &Path, build: Build, is_apples: bool) -> Result<(), String> {
    if is_apples {
        return CONTROL.offer(app, build);
    }
    let agent = CONTROL.agent(app, build);
    if agent.exists() {
        crate::files::remove_file(&agent)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::shell::fake::{Fake, arg, scratch};

    #[test]
    fn it_is_signed_without_entitlements_and_offered_only_with_a_certificate_of_apples() {
        let dir = scratch("control-sign");
        let app = dir.join("A.app");
        let server = super::super::server_app::bundle(&app, Build::Debug);
        std::fs::create_dir_all(server.join("Contents")).unwrap();
        let control = CONTROL.bundle(&app, Build::Debug);
        let mut signed = Vec::new();
        let mut sh = Fake::new(|cmd: &Command, line: &str| {
            if line.contains(" --sign ") && arg(cmd, None) == control {
                signed.push(line.contains(" --entitlements "));
            }
            (0, String::new())
        });
        let done = super::super::sign(&mut sh, &app, "HASH", Build::Debug, false, None);
        drop(sh);
        let agent = CONTROL.agent(&app, Build::Debug);
        let is_offered = [true, false].map(|is_apples| {
            ready(&app, Build::Debug, is_apples).unwrap();
            agent.exists()
        });
        let _ = std::fs::remove_dir_all(&dir);
        done.unwrap();
        assert_eq!(is_offered, [true, false]);
        assert_eq!(signed, [false]);
    }
}
