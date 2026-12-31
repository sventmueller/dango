//! The drafts of the central agent on the iPhone: the lines of their list, and one on the desk, where the user changes
//! it and sends exactly what shows (docs/phase-43.md, E628).

use ide_central::model::draft::{self, Editing, sends_same};
use ide_central::model::talk::marked;
use ide_central::wire::{Call, Draft, DraftDeed, DraftKind, DraftState, Drafts};
use splat_i18n::{t, tf};

/// The most bytes the files of a draft have together, as the server takes them.
pub(crate) const MOST_BYTES: u64 = 18 * 1024 * 1024;

/// The draft reads differently than what the user agreed to send, so it stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChangedMeanwhile;

impl ChangedMeanwhile {
    pub(crate) fn words(self) -> &'static str {
        t("Der Entwurf wurde inzwischen geändert und nicht gesendet. Lies ihn noch einmal.")
    }
}

/// A draft in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) id: String,
    /// The name of an SF Symbol.
    pub(crate) symbol: &'static str,
    pub(crate) title: String,
    /// The connection it goes through, how it stands and its first words.
    pub(crate) below: String,
    pub(crate) fails: bool,
}

/// The lines of those that wait for the user and of those that are through; `written` writes a time.
pub(crate) fn lines(drafts: &Drafts, written: &dyn Fn(u64) -> String) -> (Vec<Line>, Vec<Line>) {
    let (open, through): (Vec<&Draft>, Vec<&Draft>) = (drafts.drafts.iter()).partition(|draft| {
        matches!(
            draft.state,
            DraftState::Open | DraftState::Sending | DraftState::Unclear
        )
    });
    let lines = |drafts: Vec<&Draft>| drafts.into_iter().map(|draft| line(draft, written)).collect();
    (lines(open), lines(through))
}

fn line(draft: &Draft, written: &dyn Fn(u64) -> String) -> Line {
    let state = match draft.state {
        DraftState::Open if draft.note.is_empty() => written(draft.at),
        DraftState::Open => draft.note.clone(),
        DraftState::Sending => t("Wird gesendet …").to_owned(),
        DraftState::Sent => tf("Gesendet: {}", &[&written(draft.at)]),
        DraftState::Unclear => t("Unklar, ob er angekommen ist").to_owned(),
    };
    let first = draft.text.lines().map(str::trim).find(|line| !line.is_empty());
    Line {
        id: draft.id.clone(),
        symbol: match draft.kind {
            DraftKind::Mail => "envelope",
            DraftKind::Message | DraftKind::Unknown => "text.bubble",
            DraftKind::Ticket => "ticket",
        },
        title: draft::title(draft),
        below: format!("{} · {state}\n{}", draft.connection_name, first.unwrap_or_default()),
        fails: draft.state == DraftState::Unclear,
    }
}

/// A row that only says something of the draft, by its name.
pub(crate) type Fact = (String, String);

/// Through which connection it goes and what that does with it, and what else is sent that the user cannot change.
pub(crate) fn facts(draft: &Draft) -> Vec<Fact> {
    let mut facts = vec![(t("Über").to_owned(), draft.connection_name.clone())];
    if !draft.target.is_empty() && draft.target != draft.connection_name {
        facts.push((t("Geht an").to_owned(), draft.target.clone()));
    }
    if draft.kind != DraftKind::Mail {
        facts.push((t("Aktion").to_owned(), draft::action(draft)));
    }
    let fixed = draft.arguments.iter().filter(|(_, value)| !value.is_string());
    facts.extend(fixed.map(|(name, value)| (name.clone(), value.to_string())));
    facts
}

pub(crate) fn has_to(draft: &Draft) -> bool {
    draft.kind == DraftKind::Mail || !draft.to.is_empty()
}

pub(crate) fn subject_title(draft: &Draft) -> &'static str {
    if draft.kind == DraftKind::Mail {
        t("Betreff")
    } else {
        t("Titel")
    }
}

/// The recipients in `typed`, which commas, semicolons or lines part.
pub(crate) fn recipients(typed: &str) -> Vec<String> {
    let parts = typed.split([',', ';', '\n']).map(str::trim);
    parts.filter(|one| !one.is_empty()).map(str::to_owned).collect()
}

/// How far sending got, by which the page knows whether the user can write in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Sending {
    #[default]
    No,
    /// The user agreed, and what they changed goes to the server first.
    Asked,
    Runs,
    /// The server gave no good answer, so only the draft as it is read next tells whether it left.
    Unknown,
}

