//! Settings in two layers — the user's, and a project's where a setting allows it — and the app's own state, such as
//! the recently opened folders.

use std::io;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::paths;
use crate::store::{Migration, Store};

pub use crate::store::Locked;

/// The migrations of the settings file, in order; see `store::migrate`.
const SETTINGS_MIGRATIONS: &[Migration] = &[];

const STATE_MIGRATIONS: &[Migration] = &[];

/// Where a setting may be set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Only in the user's settings.
    User,
    /// In the user's settings, and in a project's, which wins there.
    Project,
}

/// Whether a setting of the user follows them to their other Macs (E113).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sharing {
    /// The same on every Mac of the user.
    Shared,
    /// Kept on this Mac: paths, local addresses, consents and reminders.
    PerMac,
}

/// A setting as the registry of every setting knows it, whatever its type: the app gathers those of every crate, and
/// the sync takes along the ones it marks shared (E113).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Declared {
    /// The name in the JSON file.
    pub name: &'static str,
    /// Where it may be set.
    pub(crate) scope: Scope,
    /// Whether it follows the user to their other Macs.
    pub sync: Sharing,
}

/// A named setting of type `T` with its default.
pub struct Key<T> {
    /// The name in the JSON file.
    pub(crate) name: &'static str,
    /// Where it may be set.
    pub(crate) scope: Scope,
    /// Whether it follows the user to their other Macs.
    pub(crate) sync: Sharing,
    default: fn() -> T,
    kind: PhantomData<fn() -> T>,
}

impl<T> Key<T> {
    /// A setting only the user sets.
    pub const fn user(name: &'static str, sync: Sharing, default: fn() -> T) -> Key<T> {
        Key {
            name,
            scope: Scope::User,
            sync,
            default,
            kind: PhantomData,
        }
    }

    /// A setting a project may set for itself.
    pub const fn project(name: &'static str, sync: Sharing, default: fn() -> T) -> Key<T> {
        Key {
            name,
            scope: Scope::Project,
            sync,
            default,
            kind: PhantomData,
        }
    }

    /// The setting as the registry of every setting knows it.
    pub const fn declared(&self) -> Declared {
        Declared {
            name: self.name,
            scope: self.scope,
            sync: self.sync,
        }
    }

    pub fn default_value(&self) -> T {
        (self.default)()
    }
}

/// The settings many crates read; those of one feature are declared by its crate.
pub mod keys {
    use super::{Declared, Key, Sharing};

    /// The settings this crate declares, for the app's registry of every setting.
    pub const SETTINGS: &[Declared] = &[FONT_SIZE.declared()];

    /// The size of text in editors and terminals, in points.
    pub const FONT_SIZE: Key<f64> = Key::project("fontSize", Sharing::Shared, || 13.0);
}

/// Why a setting could not be set for the project.
#[cfg(test)]
#[derive(Debug)]
pub(crate) enum SetError {
    /// The setting, by name, is the user's only.
    UserOnly(&'static str),
    /// No project is open.
    NoProject,
    /// The value has no JSON form.
    Encode(serde_json::Error),
    /// The project's settings file could not be written.
    Write(io::Error),
}

#[cfg(test)]
impl std::fmt::Display for SetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SetError::UserOnly(name) => write!(f, "{name} is set by the user only"),
            SetError::NoProject => f.write_str("no project is open"),
            SetError::Encode(error) => write!(f, "the value has no JSON form: {error}"),
            SetError::Write(error) => error.fmt(f),
        }
    }
}

#[cfg(test)]
impl std::error::Error for SetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SetError::Encode(error) => Some(error),
            SetError::Write(error) => Some(error),
            SetError::UserOnly(_) | SetError::NoProject => None,
        }
    }
}

/// What the state file holds.
pub mod remembered {
    use std::path::PathBuf;

    use super::StateKey;

    /// The folders that were open when the app last quit.
    pub const OPEN_PROJECTS: StateKey<Vec<PathBuf>> = StateKey::new("openProjects", Vec::new);

