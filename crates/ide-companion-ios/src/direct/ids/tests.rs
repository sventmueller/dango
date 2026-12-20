use ide_companion::{GrantKey, Session, Workspace, grant_record, to_json};
use ide_wire_net::{Credentials, Fingerprint, Key};

use super::*;

const HOME: &str = "100.64.0.1:7341";
const ELSEWHERE: &str = "100.64.0.9:7341";

fn server(mark: u8, prefix: Option<&str>) -> Server {
    Server {
        name: "box".into(),
        addresses: vec![format!("100.64.1.{mark}:7341")],
        credentials: Credentials::shared("d".into(), Key([0; 32]), Fingerprint([mark; 32])),
        prefix: prefix.map(str::to_owned),
    }
}

/// The record that hands on the server `mark`, reached at [`HOME`], whose ids start with `prefix`.
fn record(mark: u8, prefix: Option<&str>) -> (String, String) {
    let fingerprint = Fingerprint([mark; 32]).to_hex();
    let grant = KeyGrant {
        name: "box".into(),
        addresses: vec![HOME.into(), "203.0.113.5:7341".into()],
        fingerprint: fingerprint.clone(),
        phones: Vec::new(),
        shared: None,
        prefix: prefix.map(str::to_owned),
    };
    (grant_record(&fingerprint), to_json(&grant))
}

fn ids(records: &[(String, String)], macs: &[&str]) -> Ids {
    Ids::default()
        .with_records(records)
        .with_macs(macs.iter().copied(), false)
}

fn nobody() -> impl Iterator<Item = &'static Server> {
    [].into_iter()
}

#[test]
fn a_prefix_belongs_to_the_server_a_mac_names_and_not_to_whoever_came_first() {
    let ids = ids(&[record(1, Some("p")), record(2, None)], &["mac-p"]);
    let (owner, handed, paired) = (server(1, None), server(2, None), server(3, Some("p")));
    for other in [&handed, &paired] {
        assert!(!ids.may_use(nobody(), other, ELSEWHERE, "p"), "also as the first");
    }
    assert!(
        ids.may_use(std::iter::once(&paired), &owner, ELSEWHERE, "p"),
        "who had it before counts no more"
    );
    assert!(
        ids.may_use(nobody(), &paired, HOME, "p"),
        "the same machine with a new certificate"
    );
    assert!(
        !ids.may_use(nobody(), &paired, "203.0.113.5:7341", "p"),
        "its addresses are in the tailnet"
    );
    assert!(
        !ids.may_use(nobody(), &owner, ELSEWHERE, "q"),
        "its Mac says it has another one"
    );

    let kept = [owner.clone(), server(2, Some("q")), paired];
    let left = ids.without_others(&kept).unwrap();
    assert_eq!(left[2].prefix, None);
    assert_eq!(left[..2], kept[..2]);
    assert_eq!(ids.without_others(&left), None);
}

#[test]
fn without_a_macs_word_a_prefix_stays_with_its_holder_and_a_macs_goes_to_no_paired_server() {
    let ids = ids(&[record(2, None)], &["mac-p"]);
    let (handed, paired, bound) = (server(2, None), server(3, None), server(4, Some("p")));
    for other in [&handed, &paired] {
        assert!(
            !ids.may_use(nobody(), other, ELSEWHERE, "p"),
            "a Mac writes to iCloud under it"
        );
        assert!(ids.may_use(nobody(), other, ELSEWHERE, "linux"), "no Mac does");
        assert!(
            !ids.may_use(std::iter::once(&server(5, Some("linux"))), other, ELSEWHERE, "linux"),
            "another server holds it"
        );
    }
    assert!(
        ids.may_use(nobody(), &server(2, Some("p")), ELSEWHERE, "p"),
        "an older Mac's server keeps what it has"
    );
    assert!(
        ids.may_use(std::iter::once(&bound), &bound, ELSEWHERE, "p"),
        "what was bound before stays"
    );
    assert_eq!(ids.without_others(&[bound]), None);
}

