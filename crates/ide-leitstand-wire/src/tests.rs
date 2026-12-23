use ide_factory::HunkId;

use super::*;

fn once() -> String {
    "c".into()
}

fn across<T: Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
    serde_json::from_str(&serde_json::to_string(value).unwrap()).unwrap()
}

#[test]
fn the_calls_cross_as_json_with_what_they_carry() {
    let order = OrderId("o-7".into());
    let accept = Call::Command {
        root: "/w".into(),
        command: Command::Accept {
            order: order.clone(),
            fingerprint: "f".into(),
            rejected: vec![HunkId("h".into())],
        },
        once: once(),
    };
    assert_eq!(accept.once(), Some("c"));
    let Call::Command {
        root,
        command: Command::Accept { rejected, .. },
        ..
    } = across(&accept)
    else {
        panic!("the command crosses as itself");
    };
    assert_eq!((root, rejected), (PathBuf::from("/w"), vec![HunkId("h".into())]));
    let settings = Call::Settings {
        revision: 3,
        defaults: UserDefaults::default(),
    };
    assert!(matches!(across(&settings), Call::Settings { revision: 3, .. }));
    let picture = Call::KeepFile {
        root: "/w".into(),
        draft: "d-1".into(),
        file: KeptFile::Picture {
            name: "a.png".into(),
            data: vec![1, 2],
        },
    };
    assert!(matches!(across(&picture), Call::KeepFile { file: KeptFile::Picture { data, .. }, .. } if data == [1, 2]));
}

#[test]
fn what_the_views_read_crosses_back_as_it_left() {
    let notices = Notices {
        problems: vec![ide_factory::RestoreProblem {
            log: 0,
            order: Some(OrderId("o-1".into())),
            cut: true,
            stopped_at: Some(4),
            unreadable: false,
            newer: true,
            file: Some(ide_factory::UnreadFile {
                name: ide_factory::UnreadFile::DATES.into(),
                aside: None,
            }),
        }],
        ..Notices::default()
    };
    assert_eq!(across(&notices), notices);
    let panel = ide_factory::panel::Panel::default();
    assert_eq!(across(&panel), panel);
    let refusals = not_now();
    assert_eq!(across(&refusals)[0].why, ide_factory::Refused::NotNow);
    let event = Event::DraftStarted {
        root: "/w".into(),
        draft: "d-1".into(),
        outcome: Err(vec!["no".into()]),
    };
    assert_eq!(across(&event), event);
}

#[test]
fn a_forge_and_an_account_cross_without_the_keychain() {
    let forge = ide_ci::candidates("git@github.com:acme/widget.git", &[]).remove(0);
    let crossed = across(&Forge::of("origin".into(), &forge, Some("t".into())));
    assert_eq!(crossed.forge(), forge);
    assert_eq!(
        (crossed.remote.as_str(), crossed.token.as_deref()),
        ("origin", Some("t"))
    );
    let own_server = ide_ci::candidates("git@codeberg.org:acme/widget.git", &[]).remove(0);
    let mut crossed = across(&Forge::of("origin".into(), &own_server, None));
    assert_eq!(crossed.forge(), own_server);
    crossed.kind = None;
    crossed.gitlab = true;
    assert_eq!(crossed.forge().kind, ide_ci::Kind::GitLab, "as an older peer says it");
    let harness = ide_session::accounts::Harness::Claude;
    let own = ide_session::accounts::Account::own("Eigenes", harness);
    let chosen = ide_session::accounts::Chosen {
        account: own.clone(),
        accounts: "/accounts".into(),
        key: Some("sk".into()),
    };
    let back = across(&Account::of(&chosen)).chosen(harness).unwrap();
    assert_eq!((&back.account, back.key.as_deref()), (&own, Some("sk")));
}
