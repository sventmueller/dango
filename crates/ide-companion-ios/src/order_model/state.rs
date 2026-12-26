//! What the order screen holds while it is open: the order as last read, a draft's edits, what the user wrote to it
//! and what is on its way, and what each tap leads to.

use std::collections::HashMap;

use ide_companion::deliver::Failure;
use ide_companion::{Detail, DraftEdit, OrderAct, OrderAction, OrderView};
use splat_i18n::{t, tf};

use super::{Part, adopt, can_accept, cleaned, others, parts, primary, unsaved};

#[derive(Debug, Default)]
pub(crate) struct Order {
    view: Option<OrderView>,
    /// Why the order could not be read last time.
    error: Option<String>,
    parts: Vec<Part>,
    busy: bool,
    /// The user opened a file's diff on this screen.
    diff_opened: bool,
    /// What the user typed as answers, by request, kept until the Mac took them.
    answers: HashMap<String, String>,
    /// The comment or instruction the Mac refused, by its action, for the next try.
    unsent: HashMap<OrderAction, String>,
    /// A draft as the user edits it, which differs from the Mac's until it is saved.
    form: Option<DraftEdit>,
}

/// What covers the screen while there is no order to show.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Cover {
    Loading,
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Tap {
    /// Opens the diff of the file at this path.
    Diff(String),
    Do(OrderAction),
    AddCriterion,
    /// Asks whether the draft with this title may go.
    Discard(String),
}

/// What an action needs before the Mac hears of it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Send(OrderAct),
    /// Its text, starting as what the Mac refused before.
    Write(String),
    /// A confirmation for aborting the order with this title.
    Confirm(String),
    /// The diff has to be opened first.
    Unseen,
}

impl Order {
    pub(crate) fn view(&self) -> Option<&OrderView> {
        self.view.as_ref()
    }

    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    pub(crate) fn form(&self) -> Option<&DraftEdit> {
        self.form.as_ref()
    }

    /// Takes the Mac's answer, keeping a draft's unsaved edits, and the order shown before when it brings none.
    pub(crate) fn arrived(&mut self, found: Result<Detail, Failure>) {
        match found {
            Ok(Detail::Order(view)) => {
                self.form = adopt(self.form.take(), self.view.as_ref(), &view);
                self.answers.retain(|id, _| view.requests.iter().any(|r| r.id == *id));
                self.parts = parts(&view);
                self.view = Some(view);
                self.error = None;
            }
            Ok(_) => self.error = Some(t("Die Antwort des Macs passt nicht.").to_owned()),
            Err(why) => self.error = Some(why.into_reason()),
        }
    }

    /// Forgets why the last reading failed, for another try.
    pub(crate) fn retry(&mut self) {
        self.error = None;
    }

    pub(crate) fn cover(&self) -> Option<Cover> {
        match (&self.view, &self.error) {
            (Some(_), _) => None,
            (None, None) => Some(Cover::Loading),
            (None, Some(why)) => Some(Cover::Failed(why.clone())),
        }
    }

    /// The screen's title once the order has been read.
    pub(crate) fn title(&self) -> Option<&str> {
        let view = self.view.as_ref()?;
        Some(if view.draft.is_some() {
            t("Entwurf")
        } else {
            &view.title
        })
    }

    pub(crate) fn sections(&self) -> usize {
        self.parts.len()
    }

    pub(crate) fn part(&self, section: usize) -> Option<Part> {
        self.parts.get(section).copied()
    }

    pub(crate) fn section_of(&self, part: Part) -> Option<usize> {
        self.parts.iter().position(|p| *p == part)
    }

    pub(crate) fn rows(&self, section: usize) -> usize {
        let (Some(view), Some(part)) = (&self.view, self.part(section)) else {
            return 0;
        };
        match part {
            Part::Criteria => view.criteria.len(),
            Part::Requests => view.requests.len(),
            Part::Checks => view.checks.len(),
            Part::Files => view.files.len(),
            Part::Actions => others(view).len(),
            Part::DraftCriteria => self.criteria() + 1,
            Part::DraftFiles => view.draft.as_ref().map_or(0, |d| d.files.len()),
            Part::State
            | Part::Description
            | Part::Primary
            | Part::DraftTitle
            | Part::DraftDescription
            | Part::DraftCourse
            | Part::DraftStart
            | Part::DraftDiscard => 1,
        }
    }

