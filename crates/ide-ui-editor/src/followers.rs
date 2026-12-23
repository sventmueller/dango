//! What follows the text of an editor. The document owns the text; everything else that depends on it registers here as
//! a [`Follower`] with the stage it takes its turn in, so that the order is a rule and not a list of calls. Each hears
//! of every edit, whoever made it, and starts anew from the document once the editor is put back in step.

use ide_core::signpost::Name;
use ide_document::Change;

use crate::EditorTextView;
use crate::view::system::step;

/// When a follower takes its turn within an edit; each stage finds what the ones before it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    /// What sits on places of the text moves with it, before anything reads those places.
    Track,
    /// The language servers, the providers and the rest of the app hear of the edit.
    Announce,
    /// Copies of the text take it.
    Mirror,
    /// Work that waits for typing to rest is asked for.
    Schedule,
    /// What is on screen follows.
    Show,
}

impl Turn {
    const EDIT: [Turn; 5] = [Turn::Track, Turn::Announce, Turn::Mirror, Turn::Schedule, Turn::Show];
    /// The servers get the whole text first, as that drops what they said of places in the old one.
    const RESTART: [Turn; 5] = [Turn::Announce, Turn::Track, Turn::Mirror, Turn::Schedule, Turn::Show];
}

/// Edits of the document that its view shows, in the order they were made.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Edits<'a> {
    pub(crate) changes: &'a [Change],
    /// Whether one of them touched a line break.
    pub(crate) lines: bool,
}

