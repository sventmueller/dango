//! The request the completion list waits for: a later one, closing the list or a cursor that left its place ends it
//! and tells the servers.

use ide_lsp::Ticket;
use ide_lsp::lsp_types::CompletionItem;
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_foundation::NSRange;

use crate::editor::Editor;
use crate::held::completion::{Answer, Completion, CompletionList, Origin, Place, Stand, Waiting, stand, supersede};
use crate::snippets;

fn place_of(view: &dyn Editor) -> Place {
    let selection = view.selectedRange();
    Place {
        revision: view.document().revision(),
        at: selection.location,
        length: selection.length,
    }
}

/// The list of `completion`, if a request for `view` was made that nothing ended yet.
pub(super) fn waiting_for(completion: &Completion, view: &dyn Editor) -> Option<Retained<CompletionList>> {
    let list = completion.list.borrow().clone()?;
    let ours = list
        .ivars()
        .waiting
        .borrow()
        .as_ref()
        .is_some_and(|waiting| waiting.view == view.serial());
    ours.then_some(list)
}

/// Gives up the request for `view` whose list does not show yet once the cursor left the place it was made for.
pub(super) fn give_up_left(completion: &Completion, view: &dyn Editor) {
    if let Some(list) = waiting_for(completion, view)
        && !list.shows_for(view)
        && list.stand(view) == Stand::Gone
    {
        list.close();
    }
}

/// Whether `typed`, now the end of the text before the cursor, goes on typing the prefix of a snippet among `items`.
pub(super) fn any_goes_on(view: &dyn Editor, typed: &str, items: &[CompletionItem], origins: &[Origin]) -> bool {
    let before = snippets::before(view);
    let mut rows = items.iter().zip(origins);
    rows.any(|(item, origin)| origin.is_snippet() && snippets::goes_on(&before, typed, &item.label))
}

impl CompletionList {
    /// Ends the request before, whose servers need not work on it any more, and waits for `next`.
    pub(super) fn supersede(&self, next: Option<Waiting>) {
        supersede(&self.ivars().waiting, next, Ticket::cancel);
    }

    /// Waits for the answers to a request made at the selection of `view`, which `tickets` cancel.
    pub(super) fn wait_at(&self, view: &dyn Editor, tickets: Vec<Ticket>) {
        self.supersede(Some(Waiting {
            view: view.serial(),
            place: place_of(view),
            tickets,
        }));
    }

    /// How the selection of `view` stands to where the request was made.
    fn stand(&self, view: &dyn Editor) -> Stand {
        let waiting = self.ivars().waiting.borrow();
        let Some(waiting) = waiting.as_ref().filter(|waiting| waiting.view == view.serial()) else {
            return Stand::Gone;
        };
        stand(waiting.place, place_of(view), |typed| {
            view.string()
                .substringWithRange(NSRange::new(typed.start, typed.len()))
                .to_string()
        })
    }

    /// Whether `answer` still belongs where the cursor of `view` is: the list shown followed it there, or what was
    /// typed since the request goes on with the word or with the prefix of a snippet in `answer`.
    pub(super) fn fits(&self, view: &dyn Editor, answer: &Answer) -> bool {
        let selection = view.selectedRange();
        if self.shows_for(view) && self.ivars().followed.get() == (selection.location, selection.length) {
            return true;
        }
        match self.stand(view) {
            Stand::Here => true,
            Stand::Punctuated(typed) => any_goes_on(view, &typed, &answer.items, &answer.origins),
            Stand::Gone => false,
        }
    }
}