    fn criteria(&self) -> usize {
        self.form.as_ref().map_or(0, |f| f.criteria.len())
    }

    pub(crate) fn footer(&self, section: usize) -> Option<String> {
        let (view, part) = (self.view.as_ref()?, self.part(section)?);
        let accepts = primary(view) == Some(OrderAction::Accept);
        // The first section says that what follows is the state read before.
        let stale = (section == 0).then_some(self.error.as_ref()).flatten();
        if let Some(why) = stale {
            return Some(tf("Nicht auf dem neuesten Stand: {}", &[why]));
        }
        Some(match part {
            Part::Primary if accepts && view.fingerprint.is_none() => {
                t("Das Ergebnis hat noch keinen Fingerabdruck; lade neu.").to_owned()
            }
            Part::Primary if accepts && !can_accept(view, self.diff_opened) => {
                t("Öffne vor der Abnahme den Diff einer geänderten Datei.").to_owned()
            }
            Part::Files => t("Tippe auf eine Datei, um ihren Diff zu sehen.").to_owned(),
            Part::DraftCourse => t("Mit Planung schreibt ein Planer aus deiner Beschreibung Spezifikation und Kriterien, die du freigibst. Direkt baut der Builder nach deinen Kriterien.").to_owned(),
            Part::DraftFiles => t("Anhänge änderst du am Mac.").to_owned(),
            Part::DraftStart => {
                let mut lines = view.draft.as_ref().map(|d| d.messages.clone()).unwrap_or_default();
                lines.push(t("Änderungen werden gesichert, wenn du zurückgehst.").to_owned());
                lines.join("\n")
            }
            _ => return None,
        })
    }

    /// The prominent button's action and whether it takes a tap now.
    pub(crate) fn primary(&self) -> Option<(OrderAction, bool)> {
        let view = self.view.as_ref()?;
        let action = primary(view)?;
        let ready = action != OrderAction::Accept || can_accept(view, self.diff_opened);
        Some((action, ready && !self.busy))
    }

    /// What a tap on row `row` of section `section` does, nothing while a command is on its way; files open anyway.
    pub(crate) fn tap(&self, section: usize, row: usize) -> Option<Tap> {
        let view = self.view.as_ref()?;
        match self.part(section)? {
            Part::Files => view.files.get(row).map(|file| Tap::Diff(file.path.clone())),
            _ if self.busy => None,
            Part::Actions => others(view).get(row).copied().map(Tap::Do),
            Part::DraftCriteria => (row == self.criteria()).then_some(Tap::AddCriterion),
            Part::DraftDiscard => Some(Tap::Discard(self.draft_title(view))),
            _ => None,
        }
    }

    /// What the draft is called as edited, or as the Mac has it while the title is empty.
    fn draft_title(&self, view: &OrderView) -> String {
        let typed = self.form.as_ref().map_or("", |f| f.title.trim());
        if typed.is_empty() { &view.title } else { typed }.to_owned()
    }

    /// What doing `action` takes now.
    pub(crate) fn step(&self, action: OrderAction) -> Option<Step> {
        let view = self.view.as_ref()?;
        Some(match action {
            OrderAction::Approve => Step::Send(OrderAct::Approve),
            OrderAction::Continue => Step::Send(OrderAct::Continue),
            OrderAction::Resume => Step::Send(OrderAct::Resume),
            OrderAction::Comment | OrderAction::Back => {
                Step::Write(self.unsent.get(&action).cloned().unwrap_or_default())
            }
            OrderAction::Accept => match &view.fingerprint {
                Some(fingerprint) if can_accept(view, self.diff_opened) => Step::Send(OrderAct::Accept {
                    fingerprint: fingerprint.clone(),
                }),
                _ => Step::Unseen,
            },
            OrderAction::Abort => Step::Confirm(view.title.clone()),
        })
    }

