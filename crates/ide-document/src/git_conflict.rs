//! A file git left with merge conflicts (E345), apart from a change on disk (`merge`): the places between git's
//! conflict markers, each with our lines, theirs and, where known, the lines both started from; which places are
//! still open and which the user decided. The places come from the text of one revision of the document, so a choice
//! made against an older one is refused; an undo that brings a place's markers back makes it open again.

use std::ops::Range;

use crate::document::Document;
use crate::edit::{Change, Edit, EditError};
use crate::merge::{self, Reconciliation};
use crate::revision::Revision;

/// The versions git keeps of the file, as text; a side without the file has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stages {
    /// The version both sides started from.
    pub base: Option<String>,
    /// The version of the branch that was checked out.
    pub ours: Option<String>,
    /// The version of the branch merged in.
    pub theirs: Option<String>,
}

/// What a place takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Ours,
    Theirs,
    /// Our lines, then theirs.
    Both,
}

/// Whether a place still waits for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceState {
    /// Its markers are in the text at `Place::bytes`.
    Open,
    /// Its markers are gone: by this choice, or by an edit by hand for `None`.
    Decided(Option<Choice>),
}

/// One place where both sides changed the same lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub state: PlaceState,
    /// Our lines, with their line breaks.
    pub ours: String,
    /// Their lines, with their line breaks.
    pub theirs: String,
    /// The lines both sides started from, when the markers or the version git keeps tell them.
    pub base: Option<String>,
    /// The bytes of the place, markers included, in the text of [`GitConflict::revision`]; empty when decided.
    pub bytes: Range<usize>,
    /// The same in UTF-16 code units, as the view counts them.
    pub utf16: Range<usize>,
}

/// Why a choice was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChooseError {
    /// The document changed since the places were found; [`GitConflict::follow`] finds them again.
    Stale,
    /// No open place has that number.
    NoPlace,
    Edit(EditError),
}

/// The conflicts of one document whose file git left unmerged.
#[derive(Debug, Clone)]
pub struct GitConflict {
    stages: Stages,
    /// The places of a line merge of the versions git keeps, which tell the base of a place whose markers do not.
    merged: Vec<merge::Hunk>,
    revision: Revision,
    places: Vec<Place>,
}

