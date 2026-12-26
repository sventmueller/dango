//! What a workspace edit's checks know of the files while they go through the steps, before any of them runs: folders
//! and files the steps so far made, moved or removed, with everything below them, over what is on disk.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::fs::Metadata;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

/// The most symbolic links one path may lead through, as the system's own limit.
const MOST_LINKS: usize = 32;

/// What the steps so far left at a path.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    /// Nothing.
    Gone,
    /// A file or folder of their own; what they put into the folder has places of its own.
    Made,
    /// What is on disk at this path now, with everything below it.
    From(PathBuf),
}

/// The changes the steps so far made to the files; a path's place counts for everything below it that has none.
#[derive(Debug, Default)]
pub(super) struct Plan {
    places: BTreeMap<PathBuf, Place>,
}

impl Plan {
    fn place(&self, path: &Path) -> Place {
        for above in path.ancestors() {
            match self.places.get(above) {
                Some(place) if above == path => return place.clone(),
                Some(Place::From(origin)) => return Place::From(rebased(path, above, origin)),
                Some(Place::Gone | Place::Made) => return Place::Gone,
                None => {}
            }
        }
        Place::From(path.to_path_buf())
    }

    /// Whether there is something at `path` after the steps so far.
    pub(super) fn exists(&self, path: &Path) -> bool {
        match self.place(path) {
            Place::Gone => false,
            Place::Made => true,
            Place::From(origin) => origin.symlink_metadata().is_ok(),
        }
    }

    /// Whether what is at `to` is the file or folder at `from`, whose name only changes its case on a volume that
    /// ignores case.
    pub(super) fn only_respells(&self, from: &Path, to: &Path) -> bool {
        let named_alike = from.parent() == to.parent()
            && from
                .file_name()
                .zip(to.file_name())
                .is_some_and(|(from, to)| from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase());
        let on_disk = |path: &Path| match self.place(path) {
            Place::From(origin) => origin.symlink_metadata().map(|meta| (meta.dev(), meta.ino())),
            Place::Gone | Place::Made => Err(std::io::ErrorKind::NotFound.into()),
        };
        named_alike && on_disk(from).is_ok_and(|place| on_disk(to).is_ok_and(|other| other == place))
    }

    /// Where the file at `path` is on disk before the steps run, for the editor that shows it; `None` once they
    /// removed it.
    pub(super) fn origin(&self, path: &Path) -> Option<PathBuf> {
        match self.place(path) {
            Place::Gone => None,
            Place::Made => Some(path.to_path_buf()),
            Place::From(origin) => Some(origin),
        }
    }

    /// Whether the steps so far made the file at `path`.
    pub(super) fn made(&self, path: &Path) -> bool {
        self.place(path) == Place::Made
    }

    /// A step makes the file `path`, with the folders it is in.
    pub(super) fn make(&mut self, path: &Path) {
        self.put(path, Place::Made);
    }

    /// A step removes `path` with everything below it.
    pub(super) fn remove(&mut self, path: &Path) {
        self.places.retain(|known, _| !known.starts_with(path));
        self.places.insert(path.to_path_buf(), Place::Gone);
    }

    /// A step moves `from` to `to` with everything below it.
    pub(super) fn rename(&mut self, from: &Path, to: &Path) {
        let moved = self.place(from);
        let below: Vec<(PathBuf, Place)> = self
            .places
            .iter()
            .filter(|(known, _)| known.starts_with(from) && known.as_path() != from)
            .map(|(known, place)| (rebased(known, from, to), place.clone()))
            .collect();
        self.remove(from);
        self.put(to, moved);
        self.places.extend(below);
    }

    fn put(&mut self, path: &Path, place: Place) {
        let missing: Vec<PathBuf> = path
            .ancestors()
            .skip(1)
            .take_while(|above| !self.exists(above))
            .map(Path::to_path_buf)
            .collect();
        self.places.retain(|known, _| !known.starts_with(path));
        self.places
            .extend(missing.into_iter().map(|above| (above, Place::Made)));
        self.places.insert(path.to_path_buf(), place);
    }

