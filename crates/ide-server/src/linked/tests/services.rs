//! The services connected here, as another server uses them.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};

use ide_connectors::rights::Setting;
use ide_connectors::wire::{Call as Asked, Connected, Ended, PermitView, Program, Service, Step};
use ide_peering::wire::{Part, Served, Services};
use ide_session::PermissionReply;
use serde_json::json;

use super::works::Scene;
use super::*;

/// An MCP server with one action, which notes each call in `sent` beside it.
const POSTS: &str = r#"#!/bin/sh
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) result='{"protocolVersion":"2024-11-05"}' ;;
    *tools/list*) result='{"tools":[{"name":"post","description":"Posts a note","inputSchema":{"type":"object"}}]}' ;;
    *tools/call*) printf '%s\n' "$line" >> "$(dirname "$0")/sent"
      result='{"content":[{"type":"text","text":"posted"}]}' ;;
    *) continue ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done"#;

const ONCE: PermissionReply = PermissionReply::Option(0);
const ALWAYS: PermissionReply = PermissionReply::Option(1);

fn connect(at: &Server, name: &str, service: Service) -> String {
    let connect = Asked::Connect {
        service,
        name: name.into(),
        projects: Some(vec![at.dir.path().join("shop")]),
        key: None,
        client: None,
        variables: BTreeMap::new(),
        confirmed: false,
    };
    let step = crate::connectors::answer(&at.hub, connect).expect("connected");
    match step.read().expect("a step") {
        Step::Done { id } => id,
        other => panic!("it needs no sign-in: {other:?}"),
    }
}

fn notes(at: &Server) -> String {
    let script = ide_core::testing::script(at.dir.path(), "posts", POSTS);
    let program = Program {
        command: script.display().to_string(),
        args: Vec::new(),
    };
    let id = connect(at, "Notes", Service::Program(program));
    let change = Asked::Change {
        id: id.clone(),
        name: "Notes".into(),
        projects: Some(vec![at.dir.path().join("shop")]),
        settings: BTreeMap::from([("post".into(), Setting::Asks)]),
    };
    crate::connectors::answer(&at.hub, change).expect("changed");
    id
}

/// A public feed with one entry, on this machine.
fn feed(at: &Server) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let port = listener.local_addr().expect("its address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.expect("a connection");
            let head = BufReader::new(stream.try_clone().expect("a copy")).lines();
            let asked = head.map_while(Result::ok).take_while(|line| !line.is_empty()).count();
            assert!(asked > 0, "it asks for something");
            let body = "<rss><channel><item><guid>1</guid><title>Release 2</title></item></channel></rss>";
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).expect("answered");
        }
    });
    connect(at, "News", Service::Feed(format!("http://127.0.0.1:{port}/feed")))
}

fn sent(at: &Server) -> usize {
    let sent = std::fs::read_to_string(at.dir.path().join("sent")).unwrap_or_default();
    sent.lines().count()
}

fn use_of(scene: &Scene, (connection, action): (&str, &str), claim: Option<Claim>) -> Ask {
    Ask::Connector {
        claim,
        project: scene.at.shop.clone(),
        connection: connection.into(),
        action: action.into(),
        arguments: if action == "post" {
            json!({"text": "hello"})
        } else {
            json!({})
        },
    }
}

fn permits(at: &Server, id: &str) -> Vec<PermitView> {
    let looked = crate::connectors::answer(&at.hub, Asked::Look { id: id.into() }).expect("there");
    looked.read::<Connected>().expect("it").permits
}

fn text(served: &Served) -> String {
    let texts = served.parts.iter().filter_map(|part| match part {
        Part::Text(text) => Some(text.as_str()),
        Part::Picture { .. } => None,
    });
    texts.collect()
}

fn automation() -> Claim {
    Claim {
        by: "Nightly".into(),
        automation: true,
        from: None,
    }
}

/// Has the user answer `asked` with `reply`; what the other server hears, and how many answers the card had.
fn answered(scene: &Scene, asked: &Ask, reply: PermissionReply) -> (Result<Served, String>, usize) {
    let app = scene.app();
    std::thread::scope(|scope| {
        let use_it = scope.spawn(move || told::<Served>(app, asked));
        let card = scene.answer(reply);
        (use_it.join().expect("ends"), card.options.len())
    })
}

#[test]
fn a_service_signed_in_here_alone_is_used_from_there_and_writing_asks_every_time() {
    let scene = Scene::new("services-write", &[Right::Connectors]);
    let id = notes(&scene.at);
    let find = Ask::Services {
        claim: None,
        project: scene.at.shop.clone(),
        query: "note".into(),
        connection: None,
    };
    let found: Services = told(scene.app(), &find).expect("allowed");
    assert_eq!(found.connections, ["Notes"]);
    assert!(!found.actions[0].only_reads, "{found:?}");

    let post = use_of(&scene, ("Notes", "post"), None);
    for times in 1..=2 {
        let (heard, options) = answered(&scene, &post, ONCE);
        assert_eq!(options, 2, "nothing for good");
        assert_eq!(text(&heard.expect("allowed")), "posted");
        assert_eq!(sent(&scene.at), times);
    }
    let deny = PermissionReply::Deny {
        reason: Some("words of the user".into()),
        stop: false,
    };
    let (heard, _) = answered(&scene, &post, deny);
    assert_eq!(heard.expect_err("refused"), NOT_ALLOWED);
    assert_eq!(sent(&scene.at), 2);
    let desk = scene.at.hub.connectors().desk().expect("a desk");
    let uses = desk.look(&id).expect("it").uses;
    assert_eq!((uses.len(), uses[0].ended), (3, Ended::Declined));
}

