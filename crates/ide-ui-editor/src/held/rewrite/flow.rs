//! How far the rewriting of a passage is (E571), decided without AppKit: from the first instruction over the answer as
//! it streams to the proposal, which another instruction refines, until the user takes or drops it; and what the
//! panel offers and says at each point.

use ide_core::Cancel;
use ide_writer::rewrite::Earlier;
use ide_writer::{Ended, Failure, Writer};
use splat_i18n::{t, tf};

use super::diff::Sheet;

/// Where a rewriting is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Waits for the first instruction.
    Asking,
    /// The request is checked for secrets.
    Checking,
    /// The answer comes in.
    Streaming,
    /// The first proposal is whole.
    Ready,
    /// A further instruction changed the proposal.
    Refined,
    /// The request ended without a proposal, for the reason given.
    Failed(String),
    /// The user stopped the request.
    Cancelled,
    /// The passage was changed, so the proposal no longer fits it.
    Changed,
    /// The text of the passage is gone.
    Gone,
    Accepted,
    Dropped,
}

/// A request on its way.
struct Running {
    run: u64,
    instruction: String,
    writer: Writer,
    cancel: Cancel,
}

/// A whole proposal, the instructions that led to it and who wrote it.
pub(crate) struct Proposal {
    pub(crate) earlier: Earlier,
    pub(crate) sheet: Sheet,
    writer: Writer,
}

/// How a request ended.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// The model answered; `None` when its answer proposes nothing.
    Answered(Option<(String, Sheet)>, Ended),
    /// Nothing was sent, for the reason given.
    Blocked(String),
    Failed(Failure),
}

/// What the panel offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Offers {
    pub(crate) send: bool,
    pub(crate) stop: bool,
    pub(crate) accept: bool,
}

/// What the panel says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Note {
    pub(crate) text: String,
    /// It is about something that went wrong.
    pub(crate) problem: bool,
}

pub(crate) struct Flow {
    phase: Phase,
    running: Option<Running>,
    proposal: Option<Proposal>,
    /// The answer as far as it came.
    coming: Option<Sheet>,
}

impl Flow {
    pub(crate) fn new() -> Flow {
        Flow {
            phase: Phase::Asking,
            running: None,
            proposal: None,
            coming: None,
        }
    }

    pub(crate) fn phase(&self) -> &Phase {
        &self.phase
    }

    /// Starts the request `run` to `writer` with `instruction`; how it is cancelled, unless one runs already or the
    /// passage is gone.
    pub(crate) fn begin(&mut self, run: u64, instruction: String, writer: Writer) -> Option<Cancel> {
        if !self.offers().send {
            return None;
        }
        let cancel = Cancel::new();
        self.running = Some(Running {
            run,
            instruction,
            writer,
            cancel: cancel.clone(),
        });
        self.coming = None;
        self.phase = Phase::Checking;
        Some(cancel)
    }

    /// Nothing could be asked, for the reason `why`.
    pub(crate) fn refuse(&mut self, why: String) {
        if self.offers().send {
            self.phase = Phase::Failed(why);
        }
    }

    /// The instructions so far and their proposal, for a request to `writer`; what came from another one stays here.
    pub(crate) fn earlier(&self, writer: &Writer) -> Option<&Earlier> {
        let proposal = self.proposal.as_ref().filter(|proposal| proposal.writer == *writer)?;
        Some(&proposal.earlier)
    }

    /// The checked request `run` went out; whether that request still counts.
    pub(crate) fn sent(&mut self, run: u64) -> bool {
        let counts = self.runs(run);
        if counts {
            self.phase = Phase::Streaming;
        }
        counts
    }

    /// The answer to `run` came as far as `sheet` shows; whether that request still counts.
    pub(crate) fn piece(&mut self, run: u64, sheet: Sheet) -> bool {
        let counts = self.runs(run);
        if counts {
            self.phase = Phase::Streaming;
            self.coming = Some(sheet);
        }
        counts
    }

