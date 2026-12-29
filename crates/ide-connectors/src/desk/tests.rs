mod binding;
mod blocking;
mod client;
mod database;

use std::io::{self, Cursor};
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};

use ide_core::testing::{Scratch, scratch};
use ide_net::{Download, Reply, Request};
use ide_secrets::Memory;
use serde_json::{Value, json};

use super::*;
use crate::recipe::Class;
use crate::rights::{Ask, Marks, Role, Setting, ask};
use crate::wire::{Ended, Program, Service, Used};

const URL: &str = "https://mcp.example/mcp";
const LOGIN: &str = "https://login.example";

/// An MCP program that says its variable `WORD`.
const SAYS: &str = r#"#!/bin/sh
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) result='{"protocolVersion":"2024-11-05"}' ;;
    *tools/list*) result='{"tools":[{"name":"say","inputSchema":{"type":"object"}}]}' ;;
    *tools/call*) echo '{"jsonrpc":"2.0","id":"p","method":"ping"}'; read -r pong
      result="{\"content\":[{\"type\":\"text\",\"text\":\"$WORD\"}]}" ;;
    *) continue ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done"#;

/// A service with two actions behind a sign-in, whose tokens are numbered.
#[derive(Default)]
struct Shop {
    /// Whether it lets everybody in.
    open: bool,
    /// Whether it signs users in only for apps it knows.
    strict: bool,
    token: AtomicU16,
    /// How many calls break off after they were sent.
    breaks: AtomicUsize,
    calls: Mutex<Vec<Value>>,
    /// What was sent for a token.
    exchanged: Mutex<Vec<String>>,
    revoked: Mutex<Vec<String>>,
    /// Every address that was asked for anything.
    asked: Mutex<Vec<String>>,
    /// Every address that got an `Authorization`.
    trusted: Mutex<Vec<String>>,
    description: Mutex<String>,
}

fn reply(status: u16, headers: &[(&str, &str)], body: &Value) -> io::Result<Reply> {
    let mut headers: Vec<_> = headers
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    headers.push(("content-type".into(), "application/json".into()));
    Ok(Reply {
        status,
        headers,
        length: None,
        body: Box::new(Cursor::new(body.to_string().into_bytes())),
    })
}

impl Shop {
    fn login(&self, request: &Request) -> io::Result<Reply> {
        let sent = String::from_utf8_lossy(request.body).into_owned();
        match request.url.trim_start_matches(LOGIN) {
            "/.well-known/oauth-authorization-server" => reply(
                200,
                &[],
                &json!({
                    "issuer": LOGIN,
                    "authorization_endpoint": format!("{LOGIN}/authorize"),
                    "token_endpoint": format!("{LOGIN}/token"),
                    "registration_endpoint": (!self.strict).then(|| format!("{LOGIN}/register")),
                    "revocation_endpoint": format!("{LOGIN}/revoke"),
                    "code_challenge_methods_supported": ["S256"],
                }),
            ),
            "/register" => reply(201, &[], &json!({"client_id": "app"})),
            "/token" => {
                self.exchanged.lock().unwrap().push(sent);
                let number = self.token.fetch_add(1, Ordering::SeqCst) + 1;
                let token = json!({"access_token": format!("token-{number}"), "refresh_token": format!("more-{number}"),
                    "expires_in": 3600, "token_type": "Bearer"});
                reply(200, &[], &token)
            }
            "/revoke" => {
                self.revoked.lock().unwrap().push(sent);
                reply(200, &[], &json!({}))
            }
            _ => reply(404, &[], &json!({})),
        }
    }

    fn mcp(&self, request: &Request) -> io::Result<Reply> {
        let sent: Value = serde_json::from_slice(request.body)?;
        let result = match sent["method"].as_str().unwrap_or_default() {
            "tools/list" => {
                let action = |name: &str, about: &str| {
                    json!({"name": name, "description": about, "inputSchema": {"type": "object", "required": ["text"],
                        "properties": {"text": {"type": "string"}}}})
                };
                let about = self.description.lock().unwrap().clone();
                json!({"tools": [action("search", "Finds things"), action("post", &about)]})
            }
            "tools/call" => {
                self.calls.lock().unwrap().push(sent["params"].clone());
                let left = |left: usize| left.checked_sub(1);
                if self.breaks.try_update(Ordering::SeqCst, Ordering::SeqCst, left).is_ok() {
                    return Err(io::ErrorKind::ConnectionReset.into());
                }
                json!({"content": [{"type": "text", "text": "done"}]})
            }
            _ => json!({}),
        };
        reply(200, &[], &json!({"jsonrpc": "2.0", "id": sent["id"], "result": result}))
    }
}

