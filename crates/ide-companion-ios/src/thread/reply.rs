//! How the thread screen answers the requests that wait: a button of a card, the question's panel, or a typed
//! message, which answers the request rather than waiting behind it where the Mac takes that.

use ide_companion::{ANSWERS_CHOICE, Action, CANCEL_CHOICE, RequestKind, TEXT_CHOICE};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use splat_i18n::{t, tf};

use super::ThreadController;
use super::ask::{self, Decided};
use super::card;
use crate::appearance::guarded;
use crate::remote;

impl ThreadController {
    /// The user tapped `choice` on the card of request `entry`.
    pub(super) fn chosen(&self, entry: u64, choice: &str) {
        self.answer(entry, choice, None, Vec::new());
    }

    /// Sends `text` as the answer to the request that waits, if the Mac takes typed answers for it; false otherwise.
    /// A refused answer puts `text` back into the input.
    pub(super) fn answer_typed(&self, text: &str) -> bool {
        let entry = self.ivars().feed.borrow().typed_answer().map(|request| request.entry);
        let Some(entry) = entry.filter(|_| !text.trim().is_empty()) else {
            return false;
        };
        self.answer(entry, TEXT_CHOICE, Some(text.to_owned()), Vec::new());
        true
    }

    /// What the input says while it is empty: what a typed message does with the request that waits.
    pub(super) fn hint(&self) -> String {
        let feed = self.ivars().feed.borrow();
        match feed.typed_answer() {
            Some(request) => match request.kind {
                RequestKind::Question if request.questions.len() > 1 => t("Eigene Antwort auf alle Fragen"),
                RequestKind::Question => t("Eigene Antwort auf die Frage"),
                RequestKind::Permission => t("Mit Begründung ablehnen"),
                RequestKind::Plan => t("Kommentar zum ganzen Plan"),
            }
            .to_owned(),
            None => (self.ivars().agent.borrow().as_deref())
                .map(|agent| tf("Nachricht an {}", &[agent]))
                .unwrap_or_default(),
        }
    }

    /// Shows the panel of the first question that waits for it, and takes the panel away once that question is gone,
    /// so it stays open when the user leaves the thread and comes back.
    pub(super) fn sync_panel(&self) {
        let (waiting, sending) = {
            let feed = self.ivars().feed.borrow();
            let waiting = (feed.requests().into_iter()).find(card::sheet);
            let sending = waiting.as_ref().is_some_and(|r| feed.answered(r.entry).is_some());
            (waiting, sending)
        };
        let shown = self.ivars().ask.borrow().clone();
        if let Some(panel) = shown.filter(|panel| Some(panel.entry()) == waiting.as_ref().map(|r| r.entry)) {
            // The panel stays with what the user picked until the Mac took the answer, and takes it again if not.
            return panel.set_sending(sending);
        }
        let old = self.ivars().ask.borrow_mut().take();
        if let Some(old) = old {
            old.remove();
        }
        let Some(request) = waiting else {
            return self.show_thread(true);
        };
        let entry = request.entry;
        let weak = Weak::from(self);
        if let Some(view) = self.view() {
            view.endEditing(true);
        }
        let panel = ask::embed(self, &request, move |decided| {
            let Some(this) = weak.load() else { return };
            match decided {
                Decided::Answers(answers) => this.answer(entry, ANSWERS_CHOICE, None, answers),
                Decided::Cancel => this.answer(entry, CANCEL_CHOICE, None, Vec::new()),
            }
        });
        panel.set_sending(sending);
        *self.ivars().ask.borrow_mut() = Some(panel);
        self.show_thread(false);
    }

    /// Shows the history and the bar, or hides them behind the question's panel.
    fn show_thread(&self, visible: bool) {
        if let Some(table) = self.ivars().table.get() {
            table.setHidden(!visible);
        }
        if let Some(bar) = self.ivars().bar.get() {
            bar.root.setHidden(!visible);
        }
    }

    /// With the demo launched with `-ask [empty|pick|type]`, fills the waiting question's panel once, and with `-rows`
    /// adds the prompt rows and with `-pictures` shows the tools' pictures, as `cargo xtask companion --demo` pictures them without taps.
    pub(super) fn demo_fill(&self) {
        if !self.ivars().demo {
            return;
        }
        self.demo_rows();
        self.demo_pictures();
        let arguments: Vec<String> = std::env::args().collect();
        let Some(at) = arguments.iter().position(|a| a == "-ask") else {
            return;
        };
        let panel = self.ivars().ask.borrow().clone();
        if let Some(panel) = panel {
            panel.fill(arguments.get(at + 1).map_or("empty", String::as_str));
        }
    }

    /// Answers request `entry` with `choice`, keeping its card or panel busy until the Mac's receipt says the agent
    /// took it; a refusal, or no receipt in time, gives the card and a typed `text` back (E283).
    fn answer(&self, entry: u64, choice: &str, text: Option<String>, answers: Vec<String>) {
        let Some(token) = self.ivars().feed.borrow().token(entry) else {
            return self.alert(t("Die Anfrage wartet nicht mehr."));
        };
        self.ivars().feed.borrow_mut().answer(entry, choice);
        self.redraw();
        let typed = text.clone().filter(|_| choice == TEXT_CHOICE);
        let action = Action::Answer {
            session: self.session(),
            entry,
            token,
            choice: choice.to_owned(),
            text,
            answers,
        };
        let weak = Weak::from(self);
        let alive = remote::watch(self);
        remote::act_while(self.mtm(), action, self.ivars().demo, alive, move |_, result| {
            let Some(this) = weak.load() else { return };
            guarded((), || match result {
                Ok(()) => this.poll(),
                Err(why) => {
                    this.ivars().feed.borrow_mut().unanswer(entry);
                    this.redraw();
                    if let Some(typed) = &typed {
                        this.give_back(typed);
                    }
                    this.alert(&why);
                }
            });
        });
    }

    /// Puts the typed answer `text` the Mac refused back into the input, unless the user typed something else since.
    fn give_back(&self, text: &str) {
        let Some(bar) = self.ivars().bar.get() else { return };
        if bar.typed().trim().is_empty() {
            bar.set_typed(text);
            self.update_bar();
        }
    }

    pub(super) fn stop(&self) {
        self.ivars().feed.borrow_mut().set_stopping(true);
        self.update_bar();
        let action = Action::Stop {
            session: self.session(),
        };
        self.send(action, Vec::new(), |this, result| match result {
            Ok(()) => this.poll(),
            Err(why) => {
                this.ivars().feed.borrow_mut().set_stopping(false);
                this.update_bar();
                this.alert(&why);
            }
        });
    }
}