impl GitConflict {
    /// The conflicts in the text of `document`, whose file git keeps as `stages`.
    pub fn new(stages: Stages, document: &Document) -> GitConflict {
        let merged = match (&stages.base, &stages.ours, &stages.theirs) {
            (Some(base), Some(ours), Some(theirs)) => match merge::reconcile(base, ours, theirs) {
                Reconciliation::Conflict(conflict) => conflict.hunks().to_vec(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        let mut conflict = GitConflict {
            stages,
            merged,
            revision: document.revision(),
            places: Vec::new(),
        };
        conflict.find(document);
        conflict
    }

    pub fn stages(&self) -> &Stages {
        &self.stages
    }

    /// The revision of the document whose text the places' ranges refer to.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Every place, open or decided, in the order of the text.
    pub fn places(&self) -> &[Place] {
        &self.places
    }

    /// The numbers of the open places, in the order of the text.
    pub fn open(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.places.len()).filter(|&at| self.places[at].state == PlaceState::Open)
    }

    /// Whether no place is open any more.
    pub fn is_settled(&self) -> bool {
        self.open().next().is_none()
    }

    /// The open place at or after the UTF-16 offset `caret`, else the first open one.
    pub fn place_near(&self, caret: usize) -> Option<usize> {
        self.open()
            .find(|&at| self.places[at].utf16.end > caret)
            .or_else(|| self.open().next())
    }

    /// Finds the places again after the document changed, as by typing or an undo; whether anything changed.
    pub fn follow(&mut self, document: &Document) -> bool {
        if document.revision() == self.revision {
            return false;
        }
        let before = self.places.clone();
        self.find(document);
        self.places != before
    }

    /// Gives the open place `place` the lines of `choice`, as one edit of `document` the view makes as one undo step.
    pub fn choose(&mut self, document: &mut Document, place: usize, choice: Choice) -> Result<Change, ChooseError> {
        if document.revision() != self.revision {
            return Err(ChooseError::Stale);
        }
        let found = self
            .places
            .get(place)
            .filter(|found| found.state == PlaceState::Open)
            .ok_or(ChooseError::NoPlace)?;
        let text = match choice {
            Choice::Ours => found.ours.clone(),
            Choice::Theirs => found.theirs.clone(),
            Choice::Both => format!("{}{}", found.ours, found.theirs),
        };
        let edit = Edit {
            range_utf16: found.utf16.clone(),
            text,
        };
        let change = document.apply(edit).map_err(ChooseError::Edit)?;
        if let Some(chosen) = self.places.get_mut(place) {
            chosen.state = PlaceState::Decided(Some(choice));
        }
        self.find(document);
        Ok(change)
    }

    /// Reads the places from the text of `document`: a place whose lines are found again is open, one that is gone
    /// decided, and markers no known place had are a new open place.
    fn find(&mut self, document: &Document) {
        let text = document.text();
        let found = blocks(&text.to_string());
        let mut known = std::mem::take(&mut self.places).into_iter().collect::<Vec<_>>();
        let mut places = Vec::new();
        for at in 0..found.len() {
            let block = found[at].clone();
            let utf16 =
                text.byte_to_utf16(block.bytes.start).unwrap_or(0)..text.byte_to_utf16(block.bytes.end).unwrap_or(0);
            let alike = |place: &Place| place.ours == block.ours && place.theirs == block.theirs;
            // A decided place comes back only when more such places are in the text than open ones were known.
            let in_text = found[at..]
                .iter()
                .filter(|other| other.ours == block.ours && other.theirs == block.theirs)
                .count();
            let open = known
                .iter()
                .filter(|place| place.state == PlaceState::Open && alike(place))
                .count();
            let same = known
                .iter()
                .position(|place| alike(place) && (place.state == PlaceState::Open || in_text > open));
            let base = match same {
                Some(at) => {
                    places.extend(known.drain(..at).map(decided));
                    known.remove(0).base
                }
                None => block.base.clone().or_else(|| self.base_of(&block.ours, &block.theirs)),
            };
            places.push(Place {
                state: PlaceState::Open,
                ours: block.ours,
                theirs: block.theirs,
                base,
                bytes: block.bytes,
                utf16,
            });
        }
        places.extend(known.into_iter().map(decided));
        self.places = places;
        self.revision = document.revision();
    }

    /// The base lines of a place without them in its markers, from the merge of the versions git keeps: the place
    /// with the same lines, else the one that holds them.
    fn base_of(&self, ours: &str, theirs: &str) -> Option<String> {
        let exact = self
            .merged
            .iter()
            .find(|hunk| hunk.buffer == ours && hunk.disk == theirs);
        let within = || {
            self.merged
                .iter()
                .find(|hunk| hunk.buffer.contains(ours) && hunk.disk.contains(theirs))
        };
        exact.or_else(within).map(|hunk| hunk.base.clone())
    }
}

/// A place that is no longer in the text.
fn decided(mut place: Place) -> Place {
    if place.state == PlaceState::Open {
        place.state = PlaceState::Decided(None);
    }
    place.bytes = 0..0;
    place.utf16 = 0..0;
    place
}

/// One place between git's markers, as the text holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    bytes: Range<usize>,
    ours: String,
    theirs: String,
    base: Option<String>,
}

/// Where a line of the text stands in a place.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Ours,
    Base,
    Theirs,
}

/// The places between complete conflict markers in `text`, as git writes them with or without the base lines
/// (`merge.conflictStyle` `diff3` and `zdiff3`); a place without its closing marker is none.
fn blocks(text: &str) -> Vec<Block> {
    let mut found = Vec::new();
    let mut open: Option<(usize, Section, String, String, Option<String>)> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        if marker(line, '<') {
            open = Some((start, Section::Ours, String::new(), String::new(), None));
            continue;
        }
        let Some((begin, section, ours, theirs, base)) = &mut open else {
            continue;
        };
        match *section {
            Section::Ours | Section::Base if bare(line) == "=======" => *section = Section::Theirs,
            Section::Ours if marker(line, '|') => {
                *section = Section::Base;
                *base = Some(String::new());
            }
            Section::Ours => ours.push_str(line),
            Section::Base => base.get_or_insert_with(String::new).push_str(line),
            Section::Theirs if marker(line, '>') => {
                found.push(Block {
                    bytes: *begin..at,
                    ours: std::mem::take(ours),
                    theirs: std::mem::take(theirs),
                    base: base.take(),
                });
                open = None;
            }
            Section::Theirs => theirs.push_str(line),
        }
    }
    found
}

/// `line` without its line break.
fn bare(line: &str) -> &str {
    line.trim_end_matches('\n').trim_end_matches('\r')
}

/// Whether `line` is a marker of seven `mark`s, alone or before a space and a label.
fn marker(line: &str, mark: char) -> bool {
    let line = bare(line);
    let run = line.chars().take_while(|&c| c == mark).count();
    run == 7 && (line.len() == 7 || line[7..].starts_with(' '))
}

#[cfg(test)]
mod tests;
