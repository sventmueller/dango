//! Who hears of the writes of the settings and the state.

use std::io;
use std::path::Path;

use crate::sync::LockIgnoringPoison;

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
    LISTENERS.lock_ignoring_poison().push(listener);
}

fn listeners() -> Vec<Listener> {
    LISTENERS.lock_ignoring_poison().clone()
}

pub(crate) fn changed(path: &Path, names: &[String]) {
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
