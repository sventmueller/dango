//! This Mac's side of the settings sync (B28, E112–E114), without the app: the settings file's values and a shortcut
//! per command of `keybindings.json`, the files of the shared folder a round reads and writes, and this Mac's id. A file
//! that cannot be read holds nothing the sync may conclude from: its settings wait, neither announced to the other Macs
//! as removed nor changed by them, until it can be read again (E508). How a file in iCloud Drive is read and written is
//! the app's.

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use ide_core::explain::{Explain, Explained};
use ide_core::settings::Settings;
use ide_settings_sync::{DeviceFile, Inputs, Round};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use splat_i18n::{t, tf};

/// The prefix of a shortcut of `keybindings.json` among the synced settings, one per command.
pub const SHORTCUT: &str = "keybinding:";

/// A setting another Mac changed, by its name in the settings file or its command: its value, `None` for its default.
pub type Change = (String, Option<Value>);

/// This Mac's side of a round.
#[derive(Default)]
pub struct Local {
    pub values: Map<String, Value>,
    /// Why the settings file's values are unknown.
    pub settings: Option<String>,
    /// Why the shortcuts are unknown.
    pub shortcuts: Option<String>,
}

impl Local {
    pub fn read(settings: &Settings, keybindings: &Path) -> Local {
        let mut local = Local::default();
        match settings.problems().first() {
            None => local.values = settings.user_values(),
            Some((path, locked)) => {
                local.settings = Some(tf("{}: {}", &[&path.display().to_string(), &locked.explain()]));
            }
        }
        match read_shortcuts(keybindings) {
            Ok(shortcuts) => {
                for (command, key) in shortcuts {
                    local.values.insert(format!("{SHORTCUT}{command}"), key);
                }
            }
            Err(why) => local.shortcuts = Some(why.0),
        }
        local
    }

    /// Whether the setting `name`, which `is_shared` between the user's Macs, takes part in the round.
    pub fn shares(&self, name: &str, is_shared: impl Fn(&str) -> bool) -> bool {
        if name.starts_with(SHORTCUT) {
            self.shortcuts.is_none()
        } else {
            self.settings.is_none() && is_shared(name)
        }
    }

    /// Why a part of the settings waits.
    pub fn waits(&self) -> Option<&String> {
        self.settings.as_ref().or(self.shortcuts.as_ref())
    }
}

/// The shortcuts in the file at `path`, none without a file; why when there is one that cannot be read.
fn read_shortcuts(path: &Path) -> Result<Map<String, Value>, Explained> {
    match ide_keymap::read_entries(path) {
        Ok(shortcuts) => Ok(shortcuts.unwrap_or_default()),
        Err(error) => {
            let why = Explained::of(&error);
            error.migrated().ok_or(why)
        }
    }
}

/// Makes `changes` in the shortcuts' file at `path`; why when it cannot be read or written, which then stays as it is.
fn apply_shortcuts(path: &Path, changes: &[Change]) -> Result<(), Explained> {
    let mut shortcuts = read_shortcuts(path)?;
    for (command, key) in changes {
        match key {
            Some(key) => drop(shortcuts.insert(command.clone(), key.clone())),
            None => drop(shortcuts.remove(command)),
        }
    }
    ide_keymap::write_entries(path, &shortcuts).map_err(|error| Explained::of(&error))
}

/// Takes those of `changes` out of `round` that the settings of `stored` do not show.
pub fn confirm(round: &mut Round, changes: &[Change], stored: &Settings) {
    let values = stored.user_values();
    for (name, value) in changes {
        if values.get(name) != value.as_ref() {
            round.not_applied(name);
        }
    }
}

/// Those of `changes` whose setting still has the value in `now` that the round `read`; one changed on this Mac since is
/// the newer one, so it is taken out of `round`, and the next round announces it.
pub fn still_due(
    round: &mut Round,
    changes: Vec<Change>,
    read: &Map<String, Value>,
    now: &Map<String, Value>,
) -> Vec<Change> {
    let (due, changed): (Vec<Change>, Vec<Change>) =
        (changes.into_iter()).partition(|(name, _)| read.get(name) == now.get(name));
    for (name, _) in &changed {
        round.not_applied(name);
    }
    due
}

/// Waits until the settings changed so far are on the disk or were given up, for `limit` at most; not on the main
/// thread.
pub fn written_within(limit: Duration) {
    let until = Instant::now() + limit;
    while !ide_core::settings::all_written() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The id kept in the file at `path` for the Mac whose hardware is `machine`, of which only a hash is kept beside it. An
/// id without that hash or with another one may have come from another Mac with the data folder, and two Macs with one
/// id would write one file, so a new one takes its place. One that cannot be read or kept is an error, since every new
/// id leaves a file in the shared folder that stands for a Mac which does not exist.
pub fn device_id_in(path: &Path, machine: &str) -> Result<String, SyncError> {
    let machine: String = Sha256::digest(machine).iter().map(|b| format!("{b:02x}")).collect();
    let beside = path.with_extension("machine");
    let (kept, known) = (read_line(path)?, read_line(&beside)?);
    if let Some(id) = kept.filter(|_| known.as_ref() == Some(&machine)) {
        return Ok(id);
    }
    let mut bytes = [0u8; 8];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| std::io::Read::read_exact(&mut random, &mut bytes))
        .map_err(SyncError::Io)?;
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    // In this order a crash between the two leaves an id that is replaced once more, never another Mac's.
    ide_core::atomic_write::write(path, id.as_bytes()).map_err(SyncError::Io)?;
    ide_core::atomic_write::write(&beside, machine.as_bytes()).map_err(SyncError::Io)?;
    Ok(id)
}

