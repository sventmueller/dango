//! The terminal command that opens folders and files in the app, like `code .` for VS Code.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use ide_ui_common::alert::Alert;
use objc2::MainThreadMarker;
use objc2_foundation::NSBundle;
use splat_i18n::tf;

/// Marks a command file as written by the app, so it never replaces one the user wrote.
const MARK: &str = "# Installed by";

/// Where the command goes: a folder in the user's PATH that needs no administrator.
fn target() -> PathBuf {
    ide_core::paths::home().join(".local/bin").join(ide_product::COMMAND)
}

/// The script behind the command; relative paths are resolved against the shell's folder before `open` sees them.
fn script(bundle_id: &str) -> String {
    format!(
        "#!/bin/sh\n{MARK} {name}; opens folders and files in it.\n[ \"$#\" -eq 0 ] && set -- .\nfor target in \"$@\"; do\n  \
         case \"$target\" in /*) ;; *) target=\"$PWD/$target\" ;; esac\n  open -b {bundle_id} \"$target\" || exit $?\ndone\n",
        name = ide_product::NAME
    )
}

/// Why the command was not installed.
#[derive(Debug)]
enum Refusal {
    Foreign(PathBuf),
    Io(std::io::Error),
}

fn write_command(path: &Path, bundle_id: &str) -> Result<(), Refusal> {
    match std::fs::read(path) {
        Ok(existing) if !String::from_utf8_lossy(&existing).contains(MARK) => {
            return Err(Refusal::Foreign(path.to_path_buf()));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Refusal::Io(error)),
    }
    replace(path, script(bundle_id).as_bytes()).map_err(Refusal::Io)
}

/// Writes `bytes` as the program at `path`: one that is there keeps who may use it, and whoever may read it may run it.
fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    atomic_write::write_installed(path, bytes)?;
    let mut permissions = std::fs::metadata(path)?.permissions();
    let mode = permissions.mode();
    permissions.set_mode(mode | ((mode & 0o444) >> 2));
    std::fs::set_permissions(path, permissions)
}

/// Whether `dir` is on the login shell's PATH.
fn on_path(dir: &Path) -> bool {
    crate::environment::get()
        .and_then(|env| env.iter().find(|(name, _)| name == "PATH"))
        .is_some_and(|(_, path)| path.split(':').any(|entry| Path::new(entry) == dir))
}

/// Installs the command off the main thread, as it waits for the disk, and tells the user how it went.
pub(crate) fn install(mtm: MainThreadMarker) {
    let bundle_id = NSBundle::mainBundle()
        .bundleIdentifier()
        .map_or_else(|| ide_product::BUNDLE_ID.to_string(), |id| id.to_string());
    let started = crate::util::spawn("install-command", move || {
        let outcome = write_command(&target(), &bundle_id);
        crate::util::main_soon(move || {
            if let Some(mtm) = ide_core::main_thread::marker() {
                tell(mtm, outcome);
            }
        });
    });
    if let Err(why) = started {
        tell(mtm, Err(Refusal::Io(std::io::Error::other(why))));
    }
}

fn tell(mtm: MainThreadMarker, outcome: Result<(), Refusal>) {
    let path = target();
    let command = ide_product::COMMAND;
    let alert = match outcome {
        Ok(()) => {
            let dir = path.parent().unwrap_or(Path::new("/"));
            let detail = if on_path(dir) {
                tf("„{} .“ öffnet den aktuellen Ordner im Terminal.", &[command])
            } else {
                tf(
                    "Er liegt in {}, das nicht in deinem PATH steht. Ergänze den Ordner in deiner Shell-Konfiguration.",
                    &[&ide_ui_common::panel::display_path(dir)],
                )
            };
            Alert::new(mtm, &tf("Der Befehl „{}“ ist installiert.", &[command])).informative(&detail)
        }
        Err(Refusal::Foreign(path)) => Alert::new(mtm, &tf("Der Befehl „{}“ wurde nicht installiert.", &[command]))
            .warning()
            .informative(&tf(
                "{} gibt es schon und stammt nicht von hier; es bleibt unverändert.",
                &[&ide_ui_common::panel::display_path(&path)],
            )),
        Err(Refusal::Io(error)) => Alert::new(mtm, &tf("Der Befehl „{}“ wurde nicht installiert.", &[command]))
            .warning()
            .informative(&error.to_string()),
    };
    alert.run_modal();
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;

    use ide_core::testing::scratch;

    use super::*;

    #[test]
    fn the_script_is_valid_shell_and_names_the_bundle() {
        let dir = scratch("syntax");
        let path = dir.join("cmd");
        std::fs::write(&path, script("local.example")).unwrap();
        let status = std::process::Command::new("/bin/sh")
            .arg("-n")
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(script("local.example").contains("open -b local.example"));
    }

    #[test]
    fn a_command_the_user_wrote_is_never_replaced() {
        let dir = scratch("foreign");
        let path = dir.join("bin/cmd");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "#!/bin/sh\necho mine\n").unwrap();
        assert!(matches!(
            write_command(&path, "local.example"),
            Err(Refusal::Foreign(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "#!/bin/sh\necho mine\n");
    }

    #[test]
    fn a_program_that_is_no_text_or_cannot_be_read_is_never_replaced() {
        let dir = scratch("binary");
        let path = dir.join("cmd");
        std::fs::write(&path, [0xCF, 0xFA, 0xED, 0xFE]).unwrap();
        assert!(matches!(
            write_command(&path, "local.example"),
            Err(Refusal::Foreign(_))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), [0xCF, 0xFA, 0xED, 0xFE]);
        assert!(matches!(write_command(&dir, "local.example"), Err(Refusal::Io(_))));
    }

    #[test]
    fn our_own_command_is_written_executable_and_replaced_on_reinstall() {
        let dir = scratch("own");
        let path = dir.join("bin/cmd");
        write_command(&path, "local.one").unwrap();
        write_command(&path, "local.two").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("local.two") && !text.contains("local.one"));
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o755);
    }

    #[test]
    fn a_link_stays_a_link_and_the_program_behind_it_keeps_who_may_use_it() {
        let dir = scratch("linked");
        let (link, program) = (dir.join("cmd"), dir.join("dotfiles-cmd"));
        std::fs::write(&program, script("local.one")).unwrap();
        std::fs::set_permissions(&program, Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::symlink("dotfiles-cmd", &link).unwrap();
        write_command(&link, "local.two").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(std::fs::read_to_string(&program).unwrap().contains("local.two"));
        let mode = || std::fs::metadata(&program).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(), 0o700);
        std::fs::remove_file(&program).unwrap();
        assert!(matches!(write_command(&link, "local.three"), Err(Refusal::Io(_))));
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(!program.exists());
    }

    #[test]
    fn a_failed_write_leaves_the_command_as_it_was() {
        let dir = scratch("whole");
        let path = dir.join("cmd");
        write_command(&path, "local.one").unwrap();
        std::fs::set_permissions(dir.path(), Permissions::from_mode(0o500)).unwrap();
        let outcome = write_command(&path, "local.two");
        std::fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(outcome, Err(Refusal::Io(_))));
        assert!(std::fs::read_to_string(&path).unwrap().contains("local.one"));
    }
}
