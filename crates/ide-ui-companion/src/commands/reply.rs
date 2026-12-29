//! The iPhone's answer to a request of an agent (E283): carried out only for the request its token names, and its
//! receipt says whether the agent took it, which the Mac sees once the request no longer waits.

use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use ide_companion::{ANSWERS_CHOICE, Action, CANCEL_CHOICE, TEXT_CHOICE};
use ide_core::explain::Explained;
use ide_core::main_thread::main_after;
use ide_thread::{EntryKind, Thread};
use ide_ui_agent::{AgentTab, Refused};
use splat_i18n::t;

use crate::answer::Answer;
use crate::failed::Failed;
use crate::finding::find_tab;
use crate::state::State;
use crate::view::{reply_of, token};

/// How often the Mac looks whether the agent took an answer.
const WATCH_EVERY: Duration = Duration::from_millis(250);
/// How long the agent has to take an answer before the iPhone hears that it did not.
const WATCH_FOR: Duration = Duration::from_secs(10);

/// An answer of the iPhone as its command names it.
pub(super) struct Asked<'a> {
    pub(super) session: &'a str,
    pub(super) entry: u64,
    pub(super) token: &'a str,
    pub(super) choice: &'a str,
    pub(super) text: Option<&'a str>,
    pub(super) answers: &'a [String],
}

/// Gives the answer `asked` to its request, and the receipt once the agent took it or did not.
pub(super) fn answer(cx: &Rc<State>, prefix: &str, asked: &Asked<'_>, answer: Answer) {
    let Some((_, tab)) = find_tab(cx, prefix, asked.session) else {
        return answer.refuse(t("Den Thread gibt es auf dem Mac nicht mehr."));
    };
    let thread = tab.view_snapshot();
    if let Err(why) = check(&thread, asked.entry, asked.token) {
        return answer.done(Err(why));
    }
    // One option of several questions is only noted; the request waits on until each has its answer.
    let noted = asked.choice.starts_with('q') && several_questions(&thread, asked.entry);
    let heard = Arc::new(OnceLock::new());
    let told = Arc::clone(&heard);
    ide_ui_agent::hear_answer(&tab, asked.entry, move |receipt| {
        let _ = told.set(receipt.map_err(Failed::from));
    });
    match give(&tab, asked) {
        Err(refused) => answer.done(Err(Explained(refusal(refused).to_owned()))),
        Ok(()) if noted => answer.done(Ok(())),
        Ok(()) => {
            let watch = Watch {
                prefix: prefix.to_owned(),
                session: asked.session.to_owned(),
                entry: asked.entry,
                token: asked.token.to_owned(),
                until: Instant::now() + WATCH_FOR,
                heard,
            };
            watch.look(cx, answer);
        }
    }
}

/// Whether `action`, which came by speech, may be carried out; an answer only for what its request asks now.
pub(super) fn takes_spoken(cx: &State, prefix: &str, action: &Action) -> bool {
    let Action::Answer {
        session,
        entry,
        choice,
        answers,
        ..
    } = action
    else {
        return ide_companion::spoken::takes(action);
    };
    let found = find_tab(cx, prefix, session);
    // Without its thread the answer is refused with the reason that fits.
    found.is_none_or(|(_, tab)| may_speak(&tab.view_snapshot(), *entry, (choice, answers)))
}

fn may_speak(thread: &Thread, entry: u64, (choice, answers): (&str, &[String])) -> bool {
    let waiting = thread
        .pending_requests()
        .into_iter()
        .find(|found| found.id.get() == entry);
    waiting.is_none_or(|found| {
        crate::view::request(entry, &found.kind).is_some_and(|mut asked| {
            asked.reads = ide_agent_host::spoken::only_reads(thread, &found.kind);
            ide_companion::spoken::takes_answer(&asked, choice, answers)
        })
    })
}

fn give(tab: &AgentTab, asked: &Asked<'_>) -> Result<(), Refused> {
    let entry = asked.entry;
    match asked.choice {
        TEXT_CHOICE => {
            let text = asked.text.ok_or(Refused::Unfit)?;
            ide_ui_agent::answer_request_text(tab, entry, text)
        }
        ANSWERS_CHOICE => ide_ui_agent::answer_questions(tab, entry, asked.answers),
        CANCEL_CHOICE => ide_ui_agent::decline_request(tab, entry),
        other => {
            let reply = reply_of(other).ok_or(Refused::Unfit)?;
            ide_ui_agent::answer_request(tab, entry, reply)
        }
    }
}

/// Whether the request is entry `entry` of `thread` that waits under `token`; an iPhone too old to name it is refused,
/// as its answer could meet a new request under an old entry id.
pub(super) fn check(thread: &Thread, entry: u64, token: &str) -> Result<(), Explained> {
    if token.is_empty() {
        return Err(Explained(
            t("Aktualisiere die App auf dem iPhone, um Anfragen zu beantworten.").to_owned(),
        ));
    }
    if waits(thread, entry, token) {
        Ok(())
    } else {
        Err(Explained(t("Die Anfrage wartet nicht mehr.").to_owned()))
    }
}

fn waits(thread: &Thread, entry: u64, token: &str) -> bool {
    let id = thread.id().to_string();
    (thread.pending_requests().into_iter())
        .find(|found| found.id.get() == entry)
        .and_then(|found| self::token(&id, found))
        .is_some_and(|current| current == token)
}

