//! Speech in the conversation with the central agent (docs/phase-43.md, E626, E633): the one switch of it, and what
//! the user may have done there by their voice. The iPhone's app asks this before it reads something aloud, and the
//! server before it carries it out.

use crate::wire::{Card, CardAsk, CardState, Marks, Way};
use crate::words::is_verbatim;

/// Whether the user can speak with the central agent. While this is off, no server takes or offers any of it, and the
/// app shows none of it either, whatever a server says.
pub const IS_ON: bool = false;

/// Whether the user's spoken yes may have `card` done: only work whose place is known, and only where it says nothing
/// but what the user `spoke` or where nothing foreign stands on the card or in the conversation, which has `marks` now.
pub fn may_go<'a>(card: &Card, spoke: impl IntoIterator<Item = &'a str>, marks: Marks) -> bool {
    let CardAsk::Work {
        project: Some(_),
        way: Way::Start | Way::Send | Way::Resume,
        text,
        ..
    } = &card.ask
    else {
        return false;
    };
    let is_own = spoke.into_iter().any(|said| is_verbatim(text, said));
    card.state == CardState::Open && (is_own || !card.marks.with(marks).foreign)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::ProjectRef;

    const FOREIGN: Marks = Marks {
        private: false,
        foreign: true,
    };

    fn work(text: &str, marks: Marks) -> Card {
        Card {
            state: CardState::Open,
            revision: 1,
            ask: CardAsk::Work {
                project: Some(ProjectRef {
                    workspace: "1".into(),
                    name: "shop".into(),
                    path: String::new(),
                }),
                fits: Vec::new(),
                agent: "claude".into(),
                agent_name: "Claude".into(),
                mode: "Ask".into(),
                thread: None,
                title: String::new(),
                way: Way::Start,
                text: text.into(),
                files: Vec::new(),
            },
            marks,
            note: String::new(),
        }
    }

    #[test]
    fn work_goes_by_a_yes_in_the_users_own_words_or_where_nothing_foreign_stands() {
        let none = Marks::default();
        assert!(may_go(&work("Test it", none), [], none));
        assert!(!may_go(&work("Test it", FOREIGN), [], none), "the card came of it");
        assert!(!may_go(&work("Test it", none), [], FOREIGN), "it stands there by now");
        assert!(may_go(&work("Test it", FOREIGN), ["Hello", "Test it"], FOREIGN));
        assert!(!may_go(&work("Test it and push", FOREIGN), ["Test it"], FOREIGN));
    }

    #[test]
    fn nothing_but_open_work_for_a_known_project_goes_by_a_yes() {
        let none = Marks::default();
        let may = |change: &dyn Fn(&mut Card)| {
            let mut card = work("Test it", none);
            change(&mut card);
            may_go(&card, ["Test it"], none)
        };
        assert!(may(&|_| {}));
        for state in [
            CardState::Taken,
            CardState::Done,
            CardState::Unclear,
            CardState::Unknown,
        ] {
            assert!(!may(&|card| card.state = state), "{state:?}");
        }
        assert!(!may(&|card| {
            if let CardAsk::Work { project, .. } = &mut card.ask {
                *project = None;
            }
        }));
        assert!(!may(&|card| {
            if let CardAsk::Work { way, .. } = &mut card.ask {
                *way = Way::Unknown;
            }
        }));
        let search = CardAsk::Search {
            connection: "Mail".into(),
            action: "search".into(),
            target: "Mail".into(),
            arguments: "Test it".into(),
            connection_id: None,
            mark: None,
        };
        let calendar = CardAsk::Calendar {
            question: "Add it?".into(),
            text: "Test it".into(),
            change: String::new(),
        };
        for ask in [search, calendar, CardAsk::Unknown] {
            assert!(!may(&|card| card.ask = ask.clone()), "{ask:?}");
        }
    }
}