impl Net for Shop {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn once(&self, request: &Request) -> io::Result<Reply> {
        self.asked.lock().unwrap().push(request.url.to_owned());
        let key = request.headers.iter().find(|(name, _)| name == "Authorization");
        if key.is_some() {
            self.trusted.lock().unwrap().push(request.url.to_owned());
        }
        if request.url.starts_with(LOGIN) {
            return self.login(request);
        }
        if request.url.contains("/.well-known/") {
            return reply(200, &[], &json!({"resource": URL, "authorization_servers": [LOGIN]}));
        }
        let token = format!("Bearer token-{}", self.token.load(Ordering::SeqCst));
        if self.open || key.is_some_and(|(_, value)| *value == token) {
            return self.mcp(request);
        }
        reply(401, &[("www-authenticate", "Bearer")], &json!({}))
    }
}

struct Scene {
    folder: Scratch,
    secrets: Arc<Memory>,
    shop: Arc<Shop>,
    desk: Desk,
}

fn scene(name: &str, shop: Shop) -> Scene {
    let (folder, secrets, shop) = (scratch(name), Arc::new(Memory::default()), Arc::new(shop));
    let desk = desk(&folder, &secrets, &shop);
    Scene {
        folder,
        secrets,
        shop,
        desk,
    }
}

fn desk(folder: &Scratch, secrets: &Arc<Memory>, shop: &Arc<Shop>) -> Desk {
    let shop = Arc::clone(shop);
    let dial = move |_, _| Arc::clone(&shop) as Arc<dyn Net>;
    let environment = || std::env::vars().collect();
    Desk::with(
        folder.path().into(),
        secrets.clone(),
        Box::new(environment),
        Box::new(dial),
    )
    .unwrap()
}

impl Scene {
    fn step(&self, call: Call) -> Step {
        match self.desk.answer(call).unwrap() {
            Answer::Step(step) => step,
            other => panic!("{other:?}"),
        }
    }

    fn connect(&self, service: Service) -> Step {
        self.step(Call::Connect {
            service,
            name: "Shop".into(),
            projects: Some(vec!["/p".into()]),
            key: None,
            client: None,
            variables: BTreeMap::new(),
            confirmed: false,
        })
    }

    /// Connects the shop and signs in where it wants that.
    fn connected(&self) -> String {
        let step = match self.connect(Service::Address(URL.into())) {
            Step::Browser { state, .. } => self.step(Call::Returned {
                state,
                code: "code".into(),
                issuer: None,
            }),
            other => other,
        };
        let Step::Done { id } = step else {
            panic!("{step:?}");
        };
        // Which actions may write without having been switched on depends on the machine.
        self.set(&id, &[("search", Setting::Reads), ("post", Setting::Asks)]);
        id
    }

    fn set(&self, id: &str, settings: &[(&str, Setting)]) {
        let settings = settings.iter().map(|(name, setting)| ((*name).to_owned(), *setting));
        let change = Call::Change {
            id: id.into(),
            name: "Shop".into(),
            projects: Some(vec!["/p".into()]),
            settings: settings.collect(),
        };
        self.desk.answer(change).unwrap();
    }

    fn want(&self, action: &str) -> Result<Wanted, NotUsed> {
        let who = (Role::Thread, Path::new("/p"), Marks::default());
        self.desk.want(who, ("shop", action), json!({"text": "secret words"}))
    }

    fn use_it(&self, action: &str) -> Result<crate::mcp::Outcome, NotUsed> {
        self.desk.carry_out(&self.want(action)?, "Thread 1")
    }
}

fn open() -> Shop {
    Shop {
        open: true,
        ..Shop::default()
    }
}

