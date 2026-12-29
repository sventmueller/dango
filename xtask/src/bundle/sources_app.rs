//! The program that reads the Mac's sources inside the bundle (docs/phase-44.md, E640): a small app of its own in
//! `Contents/Helpers`, whose rights macOS counts to it alone, and the property list launchd starts it by.

use std::path::{Path, PathBuf};
use std::process::Command;

use ide_product::{SOURCES_BUNDLE_ID, SOURCES_NAME, TEAM_ID};

use super::{Build, MINIMUM_SYSTEM, PLIST_HEAD};
use crate::ICON_NAME;
use crate::icloud::Grant;

pub(crate) const PROGRAM: &str = "ide-mac-sources";

/// What the hardened runtime keeps closed otherwise; for reminders it has no entitlement.
const ENTITLEMENTS: [&str; 2] = [
    "com.apple.security.personal-information.calendars",
    "com.apple.security.personal-information.addressbook",
];

/// Why it asks, by the key macOS reads: in English for the property list and in German.
const USES: [(&str, &str, &str); 3] = [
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

fn name(build: Build) -> String {
    match build.variant() {
        Some(variant) => format!("{SOURCES_NAME} {variant}"),
        None => SOURCES_NAME.to_owned(),
    }
}

/// Where it lies in the app, as launchd is told.
fn place(build: Build) -> String {
    format!("Contents/Helpers/{}.app", name(build))
}

pub(crate) fn bundle(app: &Path, build: Build) -> PathBuf {
    app.join(place(build))
}

pub(crate) fn executable(app: &Path, build: Build) -> PathBuf {
    bundle(app, build).join("Contents/MacOS").join(PROGRAM)
}

/// Its identifier in the build's variant, which is also the service's name.
fn bundle_id(build: Build) -> String {
    match build.variant() {
        Some(variant) => format!("{SOURCES_BUNDLE_ID}.{}", variant.to_lowercase()),
        None => SOURCES_BUNDLE_ID.to_owned(),
    }
}

/// Where macOS looks for what the app may register.
fn agent(app: &Path, build: Build) -> PathBuf {
    app.join("Contents/Library/LaunchAgents")
        .join(format!("{}.plist", bundle_id(build)))
}

/// Lays it out in `app` around `program`, unsigned and not yet known to launchd.
pub(crate) fn assemble(app: &Path, build: Build, version: &str, program: &Path) -> Result<(), String> {
    let executable = executable(app, build);
    crate::files::create_dir_all(executable.parent().ok_or("no MacOS folder")?)?;
    crate::files::copy(program, &executable)?;
    let resources = bundle(app, build).join("Contents/Resources");
    let german = resources.join("de.lproj");
    crate::files::create_dir_all(&german)?;
    crate::copy_icon(&resources)?;
    crate::files::write(german.join("InfoPlist.strings"), german_uses())?;
    let plist = bundle(app, build).join("Contents/Info.plist");
    crate::files::write(&plist, info_plist(build, version))?;
    check(&plist)
}

fn check(plist: &Path) -> Result<(), String> {
    crate::run(Command::new("plutil").args(["-lint", "-s"]).arg(plist))
}

/// Readies it for signing and returns its entitlements. Without a profile of its own macOS keeps no choice of chats
/// for it, so launchd is told of it only with one, and the app says that it is missing.
pub(crate) fn ready(app: &Path, build: Build, cloud: Option<&Grant>) -> Result<String, String> {
    let profile = cloud.map(|grant| &grant.sources_profile).filter(|file| file.exists());
    let agent = agent(app, build);
    let Some(profile) = profile else {
        if cloud.is_some() {
            println!(
                "{SOURCES_NAME} is left out: assets/provisioning has no profile for {}",
                bundle_id(build)
            );
        }
        if agent.exists() {
            crate::files::remove_file(&agent)?;
        }
        return Ok(entitlements(None));
    };
    crate::files::copy(profile, bundle(app, build).join("Contents/embedded.provisionprofile"))?;
    crate::files::create_dir_all(agent.parent().ok_or("no LaunchAgents folder")?)?;
    crate::files::write(&agent, agent_plist(build))?;
    Ok(entitlements(Some(&bundle_id(build))))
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

/// What launchd is told: it starts the program when the first message comes, and never by itself.
fn agent_plist(build: Build) -> String {
    let (label, app) = (bundle_id(build), build.bundle_id());
    let program = format!("{}/Contents/MacOS/{PROGRAM}", place(build));
    format!(
        r#"{PLIST_HEAD}<dict>
	<key>Label</key>
	<string>{label}</string>
	<key>BundleProgram</key>
	<string>{program}</string>
	<key>MachServices</key>
	<dict>
		<key>{label}</key>
		<true/>
	</dict>
	<key>AssociatedBundleIdentifiers</key>
	<array>
		<string>{app}</string>
	</array>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
</dict>
</plist>
"#
    )
}

fn german_uses() -> String {
    USES.map(|(key, _, german)| format!("\"{key}\" = \"{german}\";\n"))
        .concat()
}

fn info_plist(build: Build, version: &str) -> String {
    let (name, bundle_id) = (name(build), bundle_id(build));
    let uses = USES
        .map(|(key, english, _)| format!("\t<key>{key}</key>\n\t<string>{english}</string>\n"))
        .concat();
    format!(
        r#"{PLIST_HEAD}<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>{PROGRAM}</string>
	<key>CFBundleIconFile</key>
	<string>{ICON_NAME}</string>
	<key>CFBundleIconName</key>
	<string>{ICON_NAME}</string>
	<key>CFBundleIdentifier</key>
	<string>{bundle_id}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>{name}</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
	<key>LSMinimumSystemVersion</key>
	<string>{MINIMUM_SYSTEM}</string>
	<key>LSUIElement</key>
	<true/>
	<key>NSHighResolutionCapable</key>
	<true/>
{uses}</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use crate::shell::fake::{Fake, arg, scratch};

    use super::*;

    #[test]
    fn it_has_an_identifier_of_its_own_and_says_why_it_asks() {
        assert_eq!(bundle_id(Build::Release), SOURCES_BUNDLE_ID);
        assert_eq!(bundle_id(Build::Debug), format!("{SOURCES_BUNDLE_ID}.debug"));
        let plist = info_plist(Build::Debug, "1.2.3");
        assert!(plist.contains(&format!("<string>{SOURCES_BUNDLE_ID}.debug</string>")));
        assert!(plist.contains("<key>LSUIElement</key>\n\t<true/>"));
        for (key, ..) in USES {
            assert!(plist.contains(&format!("<key>{key}</key>")), "{key}");
            assert!(german_uses().contains(&format!("\"{key}\" = ")), "{key}");
        }
    }

    #[test]
    fn launchd_starts_it_from_the_bundle_only_when_it_is_asked() {
        let app = Path::new("/x/A.app");
        let plist = agent_plist(Build::Release);
        let program = plist.split("<key>BundleProgram</key>\n\t<string>").nth(1).unwrap();
        let program = program.split('<').next().unwrap();
        assert_eq!(app.join(program), executable(app, Build::Release));
        assert!(plist.contains(&format!("<key>{SOURCES_BUNDLE_ID}</key>\n\t\t<true/>")));
        for never in ["RunAtLoad", "KeepAlive", "StartInterval"] {
            assert!(!plist.contains(never), "{never}");
        }
    }

    /// Signs an app in a folder of its own with `grant` and returns what the program got: its entitlements, whether
    /// its profile and its place in launchd's folder are there, and the place among the signed parts from the end.
    fn signed(test: &str, grant: Option<&Grant>) -> (String, bool, bool, usize) {
        let dir = scratch(test);
        let app = dir.join("A.app");
        let sources = bundle(&app, Build::Debug);
        for inner in [sources.clone(), super::super::server_app::bundle(&app, Build::Debug)] {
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
        let has_agent = agent(&app, Build::Debug).exists();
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
        assert_eq!(from_end, 3, "before the server app and the app around it");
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
