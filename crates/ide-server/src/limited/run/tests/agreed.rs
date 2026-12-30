//! Who reaches an automation with connected services, and what the user's agreement holds for.

use ide_automations::wire::{AutomationList, ListedAutomation};
use ide_secrets::{Memory, SecretStore};

use super::*;

const STRANGER: By = By::Client {
    knows: true,
    proven: false,
};
const AGREED: &str = "automation-agreements";

impl Served {
    fn listed(&self, by: By) -> Vec<ListedAutomation> {
        let listed = automations::answer(&self.hub, Call::List {}, by).expect("listed");
        listed.read::<AutomationList>().expect("a list").automations
    }

    fn agree(&self, mark: &str) -> Result<ide_wire::Content, ide_wire::Refusal> {
        let call = Call::Agree {
            id: "a-1".into(),
            mark: mark.into(),
        };
        automations::answer(&self.hub, call, APP)
    }

    /// Has the model be asked at `address` from now on.
    pub(super) fn ask_at(&self, address: &str) {
        let model = ServerModel {
            id: "local".into(),
            name: "Local".into(),
            kind: "openai-compatible".into(),
            address: address.into(),
            model: "m".into(),
        };
        crate::connectors::answer(&self.hub, Asked::SetModel { model, key: None }).expect("kept");
    }

    /// Whether the automation waits on a server that starts anew where `agreed` stands among the secrets.
    fn waits_again(&self, agreed: Option<&str>) -> bool {
        let secrets = Arc::new(Memory::default());
        if let Some(agreed) = agreed {
            secrets.set(AGREED, agreed).unwrap();
        }
        let hub = Hub::new("9.9.9", |_| {});
        automations::start(&hub, self.dir.path().join("server-automations.json"));
        crate::connectors::stand_in_with(&hub, &self.dir.path().join("connectors"), &secrets);
        automations::answer(&hub, Call::List {}, By::Agent).expect("listed");
        hub.automations().state().book.listed(0).automations[0].waits
    }
}

#[test]
fn only_the_users_own_app_reaches_it_and_agents_by_their_card() {
    let served = Served::new("limited-stranger", vec![says(DIGEST), says("RESULT: nothing")]);
    served.set(served.automation(), APP);
    let id = || "a-1".to_owned();
    let calls = [
        Call::Set {
            automation: served.automation(),
        },
        Call::Agree {
            id: id(),
            mark: String::new(),
        },
        Call::Run {
            id: id(),
            once: "r-0".into(),
            dry: false,
        },
        Call::Switch { id: id(), on: false },
        Call::Output {
            id: id(),
            started: None,
        },
        Call::Runs { id: id() },
        Call::Seen { id: id(), started: 1 },
        Call::Pause { on: true },
        Call::Remove { id: id() },
    ];
    for call in calls {
        let shown = format!("{call:?}");
        assert!(automations::answer(&served.hub, call, STRANGER).is_err(), "{shown}");
    }
    assert!(served.listed(STRANGER).is_empty());
    assert_eq!(served.listed(APP).len(), 1);
    assert!(served.hub.automations().state().book.last("a-1").is_none() && !served.waits());

    let agree = Call::Agree {
        id: id(),
        mark: String::new(),
    };
    assert!(automations::answer(&served.hub, agree, By::Agent).is_err());
    served.start(By::Agent).expect("the user agreed to the card");
    assert_eq!(served.ended().outcome, Outcome::Done);
}

#[test]
fn an_agreement_outlives_the_server_among_its_secrets_alone() {
    let served = Served::new("limited-kept", Vec::new());
    served.set(served.automation(), APP);
    let secrets = served.hub.connectors().secrets.get().unwrap();
    let agreed = secrets.get(AGREED).unwrap().expect("kept");
    assert!(!served.waits_again(Some(&agreed)));
    assert!(served.waits_again(None) && served.waits_again(Some("{")));

    let file = served.dir.path().join("server-automations.json");
    let mut plain: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(!plain.to_string().contains("agreed"), "{plain}");
    let marks: Value = serde_json::from_str(&agreed).unwrap();
    plain["automations"][0]["agreed"] = marks["a-1"].clone();
    plain["agreed"] = marks;
    std::fs::write(&file, plain.to_string()).unwrap();
    assert!(
        served.waits_again(None),
        "what stands in the plain file is no agreement"
    );

    let remove = Call::Remove { id: "a-1".into() };
    automations::answer(&served.hub, remove, APP).expect("removed");
    assert_eq!(secrets.get(AGREED).unwrap().as_deref(), Some("{}"));
}

#[test]
fn the_user_agrees_to_what_the_sheet_showed_and_to_nothing_else() {
    let served = Served::new("limited-shown", Vec::new());
    served.set(served.automation(), By::Agent);
    assert!(served.listed(By::Agent)[0].mark.is_none());
    let mark = |served: &Served| served.listed(APP)[0].mark.clone().expect("it can be agreed to");
    let shown = mark(&served);
    assert!(served.agree("").is_err() && served.waits());
    served.ask_at("http://127.0.0.1:9/v1");
    assert!(served.agree(&shown).is_err(), "another would get the data");
    assert!(served.waits());
    let shown = mark(&served);
    let mut changed = served.automation();
    changed.name = "Other".into();
    served.set(changed, By::Agent);
    assert!(served.agree(&shown).is_err() && served.waits());
    served.agree(&mark(&served)).expect("as it was shown");
    assert!(!served.waits() && served.listed(APP)[0].mark.is_none());
}

#[test]
fn an_agents_text_goes_into_no_field_that_names_a_target() {
    let served = Served::new("limited-target", Vec::new());
    let web = Stub::start(|_| Answer::json(200, &json!({}))).unwrap();
    let connect = Asked::Connect {
        service: Service::Web(web.url()),
        name: "Web".into(),
        projects: None,
        key: None,
        client: None,
        variables: BTreeMap::new(),
        confirmed: false,
    };
    crate::connectors::answer(&served.hub, connect).expect("connected");
    let connections = served.hub.connectors().desk().unwrap().list().connections;
    let connection = connections.iter().find(|one| one.name == "Web").unwrap().id.clone();
    let set = |text: &str, arguments: Value| {
        let mut automation = served.automation();
        let Kind::Connected(work) = &mut automation.work else {
            panic!("it uses services")
        };
        work.steps[0] = Step {
            connection: connection.clone(),
            action: "write".into(),
            arguments: arguments.as_object().unwrap().clone(),
            text: text.into(),
            always: false,
        };
        automations::answer(&served.hub, Call::Set { automation }, APP).map(drop)
    };
    let refused = set("path", json!({"method": "POST"})).expect_err("the agent would choose the target");
    assert!(refused.to_string().contains("„path“"), "{refused:?}");
    assert!(served.waits());
    set("body", json!({"method": "POST", "path": "/items"})).expect("content");
    assert!(!served.waits());
}

#[test]
fn every_hull_hides_the_servers_secrets_and_the_entries_of_runs() {
    let served = Served::new("limited-hidden", Vec::new());
    let hides = hidden(&served.hub);
    let logins = ide_core::paths::SIGN_INS;
    for own in ["connectors", "automations", "server-automations.json", logins] {
        assert!(hides.contains(&served.dir.path().join(own)), "{own} in {hides:?}");
    }
}