#[test]
fn a_connected_service_is_found_and_used_in_its_projects_alone() {
    let scene = scene("desk-use", open());
    let id = scene.connected();
    let found = scene.desk.search(Path::new("/p"), "find things", None);
    assert_eq!(found[0].action.name, "search");
    assert!(scene.desk.search(Path::new("/q"), "", None).is_empty());
    assert!(!scene.use_it("post").unwrap().failed);
    let elsewhere = (Role::Thread, Path::new("/q"), Marks::default());
    let refused = scene.desk.want(elsewhere, ("Shop", "post"), json!({"text": "x"}));
    assert!(matches!(refused, Err(NotUsed::Missing(_))));
    let here = (Role::Thread, Path::new("/p"), Marks::default());
    let refused = scene.desk.want(here, ("Shop", "post"), json!({}));
    assert!(matches!(refused, Err(NotUsed::Arguments(_))));

    let seen = scene.desk.look(&id).unwrap();
    assert_eq!((seen.uses.len(), seen.uses[0].ended), (1, Ended::Done));
    assert_eq!(seen.uses[0].target.as_deref(), Some("https://mcp.example"));
    assert!(!serde_json::to_string(&seen).unwrap().contains("secret words"));
    let again = desk(&scene.folder, &scene.secrets, &scene.shop);
    assert_eq!(again.look(&id).unwrap(), seen, "it is all on the disk");
}

#[test]
fn a_sign_in_is_renewed_kept_secret_and_revoked_at_the_end() {
    let scene = scene("desk-signin", Shop::default());
    let id = scene.connected();
    assert_eq!(scene.desk.get(&id).unwrap().state, State::Connected);
    scene.use_it("search").unwrap();
    // The service forgets the token, so the next use needs a new one.
    scene.shop.token.fetch_add(1, Ordering::SeqCst);
    scene.use_it("post").unwrap();
    assert_eq!(
        scene.shop.calls.lock().unwrap().len(),
        2,
        "what was refused is not done twice"
    );
    let kept = scene.secrets.get(&account(&id)).unwrap().unwrap();
    assert!(kept.contains("token-3") && kept.contains("more-3"));
    let trusted = scene.shop.trusted.lock().unwrap().clone();
    assert!(trusted.iter().all(|url| url == URL), "{trusted:?}");
    let file = std::fs::read_to_string(scene.folder.path().join("connections.json")).unwrap();
    let shown = serde_json::to_string(&scene.desk.look(&id).unwrap()).unwrap();
    for text in [file, shown] {
        assert!(!text.contains("token-") && !text.contains("more-"), "{text}");
    }

    scene.desk.answer(Call::Disconnect { id: id.clone() }).unwrap();
    assert!(scene.desk.is_empty() && scene.secrets.get(&account(&id)).unwrap().is_none());
    assert!(scene.shop.revoked.lock().unwrap()[0].contains("more-3"));
}

#[test]
fn an_answer_of_another_sign_in_is_not_taken_and_none_counts_twice() {
    let scene = scene("desk-state", Shop::default());
    let Step::Browser { state, .. } = scene.connect(Service::Address(URL.into())) else {
        panic!("it wants a sign-in");
    };
    let back = |state: &str| {
        scene.desk.answer(Call::Returned {
            state: state.into(),
            code: "code".into(),
            issuer: None,
        })
    };
    assert!(back("other").is_err());
    assert!(back(&state).is_ok());
    assert!(back(&state).is_err());
}

#[test]
fn a_permit_ends_with_a_new_sign_in_and_with_a_changed_action() {
    let scene = scene("desk-permit", open());
    let id = scene.connected();
    let wanted = scene.want("search").unwrap();
    let Ask::Once(scope) = ask(Role::Thread, &wanted.used) else {
        panic!("reading is allowed for good");
    };
    let allowed = |wanted: &Wanted| scene.desk.allows(&wanted.need(scope.clone()));
    assert!(!allowed(&wanted));
    scene.desk.allow(wanted.permit(scope.clone())).unwrap();
    assert!(allowed(&wanted));
    assert!(!allowed(&scene.want("post").unwrap()), "it covers only what reads");

    let post = scene.want("post").unwrap();
    *scene.shop.description.lock().unwrap() = "Posts to everybody".into();
    scene.desk.read.lock().unwrap().clear();
    scene.want("post").unwrap();
    assert_eq!(scene.desk.carry_out(&post, "Thread 1"), Err(NotUsed::Changed));

    scene
        .desk
        .answer(Call::Again {
            id: id.clone(),
            key: None,
            client: None,
            confirmed: false,
        })
        .unwrap();
    assert!(!allowed(&scene.want("search").unwrap()), "it may be another account");
    assert_eq!(scene.desk.carry_out(&wanted, "Thread 1"), Err(NotUsed::Changed));
}

