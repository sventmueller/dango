//! Back and forward through the places the user looked at in the editors of a window, as Xcode and VS Code keep them:
//! a place goes into the history when the user leaves it for another file or jumps more than `JUMP` lines away.

use std::path::{Path, PathBuf};

use ide_document::Anchor;

/// How many lines a move must cross within a file to leave a place behind.
const JUMP: usize = 10;
/// How many places each direction keeps.
const LIMIT: usize = 100;
/// A cursor position in a file.
#[derive(Clone, Debug)]
pub struct Place {
    pub path: PathBuf,
    /// In UTF-16 code units, as the text view counts.
    pub offset: usize,
    pub line: usize,
    /// The position in the document it was taken in, which follows the edits since (E366); the offset holds where
    /// that document is gone.
    pub anchor: Option<Anchor>,
}

impl PartialEq for Place {
    fn eq(&self, other: &Place) -> bool {
        (&self.path, self.offset, self.line) == (&other.path, other.offset, other.line)
    }
}

impl Eq for Place {}

/// The places of one window.
#[derive(Default, Debug)]
pub struct History {
    back: Vec<Place>,
    forward: Vec<Place>,
    here: Option<Place>,
    /// `here` is only where an editor was when it got the focus; the first move in it replaces it.
    tentative: bool,
    /// Back or forward is taking the user to a place, which records nothing.
    moving: bool,
}

impl History {
    /// The user is at `place` now; `focus` when an editor just got the focus rather than its cursor moving.
    pub fn arrive(&mut self, place: Place, focus: bool) {
        if self.moving {
            self.here = Some(place);
            self.tentative = false;
            return;
        }
        let Some(here) = self.here.take() else {
            self.here = Some(place);
            self.tentative = focus;
            return;
        };
        if here.path == place.path {
            let jumped = here.line.abs_diff(place.line) > JUMP;
            if focus {
                self.here = Some(here);
                return;
            }
            if jumped && !self.tentative {
                self.leave(here);
            }
            self.here = Some(place);
            self.tentative = false;
            return;
        }
        self.leave(here);
        self.here = Some(place);
        self.tentative = focus;
    }

    fn leave(&mut self, place: Place) {
        if self.back.last() != Some(&place) {
            self.back.push(place);
        }
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    /// The files of the places that way, the next one first.
    pub fn ahead(&self, back: bool) -> Vec<PathBuf> {
        let places = if back { &self.back } else { &self.forward };
        places.iter().rev().map(|place| place.path.clone()).collect()
    }

    /// Goes that way to the next place in `file`, past those before it, whose files are gone; past every place
    /// without one.
    pub fn go_to(&mut self, back: bool, file: Option<&Path>) -> Option<Place> {
        while let Some(place) = if back { self.back() } else { self.forward() } {
            if file == Some(place.path.as_path()) {
                return Some(place);
            }
        }
        None
    }

    /// The place before the one the user is at, which becomes the current one.
    fn back(&mut self) -> Option<Place> {
        let target = self.back.pop()?;
        if let Some(here) = self.here.take() {
            self.forward.push(here);
        }
        self.here = Some(target.clone());
        self.tentative = false;
        Some(target)
    }

    /// The place the last `back` left, which becomes the current one.
    fn forward(&mut self) -> Option<Place> {
        let target = self.forward.pop()?;
        if let Some(here) = self.here.take() {
            self.back.push(here);
        }
        self.here = Some(target.clone());
        self.tentative = false;
        Some(target)
    }
    /// The files of its places, the last one the user looked at first, each once, at most `limit`.
    pub fn recent_files(&self, limit: usize) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = Vec::new();
        let places = (self.here.iter())
            .chain(self.back.iter().rev())
            .chain(self.forward.iter());
        for place in places {
            if files.len() == limit {
                break;
            }
            if !files.contains(&place.path) {
                files.push(place.path.clone());
            }
        }
        files
    }

    /// Whether there is a place to go back, or forward, to.
    pub fn can_go(&self, back: bool) -> bool {
        !(if back { &self.back } else { &self.forward }).is_empty()
    }

    /// Whether the user is being taken to a place from now on, which records nothing; what it was before.
    pub fn set_moving(&mut self, moving: bool) -> bool {
        std::mem::replace(&mut self.moving, moving)
    }

