//! A program with rights of its own inside the bundle (docs/phase-44.md, E640; docs/phase-45.md, E655): a small app in
//! `Contents/Helpers`, whose rights macOS counts to it alone, and the property list launchd starts it by.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Build, MINIMUM_SYSTEM, PLIST_HEAD};
use crate::ICON_NAME;

/// Why a program asks for a right, by the key macOS reads: in English for the property list and in German.
pub(crate) type Use = (&'static str, &'static str, &'static str);

pub(crate) struct Helper {
    pub(crate) program: &'static str,
    /// Its identifier in the release.
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) uses: &'static [Use],
}

impl Helper {
    fn name(&self, build: Build) -> String {
        match build.variant() {
            Some(variant) => format!("{} {variant}", self.name),
            None => self.name.to_owned(),
        }
    }

    /// Where it lies in the app, as launchd is told.
    fn place(&self, build: Build) -> String {
        format!("Contents/Helpers/{}.app", self.name(build))
    }

    pub(crate) fn bundle(&self, app: &Path, build: Build) -> PathBuf {
        app.join(self.place(build))
    }

    pub(crate) fn executable(&self, app: &Path, build: Build) -> PathBuf {
        self.bundle(app, build).join("Contents/MacOS").join(self.program)
    }

    /// Its identifier in the build's variant, which is also the service's name.
    pub(crate) fn bundle_id(&self, build: Build) -> String {
        match build.variant() {
            Some(variant) => format!("{}.{}", self.id, variant.to_lowercase()),
            None => self.id.to_owned(),
        }
    }

    /// Where macOS looks for what the app may register.
    pub(crate) fn agent(&self, app: &Path, build: Build) -> PathBuf {
        app.join("Contents/Library/LaunchAgents")
            .join(format!("{}.plist", self.bundle_id(build)))
    }

    /// Lays it out in `app` around `program`, unsigned and not yet known to launchd.
    pub(crate) fn assemble(&self, app: &Path, build: Build, version: &str, program: &Path) -> Result<(), String> {
        let executable = self.executable(app, build);
        crate::files::create_dir_all(executable.parent().ok_or("no MacOS folder")?)?;
        crate::files::copy(program, &executable)?;
        let resources = self.bundle(app, build).join("Contents/Resources");
        let german = resources.join("de.lproj");
        crate::files::create_dir_all(&german)?;
        crate::copy_icon(&resources)?;
        crate::files::write(german.join("InfoPlist.strings"), self.german_uses())?;
        let plist = self.bundle(app, build).join("Contents/Info.plist");
        crate::files::write(&plist, self.info_plist(build, version))?;
        crate::run(Command::new("plutil").args(["-lint", "-s"]).arg(&plist))
    }

    /// Lets the app register it with launchd.
    pub(crate) fn offer(&self, app: &Path, build: Build) -> Result<(), String> {
        let agent = self.agent(app, build);
        crate::files::create_dir_all(agent.parent().ok_or("no LaunchAgents folder")?)?;
        crate::files::write(&agent, self.agent_plist(build))
    }

    /// What launchd is told: it starts the program when the first message comes, and never by itself.
    fn agent_plist(&self, build: Build) -> String {
        let (label, app) = (self.bundle_id(build), build.bundle_id());
        let program = format!("{}/Contents/MacOS/{}", self.place(build), self.program);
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

    fn german_uses(&self) -> String {
        let uses = self.uses.iter();
        uses.map(|(key, _, german)| format!("\"{key}\" = \"{german}\";\n"))
            .collect()
    }

    fn info_plist(&self, build: Build, version: &str) -> String {
        let (name, bundle_id, program) = (self.name(build), self.bundle_id(build), self.program);
        let uses: String = (self.uses.iter())
            .map(|(key, english, _)| format!("\t<key>{key}</key>\n\t<string>{english}</string>\n"))
            .collect();
        format!(
            r#"{PLIST_HEAD}<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>{program}</string>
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
}

#[cfg(test)]
mod tests {
    use super::super::{control_app::CONTROL, sources_app::SOURCES};
    use super::*;

    #[test]
    fn it_has_an_identifier_of_its_own_and_says_why_it_asks() {
        for helper in [&SOURCES, &CONTROL] {
            assert_eq!(helper.bundle_id(Build::Release), helper.id);
            assert_eq!(helper.bundle_id(Build::Debug), format!("{}.debug", helper.id));
            let plist = helper.info_plist(Build::Debug, "1.2.3");
            assert!(plist.contains(&format!("<string>{}.debug</string>", helper.id)));
            assert!(plist.contains(&format!("<string>{}</string>", helper.program)));
            assert!(plist.contains("<key>LSUIElement</key>\n\t<true/>"));
            for (key, ..) in helper.uses {
                assert!(plist.contains(&format!("<key>{key}</key>")), "{key}");
                assert!(helper.german_uses().contains(&format!("\"{key}\" = ")), "{key}");
            }
        }
    }

    #[test]
    fn launchd_starts_it_from_the_bundle_only_when_it_is_asked() {
        let app = Path::new("/x/A.app");
        for helper in [&SOURCES, &CONTROL] {
            let plist = helper.agent_plist(Build::Release);
            let program = plist.split("<key>BundleProgram</key>\n\t<string>").nth(1).unwrap();
            let program = program.split('<').next().unwrap();
            assert_eq!(app.join(program), helper.executable(app, Build::Release));
            assert!(plist.contains(&format!("<key>{}</key>\n\t\t<true/>", helper.id)));
            for never in ["RunAtLoad", "KeepAlive", "StartInterval"] {
                assert!(!plist.contains(never), "{never}");
            }
        }
    }
}