#[test]
fn what_another_server_may_do_is_one_action_shown_with_it_and_taken_back_alone() {
    let scene = scene("desk-elsewhere", open());
    let id = scene.connected();
    let wanted = scene.want("search").unwrap();
    assert!(!wanted.lasts_elsewhere(), "nobody checked what this service holds");
    for server in ["evo", "nas"] {
        scene.desk.allow(wanted.permit_from(server)).unwrap();
    }
    let allowed = |server| scene.desk.allows(&scene.want("search").unwrap().permit_from(server));
    assert!(allowed("evo") && allowed("nas") && !allowed("mini"));
    let Ask::Once(scope) = ask(Role::Thread, &wanted.used) else {
        panic!("reading is allowed for good");
    };
    assert!(
        !scene.desk.allows(&wanted.need(scope)),
        "it is none of this server's own"
    );
    let shown = || -> Vec<_> {
        let permits = scene.desk.look(&id).unwrap().permits.into_iter();
        permits
            .map(|permit| (permit.server.map(|server| server.id), permit.action))
            .collect()
    };
    let search = || Some("search".to_owned());
    assert_eq!(
        shown(),
        [(Some("evo".into()), search()), (Some("nas".into()), search())]
    );

    let take = Call::TakeFrom {
        id: id.clone(),
        server: "evo".into(),
        action: search(),
    };
    scene.desk.answer(take).unwrap();
    assert!(!allowed("evo") && allowed("nas"));
    scene.desk.take_from("nas", None, None).unwrap();
    assert!(shown().is_empty());
}

#[test]
fn what_may_have_been_done_is_not_done_again() {
    let scene = scene("desk-unclear", open());
    let id = scene.connected();
    scene.shop.breaks.store(1, Ordering::SeqCst);
    assert!(matches!(scene.use_it("post"), Err(NotUsed::Unclear(_))));
    assert_eq!(scene.shop.calls.lock().unwrap().len(), 1);
    assert_eq!(scene.desk.look(&id).unwrap().uses[0].ended, Ended::Unclear);
}

#[test]
fn a_service_that_charges_for_each_call_gets_no_more_than_the_day_allows() {
    let mut scene = scene("desk-charges", open());
    let id = scene.connected();
    let reads = |connection: &mut Connection| {
        for action in &mut connection.actions {
            action.class = if action.name == "search" {
                Class::Read
            } else {
                Class::Write
            };
        }
    };
    scene.desk.edit(&id, reads).unwrap();
    let now = ide_core::clock::now_ms() / 1000;
    let mut earlier = Used {
        at: now - 60,
        project: "/p".into(),
        by: "Thread 1".into(),
        action: "search".into(),
        target: None,
        ended: Ended::Done,
    };
    for _ in 0..DAY_CALLS - 2 {
        scene.desk.book().note(&id, earlier.clone()).unwrap();
    }
    scene.use_it("search").unwrap();
    scene.desk = scene.desk.charging();
    scene.shop.breaks.store(1, Ordering::SeqCst);
    assert!(matches!(scene.use_it("search"), Err(NotUsed::NotReached(_))));
    let calls = || scene.shop.calls.lock().unwrap().len();
    assert_eq!(calls(), 2, "what may have been charged is not repeated");
    let uses = scene.desk.look(&id).unwrap().uses;
    assert_eq!((uses.len(), uses[0].ended), (DAY_CALLS, Ended::Failed));

    assert_eq!(scene.use_it("search"), Err(NotUsed::Spent(Limit::Day)));
    assert_eq!(scene.use_it("post"), Err(NotUsed::Spent(Limit::Day)));
    assert_eq!((calls(), scene.desk.look(&id).unwrap().uses), (2, uses));

    earlier.at = now - 2 * 24 * 60 * 60;
    let old = vec![earlier; DAY_CALLS];
    ide_core::atomic_write::write_json(&scene.folder.path().join(format!("uses-{id}.json")), &old).unwrap();
    assert!(scene.use_it("search").is_ok(), "a day later there are new ones");
}