/// What goes to the server next.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Step {
    Save(Call),
    Send(Call),
}

impl Step {
    pub(crate) fn call(&self) -> &Call {
        match self {
            Step::Save(call) | Step::Send(call) => call,
        }
    }
}

/// How a page of the draft looks beside what the fields say, by which it knows whether to draw itself anew.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Look {
    pub(crate) notice: Option<draft::Notice>,
    /// The draft was changed elsewhere while the user changed it here.
    pub(crate) outrun: bool,
    pub(crate) gone: bool,
    pub(crate) may_write: bool,
    /// The marks above the text: who wrote it, and whose content stands behind it.
    pub(crate) marks: Vec<&'static str>,
    pub(crate) files: Vec<(String, String, u64)>,
    pub(crate) takes_files: bool,
    pub(crate) copies: bool,
    pub(crate) discards: bool,
}

/// A draft with what the user changed of it and how far sending it got.
#[derive(Debug, Default)]
pub(crate) struct Desk {
    draft: Option<Draft>,
    editing: Option<Editing>,
    sending: Sending,
    /// What the user agreed to send.
    seen: Option<Draft>,
    /// The user sent it and it came back, so its note says why.
    tried: bool,
    gone: bool,
}

impl Desk {
    /// Goes on with what the user changed on an earlier look at the page.
    pub(crate) fn with(kept: Option<Editing>) -> Desk {
        let kept = kept.map(|mut editing| {
            // Whether the server took what was on its way shows in the draft it has.
            editing.refused();
            editing
        });
        Desk {
            editing: kept,
            ..Desk::default()
        }
    }

    pub(crate) fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    pub(crate) fn editing(&self) -> Option<&Editing> {
        self.editing.as_ref()
    }

    /// The draft as it shows, with the user's changes.
    pub(crate) fn shown(&self) -> Option<Draft> {
        Some(self.editing.as_ref()?.shown(self.draft.as_ref()?))
    }

    /// What the user changed and the server does not have, for the next look at the page.
    pub(crate) fn to_keep(&self) -> Option<Editing> {
        self.editing.clone().filter(|editing| editing.is_edited() && !self.gone)
    }

    /// Takes in the draft as the server has it, or that it has none.
    pub(crate) fn take(&mut self, found: Option<Draft>) {
        self.gone = found.is_none();
        if self.sending == Sending::Unknown {
            self.sending = Sending::No;
        }
        let Some(draft) = found else { return };
        self.editing.get_or_insert_with(|| Editing::of(&draft)).follow(&draft);
        self.draft = Some(draft);
    }

    /// The user changed something.
    pub(crate) fn edit(&mut self, change: impl FnOnce(&mut Editing)) {
        if self.may_write()
            && let Some(editing) = &mut self.editing
        {
            change(editing);
        }
    }

    pub(crate) fn may_write(&self) -> bool {
        let open = (self.draft.as_ref()).is_some_and(|draft| draft.state == DraftState::Open);
        open && !self.gone && self.sending == Sending::No
    }

    pub(crate) fn may_send(&self) -> bool {
        let may = |(draft, editing): (&Draft, &Editing)| editing.may_send(draft);
        self.may_write() && self.draft.as_ref().zip(self.editing.as_ref()).is_some_and(may)
    }

    /// The user agreed to send what shows.
    pub(crate) fn agree(&mut self) {
        if self.may_send() {
            self.seen = self.shown();
            self.sending = Sending::Asked;
            self.tried = false;
        }
    }

    /// What goes to the server now: first what the user changed, then the sending they agreed to. An error says why
    /// that did not go after all.
    pub(crate) fn next(&mut self) -> Result<Option<Step>, ChangedMeanwhile> {
        let Some((draft, editing)) = self.draft.as_ref().zip(self.editing.as_mut()) else {
            return Ok(None);
        };
        if self.gone {
            return Ok(None);
        }
        if let Some(call) = editing.save(draft) {
            return Ok(Some(Step::Save(call)));
        }
        if self.sending != Sending::Asked {
            return Ok(None);
        }
        let same = (self.seen.as_ref()).is_some_and(|seen| sends_same(seen, &editing.shown(draft)));
        match editing.send(draft).filter(|_| same) {
            Some(call) => {
                self.sending = Sending::Runs;
                Ok(Some(Step::Send(call)))
            }
            None => {
                self.sending = Sending::No;
                Err(ChangedMeanwhile)
            }
        }
    }