/// The text of the file at `path` without the space around it; `None` without one or when it is empty.
fn read_line(path: &Path) -> Result<Option<String>, SyncError> {
    let bytes = ide_core::atomic_write::read(path).map_err(SyncError::Io)?;
    Ok(bytes
        .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string())
        .filter(|text| !text.is_empty()))
}

/// Why a round of syncing did not finish.
#[derive(Debug)]
pub enum SyncError {
    TimedOut,
    Io(std::io::Error),
    Encode(serde_json::Error),
    /// The file coordinator refused, in the system's words.
    Coordinator(String),
    /// The coordinator never handed the file over.
    NotRead,
    NotWritten,
    NoThread(ide_core::explain::Explained),
    /// A file of this Mac cannot be read, and the sync has not taken stock of its settings yet.
    Waits(String),
}

impl Explain for SyncError {
    fn explain(&self) -> String {
        match self {
            SyncError::TimedOut => t("iCloud Drive hat nicht rechtzeitig geantwortet").to_string(),
            SyncError::Io(error) => error.explain(),
            SyncError::Encode(error) => error.to_string(),
            SyncError::Coordinator(why) => why.clone(),
            SyncError::NotRead => t("iCloud Drive hat die Datei nicht zum Lesen freigegeben").to_string(),
            SyncError::NotWritten => t("iCloud Drive hat die Datei nicht zum Schreiben freigegeben").to_string(),
            SyncError::NoThread(why) => why.explain(),
            SyncError::Waits(why) => why.clone(),
        }
    }
}

/// What a round decided, before anything of it is applied or written.
#[derive(Debug)]
pub struct Decided {
    pub round: Round,
    /// This Mac's file as it is.
    pub written: Option<Vec<u8>>,
    /// Why a part of this Mac's settings waits.
    pub waits: Option<String>,
    /// Why the shortcuts wait, for the user to hear once.
    pub shortcuts: Option<String>,
}

/// Decides a round of the Mac `device`, which holds `local`, over the files in `folder`, each read with `read`;
/// `is_shared` says which settings the Macs share.
pub fn round_in(
    folder: &Path,
    device: &str,
    local: &Local,
    is_shared: impl Fn(&str) -> bool,
    read: impl Fn(&Path) -> Result<Vec<u8>, SyncError>,
) -> Result<Decided, SyncError> {
    let mut own = None;
    let mut written = None;
    let mut others = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(SyncError::Io)? {
        let path = entry.map_err(SyncError::Io)?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let bytes = match read(&path) {
            Ok(bytes) => bytes,
            // Without its own file this Mac would start over and let the others' values win over its own.
            Err(error) if path.file_stem().is_some_and(|stem| stem == device) => return Err(error),
            Err(error) => {
                ide_core::diag::report("reading a file of the settings sync", error.explain());
                continue;
            }
        };
        let Ok(file) = serde_json::from_slice::<DeviceFile>(&bytes) else {
            ide_core::diag::report("reading a file of the settings sync", path.display());
            continue;
        };
        if file.device == device {
            own = Some(file);
            written = Some(bytes);
        } else {
            others.push(file);
        }
    }
    // The first round gives what this Mac has the lowest clock, which what is unknown now would never get.
    if own.is_none()
        && let Some(why) = local.waits()
    {
        return Err(SyncError::Waits(why.clone()));
    }
    let shared = |name: &str| local.shares(name, &is_shared);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let inputs = Inputs {
        device,
        others: &others,
        local: &local.values,
        shared: &shared,
        schema: Settings::schema_version(),
        migrate: &Settings::migrate_values,
        now,
    };
    Ok(Decided {
        round: ide_settings_sync::round(own, &inputs),
        written,
        waits: local.waits().cloned(),
        shortcuts: local.shortcuts.clone(),
    })
}

/// Writes this Mac's file `own` into `folder` with `write` unless it is what `written` has: the folder's presenter hears this app's
/// own writes too, so an unchanged file written again would ask for the next round and keep the sync going every
/// second.
pub fn write_own(
    folder: &Path,
    own: &DeviceFile,
    written: Option<&[u8]>,
    write: impl FnOnce(&Path, &[u8]) -> Result<(), SyncError>,
) -> Result<(), SyncError> {
    let bytes = serde_json::to_vec_pretty(own).map_err(SyncError::Encode)?;
    if written == Some(bytes.as_slice()) {
        return Ok(());
    }
    write(&folder.join(format!("{}.json", own.device)), &bytes)
}

/// Puts `shortcuts` into the shortcuts' file at `path`; if that fails, takes them out of `round` and says why.
pub fn take_shortcuts(path: &Path, round: &mut Round, shortcuts: &[Change]) -> Result<(), Explained> {
    if shortcuts.is_empty() {
        return Ok(());
    }
    apply_shortcuts(path, shortcuts).inspect_err(|why| {
        ide_core::diag::report("taking over synced shortcuts", why);
        for (command, _) in shortcuts {
            round.not_applied(&format!("{SHORTCUT}{command}"));
        }
    })
}

#[cfg(test)]
mod tests;