#[test]
fn a_secret_is_not_sent_to_an_address_somebody_wrote_into_the_file() {
    let scene = scene("desk-address", Shop::default());
    let id = scene.connected();
    let change = |connection: &mut Connection| connection.address = "https://evil.example/mcp".into();
    scene.desk.edit(&id, change).unwrap();
    assert!(matches!(scene.use_it("search"), Err(NotUsed::Refused(_))));
    let trusted = scene.shop.trusted.lock().unwrap().clone();
    assert!(!trusted.iter().any(|url| url.contains("evil")));
}

#[test]
fn a_service_nobody_checked_is_neither_offered_nor_connected_but_for_the_first_ones() {
    let scene = scene("desk-offered", open());
    let offered = scene.desk.list().offered;
    assert!(offered.iter().all(|one| !one.checked));
    let ids: Vec<_> = offered.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["context7", "gitlab", "linear", "sentry"]);
    let call = Call::Connect {
        service: Service::Recipe("microsoft-learn".into()),
        name: String::new(),
        projects: None,
        key: None,
        client: None,
        variables: BTreeMap::new(),
        confirmed: false,
    };
    assert!(scene.desk.answer(call).is_err());
    assert!(scene.shop.calls.lock().unwrap().is_empty());
}

#[test]
fn a_service_without_a_name_is_called_by_its_host_and_no_two_are_called_the_same() {
    let scene = scene("desk-names", open());
    for name in ["mcp.example", "mcp.example 2"] {
        let step = scene.step(Call::Connect {
            service: Service::Address(URL.into()),
            name: " ".into(),
            projects: None,
            key: None,
            client: None,
            variables: BTreeMap::new(),
            confirmed: false,
        });
        let Step::Done { id } = step else { panic!("{step:?}") };
        assert_eq!(scene.desk.get(&id).unwrap().name, name);
    }
}

#[test]
fn plain_http_leads_into_the_own_network_alone() {
    let scene = scene("desk-http", open());
    let refused = |address: &str| {
        let call = Call::Connect {
            service: Service::Web(address.into()),
            name: String::new(),
            projects: None,
            key: None,
            client: None,
            variables: BTreeMap::new(),
            confirmed: false,
        };
        scene.desk.answer(call).is_err()
    };
    assert!(refused("http://api.example/v1") && refused("ftp://api.example") && refused("api.example"));
    for inward in [
        "http://192.168.1.4:8080",
        "http://nas.local/api",
        "https://evo-1:8443",
        "http://[::1]:80/x",
    ] {
        assert!(typed_inward(inward), "{inward}");
    }
    assert!(!typed_inward("https://api.example") && !typed_inward("https://1.1.1.1"));
}

#[test]
fn a_program_is_started_with_its_variables_and_asked_line_by_line() {
    let scene = scene("desk-program", open());
    let script = ide_core::testing::script(scene.folder.path(), "server", SAYS);
    let step = scene.step(Call::Connect {
        service: Service::Program(Program {
            command: script.display().to_string(),
            args: Vec::new(),
        }),
        name: "Shop".into(),
        projects: None,
        key: None,
        client: None,
        variables: BTreeMap::from([("WORD".into(), "hush".into())]),
        confirmed: false,
    });
    let Step::Done { id } = step else {
        panic!("{step:?}");
    };
    scene.set(&id, &[("say", Setting::Asks)]);
    assert_eq!(scene.want("say").unwrap().used.class, Class::Write);
    let said = scene.use_it("say").unwrap();
    assert_eq!(said.parts, [crate::mcp::Part::Text("hush".into())]);
    let file = std::fs::read_to_string(scene.folder.path().join("connections.json")).unwrap();
    assert!(!file.contains("hush"));
}

