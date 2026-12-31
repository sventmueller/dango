//! What the user attaches reaches the central agent, the thread that gets the work and the user again, and goes with the
//! conversation.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_agent::stub::Answer;
use ide_central::wire::{
    AttachedFile, Card, CardAsk, CardState, DraftAttachment, SAID_BYTES, SAID_FILES, Said, SaidFile, Talk, TalkEntry,
};
use ide_companion::Kind;
use ide_thread::{Attachment, EntryKind, Lane};
use serde_json::Value;

use super::talking::{Talking, texts};
use super::*;
use crate::limited::run::tests::{calls, says};

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nseen";
/// The largest frame an iPhone takes (`MAX_FRAME` of ide-companion-ios).
const PHONE_FRAME: u64 = 32 * 1024 * 1024;

fn said(once: &str, text: &str, files: &[(&str, &[u8])]) -> Call {
    let files = files.iter().map(|(name, content)| SaidFile {
        name: (*name).to_owned(),
        content: STANDARD.encode(content),
    });
    Call::Say {
        once: once.into(),
        text: text.into(),
        project: None,
        spoken: false,
        files: files.collect(),
    }
}

/// The last message of the user in `talk` with its files.
fn sent(talk: &Talk) -> (u64, Vec<DraftAttachment>) {
    let files = |entry: &TalkEntry| match &entry.said {
        Said::User { files, .. } => Some((entry.id, files.clone())),
        _ => None,
    };
    talk.entries.iter().rev().find_map(files).expect("a message")
}

/// Sends `text` with `files` and gives what the agent calls the files.
fn attach(talking: &Talking, once: &str, text: &str, files: &[(&str, &[u8])]) -> Vec<String> {
    let talk: Talk = talking.ask(&said(once, text, files));
    let (entry, files) = sent(&talk);
    let named = files.iter().map(|file| ide_central::history::handle(entry, &file.id));
    named.collect()
}

fn read_attachment(id: &str) -> Answer {
    calls("read_attachment", &json!({ "id": id }))
}

/// What came along with the messages to the threads in the project.
fn handed(talking: &Talking) -> Vec<Attachment> {
    let kept = talking.served.hub.tabs().kept();
    let tabs = kept.workspaces.iter().flat_map(|workspace| &workspace.tabs);
    let sessions = tabs.filter(|tab| tab.kind == Kind::Agent).filter_map(|tab| tab.session);
    let threads = sessions.map(|session| ide_server_agents::testing::thread(talking.served.hub.agents(), session));
    let of = |thread: ide_thread::Thread| -> Vec<Attachment> {
        let entries = thread.entries(&Lane::Main).iter();
        let messages = entries.filter_map(|entry| match &entry.kind {
            EntryKind::UserMessage(message) => Some(message.attachments.clone()),
            _ => None,
        });
        messages.flatten().collect()
    };
    threads.flat_map(of).collect()
}

fn card(talk: &Talk) -> (u64, Card) {
    let card = |entry: &TalkEntry| match &entry.said {
        Said::Card(card) => Some((entry.id, card.clone())),
        _ => None,
    };
    talk.entries.iter().rev().find_map(card).expect("a card")
}

#[test]
fn a_message_of_files_alone_is_kept_and_its_files_are_read_on_the_mac_and_the_iphone() {
    let talking = Talking::new("ctr-files");
    assert!(talking.talk().takes_files);
    talking.answers(vec![says("Seen.")]);
    let call = said("m1", "", &[("shot.png", PICTURE), ("note.txt", b"Hello")]);
    let talk: Talk = talking.ask(&call);
    talking.rests();
    let _: Talk = talking.ask(&call);
    talking.rests();
    assert_eq!(texts(&talking.talk().entries), ["user: ", "agent: Seen."]);
    let (entry, files) = sent(&talk);
    let named: Vec<_> = files.iter().map(|file| (file.name.as_str(), file.size)).collect();
    assert_eq!(named, [("shot.png", 12), ("note.txt", 5)]);
    assert!(talking.heard().contains("note.txt"), "the agent hears of them");

    let read_file = Call::ReadSaidFile {
        entry,
        file: files[1].id.clone(),
    };
    let phone = talking.served.join(ClientKind::Phone, device(DeviceKind::Phone));
    for app in [&talking.app, &phone] {
        let file: AttachedFile = read(app, &read_file);
        assert_eq!((file.name.as_str(), file.content.as_str()), ("note.txt", "SGVsbG8="));
    }
    let cli = talking.served.join(ClientKind::Cli, Origin::Local);
    assert!(cli.addon(CENTRAL, &read_file, WAIT).is_err());
    let unknown = Call::ReadSaidFile {
        entry,
        file: "../key".into(),
    };
    assert!(talking.app.addon(CENTRAL, &unknown, WAIT).is_err());
    let nothing = said("m2", " ", &[]);
    assert!(talking.app.addon(CENTRAL, &nothing, WAIT).is_err());

    let _: Talk = talking.ask(&Call::ClearTalk {});
    assert!(talking.app.addon(CENTRAL, &read_file, WAIT).is_err());
}

