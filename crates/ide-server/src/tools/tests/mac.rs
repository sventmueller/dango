//! Other apps of the user's Mac, as the agents of the server reach them.

use ide_mac_control::settings::{Call as Asked, MacControl, What};
use ide_mac_control::stand_in::{Mac, NOTES, SHELL};
use ide_wire::capability::MAC_CONTROL;

use super::connectors::allow;
use super::*;

const NOTES_LOOK: &str = "Darf „Checkout“ die App „Notizblock“ ansehen?";

fn answer(card: &PermissionRequest, reply: PermissionReply) -> Command {
    Command::AnswerPermission {
        request: card.request_id.clone(),
        answer: reply,
    }
}

impl Served {
    /// The artificial Mac, whose use the user switched on.
    fn mac(&self) -> Arc<Mac> {
        crate::keep_central(&self.hub, &self.dir.path().join("server-state.json"));
        let mac = Arc::new(Mac::open());
        let secrets = Arc::new(ide_secrets::Memory::default());
        self.hub.mac_control().keep(mac.clone(), secrets);
        self.hub.mac_control().switch(true).expect("switched on");
        mac
    }

    /// What `tool` tells the agent of the tab; the user agrees to what it asks, each time once.
    fn agreed(&self, tool: &str, arguments: Value) -> (Result<String, String>, PermissionRequest) {
        self.asked(tool, arguments, ONCE)
    }

    fn look(&self) -> Result<String, String> {
        self.unasked(self.inside(&self.thread), "mac_look", json!({"app": "Notizblock"}))
    }
}

fn press() -> Value {
    json!({"app": NOTES, "element": "e1"})
}

#[test]
fn each_app_is_asked_for_and_then_every_step_in_it() {
    let served = Served::new("tools-mac");
    let mac = served.mac();
    let (told, card) = served.agreed("mac_look", json!({"app": "Notizblock"}));
    let told = told.expect("looked");
    assert_eq!(card.title.as_deref(), Some(NOTES_LOOK));
    assert!(told.contains("Sichern") && told.contains("Einkauf"), "{told}");
    assert!(served.look().is_ok(), "the thread was let look at it");
    for pressed in 1..3 {
        let (told, card) = served.agreed("mac_click", press());
        told.expect("pressed");
        assert_eq!(card.title.as_deref(), Some("Darf „Checkout“ in „Notizblock“ klicken?"));
        let shown = format!("{card:?}");
        assert!(
            shown.contains("Taste „Sichern“") && shown.contains("Einkauf"),
            "{shown}"
        );
        assert_eq!(mac.pressed(), pressed);
    }
    let (told, card) = served.asked("mac_type", json!({"app": NOTES, "text": "Milch"}), refuse());
    assert!(told.is_err() && mac.text().is_empty());
    assert_eq!(card.input["command"], "Milch", "the user reads all of it before");
}

#[test]
fn what_is_allowed_for_the_thread_ends_when_the_user_stops_the_agent() {
    let served = Served::new("tools-mac-stop");
    let mac = served.mac();
    served.agreed("mac_look", json!({"app": NOTES})).0.expect("looked");
    let (told, _) = served.asked("mac_click", press(), ALWAYS);
    told.expect("pressed");
    let click = || served.unasked(served.inside(&served.thread), "mac_click", press());
    click().expect("pressed without a question");
    assert_eq!(mac.pressed(), 2);
    mac.stop();
    assert!(click().expect_err("stopped").contains("The user stopped you"));
    let (told, card) = served.asked("mac_look", json!({"app": NOTES}), refuse());
    assert!(told.is_err());
    assert_eq!(card.title.as_deref(), Some(NOTES_LOOK), "nothing is allowed any more");
    let steps = served.hub.mac_control().steps();
    let done: Vec<What> = steps.iter().map(|step| step.what).collect();
    assert_eq!(done, [What::Looked, What::Clicked, What::Clicked, What::Stopped]);
}

#[test]
fn an_app_that_runs_commands_is_asked_for_at_every_step() {
    let served = Served::new("tools-mac-shell");
    let mac = served.mac();
    served.agreed("mac_look", json!({"app": SHELL})).0.expect("looked");
    let keys = json!({"app": SHELL, "keys": "cmd+v"});
    let (_, card) = served.agreed("mac_press_key", keys.clone());
    let options = format!("{:?}", card.options);
    assert!(!options.contains("in diesem Thread"), "{options}");
    let (told, _) = served.asked("mac_press_key", keys, refuse());
    assert!(told.is_err());
    assert_eq!(mac.done().len(), 1);
}