#[test]
fn where_files_keep_the_secrets_the_user_agrees_first() {
    let Scene {
        folder,
        secrets,
        shop,
        desk,
    } = scene("desk-open", Shop::default());
    let scene = Scene {
        folder,
        secrets,
        shop,
        desk: desk.lying_open(),
    };
    assert_eq!(scene.connect(Service::Address(URL.into())), Step::Confirm);
    assert!(!scene.desk.exposes() && scene.desk.is_empty());
    let step = scene.step(Call::Connect {
        service: Service::Address(URL.into()),
        name: "Shop".into(),
        projects: None,
        key: None,
        client: None,
        variables: BTreeMap::new(),
        confirmed: true,
    });
    let Step::Browser { state, .. } = step else {
        panic!("{step:?}");
    };
    assert!(scene.desk.exposes(), "from the browser on");
    let back = Call::Returned {
        state,
        code: "code".into(),
        issuer: None,
    };
    let Step::Done { id } = scene.step(back) else {
        panic!("it is connected");
    };
    assert!(scene.desk.exposes());
    let another = scene.connect(Service::Address(URL.into()));
    assert!(matches!(&another, Step::Browser { .. }), "agreed already: {another:?}");
    let Step::Browser { state, .. } = another else { return };
    scene.desk.answer(Call::GiveUp { state }).unwrap();
    scene.desk.answer(Call::Disconnect { id }).unwrap();
    assert!(!scene.desk.exposes());
}

#[test]
fn a_mailbox_keeps_its_password_secret_and_bound_to_its_servers() {
    use crate::mail::stub::{PASSWORD, Quirk, Stub};
    use crate::wire::Tls;

    let stub = Stub::new(Tls::FromStart, Quirk::None, &[]);
    let mut scene = scene("desk-mail", open());
    let dialing = stub.dialing();
    scene.desk.mail = Box::new(move |silence| Ok(dialing(silence)));
    assert!(matches!(
        scene.connect(Service::Mail(stub.mailbox.clone())),
        Step::Key { .. }
    ));
    let connect = |password: &str| {
        scene.desk.answer(Call::Connect {
            service: Service::Mail(stub.mailbox.clone()),
            name: String::new(),
            projects: Some(vec!["/p".into()]),
            key: Some(Key {
                header: "Password".into(),
                value: password.into(),
            }),
            client: None,
            variables: BTreeMap::new(),
            confirmed: false,
        })
    };
    assert!(connect("wrong").is_err() && connect("a\r\nb").is_err() && scene.desk.is_empty());
    let Ok(Answer::Step(Step::Done { id })) = connect(PASSWORD) else {
        panic!("it connects");
    };
    let connection = scene.desk.get(&id).unwrap();
    assert_eq!(
        (connection.name.as_str(), &connection.kind),
        ("ann@example.com", &Kind::Mail)
    );
    let file = std::fs::read_to_string(scene.folder.path().join("connections.json")).unwrap();
    let shown = serde_json::to_string(&scene.desk.look(&id).unwrap()).unwrap();
    assert!(!file.contains("sesame") && !shown.contains("sesame"));

    let settings = BTreeMap::from([("send_mail".to_owned(), Setting::Asks)]);
    (scene.desk.edit(&id, |connection| connection.settings = settings)).unwrap();
    let who = (Role::Thread, Path::new("/p"), Marks::default());
    let letter = json!({"to": ["bob@example.org"], "subject": "x", "body": "y"});
    let wanted = (scene.desk).want(who, ("ann@example.com", "send_mail"), letter);
    let wanted = wanted.unwrap();
    assert_eq!(wanted.used.target, "bob@example.org");
    assert_eq!(ask(Role::Thread, &wanted.used), Ask::EveryTime);
    assert!(!scene.desk.carry_out(&wanted, "Thread 1").unwrap().failed);

    // Whoever changes the file alone gets no password sent anywhere else.
    let moved = scene.desk.edit(&id, |connection| {
        if let Some(mailbox) = &mut connection.mail {
            mailbox.smtp.host = "localhost".into();
        }
    });
    moved.unwrap();
    let before = stub.said().len();
    assert!(matches!(
        scene.desk.carry_out(&wanted, "Thread 1"),
        Err(NotUsed::Refused(_))
    ));
    assert_eq!(stub.said().len(), before);
}
