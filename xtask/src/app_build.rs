//! Which app a build makes, with the name, identifier, folder and features that keep the builds apart.

use std::path::PathBuf;

use ide_product::{BUNDLE_ID, NAME, URL_SCHEME};

use crate::{Processor, target_dir};

/// Which app a bundle holds. Debug and selftest builds are apps of their own: they keep their settings, data and URL
/// scheme apart from the app in use, and macOS cannot mistake an outdated debug build for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Build {
    /// Built for this Mac without optimisation.
    Debug,
    /// Built for this Mac as it ships, signed with the local certificate.
    Release,
    /// The app with its selftest built in, optimised or not, and with dictation for the scenarios that need it.
    Selftest { release: bool, dictation: bool },
    /// The release for one processor with Sparkle, for its disk image and Homebrew; the same app as `Release` to macOS.
    Distribution(Processor),
}

impl Build {
    pub(crate) fn of(release: bool, selftest: bool) -> Build {
        match (selftest, release) {
            (true, release) => Build::Selftest {
                release,
                dictation: false,
            },
            (false, true) => Build::Release,
            (false, false) => Build::Debug,
        }
    }

    pub(crate) fn release(self) -> bool {
        match self {
            Build::Debug => false,
            Build::Release | Build::Distribution(_) => true,
            Build::Selftest { release, .. } => release,
        }
    }

    /// Only the disk image carries Sparkle: an update must not replace a build of one's own.
    pub(crate) fn updates(self) -> bool {
        matches!(self, Build::Distribution(_))
    }

    /// The folder under `target/` the bundle lands in.
    pub(crate) fn folder(self) -> &'static str {
        match self {
            Build::Distribution(Processor::AppleSilicon) => "distribution/arm64",
            Build::Distribution(Processor::Intel) => "distribution/x86_64",
            _ => self.profile(),
        }
    }

    /// Whether the program has dictation, which builds whisper.cpp; every app build has it, only some scenarios do.
    pub(crate) fn dictation(self) -> bool {
        match self {
            Build::Debug | Build::Release | Build::Distribution(_) => true,
            Build::Selftest { dictation, .. } => dictation,
        }
    }

    /// The cargo features the build turns on.
    pub(crate) fn features(self) -> Vec<&'static str> {
        [(self.selftest(), "selftest"), (self.dictation(), "dictation")]
            .into_iter()
            .filter_map(|(on, feature)| on.then_some(feature))
            .collect()
    }

    pub(crate) fn selftest(self) -> bool {
        matches!(self, Build::Selftest { .. })
    }

    /// The cargo profile, which is also the folder under `target/` the bundle lands in.
    pub(crate) fn profile(self) -> &'static str {
        if self.release() { "release" } else { "debug" }
    }

    /// The word behind the app's name, which keeps the builds apart in the Finder and in Launch Services.
    pub(crate) fn variant(self) -> Option<&'static str> {
        match self {
            Build::Debug => Some("Debug"),
            Build::Release | Build::Distribution(_) => None,
            Build::Selftest { .. } => Some("Selftest"),
        }
    }

    /// The bundle identifier, which also names the build's defaults domain, keychain service and data folders.
    pub(crate) fn bundle_id(self) -> String {
        match self.variant() {
            Some(variant) => format!("{BUNDLE_ID}.{}", variant.to_lowercase()),
            None => BUNDLE_ID.to_string(),
        }
    }

    /// The URL scheme the build answers. Launch Services hands a URL to any one of the apps that claim its scheme, so
    /// a debug build has a scheme of its own and the selftest, which lives only as long as a scenario, claims none.
    pub(crate) fn url_scheme(self) -> Option<String> {
        match self {
            Build::Debug => Some(format!("{URL_SCHEME}-debug")),
            Build::Release | Build::Distribution(_) => Some(URL_SCHEME.to_string()),
            Build::Selftest { .. } => None,
        }
    }

    /// The bundle's file name.
    pub(crate) fn app_name(self) -> String {
        match self.variant() {
            Some(variant) => format!("{NAME} {variant}.app"),
            None => format!("{NAME}.app"),
        }
    }

    /// Where the bundle is built.
    pub(crate) fn app(self) -> PathBuf {
        target_dir().join(self.folder()).join(self.app_name())
    }
}
