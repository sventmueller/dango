//! Orders with connected services that an agent asks for: the user reads all of it first, and it is made as exactly that.

use ide_agent::{Endpoint as ModelEndpoint, ProviderKind};
use ide_connectors::rights::Setting;
use ide_connectors::wire::Call as Asked;
use ide_factory::OrderId;
use ide_factory::options::{Flow, NewOrder};
use ide_leitstand::wire::{Call as FactoryCall, Ordered};
use ide_server_factory::{Answer, Factory};
use ide_wire::capability::CONNECTORS;

use super::*;
use crate::models::ServerModel;

#[derive(Default)]
struct Makes(Mutex<Vec<NewOrder>>);

impl Factory for Makes {
    fn call(&self, call: FactoryCall, answer: Answer) {
        if let FactoryCall::New { order, .. } = call {
            self.0.lock().unwrap().push(*order);
        }
        answer(Content::of(&Ordered(Ok(OrderId("o-1".into())))).ok());
    }

    fn client_left(&self, _client: u64) {}
}

struct Fixture {
    served: Served,
    app: Arc<Client>,
    cards: Receiver<PermissionRequest>,
    makes: Arc<Makes>,
    _follower: Client,
}

fn fixture(name: &str) -> Fixture {
    let served = Served::new(name);
    let makes = Arc::new(Makes::default());
    served.hub.set_factory(makes.clone());
    let models = served.hub.connectors().models.get().expect("is there");
    let model = ServerModel {
        endpoint: ModelEndpoint::new("m1", ProviderKind::Ollama, "Local", "http://localhost:1/v1"),
        model: "small".into(),
    };
    models.set(model, None).expect("kept");
    ide_core::testing::script(served.dir.path(), "opencode", "#!/bin/sh\n");
    served.hub.connectors().agents.assume(served.dir.path());
    let (app, _) = served.app(|_| Content::of(&Verdict::No).expect("serializes"));
    let (follower, cards) = served.cards();
    Fixture {
        served,
        app,
        cards,
        makes,
        _follower: follower,
    }
}

impl Fixture {
    /// Counts the action of the connected notes as `setting` says.
    fn set(&self, id: &str, setting: Setting) {
        let change = Asked::Change {
            id: id.to_owned(),
            name: "Notes".into(),
            projects: Some(vec![self.served.folder.clone()]),
            settings: [("post".to_owned(), setting)].into(),
        };
        self.app.addon(CONNECTORS, &change, WAIT).expect("changed");
    }

    /// What the agent hears of its order once the user answered with `reply`, and what they read.
    fn asked(&self, once: &str, reply: PermissionReply) -> (Result<String, String>, String) {
        let hello = self.served.inside(&self.served.thread);
        let (heard, _) = self.served.calls(hello, "new_order", order("post", "m1"));
        let card = self.cards.recv_timeout(WAIT).expect("asked");
        assert!(self.made().is_empty(), "not before the user agreed");
        let answer = Command::AnswerPermission {
            request: card.request_id.clone(),
            answer: reply,
        };
        self.app.command_once(self.served.session, once, &answer, WAIT);
        let told = words(heard.recv_timeout(WAIT).expect("an answer"));
        while self.cards.try_recv().is_ok() {}
        (told, card.input["command"].as_str().unwrap_or_default().to_owned())
    }

    fn made(&self) -> MutexGuard<'_, Vec<NewOrder>> {
        self.makes.0.lock().expect("nobody panicked")
    }
}

fn order(action: &str, model: &str) -> Value {
    json!({
        "text": "Fix the export\nIt loses rows.",
        "services": [format!("Notes/{action}")],
        "agent": "opencode",
        "model": model,
    })
}

#[test]
fn an_order_of_an_agent_gets_services_only_once_the_user_read_and_agreed() {
    let fixture = fixture("tools-agreed");
    let id = fixture.served.connect(&fixture.app);
    fixture.set(&id, Setting::Reads);
    let (told, shown) = fixture.asked("answer-1", refuse());
    assert!(told.is_err());
    for part in ["Fix the export", "It loses rows.", "Notes: post"] {
        assert!(shown.contains(part), "{shown}");
    }
    assert!(fixture.made().is_empty());
    let (told, _) = fixture.asked("answer-2", ONCE);
    told.expect("made");
    let orders = fixture.made();
    let services = orders[0].services.as_deref().expect("reads");
    assert_eq!(orders[0].flow, Flow::Single);
    assert!(!services.agreed.is_empty());
    assert_eq!((services.agent.as_str(), services.model.as_str()), ("opencode", "m1"));
}

#[test]
fn what_no_order_may_have_is_refused_before_the_user_is_asked() {
    let fixture = fixture("tools-refused");
    let id = fixture.served.connect(&fixture.app);
    let own = || fixture.served.inside(&fixture.served.thread);
    let ask = |arguments| fixture.served.unasked(own(), "new_order", arguments);
    let writes = ask(order("post", "m1")).unwrap_err();
    assert!(writes.contains("Notes/post"), "{writes}");
    assert!(ask(order("nothing", "m1")).is_err());
    fixture.set(&id, Setting::Reads);
    let named = ask(order("post", "m9")).unwrap_err();
    assert!(named.contains("opencode: m1"), "the ways out are named: {named}");
    assert!(fixture.made().is_empty());
}
