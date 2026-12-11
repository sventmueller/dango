use super::*;

#[test]
fn this_mac_seals_once_an_iphone_did() {
    let cx = State::default();
    assert!(!private(&cx, "t".into()).is_sealed());
    note_sealed(&cx, false);
    assert!(!private(&cx, "t".into()).is_sealed());
    note_sealed(&cx, true);
    note_sealed(&cx, false);
    assert_eq!(
        private(&cx, "t".into()),
        Value::Private {
            text: "t".into(),
            sealed: true
        }
    );
}

#[test]
fn a_command_runs_once_and_is_forgotten_after_its_lifetime() {
    let command = |id: &str, sent: f64| Command {
        id: id.into(),
        sent,
        action: Action::Stop { session: "s".into() },
    };
    let mut done = HashMap::new();
    assert!(remember(&mut done, &command("a", 0.0), 1_000.0));
    assert!(!remember(&mut done, &command("a", 0.0), 2_000.0));
    let later = COMMAND_LIFETIME_MS + 1_000.0;
    assert!(remember(&mut done, &command("b", later - 10.0), later));
    assert_eq!(done.len(), 1, "the expired one is forgotten");
    assert!(!remember(&mut done, &command("b", later - 10.0), later + 5.0));
}

#[test]
fn only_commands_sent_around_or_before_the_launch_and_not_done_look_for_an_earlier_answer() {
    let command = |id: &str, sent: f64, session: &str| {
        let command = Command {
            id: id.into(),
            sent,
            action: Action::Stop {
                session: session.into(),
            },
        };
        (command.record(), Some(command))
    };
    let launched = 10.0 * COMMAND_AHEAD_MS;
    let commands = [
        command("before", launched - 1.0, "mac-1"),
        command("ahead", launched + 1.0, "mac-1"),
        command("after", launched + COMMAND_AHEAD_MS, "mac-1"),
        command("done", launched - 1.0, "mac-1"),
        command("other", launched - 1.0, "else-1"),
        ("cmd-unreadable".to_owned(), None),
    ];
    let done = HashMap::from([("done".to_owned(), launched - 1.0)]);
    assert_eq!(
        earlier(&commands, "mac", &done, launched),
        [receipt_record("before"), receipt_record("ahead")]
    );
}

#[test]
fn a_prompts_images_become_attachments_from_their_fields() {
    let image = |field: &str, media_type: &str| Image {
        name: None,
        media_type: media_type.into(),
        field: field.into(),
    };
    let images = [
        image("image0", "image/jpeg"),
        image("image1", "image/jpeg"),
        image("image2", "text/html"),
    ];
    let files = vec![
        ("image2".to_string(), b"html".to_vec()),
        ("image0".to_string(), b"jpeg".to_vec()),
    ];
    assert_eq!(
        attachments(&images, files),
        [Attachment::Image {
            name: None,
            media_type: "image/jpeg".into(),
            data: Arc::from(&b"jpeg"[..]),
        }]
    );
}
