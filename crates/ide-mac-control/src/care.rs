//! Which apps agents leave alone, and in which the user is asked about every step (docs/phase-45.md, E658, E659).

/// How careful the server and the program are with an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Care {
    /// Nobody looks at it or uses it.
    Never,
    /// The user cannot let a thread go on by itself, as the app runs commands or programs.
    EachTime,
    Usual,
}

/// Those that answer for the user or keep what is secret, besides the product's own.
const NEVER: &[&str] = &[
    "com.apple.systempreferences",
    "com.apple.keychainaccess",
    "com.apple.Passwords",
    "com.apple.SecurityAgent",
    "com.apple.LocalAuthentication",
    "com.apple.loginwindow",
    "com.apple.UserNotificationCenter",
    "com.apple.notificationcenterui",
    "com.apple.controlcenter",
    "com.apple.coreservices.uiagent",
    "com.apple.wallet",
    "com.1password",
    "com.agilebits",
    "com.bitwarden",
    "org.keepassxc",
    "com.dashlane",
    "com.lastpass",
    "me.proton.pass",
    "in.sinew.Enpass",
    "com.markmcguill.strongbox",
    "com.keepersecurity",
    "com.nordsec.nordpass",
];

const EACH_TIME: &[&str] = &[
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "io.alacritty",
    "com.github.wez.wezterm",
    "dev.warp",
    "co.zeit.hyper",
    "org.tabby",
    "com.apple.ScriptEditor2",
    "com.apple.Automator",
    "com.apple.shortcuts",
    "com.apple.finder",
    "com.apple.installer",
    "com.apple.DiskUtility",
    "com.apple.ActivityMonitor",
    "com.apple.AppStore",
    "com.apple.dt.Xcode",
    "com.apple.Spotlight",
    "com.runningwithcrayons.Alfred",
    "com.raycast.macos",
    "com.microsoft.VSCode",
    "com.microsoft.VSCodeInsiders",
    "com.vscodium",
    "com.todesktop.230313mzl4w4u92",
    "com.exafunction.windsurf",
    "com.sublimetext",
    "com.jetbrains",
    "com.google.android.studio",
    "dev.zed",
    "com.panic.Nova",
    "com.microsoft.rdc",
    "com.apple.ScreenSharing",
    "com.parallels.desktop",
    "com.vmware.fusion",
    "com.utmapp.UTM",
];

/// The sibling that shows agents' questions as well.
const SIBLING: &str = "com.muellermails.terminal";

/// How careful to be with the app of the bundle identifier `id`.
pub fn care(id: &str) -> Care {
    let server = ide_product::SERVER_BUNDLE_ID;
    let family = server.rsplit_once('.').map_or(server, |(family, _)| family);
    let own = [ide_product::BUNDLE_ID, family, SIBLING];
    if id.trim().is_empty() || own.iter().chain(NEVER).any(|of| is_of(id, of)) {
        Care::Never
    } else if EACH_TIME.iter().any(|of| is_of(id, of)) {
        Care::EachTime
    } else {
        Care::Usual
    }
}

/// Whether `id` is `of` or one of its variants, such as `com.jetbrains.goland` of `com.jetbrains`. macOS compares
/// identifiers without regard to case.
fn is_of(id: &str, of: &str) -> bool {
    let (id, of) = (id.to_lowercase(), of.to_lowercase());
    id.strip_prefix(&of)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_products_own_programs_are_left_alone_in_every_variant() {
        for id in [
            ide_product::BUNDLE_ID,
            ide_product::SERVER_BUNDLE_ID,
            ide_product::SOURCES_BUNDLE_ID,
            ide_product::CONTROL_BUNDLE_ID,
            SIBLING,
        ] {
            assert_eq!(care(id), Care::Never, "{id}");
            assert_eq!(care(&format!("{id}.debug")), Care::Never, "{id}");
        }
    }

    #[test]
    fn passwords_and_questions_of_macos_are_left_alone_however_they_are_written() {
        for id in [
            "com.apple.passwords",
            "COM.APPLE.SYSTEMPREFERENCES",
            "com.1password.1password",
            "",
            " ",
        ] {
            assert_eq!(care(id), Care::Never, "{id}");
        }
    }

    #[test]
    fn what_runs_commands_is_asked_for_each_time_and_the_rest_is_not() {
        for id in [
            "com.apple.Terminal",
            "com.jetbrains.goland",
            "com.microsoft.VSCodeInsiders",
            "dev.zed.Zed",
        ] {
            assert_ne!(care(id), Care::Never, "{id}");
        }
        assert_eq!(care("com.jetbrains.goland"), Care::EachTime);
        assert_eq!(care("com.apple.Notes"), Care::Usual);
        assert_eq!(care("com.apple.finderette"), Care::Usual);
    }
}
