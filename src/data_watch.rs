//! The app's data folder watched, so that loading the settings and the state answers from their snapshot without a
//! `stat`, and a change from outside, such as the user editing `settings.json`, is read again once reported (SN-B3).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ide_core::settings::Watched;
use ide_project::{WatchEvent, Watcher};

use crate::context::AppContext;

/// The watcher of the data folder, while it runs.
#[derive(Default)]
pub(crate) struct DataWatch {
    running: RefCell<Option<(Watcher, Watched)>>,
}

/// Starts watching the data folder; without a watcher every load asks the files' stamps, as before.
pub(crate) fn start(cx: &AppContext) {
    let folder = ide_core::paths::data_dir();
    let heard = folder.clone();
    match Watcher::start_narrow(&folder, move |event| changed(&heard, &event)) {
        Ok(watcher) => {
            *cx.data_watch().running.borrow_mut() = Some((watcher, Watched::new(&folder)));
        }
        // Before the first write of a new install the folder does not exist yet; loads then ask the stamps.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => crate::diag::report("watching the data folder", error),
    }
}

/// Hands what a watcher of `root` reports to the stores, on the watcher's thread.
pub(crate) fn changed(root: &Path, event: &WatchEvent) {
    match event {
        WatchEvent::Changed(changes) => {
            let paths: Vec<&Path> = changes
                .files
                .keys()
                .chain(&changes.dirs)
                .chain(&changes.subtrees)
                .map(PathBuf::as_path)
                .collect();
            if !paths.is_empty() {
                ide_core::settings::changed_outside(&paths);
            }
        }
        WatchEvent::Rescan(_) => ide_core::settings::changed_outside(&[root]),
    }
}