    /// Ends `run` with `outcome`; the instruction it ran with, unless that request no longer counts.
    pub(crate) fn finish(&mut self, run: u64, outcome: Outcome) -> Option<String> {
        let Running {
            instruction, writer, ..
        } = self.running.take_if(|running| running.run == run)?;
        self.coming = None;
        let failed = |why: &str| Phase::Failed(why.to_string());
        self.phase = match outcome {
            Outcome::Answered(Some((text, sheet)), Ended::Done) => {
                let earlier = self.earlier(&writer).cloned();
                let mut instructions = earlier.map(|earlier| earlier.instructions).unwrap_or_default();
                instructions.push(instruction.clone());
                let first = instructions.len() == 1;
                self.proposal = Some(Proposal {
                    earlier: Earlier {
                        instructions,
                        proposal: text,
                    },
                    sheet,
                    writer,
                });
                if first { Phase::Ready } else { Phase::Refined }
            }
            Outcome::Answered(_, Ended::Cut) => failed(t(
                "Die Antwort war zu lang und kam nicht ganz an. Wähle weniger Text aus.",
            )),
            Outcome::Answered(_, Ended::Refused) => failed(t("Das Modell hat die Anfrage abgelehnt.")),
            Outcome::Answered(None, Ended::Done) => failed(t("Das Modell hat keinen Text geschrieben.")),
            Outcome::Blocked(why) => Phase::Failed(why),
            Outcome::Failed(Failure::Cancelled) => Phase::Cancelled,
            Outcome::Failed(Failure::Failed(why)) => failed(&tf("Der Text ließ sich nicht umschreiben: {}", &[&why])),
        };
        Some(instruction)
    }

    /// Stops the request under way; the proposal before it stays.
    pub(crate) fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.cancel.cancel();
            self.coming = None;
            self.phase = Phase::Cancelled;
        }
    }

    /// Someone changed the passage, whose text is now `gone` or another one: what was proposed for it goes.
    pub(crate) fn passage_changed(&mut self, gone: bool) {
        let had = self.running.is_some() || self.proposal.is_some();
        self.stop();
        self.proposal = None;
        if gone {
            self.phase = Phase::Gone;
        } else if had {
            self.phase = Phase::Changed;
        }
    }

    /// The proposed text, which takes the passage's place now.
    pub(crate) fn accept(&mut self) -> Option<String> {
        if !self.offers().accept {
            return None;
        }
        self.phase = Phase::Accepted;
        self.proposal.take().map(|proposal| proposal.earlier.proposal)
    }

    /// Ends it without a change of the text.
    pub(crate) fn drop_all(&mut self) {
        self.stop();
        self.proposal = None;
        self.phase = Phase::Dropped;
    }

    /// The proposal on view: the answer as it comes, else the last whole one.
    pub(crate) fn sheet(&self) -> Option<&Sheet> {
        self.coming
            .as_ref()
            .or_else(|| self.proposal.as_ref().map(|proposal| &proposal.sheet))
    }

    pub(crate) fn offers(&self) -> Offers {
        let over = matches!(self.phase, Phase::Accepted | Phase::Dropped);
        let runs = self.running.is_some();
        Offers {
            send: !runs && !over && self.phase != Phase::Gone,
            stop: runs,
            accept: !runs && !over && self.proposal.is_some(),
        }
    }

    pub(crate) fn note(&self) -> Option<Note> {
        let said = |text: &str| {
            Some(Note {
                text: text.to_string(),
                problem: false,
            })
        };
        match &self.phase {
            Phase::Asking | Phase::Accepted | Phase::Dropped => None,
            Phase::Checking => said(t("Prüft den Text auf Secrets …")),
            Phase::Streaming => said(t("Schreibt …")),
            Phase::Ready | Phase::Refined => match &self.proposal {
                Some(proposal) if !proposal.sheet.changes() => said(t("Der Vorschlag ändert nichts am Text.")),
                _ => None,
            },
            Phase::Failed(why) => Some(Note {
                text: why.clone(),
                problem: true,
            }),
            Phase::Cancelled => said(t("Gestoppt.")),
            Phase::Changed => said(t(
                "Der Text wurde inzwischen geändert, deshalb ist der Vorschlag verfallen.",
            )),
            Phase::Gone => said(t(
                "Den Text gibt es nicht mehr, deshalb ist der Vorschlag verfallen. Wähle neuen Text aus.",
            )),
        }
    }

    fn runs(&self, run: u64) -> bool {
        self.running.as_ref().is_some_and(|running| running.run == run)
    }
}