    /// The server took `step` and has the draft as `found` now.
    pub(crate) fn done(&mut self, step: &Step, found: Option<Draft>) {
        if matches!(step, Step::Send(_)) {
            self.sending = Sending::No;
            self.tried = true;
        }
        self.take(found);
    }

    /// `step` failed; `refused` where the server said no, so nothing went out.
    pub(crate) fn failed(&mut self, step: &Step, refused: bool) {
        if let Some(editing) = &mut self.editing {
            editing.refused();
        }
        self.sending = match step {
            Step::Send(_) if !refused => Sending::Unknown,
            Step::Send(_) | Step::Save(_) => Sending::No,
        };
    }

    /// The user decided between their text and the one from elsewhere.
    pub(crate) fn settle(&mut self, keeps_mine: bool) {
        if let Some((draft, editing)) = self.draft.as_ref().zip(self.editing.as_mut()) {
            if keeps_mine {
                editing.keep_mine(draft);
            } else {
                editing.give_up(draft);
            }
        }
    }

    /// Does `what` with the draft as the server has it; none while something is under way or not saved.
    pub(crate) fn deed(&self, what: DraftDeed) -> Option<Call> {
        let draft = self
            .draft
            .as_ref()
            .filter(|_| !self.gone && self.sending == Sending::No)?;
        Some(draft::deed(draft, draft.revision, what))
    }

    /// `at` is when it was sent or changed last, in the user's format.
    pub(crate) fn look(&self, at: &str) -> Look {
        let Some((draft, editing)) = self.draft.as_ref().zip(self.editing.as_ref()) else {
            return Look::default();
        };
        let open = draft.state == DraftState::Open && !self.gone;
        let by_ai = (draft.by_ai && !editing.is_edited()).then(|| t("Von KI geschrieben"));
        Look {
            notice: if self.sending == Sending::No {
                draft::notice(draft, self.tried, at)
            } else {
                Some(draft::Notice {
                    symbol: "paperplane",
                    text: t("Wird gesendet …").to_owned(),
                    fails: false,
                    works: true,
                })
            },
            outrun: editing.is_outrun(draft),
            gone: self.gone,
            may_write: self.may_write(),
            marks: by_ai.into_iter().chain(marked(draft.marks)).collect(),
            files: (draft.attachments.iter())
                .map(|file| (file.id.clone(), file.name.clone(), file.size))
                .collect(),
            takes_files: open && draft.takes_files,
            copies: draft.state == DraftState::Unclear || self.gone,
            discards: (open || draft.state == DraftState::Unclear) && self.sending == Sending::No,
        }
    }
}