    /// Recently opened folders, the latest first.
    pub const RECENT_PROJECTS: StateKey<Vec<PathBuf>> = StateKey::new("recentProjects", Vec::new);
}

type OnChange = dyn Fn(&Path, &[String]) + Send + Sync;
type OnUnwritten = dyn Fn(&Path, &[String], &io::Error) + Send + Sync;

/// What hears of the settings' writes.
#[derive(Clone)]
enum Listener {
    Changed(std::sync::Arc<OnChange>),
    Unwritten(std::sync::Arc<OnUnwritten>),
}

static LISTENERS: std::sync::Mutex<Vec<Listener>> = std::sync::Mutex::new(Vec::new());

/// Calls `listener` with the settings file and the names of the settings after every write of a setting, on the
/// thread that wrote it.
pub fn on_change(listener: impl Fn(&Path, &[String]) + Send + Sync + 'static) {
    listen(Listener::Changed(std::sync::Arc::new(listener)));
}

/// Calls `listener` when changes of the user's settings or state that were taken at once did not reach the disk
/// afterwards: with the file, the names that hold what the file has again, and why; on the thread that wrote.
pub fn on_unwritten(listener: impl Fn(&Path, &[String], &io::Error) + Send + Sync + 'static) {
    listen(Listener::Unwritten(std::sync::Arc::new(listener)));
}

fn listen(listener: Listener) {
    use crate::sync::LockIgnoringPoison;
    LISTENERS.lock_ignoring_poison().push(listener);
}

fn listeners() -> Vec<Listener> {
    use crate::sync::LockIgnoringPoison;
    LISTENERS.lock_ignoring_poison().clone()
}

fn changed(path: &Path, names: &[String]) {
    for listener in listeners() {
        if let Listener::Changed(listener) = listener {
            listener(path, names);
        }
    }
}

pub(crate) fn unwritten(path: &Path, names: &[String], error: &io::Error) {
    for listener in listeners() {
        if let Listener::Unwritten(listener) = listener {
            listener(path, names, error);
        }
    }
}

/// Whether every change of the user's settings and state is on disk, which the upkeep lane writes after the change
/// returned; a quit waits for it.
pub fn all_written() -> bool {
    crate::store::all_written()
}

/// A folder whose changes from outside the app a watcher reports through [`changed_outside`] while this lives: the
/// settings, state and layout files below it are then not looked at again on every load, only once reported changed.
#[must_use = "dropping it stops trusting the watcher at once"]
pub struct Watched {
    /// `None` when the folder's name has links in it, as then the files' names differ from those the watcher reports.
    root: Option<PathBuf>,
}

impl Watched {
    /// Trusts the watcher of `root`, whose reports name paths with links resolved, from now on.
    pub fn new(root: &Path) -> Watched {
        let resolved = root.canonicalize().is_ok_and(|resolved| resolved == root);
        if resolved {
            crate::store::watch(root);
        }
        Watched {
            root: resolved.then(|| root.to_path_buf()),
        }
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        if let Some(root) = &self.root {
            crate::store::unwatch(root);
        }
    }
}

/// The files or folders at `paths` changed from outside the app, as a watcher of a [`Watched`] folder reports: the
/// stores of the files at or below them read them again. Looks at the files, so it belongs on the watcher's thread.
pub fn changed_outside(paths: &[&Path]) {
    crate::store::changed_outside(paths);
}

/// How many folders the recent list keeps.
pub(crate) const RECENT_LIMIT: usize = 12;

/// The user's settings and, inside a project, the project's.
#[derive(Debug, Clone)]
pub struct Settings {
    user: Store,
    project: Option<Store>,
}

impl Settings {
    /// The user's settings from `path`.
    pub fn load(path: PathBuf) -> Settings {
        Settings {
            user: Store::load(path, SETTINGS_MIGRATIONS),
            project: None,
        }
    }

    /// The user's settings from the app's data folder; a change returns before it is on disk (see [`all_written`]),
    /// and [`on_unwritten`] tells when it does not get there.
    pub fn load_user() -> Settings {
        Settings {
            user: Store::load_behind(paths::data_dir().join("settings.json"), SETTINGS_MIGRATIONS),
            project: None,
        }
    }