/// An editor that closes ends the request its panel waits for.
impl Drop for Flow {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(text: &str) -> Sheet {
        Sheet::new("old\n", text, true)
    }

    fn answered(text: &str) -> Outcome {
        Outcome::Answered(Some((text.to_string(), sheet(text))), Ended::Done)
    }

    fn writer(provider: &str) -> Writer {
        Writer {
            provider: provider.into(),
            model: "m".into(),
            endpoint: None,
        }
    }

    fn with_proposal() -> Flow {
        let mut flow = Flow::new();
        flow.begin(1, "shorter".into(), writer("one")).unwrap();
        flow.finish(1, answered("new\n")).unwrap();
        flow
    }

    #[test]
    fn an_instruction_leads_over_the_check_and_the_stream_to_a_proposal() {
        let mut flow = Flow::new();
        assert_eq!((flow.phase(), flow.note()), (&Phase::Asking, None));
        assert!(flow.begin(1, "shorter".into(), writer("one")).is_some());
        assert_eq!(flow.phase(), &Phase::Checking);
        let running = Offers {
            send: false,
            stop: true,
            accept: false,
        };
        assert_eq!(flow.offers(), running);
        assert!(
            flow.begin(2, "again".into(), writer("one")).is_none(),
            "one request at a time"
        );
        assert!(flow.sent(1) && flow.piece(1, sheet("ne")));
        assert_eq!((flow.phase(), flow.offers()), (&Phase::Streaming, running));
        assert_eq!(flow.finish(1, answered("new\n")), Some("shorter".into()));
        assert_eq!(flow.phase(), &Phase::Ready);
        assert_eq!(
            flow.offers(),
            Offers {
                send: true,
                stop: false,
                accept: true
            }
        );
        assert_eq!(flow.accept(), Some("new\n".into()));
        assert_eq!((flow.accept(), flow.phase()), (None, &Phase::Accepted));
    }

    #[test]
    fn a_further_instruction_refines_the_proposal_with_all_before_it() {
        let mut flow = with_proposal();
        flow.begin(2, "in English".into(), writer("one")).unwrap();
        assert!(flow.piece(2, sheet("newer")));
        flow.finish(2, answered("newer\n")).unwrap();
        assert_eq!(flow.phase(), &Phase::Refined);
        assert_eq!(
            flow.earlier(&writer("one")),
            Some(&Earlier {
                instructions: vec!["shorter".into(), "in English".into()],
                proposal: "newer\n".into()
            })
        );
        assert_eq!(flow.accept(), Some("newer\n".into()));
    }

    #[test]
    fn another_writer_hears_nothing_of_what_came_before_and_starts_anew() {
        let mut flow = with_proposal();
        assert!(flow.earlier(&writer("one")).is_some());
        assert_eq!(flow.earlier(&writer("two")), None);
        flow.begin(2, "in English".into(), writer("two")).unwrap();
        flow.finish(2, Outcome::Blocked("a secret".into())).unwrap();
        assert!(flow.offers().accept, "the proposal so far can still be taken");
        flow.begin(3, "in English".into(), writer("two")).unwrap();
        flow.finish(3, answered("newer\n")).unwrap();
        assert_eq!(flow.phase(), &Phase::Ready);
        assert_eq!(
            flow.earlier(&writer("two")),
            Some(&Earlier {
                instructions: vec!["in English".into()],
                proposal: "newer\n".into()
            })
        );
        assert_eq!(flow.earlier(&writer("one")), None);
    }

