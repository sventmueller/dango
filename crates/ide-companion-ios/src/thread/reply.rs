//! How the thread screen answers the requests that wait: a button of a card, the question's sheet, or a typed
//! message, which answers the request rather than waiting behind it where the Mac takes that.

use ide_companion::{ANSWERS_CHOICE, Action, CANCEL_CHOICE, RequestKind, TEXT_CHOICE};
use objc2::DefinedClass;
use objc2::rc::Weak;
use splat_i18n::{t, tf};

use super::ThreadController;
use super::ask::{self, Decided};
use super::card::{OPEN, STOP};

impl ThreadController {
    /// The user tapped `choice` on the card of request `entry`.
    pub(super) fn chosen(&self, entry: u64, choice: &str) {
        match choice {
            OPEN => self.open_sheet(entry),
            STOP => self.stop(),
            _ => self.answer(entry, choice, None, Vec::new()),
        }
    }

    /// Sends `text` as the answer to the request that waits, if the Mac takes typed answers for it; false otherwise.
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

    fn open_sheet(&self, entry: u64) {
        let request = self
            .ivars()
            .feed
            .borrow()
            .requests()
            .into_iter()
            .find(|r| r.entry == entry);
        let Some(request) = request else { return };
        let weak = Weak::from(self);
        let sheet = ask::present(self, &request, move |decided| {
            let Some(this) = weak.load() else { return };
            match decided {
                Decided::Answers(answers) => this.answer(entry, ANSWERS_CHOICE, None, answers),
                Decided::Cancel => this.answer(entry, CANCEL_CHOICE, None, Vec::new()),
            }
        });
        *self.ivars().ask.borrow_mut() = Some(Weak::from(&*sheet));
    }

    /// With the demo launched with `-ask [empty|pick|type]`, opens the waiting question's sheet once, as
    /// `cargo xtask companion --demo` pictures it without taps.
    pub(super) fn demo_sheet(&self) {
        if !self.ivars().demo || self.ivars().ask.borrow().is_some() {
            return;
        }
        let arguments: Vec<String> = std::env::args().collect();
        let Some(at) = arguments.iter().position(|a| a == "-ask") else {
            return;
        };
        let entry = (self.ivars().feed.borrow().requests().into_iter())
            .find(super::card::sheet)
            .map(|request| request.entry);
        let Some(entry) = entry else { return };
        self.open_sheet(entry);
        let sheet = self.ivars().ask.borrow().as_ref().and_then(Weak::load);
        if let Some(sheet) = sheet {
            sheet.fill(arguments.get(at + 1).map_or("empty", String::as_str));
        }
    }

    /// Closes the question's sheet once its request no longer waits, as when it was answered on the Mac.
    pub(super) fn close_gone_sheet(&self) {
        let sheet = self.ivars().ask.borrow().as_ref().and_then(Weak::load);
        let Some(sheet) = sheet else { return };
        let open = self
            .ivars()
            .feed
            .borrow()
            .requests()
            .iter()
            .any(|r| r.entry == sheet.entry());
        if !open {
            self.ivars().ask.borrow_mut().take();
            sheet.dismissViewControllerAnimated_completion(true, None);
        }
    }

    fn answer(&self, entry: u64, choice: &str, text: Option<String>, answers: Vec<String>) {
        self.ivars().feed.borrow_mut().answer(entry, choice);
        self.redraw();
        let action = Action::Answer {
            session: self.ivars().session.clone(),
            entry,
            choice: choice.to_owned(),
            text,
            answers,
        };
        self.send(action, Vec::new(), move |this, result| match result {
            Ok(()) => this.poll(),
            Err(why) => {
                this.ivars().feed.borrow_mut().unanswer(entry);
                this.redraw();
                this.alert(&why);
            }
        });
    }

    pub(super) fn stop(&self) {
        self.ivars().feed.borrow_mut().set_stopping(true);
        self.update_bar();
        let action = Action::Stop {
            session: self.ivars().session.clone(),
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
