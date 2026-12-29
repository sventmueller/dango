use ide_agent::{Endpoint, ProviderKind};
use ide_connectors::wire::{Call, Program, Service};
use ide_core::testing::Scratch;
use ide_factory::OrderId;
use ide_factory::services::ServiceUse;

use super::*;
use crate::models::ServerModel;

const SERVICE: &str = r#"#!/bin/sh
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) result='{"protocolVersion":"2024-11-05"}' ;;
    *tools/list*) result='{"tools":[{"name":"list","inputSchema":{"type":"object"}},{"name":"post","inputSchema":{"type":"object"}}]}' ;;
    *) continue ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done"#;

struct Fixture {
    dir: Scratch,
    hub: Arc<Hub>,
    services: OrderServices,
}

fn model(address: &str) -> ServerModel {
    ServerModel {
        endpoint: Endpoint::new("m1", ProviderKind::Ollama, "Local", address),
        model: "small".into(),
    }
}

fn fixture(name: &str) -> Fixture {
    let dir = Scratch::new(name);
    let hub = Hub::new("0", |_| {});
    crate::connectors::stand_in(&hub, &dir.path().join("connectors"));
    let desk = hub.connectors().desk().unwrap();
    let script = ide_core::testing::script(dir.path(), "service", SERVICE);
    let connect = Call::Connect {
        service: Service::Program(Program {
            command: script.display().to_string(),
            args: Vec::new(),
        }),
        name: "Tracker".into(),
        projects: None,
        key: None,
        client: None,
        variables: std::collections::BTreeMap::new(),
        confirmed: false,
    };
    desk.answer(connect).expect("connected");
    let connection = desk.list().connections[0].id.clone();
    set(&hub, &connection, Setting::Reads);
    let models = hub.connectors().models.get().unwrap();
    models.set(model("http://localhost:1/v1"), None).unwrap();
    let mut services = OrderServices {
        agent: "opencode".into(),
        model: "m1".into(),
        uses: vec![ServiceUse {
            connection,
            action: "list".into(),
        }],
        agreed: String::new(),
    };
    services.agreed = whole(&hub, dir.path(), &services).unwrap();
    Fixture { dir, hub, services }
}

fn set(hub: &Hub, connection: &str, setting: Setting) {
    let change = Call::Change {
        id: connection.to_owned(),
        name: "Tracker".into(),
        projects: None,
        settings: [("list".to_owned(), setting)].into(),
    };
    hub.connectors().desk().unwrap().answer(change).expect("changed");
}

impl Fixture {
    fn begun(&self, services: &OrderServices) -> Result<OrderAgent, Unfit> {
        let order = LimitedOrder {
            root: self.dir.path().to_path_buf(),
            order: OrderId("o-1".into()),
            title: "Fix it".into(),
            services: services.clone(),
            worktree: self.dir.path().join("worktree"),
            writes: Vec::new(),
            reads: vec!["/usr".into(), "/not/there".into()],
            env: Vec::new(),
            heard: Box::new(|_| {}),
        };
        OrderAgent::new(Arc::downgrade(&self.hub), order)
    }
}

#[test]
fn an_order_begins_only_with_what_the_user_agreed_to() {
    let fixture = fixture("order-agreed");
    let agreed = &fixture.services;
    assert!(fixture.begun(agreed).is_ok());
    let changes: [fn(&mut OrderServices); 4] = [
        |services| services.agreed.clear(),
        |services| services.agreed.push('0'),
        |services| services.agent = "claude".into(),
        |services| services.uses.push(services.uses[0].clone()),
    ];
    for change in changes {
        let mut other = agreed.clone();
        change(&mut other);
        assert!(fixture.begun(&other).is_err(), "{other:?}");
    }
    let models = fixture.hub.connectors().models.get().unwrap();
    models.set(model("http://localhost:2/v1"), None).unwrap();
    assert!(fixture.begun(agreed).is_err(), "the model answers elsewhere");
    models.set(model("http://localhost:1/v1"), None).unwrap();
    assert!(fixture.begun(agreed).is_ok());
    set(&fixture.hub, &agreed.uses[0].connection, Setting::Off);
    assert!(fixture.begun(agreed).is_err(), "the action is off");
}

