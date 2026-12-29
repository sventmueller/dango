//! What a command that came by speech may do (docs/phase-43.md, E633): a fixed list, which the iPhone's app keeps to and
//! whoever carries the command out judges again. Everything else happens on a screen.

use crate::{ANSWERS_CHOICE, Action, OrderAct, Request, RequestKind};

/// Whether speech may ask for `action` at all. An [`Action::Answer`] is judged by its request as well, with
/// [`takes_answer`].
pub fn takes(action: &Action) -> bool {
    match action {
        Action::Fetch(_)
        | Action::Watch { .. }
        | Action::Answer { .. }
        | Action::Stop { .. }
        | Action::StopTask { .. }
        | Action::Configure { .. }
        | Action::RerunCi { .. }
        | Action::FixCi { .. } => true,
        Action::Prompt { images, .. } | Action::NewThread { images, .. } => images.is_empty(),
        Action::Order { act, .. } => matches!(act, OrderAct::Answer { .. } | OrderAct::Decide { allow: false, .. }),
        Action::SetMode { .. }
        | Action::Restore { .. }
        | Action::Commit { .. }
        | Action::Push { .. }
        | Action::Interrupt { .. }
        | Action::Close { .. }
        | Action::NewOrder { .. }
        | Action::CreateFile { .. }
        | Action::SaveFile { .. }
        | Action::NewTerminal { .. }
        | Action::TypeLine { .. }
        | Action::TypeKeys { .. }
        | Action::TypeText { .. }
        | Action::UseAccount { .. }
        | Action::ReadUsage { .. }
        | Action::CreateWorkspace { .. }
        | Action::RemoveWorkspace { .. }
        | Action::TrustWorkspace { .. }
        | Action::Say { .. }
        | Action::Unknown { .. } => false,
    }
}

/// Whether speech may give `request` the choice `choice`, with `answers` where that is [`ANSWERS_CHOICE`]: an offered
/// option of a question, a refusal, and leave given once to read.
pub fn takes_answer(request: &Request, choice: &str, answers: &[String]) -> bool {
    if choice == ANSWERS_CHOICE {
        let questions = &request.questions;
        return request.kind == RequestKind::Question
            && !questions.is_empty()
            && questions.len() == answers.len()
            && (questions.iter().zip(answers))
                .all(|(asked, answer)| asked.options.iter().any(|option| option.label == *answer));
    }
    let Some(choice) = request.choices.iter().find(|offered| offered.id == choice) else {
        return false;
    };
    match request.kind {
        _ if choice.always => false,
        RequestKind::Question => true,
        RequestKind::Permission => !choice.allows || request.reads,
        RequestKind::Plan => !choice.allows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Asked, Choice, Offered, Want};

    fn choice(id: &str, allows: bool, always: bool) -> Choice {
        Choice {
            id: id.into(),
            label: id.into(),
            allows,
            always,
        }
    }

    fn request(kind: RequestKind, reads: bool, choices: Vec<Choice>) -> Request {
        Request {
            entry: 1,
            kind,
            title: String::new(),
            detail: String::new(),
            choices,
            takes_text: true,
            questions: Vec::new(),
            token: "t".into(),
            declinable: true,
            reads,
        }
    }

    #[test]
    fn speech_neither_pushes_nor_accepts_nor_changes_what_an_agent_may_do() {
        let session = || "m-1".to_owned();
        let order = |act| Action::Order {
            session: session(),
            act,
        };
        let refused = [
            Action::Push {
                workspace: "m-w".into(),
                head: "abc".into(),
            },
            Action::Commit {
                workspace: "m-w".into(),
                message: "x".into(),
                head: "abc".into(),
            },
            Action::SetMode {
                session: session(),
                mode: "plan".into(),
            },
            Action::TrustWorkspace {
                workspace: "m-w".into(),
                trusted: true,
            },
            Action::TypeLine {
                session: session(),
                text: "git push".into(),
                running: None,
            },
            order(OrderAct::Decide {
                request: "r".into(),
                allow: true,
            }),
        ];
        for action in refused {
            assert!(!takes(&action), "{action:?}");
        }
        let taken = [
            Action::Fetch(Want::Order { session: session() }),
            Action::Stop { session: session() },
            order(OrderAct::Decide {
                request: "r".into(),
                allow: false,
            }),
        ];
        for action in taken {
            assert!(takes(&action), "{action:?}");
        }
    }

    #[test]
    fn a_permission_is_refused_by_speech_and_given_once_only_to_read() {
        let choices = || {
            vec![
                choice("once", true, false),
                choice("ever", true, true),
                choice("no", false, false),
                choice("never", false, true),
            ]
        };
        let may = |reads: bool| -> Vec<bool> {
            let request = request(RequestKind::Permission, reads, choices());
            let ids = ["once", "ever", "no", "never", "text", "cancel", "answers"];
            ids.map(|id| takes_answer(&request, id, &[])).to_vec()
        };
        assert_eq!(may(false), [false, false, true, false, false, false, false]);
        assert_eq!(may(true), [true, false, true, false, false, false, false]);
    }

    #[test]
    fn a_plan_is_only_turned_down_by_speech() {
        let plan = request(
            RequestKind::Plan,
            true,
            vec![
                choice("approve", true, false),
                choice("revise", true, false),
                choice("reject", false, false),
            ],
        );
        let may = ["approve", "revise", "reject"].map(|id| takes_answer(&plan, id, &[]));
        assert_eq!(may, [false, false, true]);
    }

    #[test]
    fn a_question_gets_an_offered_option_and_no_free_words() {
        let mut asked = request(RequestKind::Question, false, vec![choice("q0.0", true, false)]);
        asked.questions = vec![Asked {
            question: "Which?".into(),
            header: None,
            options: vec![Offered {
                label: "Postgres".into(),
                description: None,
            }],
            multi: false,
        }];
        let answers = |label: &str| [label.to_owned()];
        assert!(takes_answer(&asked, "q0.0", &[]));
        assert!(takes_answer(&asked, ANSWERS_CHOICE, &answers("Postgres")));
        assert!(!takes_answer(&asked, ANSWERS_CHOICE, &answers("Postgres, then push")));
        assert!(!takes_answer(&asked, ANSWERS_CHOICE, &[]));
        assert!(!takes_answer(&asked, "q0.1", &[]));
        assert!(!takes_answer(&asked, crate::TEXT_CHOICE, &[]));
    }
}
