//! The program that reads the Mac's sources inside the bundle (docs/phase-44.md, E640), with the profile and the
//! entitlements it needs for that.

use std::path::Path;

use ide_product::{SOURCES_BUNDLE_ID, SOURCES_NAME, TEAM_ID};

use super::helper_app::{Helper, Use};
use super::{Build, PLIST_HEAD};
use crate::icloud::Grant;

/// What the hardened runtime keeps closed otherwise; for reminders it has no entitlement.
const ENTITLEMENTS: [&str; 2] = [
    "com.apple.security.personal-information.calendars",
    "com.apple.security.personal-information.addressbook",
];

/// Why it asks, by the key macOS reads: in English for the property list and in German.
const USES: [Use; 3] = [
    (
        "NSCalendarsFullAccessUsageDescription",
        "The hub reads your events and adds or changes one only after you agree.",
        "Die Zentrale liest deine Termine und legt einen nur an oder ändert ihn, wenn du zustimmst.",
    ),
    (
        "NSRemindersFullAccessUsageDescription",
        "The hub reads your reminders and adds or changes one only after you agree.",
        "Die Zentrale liest deine Erinnerungen und legt eine nur an oder ändert sie, wenn du zustimmst.",
    ),
    (
        "NSContactsUsageDescription",
        "The hub shows names in place of the numbers in your messages.",
        "Die Zentrale zeigt statt der Nummern in deinen Nachrichten Namen.",
    ),
];

pub(crate) const SOURCES: Helper = Helper {
    program: "ide-mac-sources",
    id: SOURCES_BUNDLE_ID,
    name: SOURCES_NAME,
    uses: &USES,
};

/// Readies it for signing and returns its entitlements. Without a profile of its own macOS keeps no choice of chats
/// for it, so launchd is told of it only with one, and the app says that it is missing.
pub(crate) fn ready(app: &Path, build: Build, cloud: Option<&Grant>) -> Result<String, String> {
    let profile = cloud.map(|grant| &grant.sources_profile).filter(|file| file.exists());
    let agent = SOURCES.agent(app, build);
    let Some(profile) = profile else {
        if cloud.is_some() {
            println!(
                "{SOURCES_NAME} is left out: assets/provisioning has no profile for {}",
                SOURCES.bundle_id(build)
            );
        }
        if agent.exists() {
            crate::files::remove_file(&agent)?;
        }
        return Ok(entitlements(None));
    };
    crate::files::copy(
        profile,
        SOURCES.bundle(app, build).join("Contents/embedded.provisionprofile"),
    )?;
    SOURCES.offer(app, build)?;
    Ok(entitlements(Some(&SOURCES.bundle_id(build))))
}

/// The entitlements, with the identifier the profile grants.
fn entitlements(granted: Option<&str>) -> String {
    let flags = ENTITLEMENTS
        .map(|key| format!("\t<key>{key}</key>\n\t<true/>\n"))
        .concat();
    let identifier = granted.map_or_else(String::new, |id| {
        format!(
            "\t<key>com.apple.application-identifier</key>\n\t<string>{TEAM_ID}.{id}</string>\n\
             \t<key>com.apple.developer.team-identifier</key>\n\t<string>{TEAM_ID}</string>\n"
        )
    });
    format!("{PLIST_HEAD}<dict>\n{flags}{identifier}</dict>\n</plist>\n")
}

#[cfg(test)]
mod tests {
    use crate::shell::fake::{Fake, arg, scratch};

    use std::process::Command;

    use super::super::control_app::CONTROL;
    use super::*;

    /// Signs an app in a folder of its own with `grant` and returns what the program got: its entitlements, whether
    /// its profile and its place in launchd's folder are there, and the place among the signed parts from the end.
    fn signed(test: &str, grant: Option<&Grant>) -> (String, bool, bool, usize) {
        let dir = scratch(test);
        let app = dir.join("A.app");
        let sources = SOURCES.bundle(&app, Build::Debug);
        let control = CONTROL.bundle(&app, Build::Debug);
        for inner in [
            sources.clone(),
            control,
            super::super::server_app::bundle(&app, Build::Debug),
        ] {
            std::fs::create_dir_all(inner.join("Contents")).unwrap();
        }
        let mut parts = Vec::new();
        let mut sh = Fake::new(|cmd: &Command, line: &str| {
            if line.contains(" --sign ") {
                let has_plist = line.contains(" --entitlements ");
                let plist = has_plist.then(|| std::fs::read_to_string(arg(cmd, Some("--entitlements"))).unwrap());
                parts.push((arg(cmd, None), plist.unwrap_or_default()));
            }
            (0, String::new())
        });
        let result = super::super::sign(&mut sh, &app, "HASH", Build::Debug, false, grant);
        drop(sh);
        let has_profile = sources.join("Contents/embedded.provisionprofile").exists();
        let has_agent = SOURCES.agent(&app, Build::Debug).exists();
        let _ = std::fs::remove_dir_all(&dir);
        result.unwrap();
        let place = parts.iter().rposition(|(part, _)| *part == sources).unwrap();
        let from_end = parts.len() - place;
        (parts.swap_remove(place).1, has_profile, has_agent, from_end)
    }

    #[test]
    fn only_a_build_with_its_profile_offers_it_to_launchd() {
        let dir = scratch("sources-profile");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.provisionprofile");
        let mut grant = Grant::debug(false);
        grant.sources_profile.clone_from(&file);

        let (plist, has_profile, has_agent, _) = signed("sources-without", Some(&grant));
        assert!(!has_profile && !has_agent && !plist.contains("application-identifier"));
        let (_, has_profile, has_agent, _) = signed("sources-local", None);
        assert!(!has_profile && !has_agent);

        std::fs::write(&file, "profile").unwrap();
        let (plist, has_profile, has_agent, from_end) = signed("sources-with", Some(&grant));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(has_profile && has_agent);
        assert!(plist.contains(&format!("<string>{TEAM_ID}.{SOURCES_BUNDLE_ID}.debug</string>")));
        assert_eq!(
            from_end, 4,
            "before the other program, the server app and the app around it"
        );
    }

    #[test]
    fn it_gets_neither_the_microphone_nor_icloud_nor_a_debugger() {
        let plist = entitlements(Some(SOURCES_BUNDLE_ID));
        for key in ENTITLEMENTS {
            assert!(plist.contains(&format!("<key>{key}</key>\n\t<true/>")));
        }
        for never in ["audio-input", "icloud", "get-task-allow", "disable-library-validation"] {
            assert!(!plist.contains(never), "{never}");
        }
    }
}