    #[test]
    fn a_request_that_ends_without_a_proposal_says_why_and_leaves_the_one_before() {
        let why = |outcome: Outcome| {
            let mut flow = with_proposal();
            flow.begin(2, "again".into(), writer("one")).unwrap();
            flow.piece(2, sheet("half"));
            flow.finish(2, outcome).unwrap();
            assert!(flow.offers().accept && flow.offers().send);
            assert_eq!(flow.sheet(), Some(&sheet("new\n")));
            let note = flow.note().unwrap();
            (flow.phase().clone(), note)
        };
        let cut = why(Outcome::Answered(Some(("half".into(), sheet("half"))), Ended::Cut));
        assert!(matches!(cut.0, Phase::Failed(_)) && cut.1.problem);
        let nothing = why(Outcome::Answered(None, Ended::Done));
        assert_eq!(nothing.1.text, t("Das Modell hat keinen Text geschrieben."));
        let blocked = why(Outcome::Blocked("a secret".into()));
        assert_eq!(blocked.0, Phase::Failed("a secret".into()));
        let offline = why(Outcome::Failed(Failure::Failed("offline".into())));
        assert_eq!(
            offline.1.text,
            tf("Der Text ließ sich nicht umschreiben: {}", &["offline"])
        );
        let stopped = why(Outcome::Failed(Failure::Cancelled));
        assert_eq!((stopped.0, stopped.1.problem), (Phase::Cancelled, false));
    }

    #[test]
    fn stopping_cancels_the_request_and_nothing_of_it_counts_any_more() {
        let mut flow = Flow::new();
        let cancel = flow.begin(1, "shorter".into(), writer("one")).unwrap();
        flow.stop();
        assert!(cancel.is_cancelled());
        assert_eq!(flow.phase(), &Phase::Cancelled);
        assert!(!flow.sent(1) && !flow.piece(1, sheet("late")));
        assert_eq!(flow.finish(1, answered("late")), None);
        assert!(flow.sheet().is_none() && flow.offers().send);
    }

    #[test]
    fn a_change_of_the_passage_ends_the_request_and_the_proposal() {
        let mut flow = with_proposal();
        let cancel = flow.begin(2, "again".into(), writer("one")).unwrap();
        flow.passage_changed(false);
        assert!(cancel.is_cancelled() && flow.sheet().is_none());
        assert_eq!((flow.accept(), flow.phase()), (None, &Phase::Changed));
        assert!(flow.note().is_some() && flow.offers().send);
        assert!(flow.earlier(&writer("one")).is_none());

        let mut asking = Flow::new();
        asking.passage_changed(false);
        assert_eq!(asking.phase(), &Phase::Asking, "nothing was proposed yet");
        asking.passage_changed(true);
        assert_eq!(asking.phase(), &Phase::Gone);
        assert!(!asking.offers().send && asking.begin(1, "x".into(), writer("one")).is_none());
    }

    #[test]
    fn dropping_it_or_closing_the_editor_cancels_the_request() {
        let mut flow = with_proposal();
        let cancel = flow.begin(2, "again".into(), writer("one")).unwrap();
        flow.drop_all();
        assert!(cancel.is_cancelled());
        assert_eq!((flow.accept(), flow.phase()), (None, &Phase::Dropped));

        let mut closed = Flow::new();
        let cancel = closed.begin(1, "shorter".into(), writer("one")).unwrap();
        drop(closed);
        assert!(cancel.is_cancelled());
    }

    #[test]
    fn a_proposal_that_changes_nothing_says_so() {
        let mut flow = Flow::new();
        flow.begin(1, "shorter".into(), writer("one")).unwrap();
        flow.finish(1, answered("old\n")).unwrap();
        assert_eq!(flow.note().unwrap().text, t("Der Vorschlag ändert nichts am Text."));
    }
}