    /// `path` with every symlink resolved as the steps so far leave them; of a file that does not exist yet, the
    /// folder it would be in. `None` for a link that leads nowhere and for `..` in the part that does not exist,
    /// which could not be checked, nor can a part the disk refuses to tell of.
    pub(super) fn resolve(&self, path: &Path) -> Option<PathBuf> {
        if self.places.is_empty() {
            return resolve_on_disk(path);
        }
        let mut found = PathBuf::from("/");
        // Each part with whether it comes from a link, whose target has to exist.
        let mut rest: VecDeque<(Part, bool)> = parts(path).map(|part| (part, false)).collect();
        let mut links = 0;
        while let Some((part, linked)) = rest.pop_front() {
            let name = match part {
                Part::Root => {
                    found = PathBuf::from("/");
                    continue;
                }
                Part::Up if self.exists(&found) => {
                    found.pop();
                    continue;
                }
                Part::Up => return None,
                Part::Name(name) => name,
            };
            let next = found.join(&name);
            let on_disk = match self.place(&next) {
                Place::From(origin) => found_at(&origin)?.map(|meta| (origin, meta)),
                Place::Made => None,
                Place::Gone if linked => return None,
                Place::Gone => None,
            };
            let Some((origin, meta)) = on_disk else {
                if linked && !self.exists(&next) {
                    return None;
                }
                found = next;
                continue;
            };
            if meta.file_type().is_symlink() {
                links += 1;
                if links > MOST_LINKS {
                    return None;
                }
                for part in parts(&origin.read_link().ok()?).collect::<Vec<_>>().into_iter().rev() {
                    rest.push_front((part, true));
                }
            } else if origin == next {
                found.push(spelled(&origin).unwrap_or(name));
            } else {
                found = next;
            }
        }
        Some(found)
    }
}

enum Part {
    Root,
    Up,
    Name(OsString),
}

fn parts(path: &Path) -> impl Iterator<Item = Part> {
    path.components().filter_map(|component| match component {
        Component::RootDir => Some(Part::Root),
        Component::ParentDir => Some(Part::Up),
        Component::Normal(name) => Some(Part::Name(name.to_owned())),
        Component::CurDir | Component::Prefix(_) => None,
    })
}

/// The name of the file at `path`, no link, as the volume spells it, which may ignore case.
fn spelled(path: &Path) -> Option<OsString> {
    path.canonicalize().ok()?.file_name().map(OsString::from)
}

/// `path`, at or below `from`, as it is named once `from` is `to`.
pub(super) fn rebased(path: &Path, from: &Path, to: &Path) -> PathBuf {
    match path.strip_prefix(from) {
        Ok(rest) if !rest.as_os_str().is_empty() => to.join(rest),
        _ => to.to_path_buf(),
    }
}

