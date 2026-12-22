//! The paths of a workspace whose files are on another machine: its folder here and its folder there (E214).

use std::path::{Component, Path, PathBuf};

/// A folder on this Mac and the one it stands for on another machine.
///
/// ```
/// use std::path::Path;
///
/// use ide_remote::path_map::PathMap;
///
/// let map = PathMap::new("/copies/app", "/srv/app");
/// assert_eq!(map.to_there(Path::new("/copies/app/src/a.rs")).as_deref(), Some(Path::new("/srv/app/src/a.rs")));
/// assert_eq!(map.to_here(Path::new("/srv/app/src")).as_deref(), Some(Path::new("/copies/app/src")));
/// assert_eq!(map.to_there(Path::new("/elsewhere")), None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathMap {
    here: PathBuf,
    there: PathBuf,
}

impl PathMap {
    /// The folder `here` stands for `there`.
    pub fn new(here: impl Into<PathBuf>, there: impl Into<PathBuf>) -> PathMap {
        PathMap {
            here: here.into(),
            there: there.into(),
        }
    }

    /// What `path` on this Mac is on the other machine; `None` outside the folder.
    pub fn to_there(&self, path: &Path) -> Option<PathBuf> {
        moved(path, &self.here, &self.there)
    }

    /// What `path` on the other machine is on this Mac; `None` outside the folder.
    pub fn to_here(&self, path: &Path) -> Option<PathBuf> {
        moved(path, &self.there, &self.here)
    }

    /// `path` as a message to the other machine may name it: a relative one as it is, one in the folder as it is
    /// there, and of any other only the file's name, as the folders of this Mac are none of its business.
    pub fn named(&self, path: &Path) -> PathBuf {
        if path.is_relative() {
            return path.to_path_buf();
        }
        self.to_there(path)
            .or_else(|| path.file_name().map(PathBuf::from))
            .unwrap_or_default()
    }
}

/// `path` with `from` before it replaced by `to`; `None` where it lies elsewhere or climbs with `..`.
fn moved(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    if rest.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    if rest.as_os_str().is_empty() {
        return Some(to.to_path_buf());
    }
    Some(to.join(rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_move_both_ways_only_inside_the_folder() {
        let map = PathMap::new("/c/app", "/srv/app");
        assert_eq!(map.to_there(Path::new("/c/app")), Some(PathBuf::from("/srv/app")));
        assert_eq!(
            map.to_there(Path::new("/c/app/a b/ü")),
            Some(PathBuf::from("/srv/app/a b/ü"))
        );
        assert_eq!(map.to_there(Path::new("/c/apple")), None);
        assert_eq!(map.to_there(Path::new("/c/app/../secret")), None);
        assert_eq!(map.to_here(Path::new("/srv/app/x")), Some(PathBuf::from("/c/app/x")));
        assert_eq!(map.to_here(Path::new("/srv/app/../../etc")), None);
        assert_eq!(
            PathMap::new("/c/r", "/").to_here(Path::new("/etc/x")),
            Some(PathBuf::from("/c/r/etc/x"))
        );
    }

    #[test]
    fn a_message_names_no_folder_of_this_mac() {
        let map = PathMap::new("/Users/me/c/app", "/srv/app");
        assert_eq!(map.named(Path::new("src/a.rs")), PathBuf::from("src/a.rs"));
        assert_eq!(
            map.named(Path::new("/Users/me/c/app/a.rs")),
            PathBuf::from("/srv/app/a.rs")
        );
        assert_eq!(
            map.named(Path::new("/Users/me/Desktop/shot.pdf")),
            PathBuf::from("shot.pdf")
        );
    }
}