#[test]
fn the_agent_reads_a_text_and_sees_a_picture() {
    let talking = Talking::new("ctr-files-read");
    let files: &[(&str, &[u8])] = &[
        ("shot.png", PICTURE),
        ("note.txt", b"The code is 4711"),
        ("a.pdf", b"%PDF-1.7"),
    ];
    // The entry is the first of the conversation, so what it is called is known beforehand.
    let _ = attach(&talking, "m0", "Look", files);
    talking.rests();
    let ids = {
        let (entry, files) = sent(&talking.talk());
        let named = files.iter().map(|file| ide_central::history::handle(entry, &file.id));
        named.collect::<Vec<_>>()
    };
    talking.say("The note", None, vec![read_attachment(&ids[1]), says("4711.")]);
    assert!(talking.result().contains("The code is 4711"), "{}", talking.result());

    talking.say("The picture", None, vec![read_attachment(&ids[0]), says("A shop.")]);
    let shown = format!("data:image/png;base64,{}", STANDARD.encode(PICTURE));
    assert!(talking.heard().contains(&shown), "{}", talking.heard());

    talking.say("The PDF", None, vec![read_attachment(&ids[2]), says("No.")]);
    assert!(
        talking.result().contains("The PDF could not be read here"),
        "{}",
        talking.result()
    );
    talking.say("Another", None, vec![read_attachment("1-nothing"), says("No.")]);
    assert!(
        talking.result().contains("attached no file with the id"),
        "{}",
        talking.result()
    );
}

#[test]
fn a_model_that_takes_no_picture_says_so_instead_of_failing() {
    let talking = Talking::new("ctr-files-blind");
    talking.answers(vec![says("Yes?")]);
    let ids = attach(&talking, "m1", "Look", &[("shot.png", PICTURE)]);
    talking.rests();
    let refuses = Answer::json(400, &json!({"error": {"message": "no image input"}}));
    let said = talking.say(
        "What is it?",
        None,
        vec![read_attachment(&ids[0]), refuses, says("I cannot see it.")],
    );
    assert_eq!(texts(&said).last().map(String::as_str), Some("agent: I cannot see it."));
    let request = talking.stub.seen().last().expect("a request").json();
    assert!(!request.to_string().contains("image_url"));
    assert!(
        talking.result().contains("did not take the picture"),
        "{}",
        talking.result()
    );
}

#[test]
fn the_files_of_the_users_own_words_go_along_with_the_work() {
    let talking = Talking::new("ctr-files-work");
    let text = "Build this in shop";
    let long = "x".repeat(200_000);
    let give = calls("give_work", &json!({"project": "shop", "text": text}));
    talking.answers(vec![give, says("Started.")]);
    let files: &[(&str, &[u8])] = &[
        ("shot.png", PICTURE),
        ("note.txt", b"Hello"),
        ("log.txt", long.as_bytes()),
    ];
    let _ = attach(&talking, "m1", text, files);
    talking.rests();
    let lines = texts(&talking.talk().entries);
    assert_eq!(lines[1], format!("task: {text}"), "{}", talking.result());
    let went = handed(&talking);
    let [
        Attachment::Image { data, .. },
        Attachment::External { text, .. },
        Attachment::File { path, .. },
    ] = went.as_slice()
    else {
        panic!("{went:?}")
    };
    assert_eq!((data.as_ref(), text.as_str()), (PICTURE, "Hello"));
    assert_eq!(std::fs::read_to_string(path).expect("the copy"), long);

    let _: Talk = talking.ask(&Call::ClearTalk {});
    assert!(!path.exists(), "the open copy goes with the conversation");
}

#[test]
fn files_the_agent_names_itself_wait_on_a_card_that_names_them() {
    let talking = Talking::new("ctr-files-card");
    talking.answers(vec![says("Which project?")]);
    let ids = attach(&talking, "m1", "Build this", &[("shot.png", PICTURE)]);
    talking.rests();
    let text = "In shop";
    let give = |id: &str| {
        calls(
            "give_work",
            &json!({"project": "shop", "text": text, "attachments": [id]}),
        )
    };
    let said = talking.say(text, None, vec![give(&ids[0]), says("Look at the card.")]);
    assert_eq!(texts(&said)[1], "card Open", "{}", talking.result());
    assert!(handed(&talking).is_empty());
    let (id, shown) = card(&talking.talk());
    let CardAsk::Work { files, .. } = &shown.ask else {
        panic!("{shown:?}")
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file.name, "shot.png");
    assert!(shown.marks.private && shown.marks.foreign);
    let done: Talk = talking.ask(&Call::AnswerCard {
        card: id,
        revision: shown.revision,
        go: true,
        spoken: false,
    });
    assert_eq!(card(&done).1.state, CardState::Done);
    assert!(matches!(handed(&talking).as_slice(), [Attachment::Image { .. }]));

    talking.say(text, None, vec![give("1-nothing"), says("Hm.")]);
    assert!(
        talking.result().contains("attached no file with the id"),
        "{}",
        talking.result()
    );
}

/// A message at the limits crosses in one frame from the Mac and the iPhone, and one file of that size back to either.
#[test]
fn as_much_as_may_be_attached_fits_into_one_message_of_every_client() {
    let encoded = |bytes: u64| usize::try_from(bytes.div_ceil(3) * 4).expect("a length");
    let each = SAID_BYTES / SAID_FILES as u64;
    let file = |bytes| SaidFile {
        name: "n".repeat(255),
        content: "A".repeat(encoded(bytes)),
    };
    let say = Call::Say {
        once: "once".into(),
        text: "t".repeat(100_000),
        project: None,
        spoken: false,
        files: (0..SAID_FILES).map(|_| file(each)).collect(),
    };
    let taken = crate::limits::own_for(false).message_bytes.expect("a limit");
    let bytes = |value: Value| value.to_string().len() as u64;
    let envelope = 1024;
    assert!(bytes(serde_json::to_value(&say).expect("written")) + envelope < taken);
    let answer = AttachedFile {
        name: "n".repeat(255),
        content: "A".repeat(encoded(SAID_BYTES)),
    };
    let answer = bytes(serde_json::to_value(&answer).expect("written")) + envelope;
    assert!(answer < taken && answer < PHONE_FRAME, "{answer}");
}