/// What the user is asked before `draft` goes out: the question and all that names where it goes.
pub(crate) fn question(draft: &Draft) -> (String, String) {
    let title = tf("Über „{}“ senden?", &[&draft.connection_name]);
    let mut lines = Vec::new();
    if !draft.to.is_empty() {
        lines.push(format!("{} {}", t("An:"), draft.to.join(", ")));
    }
    if let Some(subject) = draft.subject.as_deref().filter(|subject| !subject.is_empty()) {
        lines.push(format!("{}: {subject}", subject_title(draft)));
    }
    if draft.kind != DraftKind::Mail {
        lines.push(format!("{}: {}", t("Aktion"), draft::action(draft)));
    }
    match draft.attachments.len() {
        0 => {}
        1 => lines.push(t("Mit einem Anhang").to_owned()),
        many => lines.push(tf("Mit {} Anhängen", &[&many.to_string()])),
    }
    lines.push(t("Gesendetes lässt sich hier nicht zurückholen.").to_owned());
    (title, lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub_model::demo::pages::Sample;

    fn sample() -> Draft {
        Sample::new(1_000_000).drafts.drafts.remove(0)
    }

    fn desk() -> Desk {
        let mut desk = Desk::default();
        desk.take(Some(sample()));
        desk
    }

    fn newer(change: impl FnOnce(&mut Draft)) -> Draft {
        let mut draft = sample();
        draft.revision += 1;
        change(&mut draft);
        draft
    }

    #[test]
    fn what_the_user_changed_goes_to_the_server_before_it_is_sent() {
        let mut desk = desk();
        assert_eq!(desk.next(), Ok(None));
        desk.edit(|editing| editing.now.text = "Better words".into());
        assert!(desk.may_send());
        desk.agree();
        assert!(!desk.may_write(), "what shows is what goes out");
        let save = desk.next().unwrap().expect("the change");
        assert!(matches!(&save, Step::Save(_)), "{save:?}");
        desk.done(&save, Some(newer(|draft| draft.text = "Better words".into())));
        let send = desk.next().unwrap().expect("the sending");
        let Call::UseDraft { revision, deed, .. } = send.call() else {
            panic!("{send:?}")
        };
        assert_eq!((*revision, deed), (sample().revision + 1, &DraftDeed::Send {}));
        assert_eq!(desk.next(), Ok(None), "it goes once");
        let sent = newer(|draft| draft.state = DraftState::Sent);
        desk.done(&send, Some(sent));
        assert!(!desk.may_write());
    }

    #[test]
    fn a_draft_changed_elsewhere_meanwhile_is_not_sent() {
        let mut desk = desk();
        desk.agree();
        desk.take(Some(newer(|draft| draft.text = "Other words".into())));
        assert!(desk.next().is_err());
        assert!(desk.may_write());

        desk.edit(|editing| editing.now.text = "Mine".into());
        desk.take(Some(newer(|draft| {
            draft.revision += 1;
            draft.text = "Theirs".into();
        })));
        assert!(desk.look("").outrun && !desk.may_send());
        assert_eq!(desk.next(), Ok(None), "it must not write over theirs");
        desk.settle(true);
        assert!(matches!(desk.next(), Ok(Some(Step::Save(_)))));
    }

    #[test]
    fn nobody_writes_in_a_draft_until_it_is_known_what_came_of_sending_it() {
        let mut desk = desk();
        desk.agree();
        let send = desk.next().unwrap().expect("the sending");
        desk.failed(&send, false);
        assert!(!desk.may_write());
        assert_eq!(desk.next(), Ok(None), "it is never sent again by itself");
        desk.take(Some(newer(|draft| draft.state = DraftState::Unclear)));
        let look = desk.look("");
        assert!(look.copies && !look.may_write && look.notice.is_some());

        let mut desk = self::desk();
        desk.agree();
        let send = desk.next().unwrap().expect("the sending");
        desk.failed(&send, true);
        assert!(desk.may_write(), "the server said no");
    }

    #[test]
    fn a_draft_that_is_gone_keeps_its_text_to_copy() {
        let mut desk = desk();
        desk.edit(|editing| editing.now.text = "Mine".into());
        assert!(desk.to_keep().is_some());
        desk.take(None);
        let look = desk.look("");
        assert!(look.gone && look.copies && !look.discards && !look.may_write);
        assert_eq!(desk.shown().map(|draft| draft.text), Some("Mine".into()));
        assert_eq!((desk.to_keep(), desk.next()), (None, Ok(None)));
        assert_eq!(desk.deed(DraftDeed::Discard {}), None);
    }

    #[test]
    fn a_page_goes_on_with_what_an_earlier_one_kept() {
        let mut first = desk();
        first.edit(|editing| editing.now.text = "Mine".into());
        let mut next = Desk::with(first.to_keep());
        next.take(Some(sample()));
        assert_eq!(next.shown().map(|draft| draft.text), Some("Mine".into()));
        assert!(matches!(next.next(), Ok(Some(Step::Save(_)))));
    }

    #[test]
    fn the_question_names_the_connection_the_recipients_and_the_files() {
        let (title, all) = question(&sample());
        assert!(title.contains(&sample().connection_name), "{title}");
        for one in &sample().to {
            assert!(all.contains(one), "{all}");
        }
        assert!(all.contains(t("Mit einem Anhang")), "{all}");
        assert_eq!(recipients(" a@b.c, d@e.f;\n g@h.i ,"), ["a@b.c", "d@e.f", "g@h.i"]);
    }

    #[test]
    fn the_list_parts_what_waits_from_what_is_through() {
        let (open, through) = lines(&Sample::new(1_000_000).drafts, &|at| format!("t{at}"));
        assert!(open.len() >= 2 && !through.is_empty());
        assert!(open.iter().all(|line| line.below.contains(" · ")));
        assert!(through[0].below.contains(&tf("Gesendet: {}", &[""])), "{through:?}");
    }
}
