use base64::Engine;

use super::*;
use crate::commands::ran;
use crate::held::Backoff;

fn image(field: &str, media_type: &str) -> Image {
    Image {
        name: None,
        media_type: media_type.into(),
        field: field.into(),
        data: None,
    }
}

fn jpeg(data: &[u8]) -> Attachment {
    Attachment::Image {
        name: None,
        media_type: "image/jpeg".into(),
        data: Arc::from(data),
    }
}

#[test]
fn a_prompt_runs_with_every_image_it_announces_in_its_order() {
    let images = [image("image0", "image/jpeg"), image("image1", "image/jpeg")];
    let files = vec![
        ("image1".to_owned(), Ok(b"second".to_vec())),
        ("image0".to_owned(), Ok(b"first".to_vec())),
    ];
    assert_eq!(attach(&images, files), Read::All(vec![jpeg(b"first"), jpeg(b"second")]));
    assert_eq!(attach(&[], Vec::new()), Read::All(Vec::new()));
}

#[test]
fn a_missing_image_or_one_of_another_type_refuses_the_prompt() {
    let images = [image("image0", "image/jpeg"), image("image1", "image/jpeg")];
    let one = vec![("image0".to_owned(), Ok(b"first".to_vec()))];
    assert_eq!(attach(&images, one), Read::Lost);
    let html = [image("image0", "text/html")];
    assert_eq!(
        attach(&html, vec![("image0".to_owned(), Ok(b"<p>".to_vec()))]),
        Read::Lost
    );
}

#[test]
fn an_image_whose_file_could_not_be_read_is_tried_again() {
    let images = [image("image0", "image/jpeg")];
    let unread = vec![("image0".to_owned(), Err(io::Error::other("busy")))];
    assert_eq!(attach(&images, unread), Read::Again);
}

#[test]
fn a_prompt_the_server_handed_on_brings_every_image_along_or_is_refused() {
    let encoded = base64::engine::general_purpose::STANDARD.encode(b"jpeg");
    let carrying = |data: Option<String>| Action::Prompt {
        session: "local-1".into(),
        text: "look".into(),
        images: vec![Image {
            name: Some("a.jpg".into()),
            data,
            ..image("image0", "image/jpeg")
        }],
    };
    let named = Attachment::Image {
        name: Some("a.jpg".into()),
        media_type: "image/jpeg".into(),
        data: Arc::from(&b"jpeg"[..]),
    };
    let opening = Action::NewThread {
        workspace: "local".into(),
        agent: "claude".into(),
        prompt: None,
        images: carrying(Some(encoded.clone())).images().to_vec(),
    };
    assert_eq!(carried(&opening), Ok(vec![named.clone()]), "a new thread's too");
    assert_eq!(carried(&carrying(Some(encoded))), Ok(vec![named]));
    assert_eq!(carried(&carrying(None)), Err(lost()));
    assert_eq!(carried(&carrying(Some("not base64!".into()))), Err(lost()));
    let stop = Action::Stop {
        session: "local-1".into(),
    };
    assert_eq!(carried(&stop), Ok(Vec::new()));
}

#[test]
fn a_prompt_waits_for_the_next_look_while_its_images_cannot_be_read_and_is_refused_once_one_is_lost() {
    use ide_companion::{Outcome, Receipt, from_json, receipt_record};
    let stage = crate::testing::stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    let now = millis_now();
    let prompt = |id: &str| Command {
        id: id.into(),
        sent: now,
        action: Action::Prompt {
            session: "mac-1-2".into(),
            text: "look".into(),
            images: vec![image("image0", "image/jpeg")],
        },
        spoken: false,
    };
    let again = prompt("again");
    assert_eq!(cx.commands.ran.borrow_mut().begin(&again, now), ran::Begun::New);
    took(&cx, "mac", &again.record(), &again, Read::Again);
    assert!(!cx.commands.ran.borrow().taken("again"), "a later look carries it out");
    assert!(
        cx.commands.backoff.borrow().waits("again", millis_now()),
        "but not at once"
    );
    assert!(fake.saved(&receipt_record("again")).is_none());
    assert!(fake.names("delete").is_empty());
    let gone = prompt("gone");
    took(&cx, "mac", &gone.record(), &gone, Read::Lost);
    let fields = fake.saved(&receipt_record("gone")).unwrap();
    let receipt = from_json::<Receipt>(fields[0].1.text().unwrap()).unwrap();
    assert_eq!(receipt.outcome, Outcome::Refused(lost().0));
    assert!(!receipt.unclear);
    assert_eq!(fake.names("delete"), [gone.record()]);
}

#[test]
fn a_prompt_whose_images_could_not_be_read_waits_twice_as_long_each_time_up_to_a_minute() {
    let mut backoff = Backoff::default();
    assert!(!backoff.waits("c", 0.0));
    let mut now = 0.0;
    let mut waits = Vec::new();
    for _ in 0..7 {
        backoff.failed("c", now);
        let mut waited = 0.0;
        while backoff.waits("c", now + waited) {
            waited += 1_000.0;
        }
        waits.push(waited / 1_000.0);
        now += waited;
    }
    assert_eq!(waits, [2.0, 4.0, 8.0, 16.0, 32.0, 60.0, 60.0]);
    assert!(!backoff.waits("other", now));
    backoff.failed("c", now);
    backoff.forget("c");
    assert!(!backoff.waits("c", now), "a read that worked ends the waits");
}
