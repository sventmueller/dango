//! The disk image an app is released in, with the window Finder lays out for it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};

use ide_product::NAME;

use crate::*;

/// Packs the app with a link to /Applications into a compressed, read-only image next to it; with `layout`, Finder
/// sets its window up first, once no other image has its attention.
pub(crate) fn disk_image(sh: &mut dyn Shell, app: &Path, layout: Option<&Mutex<()>>) -> Result<PathBuf, String> {
    let out = app.parent().ok_or("the app has no parent folder")?;
    let staging = out.join("dmg-staging");
    let writable = out.join(format!("{NAME}-writable.dmg"));
    let image = out.join(format!("{NAME}.dmg"));
    for file in [&writable, &image] {
        if file.exists() {
            files::remove_file(file)?;
        }
    }
    if staging.exists() {
        files::remove_dir_all(&staging)?;
    }
    files::create_dir_all(&staging)?;
    sh.run(Command::new("ditto").arg(app).arg(staging.join(format!("{NAME}.app"))))?;
    std::os::unix::fs::symlink("/Applications", staging.join("Applications"))
        .map_err(|e| format!("{}: {e}", staging.display()))?;
    sh.run(
        Command::new("hdiutil")
            .args(["create", "-volname", NAME, "-format", "UDRW", "-ov", "-srcfolder"])
            .arg(&staging)
            .arg(&writable)
            .stdout(Stdio::null()),
    )?;
    if let Some(finder) = layout {
        let _alone = finder.lock().unwrap_or_else(PoisonError::into_inner);
        lay_out_image(sh, &writable)?;
    }
    sh.run(
        Command::new("hdiutil")
            // LZMA, which macOS opens from 10.15 on, about a quarter smaller than zlib's best.
            .args(["convert", "-format", "ULMO", "-o"])
            .arg(&image)
            .arg(&writable)
            .stdout(Stdio::null()),
    )?;
    files::remove_file(&writable)?;
    files::remove_dir_all(&staging)?;
    Ok(image)
}

/// Mounts the writable image where Finder sees it, has Finder lay out its window and unmounts it again.
fn lay_out_image(sh: &mut dyn Shell, writable: &Path) -> Result<(), String> {
    let attached = sh.stdout(
        Command::new("hdiutil")
            .args(["attach", "-readwrite", "-noverify", "-noautoopen"])
            .arg(writable),
    )?;
    let mount = mount_point(&attached).ok_or("hdiutil attach reported no mount point")?;
    let laid_out = lay_out(sh, &root().join("assets/dmg-background.tiff"), &mount);
    let detached = sh.run(Command::new("hdiutil").arg("detach").arg(&mount).stdout(Stdio::null()));
    if detached.is_err() {
        sh.run(
            Command::new("hdiutil")
                .args(["detach", "-force"])
                .arg(&mount)
                .stdout(Stdio::null()),
        )?;
    }
    laid_out.map_err(|e| format!("laying out the disk image window: {e}"))
}

/// Where `hdiutil attach` says it mounted the image.
fn mount_point(attached: &str) -> Option<PathBuf> {
    attached
        .lines()
        .find_map(|l| l.split('\t').map(str::trim).find(|f| f.starts_with("/Volumes/")))
        .map(PathBuf::from)
}

/// The centres of the two icons in points from the top left of the window's content, either side of the arrow in
/// the background.
const APP_ICON_AT: (u32, u32) = (120, 150);
const APPLICATIONS_ICON_AT: (u32, u32) = (380, 150);

