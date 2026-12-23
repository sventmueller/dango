//! How the thread screen answers the requests that wait: a button of a card, the question's panel, or a typed
//! message, which answers the request rather than waiting behind it where the Mac takes that.

use std::cell::RefCell;

use ide_companion::{ANSWERS_CHOICE, CANCEL_CHOICE, TEXT_CHOICE};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use splat_i18n::t;

use super::ThreadController;
use super::ask::{self, AskController};
use super::bar::Bar;
use super::card;
use crate::appearance::guarded;
use crate::ask_model::Decided;
use crate::remote;
use crate::thread_model::requests::{Requests, answer};

#[derive(Default)]
pub(super) struct Asks {
    requests: RefCell<Requests>,
    /// The panel of the question that waits, while it shows.
    panel: RefCell<Option<Retained<AskController>>>,
}

impl Asks {
    /// Brings the cards over `bar` and the panel up to what waits in `thread`.
    pub(super) fn show(&self, thread: &ThreadController, bar: &Bar) {
        let changed = self.requests.borrow_mut().update(&thread.ivars().feed.borrow());
        if changed {
            self.show_cards(thread, bar);
        }
        self.sync_panel(thread);
    }

    fn show_cards(&self, thread: &ThreadController, bar: &Bar) {
        for old in bar.cards.arrangedSubviews() {
            old.removeFromSuperview();
        }
        let requests = self.requests.borrow();
        for (request, answered) in requests.cards() {
            let weak = Weak::from(thread);
            let entry = request.entry;
            let choose = move |choice: &str| {
                if let Some(thread) = weak.load() {
                    guarded((), || Self::answer(&thread, entry, choice, (None, Vec::new())));
                }
            };
            bar.cards
                .addArrangedSubview(&card::card(thread.mtm(), request, answered, choose));
        }
        bar.cards.setHidden(requests.cards().next().is_none());
    }

    /// Shows the panel of the first question that waits for it, and takes the panel away once that question is gone,
    /// so it stays open when the user leaves the thread and comes back.
    fn sync_panel(&self, thread: &ThreadController) {
        let waiting = (self.requests.borrow().panel()).map(|(request, sending)| (request.clone(), sending));
        let shown = self.panel.borrow().clone();
        if let (Some(panel), Some((request, sending))) = (&shown, &waiting)
            && panel.entry() == request.entry
        {
            // The panel stays with what the user picked until the Mac took the answer, and takes it again if not.
            return panel.set_sending(*sending);
        }
        *self.panel.borrow_mut() = None;
        if let Some(old) = shown {
            old.remove();
        }
        let Some((request, sending)) = waiting else {
            return thread.show_history(true);
        };
        let entry = request.entry;
        let weak = Weak::from(thread);
        if let Some(view) = thread.view() {
            view.endEditing(true);
        }
        let panel = ask::embed(thread, request, move |decided| {
            let Some(thread) = weak.load() else { return };
            match decided {
                Decided::Answers(answers) => Self::answer(&thread, entry, ANSWERS_CHOICE, (None, answers)),
                Decided::Cancel => Self::answer(&thread, entry, CANCEL_CHOICE, (None, Vec::new())),
            }
        });
        panel.set_sending(sending);
        *self.panel.borrow_mut() = Some(panel);
        thread.show_history(false);
    }

    pub(super) fn panel(&self) -> Option<Retained<AskController>> {
        self.panel.borrow().clone()
    }

    /// Sends `text` as the answer to the request of `thread` that waits.
    pub(super) fn answer_typed(thread: &ThreadController, text: String) {
        let entry = (thread.ivars().feed.borrow().typed_answer()).map(|request| request.entry);
        if let Some(entry) = entry {
            Self::answer(thread, entry, TEXT_CHOICE, (Some(text), Vec::new()));
        }
    }

    /// Answers request `entry` of `thread` with `choice` and its text or answers `said`, keeping its card or panel busy
    /// until the Mac's receipt says the agent took it; a refusal, or no receipt in time, gives the card and a typed text
    /// back (E283).
    fn answer(thread: &ThreadController, entry: u64, choice: &str, said: (Option<String>, Vec<String>)) {
        let ivars = thread.ivars();
        let sent = answer(&mut ivars.feed.borrow_mut(), thread.session(), entry, choice, said);
        let Some(sent) = sent else {
            return thread.alert(t("Die Anfrage wartet nicht mehr."));
        };
        thread.redraw();
        let (weak, typed) = (Weak::from(thread), sent.typed);
        let alive = remote::watch(thread);
        remote::act_while(thread.mtm(), sent.action, ivars.demo, alive, move |_, result| {
            let Some(thread) = weak.load() else { return };
            guarded((), || match result {
                Ok(()) => thread.poll(),
                Err(why) => {
                    thread.ivars().feed.borrow_mut().unanswer(entry);
                    thread.redraw();
                    if let Some(typed) = &typed {
                        thread.give_back(typed);
                    }
                    thread.alert(&why);
                }
            });
        });
    }
}
