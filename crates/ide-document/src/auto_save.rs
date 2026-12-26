//! When an open document is saved on its own (E562), and what speaks against it.

use serde::{Deserialize, Serialize};

/// When documents are saved without being asked to, as the user chose.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoSave {
    /// Only when the user saves.
    #[default]
    Off,
    /// Once typing rested for a moment.
    AfterPause,
    /// When the user leaves the editor.
    OnLeaving,
}

/// What keeps a document from being saved on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    /// Nothing is unsaved.
    Saved,
    /// It has no file yet.
    Unnamed,
    ReadOnly,
    /// The user has yet to settle a change of its file made elsewhere, or the file is gone (E24).
    Conflict,
    /// The user gave the unsaved text up.
    GivenUp,
    /// It is no document of its own but a place in a review, where each save counts as an answer (E368).
    Excerpt,
    /// An input method has not settled its text yet.
    Composing,
    /// The app asks the user something, which may be whether to save.
    Asking,
    /// A write of it runs.
    Writing,
}

impl Obstacle {
    /// Whether it goes by itself, so that the save is worth another try.
    fn passes(self) -> bool {
        matches!(self, Obstacle::Composing | Obstacle::Asking | Obstacle::Writing)
    }
}

/// Whether a document is saved on its own now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Save,
    /// Not yet; it is to be asked again in a moment.
    Later,
    /// Not until something else happens to it.
    No,
}

/// Whether a document that `obstacles` stand in the way of is saved on its own now. One that is saved while a write of it
/// runs is looked at again after that, which may leave older text in the file.
pub fn verdict(obstacles: impl IntoIterator<Item = Obstacle>) -> Verdict {
    let (mut saved, mut writing, mut verdict) = (false, false, Verdict::Save);
    for obstacle in obstacles {
        match obstacle {
            Obstacle::Saved => saved = true,
            _ if !obstacle.passes() => return Verdict::No,
            _ => verdict = Verdict::Later,
        }
        writing |= obstacle == Obstacle::Writing;
    }
    if saved && !writing { Verdict::No } else { verdict }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_waits_for_what_passes_and_is_left_alone_for_anything_else() {
        assert_eq!(verdict([]), Verdict::Save);
        for passing in [Obstacle::Composing, Obstacle::Asking, Obstacle::Writing] {
            assert_eq!(verdict([passing]), Verdict::Later, "{passing:?}");
            for lasting in [
                Obstacle::Saved,
                Obstacle::Unnamed,
                Obstacle::ReadOnly,
                Obstacle::Conflict,
                Obstacle::GivenUp,
                Obstacle::Excerpt,
            ] {
                assert_eq!(verdict([lasting]), Verdict::No, "{lasting:?}");
                if (passing, lasting) != (Obstacle::Writing, Obstacle::Saved) {
                    assert_eq!(verdict([passing, lasting]), Verdict::No, "{passing:?} and {lasting:?}");
                    assert_eq!(verdict([lasting, passing]), Verdict::No, "{lasting:?} and {passing:?}");
                }
            }
        }
    }

    #[test]
    fn a_text_back_at_the_saved_one_is_looked_at_again_once_the_running_write_is_over() {
        assert_eq!(verdict([Obstacle::Saved, Obstacle::Writing]), Verdict::Later);
        assert_eq!(verdict([Obstacle::Writing, Obstacle::Saved]), Verdict::Later);
        assert_eq!(
            verdict([Obstacle::Saved, Obstacle::Writing, Obstacle::GivenUp]),
            Verdict::No
        );
    }

    #[test]
    fn the_choice_is_off_until_made_and_keeps_its_names_in_the_settings_file() {
        assert_eq!(AutoSave::default(), AutoSave::Off);
        for (choice, name) in [
            (AutoSave::Off, "\"off\""),
            (AutoSave::AfterPause, "\"afterPause\""),
            (AutoSave::OnLeaving, "\"onLeaving\""),
        ] {
            assert_eq!(serde_json::to_string(&choice).unwrap(), name);
            assert_eq!(serde_json::from_str::<AutoSave>(name).unwrap(), choice);
        }
    }
}