    /// Starts taking the user on to `place`, whose editor opened only now, unless they moved on since; whether they
    /// were being taken somewhere already.
    pub fn resume(&mut self, place: &Place) -> Option<bool> {
        (self.moving || self.here.as_ref() == Some(place)).then(|| self.set_moving(true))
    }

    /// The user was taken to `place`.
    pub fn reached(&mut self, place: Place) {
        self.here = Some(place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str, line: usize) -> Place {
        Place {
            path: PathBuf::from(path),
            offset: line * 10,
            line,
            anchor: None,
        }
    }

    #[test]
    fn leaving_a_file_or_jumping_far_leaves_a_place_typing_does_not() {
        let mut history = History::default();
        history.arrive(at("a", 0), true);
        history.arrive(at("a", 3), false);
        history.arrive(at("a", 5), false);
        assert!(history.back.is_empty(), "small moves while typing");
        history.arrive(at("a", 40), false);
        assert_eq!(history.back, [at("a", 5)], "a jump within the file");
        history.arrive(at("b", 0), true);
        assert_eq!(history.back, [at("a", 5), at("a", 40)], "another file");
        history.arrive(at("b", 120), false);
        assert_eq!(
            history.back.len(),
            2,
            "the first move in a file just opened replaces where it opened"
        );
        assert_eq!(history.here, Some(at("b", 120)));
    }

    #[test]
    fn back_and_forward_walk_the_places_and_a_new_move_drops_forward() {
        let mut history = History::default();
        history.arrive(at("a", 0), false);
        history.arrive(at("b", 0), false);
        history.arrive(at("c", 0), false);
        assert_eq!(history.back(), Some(at("b", 0)));
        assert_eq!(history.back(), Some(at("a", 0)));
        assert_eq!(history.back(), None);
        assert_eq!(history.forward(), Some(at("b", 0)));
        history.arrive(at("d", 0), false);
        assert!(history.forward.is_empty(), "a new place ends the way forward");
        assert_eq!(history.back(), Some(at("b", 0)));
    }

    #[test]
    fn going_to_a_file_passes_the_places_whose_files_are_gone() {
        let mut history = History::default();
        for path in ["a", "gone", "b", "here"] {
            history.arrive(at(path, 0), false);
        }
        assert_eq!(history.ahead(true), ["b", "gone", "a"].map(PathBuf::from));
        assert_eq!(history.go_to(true, Some(Path::new("a"))), Some(at("a", 0)));
        assert_eq!(history.ahead(true), Vec::<PathBuf>::new());
        assert_eq!(history.ahead(false), ["gone", "b", "here"].map(PathBuf::from));
        assert_eq!(history.go_to(false, None), None, "none of their files is there");
        assert_eq!(history.ahead(false), Vec::<PathBuf>::new());
    }

    #[test]
    fn going_somewhere_records_nothing_on_the_way() {
        let mut history = History::default();
        history.arrive(at("a", 0), false);
        history.arrive(at("b", 50), false);
        let target = history.back();
        history.moving = true;
        history.arrive(at("a", 0), true);
        history.arrive(at("a", 0), false);
        history.moving = false;
        assert_eq!(target, Some(at("a", 0)));
        assert!(history.back.is_empty());
        assert_eq!(history.forward, [at("b", 50)]);
    }

    #[test]
    fn the_recent_files_come_once_each_with_the_one_in_front_first() {
        let mut history = History::default();
        assert!(history.recent_files(5).is_empty());
        for path in ["a", "b", "a", "c"] {
            history.arrive(at(path, 0), false);
        }
        assert_eq!(history.recent_files(5), ["c", "a", "b"].map(PathBuf::from));
        assert_eq!(history.recent_files(2), ["c", "a"].map(PathBuf::from));
        history.back();
        assert_eq!(history.recent_files(5), ["a", "b", "c"].map(PathBuf::from));
        assert!(history.can_go(true) && history.can_go(false));
    }

    #[test]
    fn a_place_whose_editor_opens_late_is_gone_to_only_while_the_user_waits_for_it() {
        let mut history = History::default();
        history.arrive(at("a", 0), false);
        history.arrive(at("b", 0), false);
        let place = history.back().unwrap();
        history.reached(place.clone());
        assert_eq!(history.resume(&place), Some(false));
        assert_eq!(
            history.resume(&at("elsewhere", 0)),
            Some(true),
            "still being taken there"
        );
        history.set_moving(false);
        history.arrive(at("c", 0), false);
        assert_eq!(history.resume(&place), None, "the user went on");
    }
}
