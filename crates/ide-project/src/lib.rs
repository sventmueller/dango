//! A project folder without a window: its tree read one folder at a time, changes on disk, its files as quick open
//! finds them, project search and replace, the `.editorconfig` settings of its files and whether the user trusts it.
//!
//! The watcher and quick open run threads of their own and answer through callbacks; everything else blocks and
//! belongs on a background thread. Long work takes a [`Cancel`] and has a limit.
//!
//! `search_panel` and [`files_panel`] are what the app's search and files panels decide without AppKit. The feature
//! `search` brings the project search, its panel and replace, `prettier` Prettier as a formatter.
//!
//! [`tasks`] reads the tasks a project or the user names (E374); [`variables`] fills in `${file}` and its kind for them
//! and for launch configurations, both written as JSON with comments ([`jsonc`]).

#![forbid(unsafe_code)]

pub mod editorconfig;
pub mod file_list;
pub mod files_panel;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
pub mod fuzzy;
pub mod index;
pub mod jsonc;
pub mod open_files;
pub mod order;
#[cfg(feature = "prettier")]
pub mod prettier;
pub mod prewarm;
#[cfg(feature = "search")]
pub mod replace;
#[cfg(feature = "search")]
pub mod search;
#[cfg(feature = "search")]
pub mod search_panel;
pub mod site;
pub mod tasks;
pub mod tree;
pub mod trust;
pub mod variables;
pub mod watch;

mod by_stamp;
mod changes;
mod git_index;
mod rules;
#[cfg(feature = "search")]
mod text;

pub use index::{FileIndex, Hit, Indexed, QuickOpen};
#[cfg(feature = "search")]
pub use replace::{Replacement, replacements};
#[cfg(feature = "search")]
pub use search::{FileResult, LineResult, Preview, SearchError, SearchOptions, Summary, search, search_with};
pub use tree::{Entry, Kind, Tree, TreeOptions};
pub use trust::TrustStore;
pub use watch::{Changes, FileChange, RescanReason, WatchEvent, Watcher};

pub use ide_core::Cancel;

#[cfg(test)]
pub(crate) mod testing {
    use std::path::Path;

    pub(crate) use ide_core::testing::scratch;

    /// Writes `content` to `root/relative`, creating the folders on the way.
    pub(crate) fn write(root: &Path, relative: &str, content: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    /// Runs `git args` in `root` with a name and address for commits, and fails the test if git does.
    pub(crate) fn git(root: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
            .args(args)
            .current_dir(root)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// A list of the one range `range`.
    pub(crate) fn one(range: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
        vec![range]
    }

    /// Lets a bound on disk work hold in unoptimised test builds, where the walk runs about twice as slow.
    pub(crate) fn walk_factor() -> u32 {
        if cfg!(debug_assertions) { 3 } else { 1 }
    }

    /// Lets a bound on computation hold in unoptimised test builds, where the matcher runs about fifteen times slower.
    pub(crate) fn compute_factor() -> u32 {
        if cfg!(debug_assertions) { 20 } else { 1 }
    }

    #[test]
    fn the_long_lived_parts_can_move_to_and_be_shared_between_background_threads() {
        fn send_and_sync<T: Send + Sync>() {}
        send_and_sync::<crate::Tree>();
        send_and_sync::<crate::FileIndex>();
        send_and_sync::<crate::QuickOpen>();
        send_and_sync::<crate::Watcher>();
        send_and_sync::<crate::TrustStore>();
        send_and_sync::<crate::Cancel>();
    }
}
