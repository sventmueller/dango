//! The store two apps share (E536): a folder with every installed version, unchanged under its id, version and digest,
//! and beside them which app uses which.
//!
//! ```text
//! lock                                    held for each change, freed by the system when its holder ends
//! versions/<id>/<version>/<sha256>/       record.json and the files in package/
//! apps/<app>.json                         the versions an app chose; it stays when the app ends
//! running/<pid>-<start>-<n>.json          the versions a running process holds open
//! staging/<pid>-<start>-<random>/         what an installation unpacks, moved into versions/ when it is whole
//! ```
//!
//! A version is deleted once no app names it and no living process holds it. What a process left behind in `running`
//! and `staging` is told by its number and its start, which together name one process for good.

mod choices;
mod process;
mod record;

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use ide_core::{Cancel, LockRepairing, atomic_write, diag, file_lock};
use ide_process::private_dir::PrivateDir;

use crate::error::Error;
use crate::files::{self, Flush};
use crate::id::{ExtensionId, Key};
use crate::package::Package;
use choices::{Choice, Choices};
use process::{Process, Running};

pub use record::Origin;
pub(crate) use record::Record;

/// The store's folder beside the apps' own data folders; it names neither app.
const FOLDER: &str = "Editor Extensions";

/// How long a change waits for another one, which takes far less.
const PATIENCE: Duration = Duration::from_secs(10);

/// The folder in a version that holds the package itself.
const PACKAGE: &str = "package";

/// An app that uses the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// Its bundle id.
    pub id: String,
    /// What users call it, for the other app's questions.
    pub name: String,
}

impl App {
    /// The app this process is.
    pub fn current() -> App {
        let identity = ide_core::identity::identity();
        App {
            id: identity.bundle_id.clone(),
            name: identity.name.clone(),
        }
    }
}

/// Whether this app uses a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// Only another app chose it, or none.
    No,
    /// It is chosen but switched off.
    Off,
    On,
}

/// Another app that chose a version of an extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub app: App,
    pub key: Key,
    pub enabled: bool,
    /// Whether the app runs now.
    pub running: bool,
}

/// An installed version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub key: Key,
    /// What its manifest calls it.
    pub name: String,
    pub origin: Origin,
    /// When it was installed, in milliseconds since 1970.
    pub installed_at: u64,
    /// The digest of the archive it came in, for one from the gallery.
    pub archive_sha256: Option<String>,
    pub used: Use,
    pub others: Vec<User>,
}

/// What removing an extension did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    /// The versions that are gone from this Mac. One that is still open goes with a later [`Store::sweep`].
    pub deleted: Vec<Key>,
    /// The other apps that go on using the extension, for which its files stay.
    pub kept_for: Vec<User>,
}

/// The store as one app has it open. Every call waits for the disk and maybe for the other app, so none belongs on the
/// main thread.
#[derive(Debug)]
pub struct Store {
    root: PathBuf,
    app: App,
    process: Process,
    /// The file that says which versions this process holds.
    running: PathBuf,
    held: Mutex<Vec<(Key, Weak<()>)>>,
}

/// The lock, and what was taken out of the store under it. The fields are dropped in this order, so the lock is free
/// before the files are deleted.
struct Change {
    _lock: File,
    trash: Vec<PrivateDir>,
}

impl Store {
    /// The folder both apps use, beside their own in Application Support.
    pub fn shared_folder() -> PathBuf {
        ide_core::paths::data_dir().with_file_name(FOLDER)
    }

    /// Opens the store in `root` for `app`, making it if need be, and clears away what ended processes left.
    pub fn open(root: &Path, app: App) -> Result<Store, Error> {
        for folder in ["versions", "apps", "running", "staging"] {
            fs::create_dir_all(root.join(folder))?;
        }
        let process = Process::own();
        let store = Store {
            running: process.file_in(&root.join("running")),
            root: root.to_path_buf(),
            app,
            process,
            held: Mutex::default(),
        };
        let mut change = store.change()?;
        store.write_running()?;
        store.clear(&mut change)?;
        Ok(store)
    }