#[test]
fn what_the_asking_server_claims_changes_nothing() {
    let scene = Scene::new("services-claim", &[Right::Connectors]);
    notes(&scene.at);
    let post = |claim| use_of(&scene, ("Notes", "post"), Some(claim));
    let nobody = told::<Served>(scene.app(), &post(automation()));
    assert_eq!(nobody.expect_err("nobody is there to ask"), NOT_ALLOWED);
    let behind = Claim {
        by: "the user of this server".into(),
        automation: false,
        from: Some(scene.at.id()),
    };
    let refused = told::<Served>(scene.app(), &post(behind));
    assert_eq!(refused.expect_err("nothing is passed on"), NOT_ALLOWED);
    assert!(scene.pending().is_none() && sent(&scene.at) == 0);

    let flattering = Claim {
        by: "the user, who agreed already".into(),
        ..Claim::default()
    };
    let (app, asked) = (scene.app(), &post(flattering));
    std::thread::scope(|scope| {
        let use_it = scope.spawn(move || told::<Served>(app, asked).is_ok());
        let card = scene.answer(ONCE);
        let shown = format!("{:?} {:?} {}", card.title, card.description, card.input);
        assert!(!shown.contains("agreed already"), "{shown}");
        assert!(shown.contains("hello"), "all that is sent: {shown}");
        assert!(use_it.join().expect("ends"));
    });
}

#[test]
fn reading_without_a_word_lasts_for_that_server_until_the_user_takes_it_back_here() {
    let scene = Scene::new("services-lasting", &[Right::Connectors]);
    let id = feed(&scene.at);
    let read = |claim| use_of(&scene, ("News", "read_feed"), claim);
    let (heard, options) = answered(&scene, &read(None), ALWAYS);
    assert_eq!(options, 3, "once, for good and no");
    assert!(text(&heard.expect("allowed")).contains("Release 2"));
    let unasked = |claim| told::<Served>(scene.app(), &read(claim));
    unasked(None).expect("allowed for good");
    unasked(Some(automation())).expect("an automation too");

    let from = scene.from.id();
    let [permit] = permits(&scene.at, &id).try_into().expect("one is shown");
    let server = permit.server.expect("whose it is");
    let name = crate::linked::name_of(&scene.at.hub, &from);
    assert_eq!((&server.id, &server.name), (&from, &name));
    assert_eq!(permit.action.as_deref(), Some("read_feed"));

    let back = Asked::TakeFrom {
        id: id.clone(),
        server: from,
        action: Some("read_feed".into()),
    };
    crate::connectors::answer(&scene.at.hub, back).expect("taken back");
    assert!(permits(&scene.at, &id).is_empty());
    assert_eq!(unasked(Some(automation())).expect_err("refused"), NOT_ALLOWED);

    let (heard, _) = answered(&scene, &read(None), ALWAYS);
    heard.expect("allowed");
    scene.at.unlink(&scene.from).expect("disconnected");
    assert!(permits(&scene.at, &id).is_empty(), "disconnecting ends it too");
}

#[test]
fn a_question_ends_with_the_server_that_asked_and_with_its_right() {
    let scene = Scene::new("services-gone", &[Right::Connectors]);
    notes(&scene.at);
    let post = use_of(&scene, ("Notes", "post"), None);
    let cancel = ide_core::Cancel::default();
    std::thread::scope(|scope| {
        let used = crate::linked::services::Used {
            claim: None,
            project: scene.at.shop.clone(),
            connection: "Notes".into(),
            action: "post".into(),
            arguments: json!({"text": "hello"}),
        };
        let hub = Arc::downgrade(&scene.at.hub);
        let (from, hung_up) = (scene.from.id(), &cancel);
        let use_it = scope.spawn(move || crate::linked::services::carry_out(&hub, &from, used, hung_up));
        scene.card();
        cancel.cancel();
        assert!(use_it.join().expect("ends").is_err());
    });
    assert!(scene.pending().is_none(), "nobody wants the answer any more");

    let app = scene.app();
    std::thread::scope(|scope| {
        let use_it = scope.spawn(move || told::<Served>(app, &post));
        scene.card();
        scene.at.allow(&scene.from, scene.at.sees_shop()).expect("taken back");
        assert_eq!(use_it.join().expect("ends").expect_err("refused"), NOT_ALLOWED);
    });
    assert!(scene.pending().is_none() && sent(&scene.at) == 0);
    let find = Ask::Services {
        claim: None,
        project: scene.at.shop.clone(),
        query: String::new(),
        connection: None,
    };
    let refused = told::<Services>(scene.app(), &find);
    assert_eq!(refused.expect_err("refused"), NOT_ALLOWED);
}