#[test]
fn passwords_barred_apps_and_agents_nobody_follows_are_left_out() {
    let served = Served::new("tools-mac-never");
    let mac = served.mac();
    let own = || served.inside(&served.thread);
    let barred = served.unasked(own(), "mac_look", json!({"app": "Systemeinstellungen"}));
    assert!(barred.expect_err("barred").contains("left alone"));
    served.agreed("mac_look", json!({"app": NOTES})).0.expect("looked");
    let secret = json!({"app": NOTES, "element": "e3", "text": "x"});
    let told = served.unasked(own(), "mac_set_value", secret);
    assert!(told.expect_err("a password").contains("only the user fills in"));
    let apps = served.unasked(own(), "mac_apps", json!({})).expect("listed");
    assert!(apps.contains(NOTES) && !apps.contains("systempreferences"), "{apps}");

    served.hub.mac_control().switch(false).expect("off");
    let told = served.unasked(own(), "mac_click", press());
    assert!(told.expect_err("off").contains("switched"));
    assert!(mac.done().is_empty());
}

#[test]
fn only_the_users_own_app_answers_and_changes_it_and_reads_what_was_allowed_for_good() {
    let served = Served::new("tools-mac-foreign");
    let mac = served.mac();
    let (app, _) = served.app(|_| Content::of(&Verdict::No).expect("serializes"));
    let (other, cards) = served.cards();
    let ask = |client: &Client, call: &Asked| client.addon(MAC_CONTROL, call, WAIT);
    let forget = Asked::ForgetApp {
        project: served.folder.clone(),
        app: NOTES.into(),
    };
    for call in [&Asked::MacControl {}, &Asked::UseMac { on: true }, &forget] {
        assert!(ask(&other, call).is_err(), "{call:?}");
    }
    let (heard, _) = served.calls(served.inside(&served.thread), "mac_look", json!({"app": NOTES}));
    let card = cards.recv_timeout(WAIT).expect("asked");
    let answered = other.command_once(served.session, "foreign", &allow(&card), WAIT);
    assert!(
        format!("{answered:?}").contains("only the user's own app"),
        "{answered:?}"
    );
    app.command_once(served.session, "own", &answer(&card, ALWAYS), WAIT);
    words(heard.recv_timeout(WAIT).expect("an answer")).expect("allowed");

    let shown = |call: &Asked| {
        let content = ask(&app, call).expect("answers").expect("the page");
        content.read::<MacControl>().expect("the page")
    };
    let page = shown(&Asked::MacControl {});
    assert!(page.on && page.rights.is_some_and(|rights| rights.accessibility));
    let allowed: Vec<_> = page.allowed.iter().map(|allowed| allowed.app.as_str()).collect();
    assert_eq!((allowed, page.steps.len()), (vec![NOTES], 1));
    assert_eq!(shown(&forget).allowed, []);
    assert!(!served.hub.mac_control().may_look(&served.thread, NOTES, false));
    assert!(!shown(&Asked::UseMac { on: false }).on);
    assert!(mac.done().is_empty());
}

#[test]
fn the_question_says_how_a_step_is_done() {
    let served = Served::new("tools-mac-words");
    let mac = served.mac();
    served.agreed("mac_look", json!({"app": NOTES})).0.expect("looked");
    let steps = [
        (
            "mac_click",
            json!({"app": NOTES, "element": "e1", "double": true}),
            "Doppelklick",
        ),
        (
            "mac_click",
            json!({"app": NOTES, "element": "e1", "button": "right"}),
            "Rechtsklick",
        ),
        (
            "mac_set_value",
            json!({"app": NOTES, "element": "e2", "text": "x"}),
            "Inhalt wird ersetzt",
        ),
        (
            "mac_scroll",
            json!({"app": NOTES, "element": "e2", "direction": "up", "steps": 3}),
            "Nach oben, Schritte: 3",
        ),
        (
            "mac_drag",
            json!({"app": NOTES, "from_x": 1, "from_y": 2, "to_x": 3, "to_y": 4}),
            "Ziehen von (1, 2) nach Ordner „Archiv“ (3, 4)",
        ),
        ("mac_type", json!({"app": NOTES, "text": "ls\n"}), "ls⏎"),
    ];
    for (tool, arguments, said) in steps {
        let (told, card) = served.asked(tool, arguments, refuse());
        assert!(told.is_err());
        let shown = format!("{:?} {}", card.description, card.input["command"]);
        assert!(shown.contains(said), "{tool}: {shown}");
    }
    assert!(mac.done().is_empty());
}

#[test]
fn an_agent_outside_is_asked_for_each_time_and_uses_nothing_allowed_for_good() {
    let served = Served::new("tools-mac-outside");
    let _mac = served.mac();
    let (_app, errands) = served.app(|_| Content::of(&Verdict::Always).expect("serializes"));
    let looked = |hello| {
        let (heard, _) = served.calls(hello, "mac_look", json!({"app": NOTES}));
        words(heard.recv_timeout(WAIT).expect("an answer"))
    };
    looked(served.outside()).expect("allowed this once");
    let Ok(Errand::Ask(asked)) = errands.recv_timeout(WAIT) else {
        panic!("the app hears the question");
    };
    assert!(!asked.always, "nothing is offered for good");
    let book = served.hub.mac_control();
    assert!(!book.is_allowed(&served.folder, NOTES));
}