    /// These settings inside the project at `root`.
    #[must_use]
    pub fn in_project(mut self, root: &Path) -> Settings {
        self.project = Some(Store::load(Settings::project_file(root), SETTINGS_MIGRATIONS));
        self
    }

    /// The file of the settings of the project at `root`.
    pub fn project_file(root: &Path) -> PathBuf {
        paths::project_dir(root).join("settings.json")
    }

    /// The value of `key`: the project's where allowed, else the user's, else the default. A value of the wrong type
    /// counts as unset.
    pub fn get<T: DeserializeOwned>(&self, key: &Key<T>) -> T {
        let project = match key.scope {
            Scope::Project => self.project.as_ref().and_then(|p| p.get(key.name)),
            Scope::User => None,
        };
        project
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .or_else(|| {
                self.user
                    .get(key.name)
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
            })
            .unwrap_or_else(|| key.default_value())
    }

    /// Sets `key` in the user's settings and writes them.
    pub fn set<T: Serialize>(&mut self, key: &Key<T>, value: &T) -> io::Result<()> {
        let value = serde_json::to_value(value).map_err(io::Error::other)?;
        self.set_value(key.name, value)
    }

    /// Sets the user's setting `name` to `value` as it is stored, and writes them.
    pub fn set_value(&mut self, name: &str, value: serde_json::Value) -> io::Result<()> {
        self.user.set(name, value, SETTINGS_MIGRATIONS)?;
        changed(self.user.path(), &[name.to_string()]);
        Ok(())
    }

    /// Takes the user's setting `name` out, so that it falls back to its default, and writes them.
    pub fn remove(&mut self, name: &str) -> io::Result<()> {
        self.user.remove(name, SETTINGS_MIGRATIONS)?;
        changed(self.user.path(), &[name.to_string()]);
        Ok(())
    }

    /// The user's settings as they are stored, by name, without the file's version.
    pub fn user_values(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut values = self.user.values().clone();
        values.remove("version");
        values
    }

    /// The version the settings file has after its migrations, which a synced copy carries (E114).
    pub fn schema_version() -> u64 {
        1 + SETTINGS_MIGRATIONS.len() as u64
    }

    /// Brings `values` of an older schema `version` to the current one with the settings' migrations.
    pub fn migrate_values(values: &mut serde_json::Map<String, serde_json::Value>, version: u64) {
        crate::store::migrate_from(values, version, SETTINGS_MIGRATIONS);
    }

    /// Sets `key` in the project's settings and writes them.
    #[cfg(test)]
    pub(crate) fn set_for_project<T: Serialize>(&mut self, key: &Key<T>, value: &T) -> Result<(), SetError> {
        if key.scope != Scope::Project {
            return Err(SetError::UserOnly(key.name));
        }
        let project = self.project.as_mut().ok_or(SetError::NoProject)?;
        let value = serde_json::to_value(value).map_err(SetError::Encode)?;
        project
            .set(key.name, value, SETTINGS_MIGRATIONS)
            .map_err(SetError::Write)
    }

    /// Settings files that are not written, and why: one the user should look at.
    pub fn problems(&self) -> Vec<(PathBuf, Locked)> {
        [Some(&self.user), self.project.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|store| store.locked().map(|locked| (store.path().to_path_buf(), locked)))
            .collect()
    }
}

/// A named entry of the app's state file with its default; never synced to other Macs.
pub struct StateKey<T> {
    /// The name in the JSON file.
    pub(crate) name: &'static str,
    default: fn() -> T,
    kind: PhantomData<fn() -> T>,
}

impl<T> StateKey<T> {
    pub const fn new(name: &'static str, default: fn() -> T) -> StateKey<T> {
        StateKey {
            name,
            default,
            kind: PhantomData,
        }
    }
}

/// What the app remembers between runs that the user does not set: open and recent folders.
#[derive(Debug, Clone)]
pub struct State {
    store: Store,
}

