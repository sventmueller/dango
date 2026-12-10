//! The app icon: an Icon Composer document in `assets/`, compiled into the files every bundle carries.

use std::path::Path;
use std::process::Command;

use crate::*;

/// The Icon Composer document the icon is drawn in.
pub(crate) const ICON_SOURCE: &str = "assets/AppIcon.icon";

/// The compiled icon in `assets/`, checked in because only Xcode's actool can compile it and a build needs no Xcode:
/// the layered icon macOS 26 and later draw in `Assets.car`, the flat one for earlier versions in `AppIcon.icns`.
pub(crate) const ICON_FILES: [&str; 2] = ["Assets.car", "AppIcon.icns"];

/// The name of the icon in the asset catalog and of its icon file, which the property list points to.
pub(crate) const ICON_NAME: &str = "AppIcon";

/// The same icon compiled for the iPhone companion, in `assets/companion/`: the catalog and the flat icon of the home
/// screen, which `CFBundleIconFiles` names without its scale suffix.
pub(crate) const PHONE_ICON_FILES: [&str; 2] = ["Assets.car", "AppIcon60x60@2x.png"];

const PHONE_ICON_FOLDER: &str = "assets/companion";

/// What actool compiles for one platform and where the result is checked in.
struct Catalog {
    platform: &'static str,
    minimum: &'static str,
    device: Option<&'static str>,
    folder: &'static str,
    files: &'static [&'static str],
}

const CATALOGS: [Catalog; 2] = [
    Catalog {
        platform: "macosx",
        minimum: MINIMUM_SYSTEM,
        device: None,
        folder: "assets",
        files: &ICON_FILES,
    },
    Catalog {
        platform: "iphoneos",
        minimum: crate::companion::MINIMUM_IOS,
        device: Some("iphone"),
        folder: PHONE_ICON_FOLDER,
        files: &PHONE_ICON_FILES,
    },
];

/// Compiles `ICON_SOURCE` with actool into `assets/` for the Mac and `assets/companion/` for the iPhone.
pub(crate) fn compile_icon() -> Result<(), String> {
    compile_icon_in(&mut System, &root(), &target_dir().join("icon"))
}

/// `compile_icon` for the workspace at `root`, compiling into `out`.
fn compile_icon_in(sh: &mut dyn Shell, root: &Path, out: &Path) -> Result<(), String> {
    for catalog in &CATALOGS {
        let out = out.join(catalog.platform);
        if out.exists() {
            files::remove_dir_all(&out)?;
        }
        files::create_dir_all(&out)?;
        let mut actool = Command::new("xcrun");
        actool.args(["actool", "--compile"]).arg(&out).args([
            "--platform",
            catalog.platform,
            "--minimum-deployment-target",
            catalog.minimum,
        ]);
        if let Some(device) = catalog.device {
            actool.args(["--target-device", device]);
        }
        sh.run(
            actool
                .args(["--app-icon", ICON_NAME, "--include-all-app-icons"])
                .arg("--output-partial-info-plist")
                .arg(out.join("partial.plist"))
                .args(["--errors", "--warnings", "--output-format", "human-readable-text"])
                .arg(root.join(ICON_SOURCE)),
        )?;
        let folder = root.join(catalog.folder);
        files::create_dir_all(&folder)?;
        for file in catalog.files {
            files::copy(out.join(file), folder.join(file))?;
        }
    }
    Ok(())
}

/// Copies the compiled icon from `assets/` into a bundle's resources.
pub(crate) fn copy_icon(resources: &Path) -> Result<(), String> {
    copy_icon_from(&root().join("assets"), resources)
}

/// `copy_icon` from the folder `assets`.
/// Copies the compiled iPhone icon into the companion's bundle.
pub(crate) fn copy_phone_icon(app: &Path) -> Result<(), String> {
    copy_files(&root().join(PHONE_ICON_FOLDER), app, &PHONE_ICON_FILES)
}

fn copy_icon_from(assets: &Path, resources: &Path) -> Result<(), String> {
    copy_files(assets, resources, &ICON_FILES)
}

fn copy_files(assets: &Path, resources: &Path, names: &[&str]) -> Result<(), String> {
    for file in names {
        let compiled = assets.join(file);
        if !compiled.exists() {
            return Err(format!(
                "{} is missing: `cargo xtask icon` compiles it from {ICON_SOURCE} (needs Xcode)",
                compiled.display()
            ));
        }
        files::copy(&compiled, resources.join(file))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::shell::fake::{Fake, arg, scratch};

    #[test]
    fn actool_compiles_the_document_into_the_assets_folder() {
        let root = scratch("icon-compile");
        let out = root.join("target/icon");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("left-over"), "").unwrap();
        std::fs::create_dir_all(out.join("macosx")).unwrap();
        std::fs::write(out.join("macosx/left-over"), "").unwrap();
        let mut sh = Fake::new(|cmd: &Command, _: &str| {
            let compiled = arg(cmd, Some("--compile"));
            for file in ICON_FILES.iter().chain(&PHONE_ICON_FILES) {
                std::fs::write(compiled.join(file), compiled.display().to_string()).unwrap();
            }
            (0, String::new())
        });
        compile_icon_in(&mut sh, &root, &out).unwrap();
        assert!(!out.join("macosx/left-over").exists());
        for file in ICON_FILES {
            let mac = out.join("macosx").display().to_string();
            assert_eq!(std::fs::read_to_string(root.join("assets").join(file)).unwrap(), mac);
        }
        for file in PHONE_ICON_FILES {
            let phone = out.join("iphoneos").display().to_string();
            assert_eq!(
                std::fs::read_to_string(root.join(PHONE_ICON_FOLDER).join(file)).unwrap(),
                phone
            );
        }
        let mac = &sh.commands[0];
        assert!(
            mac.starts_with(&format!("xcrun actool --compile {}", out.join("macosx").display())),
            "{mac}"
        );
        assert!(mac.contains(&format!(
            "--platform macosx --minimum-deployment-target {MINIMUM_SYSTEM} --app-icon AppIcon"
        )));
        assert!(mac.ends_with(&root.join(ICON_SOURCE).display().to_string()));
        assert!(sh.commands[1].contains("--platform iphoneos --minimum-deployment-target 18.0 --target-device iphone"));

        let mut failing = Fake::new(|_: &Command, _: &str| (1, String::new()));
        assert!(compile_icon_in(&mut failing, &root, &out).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_bundle_gets_the_compiled_icon_or_a_hint_how_to_compile_it() {
        let dir = scratch("icon-copy");
        let resources = dir.join("Resources");
        std::fs::create_dir_all(&resources).unwrap();
        copy_icon_from(&root().join("assets"), &resources).unwrap();
        for file in ICON_FILES {
            assert!(resources.join(file).is_file(), "{file}");
        }
        let missing = copy_icon_from(&dir.join("assets"), &resources).unwrap_err();
        assert!(missing.ends_with("is missing: `cargo xtask icon` compiles it from assets/AppIcon.icon (needs Xcode)"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_repository_carries_the_icon_and_its_compiled_files() {
        let root = root();
        assert!(root.join(ICON_SOURCE).join("icon.json").exists());
        for file in ICON_FILES {
            assert!(root.join("assets").join(file).exists(), "{file}");
        }
        for file in PHONE_ICON_FILES {
            assert!(root.join(PHONE_ICON_FOLDER).join(file).exists(), "{file}");
        }
    }
}