impl<'a> Edits<'a> {
    pub(crate) fn of(changes: &'a [Change]) -> Edits<'a> {
        let lines =
            |change: &Change| change.start.line != change.new_end.line || change.start.line != change.old_end.line;
        Edits {
            changes,
            lines: changes.iter().any(lines),
        }
    }
}

enum Work<V> {
    Nothing,
    Each(fn(&V, &Change)),
    Once(fn(&V, &Edits<'_>)),
}

/// One thing that follows the text of a view `V`.
pub(crate) struct Follower<V = EditorTextView> {
    /// The interval of its turn on Instruments' track.
    name: Name,
    turn: Turn,
    work: Work<V>,
    restart: Option<fn(&V)>,
}

impl<V> Follower<V> {
    /// Does `work` for each edit, in order.
    pub(crate) const fn each(name: Name, turn: Turn, work: fn(&V, &Change)) -> Follower<V> {
        Follower {
            name,
            turn,
            work: Work::Each(work),
            restart: None,
        }
    }

    /// Does `work` once for all edits made together.
    pub(crate) const fn once(name: Name, turn: Turn, work: fn(&V, &Edits<'_>)) -> Follower<V> {
        Follower {
            name,
            turn,
            work: Work::Once(work),
            restart: None,
        }
    }

    /// Follows edits by other ways and only starts anew with the others.
    pub(crate) const fn on_restart(name: Name, turn: Turn, restart: fn(&V)) -> Follower<V> {
        Follower {
            name,
            turn,
            work: Work::Nothing,
            restart: Some(restart),
        }
    }

    /// Starts anew from the document's text with `restart` once the editor is put back in step.
    pub(crate) const fn restarting(self, restart: fn(&V)) -> Follower<V> {
        Follower {
            name: self.name,
            turn: self.turn,
            work: match self.work {
                Work::Nothing => Work::Nothing,
                Work::Each(work) => Work::Each(work),
                Work::Once(work) => Work::Once(work),
            },
            restart: Some(restart),
        }
    }

    /// Takes the document's text of `view` from the start.
    pub(crate) fn restart(&self, view: &V) {
        if let Some(restart) = self.restart {
            restart(view);
        }
    }
}

impl<V> std::fmt::Debug for Follower<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.name.fmt(f)
    }
}

/// Everything that follows the text of an editor.
pub(crate) const FOLLOWERS: &[Follower] = &[
    crate::highlight::LINES,
    crate::fold::FOLDED,
    #[cfg(feature = "syntax")]
    crate::structure::EDITED,
    crate::multi::CARETS,
    #[cfg(feature = "lsp")]
    crate::insets::PLACED,
    crate::changes::STALE,
    #[cfg(feature = "lsp")]
    crate::lenses::PLACED,
    crate::excerpt::BOUNDS,
    crate::host::SERVERS,
    #[cfg(feature = "prediction")]
    crate::predict::PROPOSAL,
    crate::host::TOOLS,
    crate::host::READERS,
    crate::vim::COPY,
    crate::highlight::COLOURS,
    #[cfg(feature = "syntax")]
    crate::structure::PARSE,
    crate::recovery::CRASH_COPY,
    crate::conflict::MARKERS,
    crate::changes::MARKS,
    #[cfg(feature = "sticky")]
    crate::sticky::HEADERS,
    #[cfg(feature = "lsp")]
    crate::line_diagnostics::LINE_ENDS,
    #[cfg(feature = "blame")]
    crate::blame::LINE_END,
    crate::long_lines::WRAP,
    crate::file::DIRTY,
    crate::whitespace::MARKS,
    #[cfg(feature = "minimap")]
    crate::minimap::MAP,
    crate::container::NUMBERS,
    crate::fold::LAYOUT,
];

/// Has `followers` follow `changes`, which the document and `view` made.
pub(crate) fn follow<V>(followers: &[Follower<V>], view: &V, changes: &[Change]) {
    if changes.is_empty() {
        return;
    }
    let edits = Edits::of(changes);
    for turn in Turn::EDIT {
        for change in changes {
            for follower in at(followers, turn) {
                if let Work::Each(work) = follower.work {
                    step(follower.name, || work(view, change));
                }
            }
        }
        for follower in at(followers, turn) {
            if let Work::Once(work) = follower.work {
                step(follower.name, || work(view, &edits));
            }
        }
    }
}

/// Those of `followers` that start anew once the editor is put back in step, in the order they do.
pub(crate) fn restarting<V>(followers: &[Follower<V>]) -> impl Iterator<Item = &Follower<V>> {
    Turn::RESTART
        .into_iter()
        .flat_map(|turn| at(followers, turn))
        .filter(|follower| follower.restart.is_some())
}

fn at<V>(followers: &[Follower<V>], turn: Turn) -> impl Iterator<Item = &Follower<V>> {
    followers.iter().filter(move |follower| follower.turn == turn)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use ide_core::signpost::name;
    use ide_document::{Document, Edit};

    use super::*;

    type Heard = RefCell<Vec<String>>;

    /// Registered in no order of their stages, as features may.
    const SHUFFLED: &[Follower<Heard>] = &[
        Follower::once(name!("show"), Turn::Show, |heard: &Heard, edits| {
            heard
                .borrow_mut()
                .push(format!("show {} {}", edits.changes.len(), edits.lines));
        })
        .restarting(|heard: &Heard| heard.borrow_mut().push("show anew".into())),
        Follower::once(name!("schedule"), Turn::Schedule, |heard: &Heard, _| {
            heard.borrow_mut().push("schedule".into());
        }),
        Follower::each(name!("announce"), Turn::Announce, |heard: &Heard, change| {
            heard.borrow_mut().push(format!("announce {}", change.text));
        })
        .restarting(|heard: &Heard| heard.borrow_mut().push("announce anew".into())),
        Follower::once(name!("mirror"), Turn::Mirror, |heard: &Heard, _| {
            heard.borrow_mut().push("mirror".into());
        }),
        Follower::each(name!("track"), Turn::Track, |heard: &Heard, change| {
            heard.borrow_mut().push(format!("track {}", change.text));
        })
        .restarting(|heard: &Heard| heard.borrow_mut().push("track anew".into())),
        Follower::on_restart(name!("layout"), Turn::Show, |heard: &Heard| {
            heard.borrow_mut().push("layout anew".into());
        }),
    ];

    fn changes(texts: &[&str]) -> Vec<Change> {
        let mut document = Document::untitled("");
        texts
            .iter()
            .map(|text| {
                let edit = Edit {
                    range_utf16: 0..0,
                    text: (*text).to_string(),
                };
                document.apply(edit).unwrap()
            })
            .collect()
    }

    #[test]
    fn followers_take_their_turns_by_stage_and_not_by_registration() {
        let heard = Heard::default();
        follow(SHUFFLED, &heard, &changes(&["a", "b\n"]));
        assert_eq!(
            *heard.borrow(),
            [
                "track a",
                "track b\n",
                "announce a",
                "announce b\n",
                "mirror",
                "schedule",
                "show 2 true",
            ]
        );
        heard.borrow_mut().clear();
        follow(SHUFFLED, &heard, &changes(&["c"]));
        assert_eq!(heard.borrow().last().map(String::as_str), Some("show 1 false"));
        heard.borrow_mut().clear();
        follow(SHUFFLED, &heard, &[]);
        assert!(heard.borrow().is_empty(), "without an edit nothing follows");
    }

    #[test]
    fn a_restart_tells_the_servers_first_and_lays_out_last() {
        let heard = Heard::default();
        for follower in restarting(SHUFFLED) {
            follower.restart(&heard);
        }
        assert_eq!(
            *heard.borrow(),
            ["announce anew", "track anew", "show anew", "layout anew"]
        );
    }

    #[test]
    fn every_copy_of_the_text_in_an_editor_starts_anew_and_the_layout_comes_last() {
        for follower in FOLLOWERS.iter().filter(|follower| follower.turn == Turn::Mirror) {
            assert!(follower.restart.is_some(), "{follower:?} would keep the old text");
        }
        let last = restarting(FOLLOWERS).last().unwrap();
        assert_eq!(format!("{last:?}"), format!("{:?}", crate::fold::LAYOUT));
    }
}