#[test]
fn an_iphone_updated_before_its_mac_keeps_the_servers_handed_on_by_1_0_48() {
    let fingerprint = Fingerprint([2; 32]).to_hex();
    let before = format!(r#"{{"name":"evo-1","addresses":["{HOME}"],"fingerprint":"{fingerprint}","phones":[]}}"#);
    let shared = format!(
        r#"{{"name":"evo-1","addresses":["{HOME}"],"credentials":{{"device":"d","key":"00","fingerprint":"{fingerprint}"}}}}"#
    );
    for text in [before, shared] {
        let ids = ids(&[(grant_record(&fingerprint), text)], &["mac-studio.1"]);
        assert_eq!(ids.handed.as_deref().map(<[_]>::len), Some(1));
        let mut linux = server(2, None);
        assert!(ids.may_use(nobody(), &linux, HOME, "linux.1"));
        assert!(!ids.may_use(nobody(), &linux, HOME, "studio.1"), "its Mac's own ids");
        linux.prefix = Some("linux.1".into());
        assert!(ids.may_use(std::iter::once(&linux), &linux, HOME, "linux.1"));
        assert_eq!(ids.without_others(&[linux]), None);
    }
}

#[test]
fn what_was_read_is_kept_and_nothing_lasts_before_that() {
    let none = Ids::default();
    assert!(!none.are_read());
    assert!(none.may_use(nobody(), &server(3, None), ELSEWHERE, "p"));
    let one = none.with_macs(["mac-p", "other"].into_iter(), true);
    assert_eq!(one, none, "one snapshot does not tell which there are");
    let read = ids(&[record(1, Some("p"))], &["mac-b", "mac-a"]);
    assert!(read.are_read());
    let more = read.with_macs(["mac-c", "mac-a"].into_iter(), true);
    assert_eq!(
        more.macs.as_deref(),
        Some(&["a".to_owned(), "b".into(), "c".into()][..])
    );
    let text = serde_json::to_string(&more).unwrap();
    assert_eq!(serde_json::from_str::<Ids>(&text).unwrap(), more);
    assert_eq!(serde_json::from_str::<Ids>("{}").unwrap(), none);
}

#[test]
fn a_record_speaks_for_the_server_it_is_named_after_only() {
    let (_, about_one) = record(1, Some("p"));
    let spoofed = vec![
        (grant_record(&Fingerprint([2; 32]).to_hex()), about_one),
        ("phone-key-a".into(), "{}".into()),
    ];
    assert_eq!(ids(&spoofed, &[]).handed, Some(Vec::new()));
    let shared = Grant {
        name: "box".into(),
        addresses: Vec::new(),
        credentials: GrantKey {
            device: "d".into(),
            key: "00".into(),
            fingerprint: "ff".into(),
        },
        prefix: Some("p".into()),
    };
    let handed = ids(&[(grant_record("ff"), to_json(&shared))], &[]).handed.unwrap();
    assert_eq!(
        handed[0].prefix.as_deref(),
        Some("p"),
        "one with a shared key counts as well"
    );
}

#[test]
fn a_snapshot_lists_nothing_under_another_servers_ids() {
    let workspace = |id: &str| -> Workspace {
        serde_json::from_value(serde_json::json!({"id": id, "name": "app", "path": "~/app", "mac": "Studio"})).unwrap()
    };
    let session = |id: &str, workspace: &str| -> Session {
        serde_json::from_value(serde_json::json!({
            "id": id, "workspace": workspace, "kind": "Terminal", "title": "zsh", "detail": "", "status": "Idle"
        }))
        .unwrap()
    };
    let snapshot = own_only(Snapshot {
        prefix: "mine.1.0".into(),
        workspaces: vec![workspace("mine.1.0-w1"), workspace("other.1.0-w1")],
        sessions: vec![
            session("mine.1.0-t1", "mine.1.0-w1"),
            session("other.1.0-t1", "other.1.0-w1"),
        ],
        ..Snapshot::default()
    });
    assert_eq!(snapshot.workspaces.len(), 1);
    assert_eq!(snapshot.sessions.len(), 1);
    assert!(snapshot.workspaces[0].id.starts_with("mine") && snapshot.sessions[0].id.starts_with("mine"));
}

#[test]
fn icloud_leads_to_the_macs_it_holds_snapshots_of_only() {
    assert!(!Ids::default().has_mac("a"), "nothing was read yet");
    let read = ids(&[record(1, Some("linux"))], &["mac-a"]);
    assert!(read.has_mac("a"));
    assert!(!read.has_mac("linux"), "a Linux server writes none");
    let shown = vec!["linux-a1".to_owned(), "a-a1".to_owned()];
    assert_eq!(read.of_macs(shown.clone()), ["a-a1"], "its threads are not named there");
    assert!(Ids::default().of_macs(shown).is_empty());
}