#[test]
fn nobody_agrees_to_a_write_or_an_agent_that_does_not_fit_its_model() {
    let fixture = fixture("order-agreement");
    let mut writes = fixture.services.clone();
    writes.uses[0].action = "post".into();
    assert!(whole(&fixture.hub, fixture.dir.path(), &writes).is_err());
    let misfit = OrderServices {
        agent: "claude".into(),
        ..fixture.services.clone()
    };
    assert!(whole(&fixture.hub, fixture.dir.path(), &misfit).is_err());
}

#[test]
fn where_the_secrets_lie_is_hidden_whatever_else_is_open() {
    let fixture = fixture("order-hides");
    let agent = fixture.begun(&fixture.services).unwrap();
    let folder = fixture.dir.path().join("connectors");
    assert!(agent.hides.contains(&folder));
    assert!(
        !agent.reads.contains(&PathBuf::from("/not/there")),
        "a hull binds only what is there"
    );
    let [home, temp] = ["home", "temp"].map(|name| {
        let folder = fixture.dir.path().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    });
    let hull = ide_process::sandbox::Hull::new(&agent.reads, &home, &temp)
        .writes(&[fixture.dir.path().to_path_buf()])
        .hides(&agent.hides);
    let hidden = folder.canonicalize().unwrap();
    let profile = hull.render();
    let last = profile.rfind("(allow file-read*").unwrap();
    let denied = profile.rfind("(deny file-read*").unwrap();
    assert!(denied > last, "the last word counts");
    assert!(profile[denied..].contains(&*hidden.to_string_lossy()), "{profile}");
    let args = hull.bwrap_args().unwrap();
    let named = |arg: &std::ffi::OsString| Path::new(arg) == hidden;
    let open = args.windows(2).any(|two| two[0] == "--bind" && named(&two[1]));
    assert!(args.iter().any(named) && !open, "covered under Linux: {args:?}");
}

#[test]
fn the_agents_commands_get_no_secret_and_no_socket_of_the_user() {
    let login = [
        "PATH",
        "LANG",
        "SSH_AUTH_SOCK",
        "HOME",
        "ANTHROPIC_API_KEY",
        "GITHUB_TOKEN",
    ];
    let login = login.map(|name| (name.to_owned(), "x".to_owned()));
    let kept = environment(&login, Path::new("/nobody"));
    let names: Vec<&str> = kept.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["PATH", "LANG"]);
}

#[test]
fn a_prompt_keeps_the_order_itself_and_what_came_last() {
    let ask = |said: Vec<(bool, String)>| TurnAsk {
        prompt: "go on".into(),
        said,
    };
    let first = worded(&ask(Vec::new()), false);
    assert!(first.starts_with(RULES) && first.ends_with("go on") && !first.contains("# Earlier"));
    let long = "x".repeat(60_000);
    let said = vec![
        (false, "the order".into()),
        (true, long),
        (false, "the finding".into()),
        (true, "y".repeat(50_000)),
    ];
    let later = worded(&ask(said), true);
    assert!(later.len() < 100_000, "{}", later.len());
    assert!(later.contains("the order") && later.contains("the finding") && later.contains("left out"));
    assert!(!later.contains("xxxx") && later.ends_with("go on"));
}

#[test]
fn only_an_agent_the_server_keeps_itself_is_offered_and_agreed_to() {
    let fixture = fixture("order-unproven");
    let bin = fixture.dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let version = Agent::OpenCode.versions()[0];
    ide_core::testing::script(&bin, "opencode", &format!("#!/bin/sh\necho {version}\n"));
    let environment = vec![("PATH".into(), bin.display().to_string())];
    fixture.hub.agents().assume_login_environment(environment);
    let agreed = || agreement(&fixture.hub, fixture.dir.path(), &fixture.services);
    let offered = || {
        let agents = offers::agents(&fixture.hub);
        agents.into_iter().find(|agent| agent.id == "opencode").unwrap()
    };
    assert!(agreed().is_err(), "the user's own does not count, whatever it says");
    assert!(offered().refused.is_some());
    fixture.hub.connectors().agents.assume(&bin);
    assert_eq!(agreed().unwrap(), fixture.services.agreed);
    let offered = offered();
    assert_eq!((offered.refused, offered.models), (None, vec!["m1".to_owned()]));
}