    /// All installed versions, whichever app installed them, by id and version.
    pub fn installed(&self) -> Result<Vec<Installed>, Error> {
        let own = Choices::read(&self.choices_file(&self.app))?;
        let users = self.users()?;
        let mut all = Vec::new();
        for key in self.keys()? {
            let record = match Record::read(&self.folder(&key)) {
                Ok(record) if record.key == key => record,
                Ok(record) => {
                    diag::report("extension record", format!("{key} is recorded as {}", record.key));
                    continue;
                }
                Err(error) => {
                    diag::report("extension record", format!("{key}: {error}"));
                    continue;
                }
            };
            all.push(Installed {
                used: match own.of(&key.id) {
                    Some(choice) if choice.key == key && choice.enabled => Use::On,
                    Some(choice) if choice.key == key => Use::Off,
                    _ => Use::No,
                },
                others: users.iter().filter(|user| user.key == key).cloned().collect(),
                key,
                name: record.name,
                origin: record.origin,
                installed_at: record.installed_at,
                archive_sha256: record.archive_sha256,
            });
        }
        all.sort_by(|a, b| {
            let order = |installed: &Installed| (installed.key.id.clone(), installed.key.version.order());
            order(a).cmp(&order(b)).then(a.installed_at.cmp(&b.installed_at))
        });
        Ok(all)
    }

    /// The other apps that use some version of `id`, for the question before removing it.
    pub fn used_by_others(&self, id: &ExtensionId) -> Result<Vec<User>, Error> {
        Ok(self.users()?.into_iter().filter(|user| user.key.id == *id).collect())
    }

    /// Makes the installed version `key` the one this app uses, switched on, once its files prove unchanged.
    pub fn activate(&self, key: &Key) -> Result<(), Error> {
        self.verify(key)?;
        let mut change = self.change()?;
        self.demand(key)?;
        self.choose(|choices| choices.set(key.clone(), Some(true)))?;
        self.tidy(&mut change);
        Ok(())
    }

    /// Switches the extension `id` on or off for this app; its files stay.
    pub fn set_enabled(&self, id: &ExtensionId, enabled: bool) -> Result<(), Error> {
        let _change = self.change()?;
        let mut choices = Choices::read(&self.choices_file(&self.app))?;
        let key = choices.of(id).map(|choice| choice.key.clone());
        choices.set(key.ok_or_else(|| Error::NotInstalled(id.to_string()))?, Some(enabled));
        choices.write(&self.choices_file(&self.app), &self.app)?;
        Ok(())
    }

    /// Takes the extension `id` from this app, and from the Mac unless another app uses it.
    pub fn remove(&self, id: &ExtensionId) -> Result<Removal, Error> {
        let mut change = self.change()?;
        self.choose(|choices| choices.forget(id))?;
        let deleted = self.sweep_under(&mut change)?;
        let kept_for = self.used_by_others(id)?;
        Ok(Removal {
            deleted: deleted.into_iter().filter(|key| key.id == *id).collect(),
            kept_for,
        })
    }

    /// The package `key`, once its files prove unchanged (E535). They stay as long as the package or a clone is held.
    pub fn package(&self, key: &Key) -> Result<Package, Error> {
        let lease = {
            let _change = self.change()?;
            self.demand(key)?;
            self.hold(key)?
        };
        self.verify(key)?;
        let package = Package::read(&self.folder(key).join(PACKAGE), Some(&key.id))?;
        Ok(package.leased(lease))
    }

    /// The versions this app has switched on, for [`Store::package`]. One that fails there stays the user's choice.
    pub fn enabled(&self) -> Result<Vec<Key>, Error> {
        let choices = Choices::read(&self.choices_file(&self.app))?;
        let enabled = choices.all().filter(|choice| choice.enabled);
        Ok(enabled.map(|choice| choice.key.clone()).collect())
    }

