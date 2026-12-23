//! The pictures of a thread that showed so far: which are fetched next, and how far each got (E507).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::{Path, PathBuf};

/// A picture by its call's entry and its place there.
pub(crate) type Key = (u64, usize);

/// How many pictures are fetched at a time.
const AT_ONCE: usize = 3;

/// How far a picture got.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Held<T> {
    Coming,
    Here { file: PathBuf, thumb: T },
    Failed,
}

/// What a tap on a picture does.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Tap {
    Nothing,
    Open(PathBuf),
    /// It is asked for again.
    Again,
}

/// The pictures; the files of those that are here go with it.
#[derive(Debug)]
pub(crate) struct Pictures<T> {
    held: HashMap<Key, Held<T>>,
    /// Those to fetch, the last one first, as it showed last.
    asked: Vec<Key>,
    fetching: usize,
}

impl<T> Default for Pictures<T> {
    fn default() -> Self {
        Self {
            held: HashMap::new(),
            asked: Vec::new(),
            fetching: 0,
        }
    }
}

impl<T> Pictures<T> {
    pub(crate) fn get(&self, key: Key) -> Option<&Held<T>> {
        self.held.get(&key)
    }

    /// Asks for picture `key` unless it is here, on its way or failed.
    pub(crate) fn ask(&mut self, key: Key) {
        if let Entry::Vacant(free) = self.held.entry(key) {
            free.insert(Held::Coming);
            self.asked.push(key);
        }
    }

    /// The picture to fetch now, if one waits and few enough are on their way.
    pub(crate) fn next(&mut self) -> Option<Key> {
        if self.fetching >= AT_ONCE {
            return None;
        }
        let key = self.asked.pop()?;
        self.fetching += 1;
        Some(key)
    }

    /// Picture `key`, taken from [`Self::next`], came as its file and thumbnail, or did not.
    pub(crate) fn came(&mut self, key: Key, made: Option<(PathBuf, T)>) {
        self.fetching = self.fetching.saturating_sub(1);
        let held = made.map_or(Held::Failed, |(file, thumb)| Held::Here { file, thumb });
        self.held.insert(key, held);
    }

    /// The user taps picture `key`: it opens, or is asked for again where it failed.
    pub(crate) fn tap(&mut self, key: Key) -> Tap {
        match self.held.get(&key) {
            Some(Held::Here { file, .. }) => Tap::Open(file.clone()),
            Some(Held::Failed) => {
                self.held.remove(&key);
                self.ask(key);
                Tap::Again
            }
            Some(Held::Coming) | None => Tap::Nothing,
        }
    }
}

impl<T> Drop for Pictures<T> {
    fn drop(&mut self) {
        for held in self.held.values() {
            if let Held::Here { file, .. } = held {
                let _ = std::fs::remove_file(file);
            }
        }
    }
}

/// The ending of a file with a picture of type `media_type`.
fn ending(media_type: &str) -> &'static str {
    match media_type {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    }
}

/// Writes `picture` into `folder` as a file of name `name` with its type's ending.
pub(crate) fn save(picture: &ide_companion::Picture, folder: &Path, name: &str) -> Option<PathBuf> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(&picture.data).ok()?;
    let file = folder.join(format!("{name}.{}", ending(&picture.media_type)));
    std::fs::write(&file, bytes).ok()?;
    Some(file)
}

#[cfg(test)]
mod tests {
    use ide_companion::Picture;

    use super::super::samples::Folder;
    use super::*;

    #[test]
    fn the_pictures_that_showed_last_come_first_and_few_at_a_time() {
        let mut pictures = Pictures::<()>::default();
        for index in 0..5 {
            pictures.ask((1, index));
        }
        pictures.ask((1, 4));
        let first: Vec<Key> = std::iter::from_fn(|| pictures.next()).collect();
        assert_eq!(first, [(1, 4), (1, 3), (1, 2)]);
        pictures.came((1, 4), None);
        assert_eq!(pictures.next(), Some((1, 1)), "a failure makes room too");
        assert_eq!(pictures.next(), None);
    }

    #[test]
    fn a_failed_picture_comes_again_only_on_a_tap() {
        let mut pictures = Pictures::<()>::default();
        assert_eq!(pictures.tap((1, 0)), Tap::Nothing);
        pictures.ask((1, 0));
        assert_eq!(pictures.tap((1, 0)), Tap::Nothing, "it is on its way");
        pictures.next();
        pictures.came((1, 0), None);
        pictures.ask((1, 0));
        assert_eq!(pictures.next(), None, "showing it again fetches nothing");
        assert_eq!(pictures.tap((1, 0)), Tap::Again);
        assert_eq!(pictures.get((1, 0)), Some(&Held::Coming));
        assert_eq!(pictures.next(), Some((1, 0)));
    }

    #[test]
    fn a_picture_that_is_here_opens_and_its_file_goes_with_the_thread() {
        let folder = Folder::new("pictures");
        let picture = Picture {
            media_type: "image/gif".into(),
            data: "R0lG".into(),
        };
        let file = save(&picture, folder.path(), "a").expect("a file");
        assert!(file.ends_with("a.gif") && file.exists());
        let mut pictures = Pictures::default();
        pictures.ask((1, 0));
        pictures.next();
        pictures.came((1, 0), Some((file.clone(), ())));
        assert_eq!(pictures.tap((1, 0)), Tap::Open(file.clone()));
        drop(pictures);
        assert!(!file.exists());
    }

    #[test]
    fn a_picture_that_cannot_be_read_leaves_no_file() {
        let folder = Folder::new("pictures-broken");
        let broken = Picture {
            media_type: "image/png".into(),
            data: "not base64!".into(),
        };
        assert_eq!(save(&broken, folder.path(), "a"), None);
        assert!(!folder.path().join("a.png").exists());
    }
}