/// What is at `path` itself, if anything; `None` when the disk does not say.
fn found_at(path: &Path) -> Option<Option<Metadata>> {
    match path.symlink_metadata() {
        Ok(meta) => Some(Some(meta)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Some(None),
        Err(_) => None,
    }
}

fn resolve_on_disk(path: &Path) -> Option<PathBuf> {
    let mut existing = path;
    let mut rest = vec![];
    loop {
        if let Ok(found) = existing.canonicalize() {
            return Some(rest.iter().rev().fold(found, |path, part| path.join(part)));
        }
        if found_at(existing)?.is_some() {
            return None;
        }
        rest.push(existing.file_name()?.to_owned());
        existing = existing.parent()?;
    }
}

#[cfg(test)]
mod tests {
    use ide_core::testing::scratch;

    use super::*;

    #[test]
    fn a_folder_moved_takes_what_is_below_it_along_and_leaves_nothing() {
        let dir = scratch("plan-rename");
        let at = |rel: &str| dir.join(rel);
        std::fs::create_dir_all(at("a/deep")).unwrap();
        std::fs::write(at("a/deep/x.rs"), "").unwrap();
        let mut plan = Plan::default();
        plan.make(&at("a/new.rs"));
        plan.remove(&at("a/deep/gone.rs"));
        plan.rename(&at("a"), &at("b"));
        assert!(plan.exists(&at("b/deep/x.rs")) && plan.exists(&at("b/new.rs")));
        assert_eq!(plan.origin(&at("b/deep/x.rs")), Some(at("a/deep/x.rs")));
        assert!(plan.made(&at("b/new.rs")));
        for gone in ["a", "a/deep/x.rs", "a/new.rs", "b/deep/gone.rs"] {
            assert!(!plan.exists(&at(gone)), "{gone}");
            assert_eq!(plan.origin(&at(gone)), None, "{gone}");
        }
        plan.rename(&at("b"), &at("c/d"));
        assert_eq!(plan.origin(&at("c/d/deep/x.rs")), Some(at("a/deep/x.rs")));
        assert!(plan.exists(&at("c")) && !plan.exists(&at("c/other")));
    }

    #[test]
    fn a_folder_removed_and_made_again_holds_only_what_was_put_there_since() {
        let dir = scratch("plan-remove");
        let at = |rel: &str| dir.join(rel);
        std::fs::create_dir(at("a")).unwrap();
        for name in ["a/x.rs", "a/y.rs"] {
            std::fs::write(at(name), "").unwrap();
        }
        let mut plan = Plan::default();
        plan.remove(&at("a"));
        assert!(!plan.exists(&at("a/x.rs")));
        plan.make(&at("a/x.rs"));
        assert!(plan.exists(&at("a")) && plan.exists(&at("a/x.rs")));
        assert!(!plan.exists(&at("a/y.rs")));
    }

    #[test]
    fn links_resolve_where_the_steps_moved_them() {
        let dir = scratch("plan-links");
        let root = dir.path().canonicalize().unwrap();
        let at = |rel: &str| root.join(rel);
        std::fs::create_dir_all(at("a/real")).unwrap();
        std::fs::create_dir(at("other")).unwrap();
        std::os::unix::fs::symlink(at("other"), at("a/away")).unwrap();
        std::os::unix::fs::symlink("real", at("a/near")).unwrap();
        std::os::unix::fs::symlink("nowhere", at("a/dangling")).unwrap();
        let mut plan = Plan::default();
        plan.rename(&at("a"), &at("b"));
        assert_eq!(plan.resolve(&at("b/away/x")), Some(at("other/x")));
        assert_eq!(plan.resolve(&at("b/near/x")), Some(at("b/real/x")));
        assert_eq!(plan.resolve(&at("b/dangling")), None);
        assert_eq!(plan.resolve(&at("b/real/../new/x")), Some(at("b/new/x")));
        assert_eq!(plan.resolve(&at("b/new/../x")), None);
        assert_eq!(plan.resolve(&at("a/x")), Some(at("a/x")));
        plan.remove(&at("b/away"));
        assert_eq!(plan.resolve(&at("b/away/x")), Some(at("b/away/x")));
    }

    #[test]
    fn a_path_through_a_folder_the_disk_does_not_tell_of_is_not_taken_for_a_new_one() {
        use std::os::unix::fs::PermissionsExt;

        let dir = scratch("plan-locked");
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("locked")).unwrap();
        let permit = |mode| {
            std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let mut plan = Plan::default();
        plan.make(&root.join("other"));
        permit(0o000);
        let (planned, bare) = (
            plan.resolve(&root.join("locked/x")),
            Plan::default().resolve(&root.join("locked/x")),
        );
        permit(0o755);
        assert_eq!((planned, bare), (None, None));
    }
}