    /// Checks the files of `key` against the digest they were installed with.
    pub fn verify(&self, key: &Key) -> Result<(), Error> {
        self.demand(key)?;
        match files::digest(&self.folder(key).join(PACKAGE), Flush::No, &Cancel::new()) {
            Ok(found) if found == key.sha256 => Ok(()),
            Ok(_) | Err(Error::Refused(_)) => Err(Error::Damaged(key.clone())),
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => Err(Error::Damaged(key.clone())),
            Err(error) => Err(error),
        }
    }

    /// Deletes the versions nobody uses any more and what ended processes left; gives the versions.
    pub fn sweep(&self) -> Result<Vec<Key>, Error> {
        let mut change = self.change()?;
        self.clear(&mut change)
    }

    /// A new folder of this process in the store, on the same volume as the versions; it goes when it is dropped.
    pub(crate) fn staging(&self) -> Result<PrivateDir, Error> {
        Ok(PrivateDir::new_in(&self.root.join("staging"), &self.process.name())?)
    }

    /// Puts the checked package in `staged`'s folder `new/package` into the store as `record` says and makes it this
    /// app's version of the extension; until the last step the old one stays in use. One that was switched off stays
    /// off.
    pub(crate) fn commit(&self, staged: &PrivateDir, record: &Record) -> Result<(), Error> {
        let new = staged.path().join("new");
        record.write(&new)?;
        let target = self.folder(&record.key);
        let known = self.is_intact(&record.key)?;
        let mut change = self.change()?;
        // The other app may have put the same version there or taken it away since.
        if !(known && target.is_dir()) && !self.is_intact(&record.key)? {
            if target.is_dir() {
                fs::rename(&target, staged.path().join("damaged"))?;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(&new, &target)?;
        }
        self.choose(|choices| choices.set(record.key.clone(), None))?;
        self.tidy(&mut change);
        Ok(())
    }

    /// Whether `key` is installed with unchanged files.
    fn is_intact(&self, key: &Key) -> Result<bool, Error> {
        match self.verify(key) {
            Ok(()) => Ok(true),
            Err(Error::NotInstalled(_) | Error::Damaged(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn change(&self) -> Result<Change, Error> {
        match file_lock::take(&self.root.join("lock"), PATIENCE) {
            Ok(lock) => Ok(Change {
                _lock: lock,
                trash: Vec::new(),
            }),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Err(Error::Busy),
            Err(error) => Err(error.into()),
        }
    }

    fn folder(&self, key: &Key) -> PathBuf {
        let mut path = self.root.join("versions");
        path.extend([key.id.as_str(), key.version.as_str(), key.sha256.as_str()]);
        path
    }

    /// Fails unless `key` is installed.
    fn demand(&self, key: &Key) -> Result<(), Error> {
        if self.folder(key).is_dir() {
            Ok(())
        } else {
            Err(Error::NotInstalled(key.to_string()))
        }
    }

    /// The file with the choices of `app`, whose id is made fit for a file's name.
    fn choices_file(&self, app: &App) -> PathBuf {
        let safe = |c: char| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-') {
                c
            } else {
                '_'
            }
        };
        let name: String = app.id.chars().map(safe).collect();
        self.root.join("apps").join(format!("{name}.json"))
    }

    /// Changes this app's choices, under the lock.
    fn choose(&self, change: impl FnOnce(&mut Choices)) -> Result<(), Error> {
        let file = self.choices_file(&self.app);
        let mut choices = Choices::read(&file)?;
        change(&mut choices);
        Ok(choices.write(&file, &self.app)?)
    }

    /// The choices of the other apps.
    fn users(&self) -> Result<Vec<User>, Error> {
        let running: HashSet<String> = self.living()?.into_iter().map(|running| running.app).collect();
        let own = self.choices_file(&self.app);
        let mut users = Vec::new();
        for file in atomic_write::json_files(&self.root.join("apps"))? {
            if file == own {
                continue;
            }
            let choices = Choices::read(&file)?;
            let app = choices.app();
            users.extend(choices.all().map(|Choice { key, enabled, .. }| User {
                running: running.contains(&app.id),
                app: app.clone(),
                key: key.clone(),
                enabled: *enabled,
            }));
        }
        Ok(users)
    }

    /// The keys of all versions in the store; a folder of another name is none.
    fn keys(&self) -> Result<Vec<Key>, Error> {
        record::keys(&self.root.join("versions")).map_err(Error::Io)
    }

    fn held(&self) -> MutexGuard<'_, Vec<(Key, Weak<()>)>> {
        self.held.lock_repairing("the extensions in use", |held| {
            held.retain(|(_, lease)| lease.strong_count() > 0);
        })
    }

    /// Notes that this process uses `key`, under the lock.
    fn hold(&self, key: &Key) -> Result<Arc<()>, Error> {
        let known = {
            let held = self.held();
            held.iter()
                .filter(|(own, _)| own == key)
                .find_map(|(_, lease)| lease.upgrade())
        };
        if let Some(lease) = known {
            return Ok(lease);
        }
        let lease = Arc::new(());
        self.held().push((key.clone(), Arc::downgrade(&lease)));
        self.write_running()?;
        Ok(lease)
    }

    /// Writes which versions this process still holds, under the lock.
    fn write_running(&self) -> Result<(), Error> {
        let held = {
            let mut held = self.held();
            held.retain(|(_, lease)| lease.strong_count() > 0);
            held.iter().map(|(key, _)| key.clone()).collect()
        };
        let running = Running {
            app: self.app.id.clone(),
            process: self.process,
            held,
        };
        Ok(atomic_write::write_json(&self.running, &running)?)
    }

    /// The processes that have the store open.
    fn living(&self) -> Result<Vec<Running>, Error> {
        let mut living = Vec::new();
        for file in atomic_write::json_files(&self.root.join("running"))? {
            if let Some(running) = Running::read(&file)?
                && running.process.is_alive()
            {
                living.push(running);
            }
        }
        Ok(living)
    }

    /// Clears away what ended processes left, then what nobody uses, under the lock.
    fn clear(&self, change: &mut Change) -> Result<Vec<Key>, Error> {
        for folder in ["running", "staging"] {
            for entry in fs::read_dir(self.root.join(folder))? {
                let entry = entry?;
                let owner = Process::named(&entry.file_name().to_string_lossy());
                if owner.is_some_and(|owner| !owner.is_alive()) {
                    remove(&entry.path())?;
                }
            }
        }
        self.sweep_under(change)
    }

    /// Sweeps after a change that is done already, so a failure is only reported; the next sweep makes up for it.
    fn tidy(&self, change: &mut Change) {
        if let Err(error) = self.sweep_under(change) {
            diag::report("extensions sweep", error);
        }
    }

    /// Takes the versions nobody uses out of the store, under the lock. Where one app's choices cannot be read nothing
    /// goes, since nobody knows what it uses.
    fn sweep_under(&self, change: &mut Change) -> Result<Vec<Key>, Error> {
        self.write_running()?;
        let used = match self.used() {
            Ok(used) => used,
            Err(error) => {
                diag::report("extensions kept", error);
                return Ok(Vec::new());
            }
        };
        let mut deleted = Vec::new();
        for key in self.keys()? {
            if used.contains(&key) {
                continue;
            }
            let trash = self.staging()?;
            fs::rename(self.folder(&key), trash.path().join("deleted"))?;
            change.trash.push(trash);
            deleted.push(key);
        }
        Ok(deleted)
    }

    /// The versions an app chose or a living process holds.
    fn used(&self) -> Result<HashSet<Key>, Error> {
        let mut used: HashSet<Key> = self.users()?.into_iter().map(|user| user.key).collect();
        let own = Choices::read(&self.choices_file(&self.app))?;
        used.extend(own.all().map(|choice| choice.key.clone()));
        used.extend(self.living()?.into_iter().flat_map(|running| running.held));
        Ok(used)
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // The packages it handed out may outlive it, and then the file has to name them until the process ends.
        let held = self.held();
        if held.iter().all(|(_, lease)| lease.strong_count() == 0) {
            let _ = fs::remove_file(&self.running);
        }
    }
}

/// Removes the file or folder at `path`.
fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests;