    /// What the user typed as the answer to `request`.
    pub(crate) fn typed(&self, request: &str) -> &str {
        self.answers.get(request).map_or("", String::as_str)
    }

    /// Keeps `text` as the answer to `request`, so a redraw or a refusal does not lose it.
    pub(crate) fn type_answer(&mut self, request: &str, text: String) {
        self.answers.insert(request.to_owned(), text);
    }

    /// A command is on its way.
    pub(crate) fn sent(&mut self) {
        self.busy = true;
    }

    /// The Mac carried `act` out, or did not when `done` is false, which keeps the user's text for another try.
    pub(crate) fn settled(&mut self, act: &OrderAct, done: bool) {
        self.busy = false;
        match act {
            OrderAct::Answer { request, .. } if done => {
                self.answers.remove(request);
            }
            OrderAct::Comment(text) => self.keep(OrderAction::Comment, text, done),
            OrderAct::Back(text) => self.keep(OrderAction::Back, text, done),
            _ => {}
        }
    }

    fn keep(&mut self, action: OrderAction, text: &str, done: bool) {
        if done {
            self.unsent.remove(&action);
        } else {
            self.unsent.insert(action, text.to_owned());
        }
    }

    /// The user saw a file's diff: whether the Mac has to learn it, which it does once.
    pub(crate) fn diff_seen(&mut self) -> bool {
        let needs = self.view.as_ref().is_some_and(|v| v.needs_diff);
        !std::mem::replace(&mut self.diff_opened, true) && needs
    }

    /// The Mac did not take that a diff was opened, so accepting waits for the next one.
    pub(crate) fn diff_unheard(&mut self) {
        self.diff_opened = false;
    }

    pub(crate) fn edit(&mut self, f: impl FnOnce(&mut DraftEdit)) {
        if let Some(form) = &mut self.form {
            f(form);
        }
    }

    /// Whether starting the draft is worth trying: the Mac says it can start, or the user changed what it read.
    pub(crate) fn can_start(&self) -> bool {
        let Some(view) = &self.view else { return false };
        let startable = view.draft.as_ref().is_some_and(|d| d.startable);
        !self.busy && (startable || self.form.as_ref().is_some_and(|f| unsaved(f, view)))
    }

    /// Adds an empty criterion, which saving drops while it stays empty, and names its row.
    pub(crate) fn add_criterion(&mut self) -> Option<usize> {
        let form = self.form.as_mut()?;
        form.criteria.push(String::new());
        Some(form.criteria.len() - 1)
    }

    /// Whether a swipe can remove row `row` of section `section`.
    pub(crate) fn removable(&self, section: usize, row: usize) -> bool {
        !self.busy && self.part(section) == Some(Part::DraftCriteria) && row < self.criteria()
    }

    pub(crate) fn remove_criterion(&mut self, row: usize) {
        self.edit(|form| {
            if row < form.criteria.len() {
                form.criteria.remove(row);
            }
        });
    }

    /// The draft as edited, to start it.
    pub(crate) fn start(&self) -> Option<OrderAct> {
        self.form.as_ref().map(|form| OrderAct::StartDraft(cleaned(form)))
    }

    /// The draft is started or discarded, so its edits are nothing to save.
    pub(crate) fn gone(&mut self) {
        self.form = None;
    }

    /// What the Mac has to keep as the user leaves the screen: unsaved edits, unless a command already took them.
    pub(crate) fn leaving(&self) -> Option<OrderAct> {
        let (form, view) = (self.form.as_ref()?, self.view.as_ref()?);
        (!self.busy && unsaved(form, view)).then(|| OrderAct::EditDraft(cleaned(form)))
    }
}

/// The command that answers `request` with `text`, none for an empty one.
pub(crate) fn answer(request: &str, text: &str) -> Option<OrderAct> {
    let text = text.trim();
    (!text.is_empty()).then(|| OrderAct::Answer {
        request: request.to_owned(),
        text: text.to_owned(),
    })
}

#[cfg(test)]
mod tests;