/// Finder keeps window size, icon positions and background in the image's .DS_Store, so only Finder itself can
/// write them, on the mounted image. Needs the Automation permission for Finder.
///
/// `assets/dmg-background.tiff` holds `assets/dmg-background.svg`, Splat's, rendered by resvg at 500 × 300 and
/// 1000 × 600 pixels, joined with `tiffutil -cathidpicheck`; with a single 500 × 300 image, Retina screens show it
/// blurred.
fn lay_out(sh: &mut dyn Shell, background: &Path, mount: &Path) -> Result<(), String> {
    files::create_dir_all(mount.join(".background"))?;
    files::copy(background, mount.join(".background/background.tiff"))?;
    let disk = mount
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("mount point without a name")?;
    sh.run(Command::new("osascript").args(["-e", &finder_script(disk)]))?;
    // Finder saves the .DS_Store in the background once the window has closed.
    let store = mount.join(".DS_Store");
    let mut checked = Err(format!("Finder wrote no {}", store.display()));
    for _ in 0..20 {
        if let Ok(bytes) = std::fs::read(&store) {
            checked = check_layout(&bytes);
            if checked.is_ok() {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    checked
}

fn finder_script(disk: &str) -> String {
    format!(
        r#"tell application "Finder"
  tell disk "{disk}"
    open
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set bounds of container window to {{400, 200, 900, 500}}
    set viewOptions to the icon view options of container window
    set arrangement of viewOptions to not arranged
    set icon size of viewOptions to 96
    set background picture of viewOptions to file ".background:background.tiff"
    set position of item "{NAME}.app" of container window to {{{app_x}, {app_y}}}
    set position of item "Applications" of container window to {{{applications_x}, {applications_y}}}
    close
    open
    update without registering applications
    delay 1
    close
  end tell
end tell"#,
        app_x = APP_ICON_AT.0,
        app_y = APP_ICON_AT.1,
        applications_x = APPLICATIONS_ICON_AT.0,
        applications_y = APPLICATIONS_ICON_AT.1,
    )
}

/// Checks the layout Finder stored, which is what every Mac opening the image shows.
fn check_layout(store: &[u8]) -> Result<(), String> {
    for hidden in [".background", ".fseventsd"] {
        if icon_position(store, hidden).is_some() {
            return Err(format!(
                "Finder placed the hidden {hidden} in the window, which it does only while it shows hidden files; \
                 hide them with ⇧⌘. in a Finder window and build again"
            ));
        }
    }
    for (name, expected) in [
        (format!("{NAME}.app"), APP_ICON_AT),
        ("Applications".to_string(), APPLICATIONS_ICON_AT),
    ] {
        let found = icon_position(store, &name);
        if found != Some(expected) {
            return Err(format!("Finder placed {name} at {found:?} instead of {expected:?}"));
        }
    }
    Ok(())
}

/// An icon's place in a .DS_Store: an `Iloc` record after the file name in UTF-16, holding a 16-byte `blob` that
/// starts with x and y as big-endian integers.
fn icon_position(store: &[u8], name: &str) -> Option<(u32, u32)> {
    let mut key: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    key.extend_from_slice(b"Ilocblob");
    let start = store.windows(key.len()).position(|window| window == key)? + key.len() + 4;
    let coordinate = |at: usize| {
        let bytes = store.get(at..at + 4)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };
    Some((coordinate(start)?, coordinate(start + 4)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finder_lays_out_only_an_image_it_can_see_mounted() {
        let attached = "/dev/disk4\tGUID_partition_scheme\t\n/dev/disk4s1\tApple_HFS\t/Volumes/Dango 1\n";
        assert_eq!(mount_point(attached), Some(PathBuf::from("/Volumes/Dango 1")));
        assert_eq!(mount_point("/dev/disk4\tGUID_partition_scheme\t\n"), None);

        let dir = crate::shell::fake::scratch("disk-image-layout");
        let mut sh = crate::shell::fake::Fake::new(|cmd: &Command, line: &str| {
            if line.starts_with("hdiutil create") {
                std::fs::write(crate::shell::fake::arg(cmd, None), "writable").unwrap();
            }
            (0, String::new())
        });
        let app = dir.join(format!("{NAME}.app"));
        let failed = disk_image(&mut sh, &app, Some(&Mutex::new(()))).unwrap_err();
        assert_eq!(failed, "hdiutil attach reported no mount point");
        let asked = sh.of("hdiutil");
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(asked[0].starts_with("hdiutil create"));
        assert!(asked[1].starts_with("hdiutil attach -readwrite -noverify -noautoopen"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn placed(name: &str, (x, y): (u32, u32)) -> Vec<u8> {
        let mut record = u32::try_from(name.encode_utf16().count())
            .unwrap()
            .to_be_bytes()
            .to_vec();
        record.extend(name.encode_utf16().flat_map(u16::to_be_bytes));
        record.extend_from_slice(b"Ilocblob");
        record.extend_from_slice(&16u32.to_be_bytes());
        record.extend_from_slice(&x.to_be_bytes());
        record.extend_from_slice(&y.to_be_bytes());
        record.extend_from_slice(&[0xff; 8]);
        record
    }

    #[test]
    fn the_stored_layout_must_match_the_background() {
        let app = format!("{NAME}.app");
        let intended = [placed(&app, APP_ICON_AT), placed("Applications", APPLICATIONS_ICON_AT)].concat();
        assert_eq!(icon_position(&intended, &app), Some(APP_ICON_AT));
        assert!(check_layout(&intended).is_ok());
        let hidden = [placed(".background", (95, 64)), intended.clone()].concat();
        assert!(check_layout(&hidden).unwrap_err().contains("hidden .background"));
        let moved = [placed(&app, (120, 177)), placed("Applications", APPLICATIONS_ICON_AT)].concat();
        assert!(check_layout(&moved).is_err());
        assert!(finder_script("Disk").contains(&format!("item \"{app}\"")));
    }

    #[test]
    fn finder_lays_out_the_window_on_the_background_and_its_store_is_checked() {
        let mount = crate::shell::fake::scratch("release-lay-out");
        let background = root().join("assets/dmg-background.tiff");
        let store = mount.join(".DS_Store");
        let mut sh = crate::shell::fake::Fake::new(|_: &Command, _: &str| {
            let app = format!("{NAME}.app");
            let laid_out = [placed(&app, APP_ICON_AT), placed("Applications", APPLICATIONS_ICON_AT)].concat();
            std::fs::write(&store, laid_out).unwrap();
            (0, String::new())
        });
        lay_out(&mut sh, &background, &mount).unwrap();
        assert_eq!(
            std::fs::read(mount.join(".background/background.tiff")).unwrap(),
            std::fs::read(&background).unwrap()
        );
        let disk = mount.file_name().unwrap().to_str().unwrap();
        assert_eq!(sh.commands, [format!("osascript -e {}", finder_script(disk))]);
        std::fs::remove_dir_all(mount).unwrap();
    }

    #[test]
    fn the_background_the_layout_needs_is_there() {
        assert!(root().join("assets/dmg-background.tiff").is_file());
    }
}
