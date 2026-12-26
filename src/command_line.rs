//! The terminal command that opens folders and files in the app, waits for their tabs to close and compares two files,
//! like `code` for VS Code (E564).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use ide_ui_common::alert::Alert;
use objc2::MainThreadMarker;
use objc2_foundation::NSBundle;
use splat_i18n::tf;

/// The line below `#!/bin/sh` that marks a command as written by the app, so it never replaces one the user wrote; the
/// same since the first version, whose commands are still installed.
fn header() -> String {
    format!("# Installed by {}; opens folders and files in it.", ide_product::NAME)
}

/// Whether the app wrote `program`.
fn is_ours(program: &str) -> bool {
    let mut lines = program.lines();
    lines.next() == Some("#!/bin/sh") && lines.next() == Some(&*header())
}

/// Where the command goes: a folder in the user's PATH that needs no administrator.
fn target() -> PathBuf {
    ide_core::paths::home().join(".local/bin").join(ide_product::COMMAND)
}

/// Where the command puts the calls that wait or compare.
pub(crate) fn calls_folder() -> PathBuf {
    ide_core::paths::data_dir().join(ide_window_model::calls::request::FOLDER)
}

/// The script behind the command, which hands a call that waits or compares over as a file (E565).
fn script(bundle_id: &str) -> String {
    let requests = ide_core::shell_quote::quote(&calls_folder().to_string_lossy());
    include_str!("command_line/command.sh")
        .replace("@HEADER@", &header())
        .replace("@REQUESTS@", &requests)
        .replace("@NAME@", ide_product::NAME)
        .replace("@COMMAND@", ide_product::COMMAND)
        .replace("@BUNDLE@", bundle_id)
}

/// Why the command was not installed.
#[derive(Debug)]
enum Refusal {
    Foreign(PathBuf),
    Io(std::io::Error),
}

/// The program at `path`, none when nothing is there.
fn installed(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write_command(path: &Path, bundle_id: &str) -> Result<(), Refusal> {
    match installed(path).map_err(Refusal::Io)? {
        Some(program) if !is_ours(&program) => return Err(Refusal::Foreign(path.to_path_buf())),
        _ => {}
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

/// Replaces the command at `path` by today's script when this app wrote it and it differs (E566); one of the user's or
/// of another build stays.
fn renew(path: &Path, bundle_id: &str) -> std::io::Result<bool> {
    let Some(installed) = installed(path)? else {
        return Ok(false);
    };
    let today = script(bundle_id);
    let ours = is_ours(&installed) && installed.contains(&format!("open -b {bundle_id} "));
    if !ours || installed == today {
        return Ok(false);
    }
    replace(path, today.as_bytes()).map(|()| true)
}

/// Brings the installed command up to date after a launch and clears away calls nobody waits for anymore.
pub(crate) fn launched() {
    let started = ide_core::lane::UPKEEP.try_run(|| {
        if let Err(error) = renew(&target(), &ide_core::identity::identity().bundle_id) {
            ide_core::diag::report("renewing the terminal command", error);
        }
        if let Err(error) = ide_window_model::calls::request::clear_old(&calls_folder()) {
            ide_core::diag::report("clearing away old calls of the terminal command", error);
        }
    });
    if let Err(refused) = started {
        ide_core::diag::report("renewing the terminal command", format!("{refused:?}"));
    }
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
mod tests;