fn several_questions(thread: &Thread, entry: u64) -> bool {
    (thread.pending_requests().into_iter())
        .find(|found| found.id.get() == entry)
        .is_some_and(|found| matches!(&found.kind, EntryKind::Question(asked) if asked.items.len() > 1))
}

/// Why an answer did not reach the agent, in the user's words.
pub(super) fn refusal(refused: Refused) -> &'static str {
    match refused {
        Refused::NotWaiting => t("Die Anfrage wartet nicht mehr."),
        Refused::Unfit => t("Die Antwort passt nicht zur Anfrage."),
        Refused::NotDeclinable => t("Der Agent kann die Anfrage nicht ablehnen, ohne anzuhalten."),
        Refused::Failed => t("Der Agent hat die Antwort nicht angenommen."),
    }
}

/// What becomes of an answer given to a request that still waits or no longer does, at a look before or after its
/// deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    /// The agent took it.
    Taken,
    /// The Mac looks again.
    Later,
    /// The request still waits at the deadline.
    Ignored,
}

pub(super) fn outcome(still_waits: bool, past_deadline: bool) -> Outcome {
    match (still_waits, past_deadline) {
        (false, _) => Outcome::Taken,
        (true, false) => Outcome::Later,
        (true, true) => Outcome::Ignored,
    }
}

/// An answer given, whose request the Mac watches until it no longer waits.
struct Watch {
    prefix: String,
    session: String,
    entry: u64,
    token: String,
    until: Instant,
    /// What the agent's session said of the answer, where it says it, which beats what the thread shows.
    heard: Arc<OnceLock<Result<(), Failed>>>,
}

impl Watch {
    fn look(self, cx: &Rc<State>, answer: Answer) {
        if let Some(receipt) = self.heard.get() {
            return answer.finish(receipt.clone());
        }
        let Some((_, tab)) = find_tab(cx, &self.prefix, &self.session) else {
            return answer.refuse(t("Den Thread gibt es auf dem Mac nicht mehr."));
        };
        let still = waits(&tab.view_snapshot(), self.entry, &self.token);
        match outcome(still, Instant::now() >= self.until) {
            Outcome::Taken => answer.done(Ok(())),
            Outcome::Ignored => answer.refuse(t("Der Agent hat die Antwort nicht angenommen.")),
            Outcome::Later => {
                let back = cx.back();
                main_after(WATCH_EVERY, move || {
                    back.with(|cx| self.look(cx, answer));
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use ide_thread::{Lane, PermissionOption, PermissionRequest, RequestState, ThreadId, Update};

    use super::*;

    fn asked(request_id: &str, state: RequestState) -> EntryKind {
        EntryKind::PermissionRequest(PermissionRequest {
            request_id: request_id.into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::Value::Null,
            options: Vec::new(),
            default_to_no: false,
            state,
            answered_by: None,
        })
    }

    fn thread(id: &str, kind: EntryKind) -> Thread {
        let mut thread = Thread::new(ThreadId::from(id), "claude", "/work");
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some("k".into()),
            at: UNIX_EPOCH + Duration::from_secs(1_000),
            entry: kind,
        });
        thread
    }

    fn token_of(thread: &Thread) -> String {
        let entry = thread.pending_requests()[0];
        token(&thread.id().to_string(), entry).expect("a token")
    }

    #[test]
    fn speech_refuses_what_an_agent_wants_and_allows_none_of_it() {
        let mut kind = asked("r1", RequestState::Pending);
        if let EntryKind::PermissionRequest(asked) = &mut kind {
            asked.options = vec![PermissionOption::AllowOnce, PermissionOption::Deny];
        }
        let waiting = thread("t1", kind);
        let entry = waiting.pending_requests()[0].id.get();
        assert!(!may_speak(&waiting, entry, ("p0", &[])));
        assert!(may_speak(&waiting, entry, ("p1", &[])));
        assert!(!may_speak(&waiting, entry, (TEXT_CHOICE, &[])));
    }

    #[test]
    fn an_answer_reaches_only_the_request_its_token_names() {
        let waiting = thread("t1", asked("r1", RequestState::Pending));
        let token = token_of(&waiting);
        assert!(check(&waiting, 1, &token).is_ok());
        assert!(check(&waiting, 2, &token).is_err(), "another entry");
        assert!(check(&waiting, 1, "").is_err(), "an iPhone that names no request");
        let again = thread("t2", asked("r1", RequestState::Pending));
        assert!(
            check(&again, 1, &token).is_err(),
            "the same entry id in a new thread is another request"
        );
        let other = thread("t1", asked("r2", RequestState::Pending));
        assert!(check(&other, 1, &token).is_err(), "a new request of the agent");
        let decided = thread("t1", asked("r1", RequestState::Withdrawn));
        assert!(check(&decided, 1, &token).is_err());
    }

    #[test]
    fn an_answer_counts_once_its_request_no_longer_waits_and_fails_at_the_deadline() {
        assert_eq!(outcome(false, false), Outcome::Taken);
        assert_eq!(outcome(false, true), Outcome::Taken);
        assert_eq!(outcome(true, false), Outcome::Later);
        assert_eq!(outcome(true, true), Outcome::Ignored);
    }

    #[test]
    fn every_refusal_has_its_words() {
        let words = [
            Refused::NotWaiting,
            Refused::Unfit,
            Refused::NotDeclinable,
            Refused::Failed,
        ]
        .map(refusal);
        assert!(words.iter().all(|w| !w.is_empty()));
        assert_ne!(words[0], words[1]);
        assert_ne!(words[1], words[2]);
    }
}