impl State {
    /// The state kept in the file `path`.
    pub fn load(path: PathBuf) -> State {
        State {
            store: Store::load(path, STATE_MIGRATIONS),
        }
    }

    /// The state from the app's data folder; a change returns before it is on disk (see [`all_written`]).
    pub fn load_user() -> State {
        State {
            store: Store::load_behind(paths::data_dir().join("state.json"), STATE_MIGRATIONS),
        }
    }

    pub fn get<T: DeserializeOwned>(&self, key: &StateKey<T>) -> T {
        self.store
            .get(key.name)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_else(|| (key.default)())
    }

    /// Sets `key` and writes the state.
    pub fn set<T: Serialize>(&mut self, key: &StateKey<T>, value: &T) -> io::Result<()> {
        let value = serde_json::to_value(value).map_err(io::Error::other)?;
        self.store.set(key.name, value, STATE_MIGRATIONS)
    }

    /// Puts `folder` first in the recent folders.
    pub fn note_recent(&mut self, folder: &Path) -> io::Result<()> {
        let mut recent = self.get(&remembered::RECENT_PROJECTS);
        recent.retain(|p| p != folder);
        recent.insert(0, folder.to_path_buf());
        recent.truncate(RECENT_LIMIT);
        self.set(&remembered::RECENT_PROJECTS, &recent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::scratch;

    const USER_ONLY: Key<bool> = Key::user("userOnly", Sharing::Shared, || true);

    #[test]
    fn a_project_wins_only_where_the_setting_allows_it() {
        let dir = scratch("layers");
        let root = dir.join("project");
        let project_settings = root.join(&crate::identity::identity().project_dir);
        std::fs::create_dir_all(&project_settings).unwrap();
        std::fs::write(
            project_settings.join("settings.json"),
            r#"{"fontSize": 15, "userOnly": false}"#,
        )
        .unwrap();
        let mut settings = Settings::load(dir.join("user.json")).in_project(&root);
        assert_eq!(settings.get(&keys::FONT_SIZE), 15.0);
        assert!(settings.get(&USER_ONLY), "a user-only setting ignores the project");
        settings.set(&keys::FONT_SIZE, &11.0).unwrap();
        assert_eq!(settings.get(&keys::FONT_SIZE), 15.0, "the project still wins");
        assert!(matches!(
            settings.set_for_project(&USER_ONLY, &false),
            Err(SetError::UserOnly("userOnly"))
        ));
        assert!(matches!(
            Settings::load(dir.join("user.json")).set_for_project(&keys::FONT_SIZE, &13.0),
            Err(SetError::NoProject)
        ));
    }

    #[test]
    fn a_value_of_the_wrong_type_counts_as_unset() {
        let dir = scratch("wrong-type");
        std::fs::write(dir.join("user.json"), r#"{"fontSize": "large"}"#).unwrap();
        let settings = Settings::load(dir.join("user.json"));
        assert_eq!(settings.get(&keys::FONT_SIZE), keys::FONT_SIZE.default_value());
    }

    #[test]
    fn a_damaged_settings_file_is_reported() {
        let dir = scratch("problems");
        std::fs::write(dir.join("user.json"), "[1, 2").unwrap();
        let settings = Settings::load(dir.join("user.json"));
        assert_eq!(settings.problems(), vec![(dir.join("user.json"), Locked::Damaged)]);
    }

    #[test]
    fn recent_folders_are_unique_latest_first_and_limited() {
        let dir = scratch("recent");
        let mut state = State::load(dir.join("state.json"));
        for n in 0..=RECENT_LIMIT {
            state.note_recent(Path::new(&format!("/p/{n}"))).unwrap();
        }
        state.note_recent(Path::new("/p/3")).unwrap();
        let recent = State::load(dir.join("state.json")).get(&remembered::RECENT_PROJECTS);
        assert_eq!(recent.len(), RECENT_LIMIT);
        assert_eq!(recent[0], Path::new("/p/3"));
        assert_eq!(recent.iter().filter(|p| *p == Path::new("/p/3")).count(), 1);
    }
}
