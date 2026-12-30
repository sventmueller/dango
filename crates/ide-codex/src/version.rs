//! Which Codex is installed: `codex --version`, and whether this build was tested against it (E147). An older one
//! gets the ACP adapter instead; what came after the oldest is gated by [`FEATURES`], and a release after
//! [`NEWEST_CHECKED`] runs but is reported (E239).

use std::path::Path;

use ide_process::Supervisor;

use crate::CodexError;
use crate::error::SessionError;
pub use ide_agent_core::Version;
use ide_agent_core::version::Since;

/// The oldest release the protocol here was taken from and tested against (`docs/codex.md`).
pub const TESTED: Version = Version {
    major: 0,
    minor: 167,
    patch: 0,
};

/// The newest release whose release notes were read for changes to this path (`docs/codex.md`).
pub const NEWEST_CHECKED: Version = Version {
    major: 0,
    minor: 180,
    patch: 0,
};

/// What this path uses that not every release it speaks has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// `approvalsReviewer` on `thread/start` and `thread/resume`, which keeps approvals with the user.
    ApprovalsReviewer,
    /// Named permission profiles that bar the reading of a folder, by `permissions` on threads and turns.
    PermissionProfiles,
}

/// The release the bounds of [`Feature::PermissionProfiles`] were measured with.
pub(crate) const PROFILES: Version = Version {
    major: 0,
    minor: 180,
    patch: 0,
};

pub const FEATURES: &[Since<Feature>] = &[
    Since {
        feature: Feature::ApprovalsReviewer,
        release: TESTED,
    },
    Since {
        feature: Feature::PermissionProfiles,
        release: PROFILES,
    },
];

pub fn offers(feature: Feature, found: Version) -> bool {
    ide_agent_core::version::offers(FEATURES, &feature, found)
}

/// `found` when this build speaks its protocol, else why not.
pub fn check(found: Option<Version>) -> Result<Version, SessionError> {
    match found {
        Some(version) if version >= TESTED => Ok(version),
        found => Err(SessionError::Own(CodexError::Unsupported { found, tested: TESTED })),
    }
}

/// Runs `program --version` with the environment `env` through `supervisor` and checks the release it names; this
/// waits for the process, so it runs off the main thread.
pub fn probe(supervisor: &Supervisor, program: &Path, env: &[(String, String)]) -> Result<Version, SessionError> {
    check(ide_agent_core::version::probe(
        supervisor,
        program,
        env,
        "codex --version",
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_older_than_the_tested_one_are_refused() {
        assert!(check(Version::parse("codex-cli 0.167.0")).is_ok());
        assert!(check(Version::parse("codex-cli 1.0.0")).is_ok());
        assert_eq!(
            check(Version::parse("codex-cli 0.166.9")),
            Err(SessionError::Own(CodexError::Unsupported {
                found: Version::parse("0.166.9"),
                tested: TESTED
            }))
        );
        assert!(offers(Feature::ApprovalsReviewer, TESTED));
        assert!(NEWEST_CHECKED >= TESTED);
        assert_eq!(
            check(None),
            Err(SessionError::Own(CodexError::Unsupported {
                found: None,
                tested: TESTED
            }))
        );
    }
}
