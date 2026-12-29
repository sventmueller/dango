use serde_json::{Map, json};

use super::*;
use crate::seal::new_key;
use crate::wire::DraftKind;

const PRIVATE: Marks = Marks {
    private: true,
    foreign: false,
};
const AGENT: Hand = Hand::Agent { marks: PRIVATE };

struct Scene {
    folder: ide_core::testing::Scratch,
    key: String,
}

impl Scene {
    fn new() -> Scene {
        Scene {
            folder: ide_core::testing::scratch("central-drafts"),
            key: new_key().unwrap(),
        }
    }

    fn open(&self) -> Drafts {
        let vault = Vault::open(self.folder.path().to_path_buf(), &self.key).unwrap();
        Drafts::open(Arc::new(vault)).unwrap()
    }

    fn files(&self) -> usize {
        std::fs::read_dir(self.folder.path()).unwrap().count()
    }
}

fn mail(id: &str) -> Draft {
    Draft {
        id: id.into(),
        revision: 1,
        kind: DraftKind::Mail,
        state: DraftState::Open,
        connection: "c".into(),
        connection_name: "Mail".into(),
        action: "send_mail".into(),
        action_title: "Mail senden".into(),
        target: "mail.example".into(),
        to: vec!["ann@example.com".into()],
        subject: Some("Offer".into()),
        text: "Dear Ann".into(),
        arguments: Map::new(),
        takes_files: true,
        attachments: Vec::new(),
        by_ai: true,
        marks: Marks::default(),
        note: String::new(),
        at: 10,
    }
}

fn names() -> Names {
    Names {
        to: Some("to".into()),
        subject: Some("subject".into()),
        text: "body".into(),
    }
}

fn text(text: &str) -> DraftText {
    DraftText {
        to: vec!["ann@example.com".into()],
        subject: Some("Offer".into()),
        text: text.into(),
        arguments: Map::new(),
    }
}

#[test]
fn only_what_the_user_saw_leaves_and_only_once() {
    let scene = Scene::new();
    let mut drafts = scene.open();
    drafts.add(mail("d"), names(), "m".into()).unwrap();
    let user = Hand::User { revision: 1 };
    drafts.write("d", user, text("Hello Ann"), 20).unwrap();
    assert!(!drafts.get("d").unwrap().by_ai);
    assert!(matches!(drafts.take("d", 1, 30), Err(Undone::Stale)));
    let letter = drafts.take("d", 2, 30).unwrap().unwrap();
    let sent = json!({"to": ["ann@example.com"], "subject": "Offer", "body": "Hello Ann"});
    assert_eq!((letter.arguments, letter.mark.as_str()), (sent, "m"));
    assert!(drafts.take("d", 2, 31).unwrap().is_none(), "a second click");
    assert!(matches!(
        drafts.write("d", Hand::User { revision: 2 }, text("x"), 32),
        Err(Undone::Left)
    ));
    assert!(matches!(drafts.discard("d", 2), Err(Undone::Left)));
    drafts.settle("d", Sent::Done, 33).unwrap();
    assert!(drafts.take("d", 2, 34).unwrap().is_none());
    assert_eq!(scene.open().get("d").unwrap().state, DraftState::Sent);
}

#[test]
fn one_cut_off_on_its_way_is_unclear_and_never_repeated() {
    let scene = Scene::new();
    let mut drafts = scene.open();
    drafts.add(mail("d"), names(), "m".into()).unwrap();
    drafts.take("d", 1, 20).unwrap().unwrap();
    let mut drafts = scene.open();
    assert_eq!(drafts.get("d").unwrap().state, DraftState::Unclear);
    assert!(matches!(drafts.take("d", 1, 30), Err(Undone::Unclear)));
    assert_eq!(drafts.waiting().count(), 1, "the user hears of it");
    drafts.discard("d", 1).unwrap();
    assert!(drafts.read().drafts.is_empty());
}

#[test]
fn one_that_did_not_leave_waits_again_and_a_changed_service_wants_another_look() {
    let scene = Scene::new();
    let mut drafts = scene.open();
    drafts.add(mail("d"), names(), "m".into()).unwrap();
    drafts.take("d", 1, 20).unwrap().unwrap();
    drafts.settle("d", Sent::Not("no network".into()), 21).unwrap();
    assert_eq!(drafts.get("d").unwrap().note, "no network");
    drafts.take("d", 1, 22).unwrap().unwrap();
    let changed = Sent::Changed {
        target: "other.example".into(),
        mark: "n".into(),
        note: String::new(),
    };
    drafts.settle("d", changed, 23).unwrap();
    assert!(matches!(drafts.take("d", 1, 24), Err(Undone::Stale)));
    assert_eq!(drafts.take("d", 2, 25).unwrap().unwrap().mark, "n");
}

#[test]
fn the_agent_leaves_alone_what_the_user_wrote() {
    let scene = Scene::new();
    let mut drafts = scene.open();
    drafts.add(mail("d"), names(), "m".into()).unwrap();
    drafts.write("d", AGENT, text("Better"), 20).unwrap();
    let draft = drafts.get("d").unwrap();
    assert!(draft.by_ai && draft.marks.private && draft.revision == 2);
    let user = Hand::User { revision: 2 };
    drafts.write("d", user, text("Mine"), 30).unwrap();
    assert!(matches!(drafts.write("d", AGENT, text("x"), 40), Err(Undone::Theirs)));
    let user = Hand::User { revision: 3 };
    assert!(matches!(drafts.write("d", user, text(" "), 50), Err(Undone::Text)));
}

#[test]
fn a_file_is_a_sealed_copy_that_goes_with_its_draft() {
    let scene = Scene::new();
    let mut drafts = scene.open();
    drafts.add(mail("d"), names(), "m".into()).unwrap();
    let before = scene.files();
    let user = |revision| Hand::User { revision };
    drafts.attach("d", user(1), ("a.pdf", b"content".to_vec()), 20).unwrap();
    assert!(matches!(
        drafts.attach("d", user(1), ("b.pdf", Vec::new()), 20),
        Err(Undone::Stale)
    ));
    let large = vec![0; usize::try_from(BYTES).unwrap()];
    assert!(matches!(
        drafts.attach("d", user(2), ("c.pdf", large), 20),
        Err(Undone::Files)
    ));
    assert_eq!(scene.files(), before + 1);
    let id = drafts.get("d").unwrap().attachments[0].id.clone();
    let file = ("a.pdf".to_owned(), b"content".to_vec());
    assert_eq!(drafts.file("d", &id).unwrap(), file);
    drafts.take("d", 2, 30).unwrap().unwrap();
    drafts.settle("d", Sent::Done, 31).unwrap();
    drafts.prune(31 + SENT).unwrap();
    assert!(drafts.read().drafts.is_empty());
    assert_eq!(scene.files(), before);
}
