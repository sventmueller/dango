//! The thumbnails of the user's images: of those on their way by their files, and of those that arrived by the photos
//! this iPhone keeps of them (E413).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_companion::{Line, Role, ThreadView};

use crate::feed::Feed;
use crate::sent_images::{file, files};

#[derive(Debug)]
pub(crate) struct Photos<T>(HashMap<PathBuf, T>);

impl<T> Default for Photos<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<T: Clone> Photos<T> {
    pub(crate) fn put(&mut self, path: PathBuf, thumb: T) {
        self.0.insert(path, thumb);
    }

    pub(crate) fn get(&self, path: &Path) -> Option<T> {
        self.0.get(path).cloned()
    }

    /// Keeps the thumbnails of prompts that `arrived`, by command id, for their lines, whose photos lie in `folder`.
    pub(crate) fn arrived(&mut self, folder: &Path, arrived: &[(String, Vec<PathBuf>)]) {
        for (command, images) in arrived {
            for (at, image) in images.iter().enumerate() {
                if let Some(thumb) = self.0.remove(image) {
                    self.0.insert(file(folder, command, at), thumb);
                }
            }
        }
    }

    /// Reads with `load` the photos in `folder` of user line `line` that have no thumbnail yet, up to the first that is
    /// not there.
    pub(crate) fn fill(&mut self, folder: &Path, line: &Line, load: impl Fn(&Path) -> Option<T>) {
        let Some(command) = &line.command else { return };
        for path in files(folder, command) {
            if self.0.contains_key(&path) {
                continue;
            }
            let Some(photo) = load(&path) else { return };
            self.0.insert(path, photo);
        }
    }

    /// The thumbnails of user line `line`, whose photos lie in `folder`.
    pub(crate) fn of(&self, folder: &Path, line: &Line) -> Vec<T> {
        let Some(command) = &line.command else {
            return Vec::new();
        };
        (files(folder, command).iter())
            .map_while(|path| self.get(path))
            .collect()
    }
}

/// Leaves the pictures of the messages this iPhone sent to the photos it kept of them in `folder`, which need no fetch.
pub(crate) fn prefer_own(view: &mut ThreadView, feed: &Feed, folder: &Path) {
    for line in (view.lines.iter_mut()).filter(|line| line.role == Role::User && line.pictures > 0) {
        let kept = line.command.as_deref().is_some_and(|command| {
            feed.sent(command).is_some_and(|sent| !sent.images.is_empty()) || file(folder, command, 0).exists()
        });
        if kept {
            line.pictures = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::Status;

    use super::super::samples::{Folder, NOW, line, view};
    use super::*;

    fn sent(command: &str) -> Line {
        Line {
            command: Some(command.into()),
            pictures: 2,
            ..line(1, Role::User, "See these")
        }
    }

    #[test]
    fn a_prompt_that_arrives_keeps_its_thumbnails() {
        let folder = Path::new("/kept");
        let mut photos = Photos::default();
        photos.put("/tmp/a.jpg".into(), 'a');
        photos.put("/tmp/b.jpg".into(), 'b');
        assert!(photos.of(folder, &sent("c1")).is_empty());
        photos.arrived(folder, &[("c1".into(), vec!["/tmp/a.jpg".into(), "/tmp/b.jpg".into()])]);
        assert_eq!(photos.of(folder, &sent("c1")), ['a', 'b']);
        assert_eq!(photos.get(Path::new("/tmp/a.jpg")), None);
        assert!(photos.of(folder, &line(2, Role::User, "Someone else's")).is_empty());
    }

    #[test]
    fn photos_are_read_up_to_the_first_that_is_missing_and_only_once() {
        let folder = Path::new("/kept");
        let mut photos = Photos::default();
        let there = file(folder, "c1", 0);
        photos.fill(folder, &sent("c1"), |path| (*path == there).then_some('a'));
        assert_eq!(photos.of(folder, &sent("c1")), ['a']);
        photos.fill(folder, &sent("c1"), |path| (*path != there).then_some('x'));
        assert_eq!(photos.of(folder, &sent("c1"))[0], 'a');
    }

    #[test]
    fn only_messages_whose_photos_are_here_need_no_fetch() {
        let folder = Folder::new("photos");
        std::fs::write(file(folder.path(), "kept", 0), b"x").expect("a kept photo");
        let mut feed = Feed::default();
        feed.prompt("on-its-way", "See", vec!["/tmp/a.jpg".into()], NOW);
        feed.prompt("words", "See", Vec::new(), NOW);
        let mut view = view(Status::Idle, Vec::new());
        view.lines = ["kept", "on-its-way", "words", "elsewhere"].map(sent).into();
        prefer_own(&mut view, &feed, folder.path());
        let left: Vec<usize> = view.lines.iter().map(|line| line.pictures).collect();
        assert_eq!(left, [0, 0, 2, 2]);
    }
}
