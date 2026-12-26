//! What the views send, as the runtime takes it: each user command becomes the runtime's, anything else none.

use ide_factory::options::OptionChange;
use ide_factory::publish::Outgoing;
use ide_factory::{HunkId, Refusal, Refused, RequestId};

use super::*;

fn id() -> OrderId {
    OrderId("o-1".into())
}

fn hunks() -> Vec<HunkId> {
    vec![HunkId("src/lib.rs#1".into())]
}

#[test]
fn every_user_command_of_the_views_becomes_the_runtimes() {
    let texts = Outgoing::new("Title", "Body", "Comment");
    let pairs = [
        (InputKind::Approve(id()), Command::Approve(id())),
        (
            InputKind::CommentSpec(id(), "shorter".into()),
            Command::CommentSpec {
                order: id(),
                text: "shorter".into(),
            },
        ),
        (InputKind::DiffOpened(id()), Command::DiffOpened(id())),
        (
            InputKind::Accept {
                order: id(),
                fingerprint: Fingerprint::new("f"),
                rejected: hunks(),
            },
            Command::Accept {
                order: id(),
                fingerprint: Fingerprint::new("f"),
                rejected: hunks(),
            },
        ),
        (
            InputKind::KeepBranch {
                order: id(),
                fingerprint: Fingerprint::new("f"),
                rejected: hunks(),
            },
            Command::KeepBranch {
                order: id(),
                fingerprint: Fingerprint::new("f"),
                rejected: hunks(),
            },
        ),
        (
            InputKind::Publish {
                order: id(),
                fingerprint: Some(Fingerprint::new("f")),
                rejected: hunks(),
                texts: texts.clone(),
            },
            Command::Publish {
                order: id(),
                fingerprint: Some(Fingerprint::new("f")),
                rejected: hunks(),
                texts,
            },
        ),
        (
            InputKind::BackToBuilder(id(), "again".into()),
            Command::BackToBuilder {
                order: id(),
                text: "again".into(),
            },
        ),
        (
            InputKind::ChangeCriteria(id(), "- one\n".into()),
            Command::ChangeCriteria {
                order: id(),
                text: "- one\n".into(),
            },
        ),
        (
            InputKind::ChangeOption(id(), OptionChange::Scope(vec!["src".into()])),
            Command::ChangeOption {
                order: id(),
                change: OptionChange::Scope(vec!["src".into()]),
            },
        ),
        (InputKind::ByHand(id()), Command::ByHand(id())),
        (InputKind::BackToLeitstand(id()), Command::BackToLeitstand(id())),
        (InputKind::Edited(id()), Command::Edited(id())),
        (InputKind::Abort(id()), Command::Abort(id())),
        (InputKind::Delete(id()), Command::Delete(id())),
        (InputKind::Resume(Some(id())), Command::Resume(Some(id()))),
        (InputKind::Continue(id()), Command::Continue(id())),
        (
            InputKind::Answer {
                order: id(),
                request: RequestId("r-1".into()),
                text: "yes".into(),
            },
            Command::Answer {
                order: id(),
                request: RequestId("r-1".into()),
                text: "yes".into(),
            },
        ),
        (
            InputKind::ConfirmGates(ConfirmationHash::new("h")),
            Command::ConfirmGates(ConfirmationHash::new("h")),
        ),
        (InputKind::TakeIssueChange(id()), Command::TakeIssueChange(id())),
    ];
    for (kind, expected) in pairs {
        assert_eq!(Command::of(kind.clone()), Some(expected), "{kind:?}");
    }
}

#[test]
fn what_is_no_user_command_is_refused_as_not_now() {
    assert_eq!(Command::of(InputKind::Tick), None);
    assert_eq!(
        crate::not_now(),
        [Refusal {
            order: None,
            why: Refused::NotNow,
        }]
    );
}
