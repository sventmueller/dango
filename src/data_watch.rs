//! The app's data folder watched, so that loading the settings and the state answers from their snapshot without a
//! `stat`, and a change from outside, such as the user editing `settings.json`, is read again once reported (SN-B3).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ide_core::settings::{Settings, State, Watched};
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
    let (shortcuts, back) = (folder.join("keybindings.json"), cx.back());
    let watched = Watcher::start_narrow(&folder, move |event| {
        changed(&heard, &event);
        if touches(&event, &shortcuts) {
            let back = back.clone();
            crate::util::main_soon(move || {
                back.with(|cx| crate::settings_sync::keybindings_changed(cx));
            });
        }
    });
    match watched {
        Ok(watcher) => {
            *cx.data_watch().running.borrow_mut() = Some((watcher, Watched::new(&folder)));
            // Watching forgets what was read before, which the main thread then finds in memory again.
            let warmed = ide_core::lane::UPKEEP.try_run(|| {
                let _ = (Settings::load_user(), State::load_user());
            });
            if let Err(refused) = warmed {
                crate::diag::report("reading the settings and the state", format!("{refused:?}"));
            }
        }
        // Before the first write of a new install the folder does not exist yet; loads then ask the stamps.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => crate::diag::report("watching the data folder", error),
    }
}

/// Whether `event` may be about the file at `path`.
fn touches(event: &WatchEvent, path: &Path) -> bool {
    match event {
        WatchEvent::Changed(changes) => {
            changes.files.contains_key(path)
                || changes
                    .dirs
                    .iter()
                    .chain(&changes.subtrees)
                    .any(|folder| path.starts_with(folder))
        }
        WatchEvent::Rescan(_) => true,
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
