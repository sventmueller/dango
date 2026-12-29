//! Work from another server: one question of this server's own, one start whatever breaks off, and nothing but its state
//! to the other one.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use ide_agent::{Endpoint, ProviderKind};
use ide_agent_host::notify::{Notice, Notifier};
use ide_core::LockIgnoringPoison;
use ide_factory::OrderId;
use ide_factory::options::{Flow, NewOrder};
use ide_leitstand::Command as Order;
use ide_leitstand::wire::{Call as FactoryCall, Made, MadeOrder, OrderStanding, OrderState};
use ide_peering::taken::MOST_ORDERS;
use ide_peering::wire::{Stage, Standing, TOO_MUCH};
use ide_server_agents::testing::thread;
use ide_server_factory::{Answer, Factory};
use ide_session::{Command, PermissionReply};
use ide_thread::{EntryKind, Lane, PermissionRequest};
use serde_json::json;
use splat_i18n::tf;

use super::*;
use crate::linked_book::{Key, once};
use crate::models::ServerModel;
use crate::sessions;

/// Tells when a thread waits for the user, which the server says nothing of while an app is there.
struct Told(Sender<()>);

impl Notifier for Told {
    fn post(&self, notice: &Notice) {
        if notice.body.ends_with(&tf("{} wartet auf deine Antwort.", &[""])) {
            self.0.send(()).unwrap_or_default();
        }
    }
}

/// A factory that makes one order for each id of another server, as the real one does.
#[derive(Default)]
struct Makes {
    orders: Mutex<Vec<NewOrder>>,
    /// Its next answer to an order is lost, although it made it.
    forgets: AtomicBool,
    halted: Mutex<Vec<OrderId>>,
}

impl Factory for Makes {
    fn call(&self, call: FactoryCall, answer: Answer) {
        answer(match call {
            FactoryCall::OrderFrom { order, .. } => {
                let mut orders = self.orders.lock_ignoring_poison();
                let place = orders.iter().position(|made| made.elsewhere == order.elsewhere);
                let place = place.unwrap_or_else(|| {
                    orders.push((*order).clone());
                    orders.len() - 1
                });
                let made = MadeOrder {
                    id: OrderId(format!("o-{place}")),
                    title: order.title,
                };
                let is_lost = self.forgets.swap(false, Ordering::SeqCst);
                (!is_lost).then(|| Content::of(&Made::Orders { orders: vec![made] }).expect("json"))
            }
            FactoryCall::OrderStates { orders, .. } => {
                let state = |id: OrderId| OrderState {
                    id,
                    title: "Tidy".into(),
                    standing: OrderStanding::Acceptance,
                    reason: "the words of its result".into(),
                };
                let states: Vec<_> = orders.into_iter().map(state).collect();
                Some(Content::of(&Some(states)).expect("json"))
            }
            FactoryCall::Command {
                command: Order::ByHand(id),
                ..
            } => {
                self.halted.lock_ignoring_poison().push(id);
                None
            }
            _ => None,
        });
    }

    fn client_left(&self, _: u64) {}
}

/// The server `at` that carries out what `from` gives it, with an agent and a model for orders.
pub(crate) struct Scene {
    pub(crate) at: Server,
    pub(crate) from: Server,
    /// The other server's way in, which goes where it sleeps.
    inward: Option<App>,
    waits: Receiver<()>,
    makes: Arc<Makes>,
}

/// Whether others reach `server`, as they do not while it sleeps.
pub(crate) fn set_listening(server: &Server, listen: Listen) {
    server.hub.network().answer(NetworkCall::Set(NetworkSettings {
        listen,
        port: 0,
        local_network: false,
    }));
}

pub(crate) fn thread_errand(at: &Server, text: &str) -> Errand {
    Errand::Start {
        project: at.shop.clone(),
        agent: "claude".into(),
        text: text.into(),
    }
}

pub(crate) fn order_errand(at: &Server) -> Errand {
    Errand::Order {
        project: at.shop.clone(),
        title: "Tidy".into(),
        text: "Remove dead code".into(),
    }
}

/// The claim that an automation of the other server asks.
fn nightly() -> Claim {
    Claim {
        by: "Nightly".into(),
        automation: true,
        from: None,
    }
}

impl Scene {
    pub(crate) fn new(name: &str, allowed: &[Right]) -> Scene {
        let at = Server::new(&format!("{name}-at"));
        let from = Server::new(&format!("{name}-from"));
        let all = rights::grantable(cfg!(target_os = "macos"), true);
        assert!(at.hub.links().grantable.set(all).is_ok(), "nobody asked before");
        let dir = at.dir.path();
        crate::connectors::stand_in(&at.hub, &dir.join("connectors"));
        let model = ServerModel {
            endpoint: Endpoint::new("m1", ProviderKind::Ollama, "Local", "http://localhost:1/v1"),
            model: "small".into(),
        };
        let models = at.hub.connectors().models.get().expect("is there");
        models.set(model, None).expect("kept");
        ide_core::testing::script(dir, "opencode", "#!/bin/sh\n");
        at.hub.connectors().agents.assume(dir);
        let mut environment = login(&dir.join("config"));
        environment.retain(|(name, _)| name != "PATH");
        environment.push(("PATH".into(), format!("{}:/usr/bin:/bin", dir.display())));
        at.hub.agents().assume_login_environment(environment);
        at.hub.work().use_stand_in(crate::tools::tests::claude(dir));
        let makes = Arc::new(Makes::default());
        at.hub.set_factory(Arc::<Makes>::clone(&makes));
        let (tell, waits) = channel();
        at.hub.set_notifier(Arc::new(Told(tell)));
        introduce(&at, &from, true);
        from.hears_state(&at);
        at.allow(&from, at.grants(allowed)).expect("allowed");
        let inward = at.as_other(&from);
        Scene {
            at,
            from,
            inward: Some(inward),
            waits,
            makes,
        }
    }

    fn key(&self, id: &str) -> Key {
        (self.from.id(), id.to_owned())
    }

    pub(crate) fn give(&self, id: &str, errand: Errand, claim: Option<Claim>) -> Result<Stage, String> {
        let id = id.to_owned();
        told::<Standing>(self.app(), &Ask::Work { claim, id, errand }).map(|standing| standing.stage)
    }

    fn look(&self, id: &str) -> Stage {
        let asked = Ask::Look { id: id.into() };
        told::<Standing>(self.app(), &asked).expect("told").stage
    }

    pub(crate) fn app(&self) -> &App {
        self.inward.as_ref().expect("it is awake")
    }

    /// The question that waits, with the session of its thread.
    pub(crate) fn pending(&self) -> Option<(u64, PermissionRequest)> {
        let is_question = |tab: &crate::tabs::Tab| {
            tab.key
                .as_deref()
                .is_some_and(|key| key.starts_with(super::super::cards::KEY))
        };
        let kept = self.at.hub.tabs().kept().workspaces;
        let mut sessions = kept
            .iter()
            .flat_map(|workspace| &workspace.tabs)
            .filter(|tab| is_question(tab))
            .filter_map(|tab| tab.session);
        sessions.find_map(|session| {
            let thread = thread(self.at.hub.agents(), session);
            match thread.pending_requests().first().map(|entry| entry.kind.clone()) {
                Some(EntryKind::PermissionRequest(card)) => Some((session, card)),
                _ => None,
            }
        })
    }

    pub(crate) fn card(&self) -> (u64, PermissionRequest) {
        self.waits.recv_timeout(WAIT).expect("the user is asked");
        self.pending().expect("it waits")
    }

    /// Answers the question that waits; what it said.
    pub(crate) fn answer(&self, reply: PermissionReply) -> PermissionRequest {
        let (session, card) = self.card();
        let answer = Command::AnswerPermission {
            request: card.request_id.clone(),
            answer: reply,
        };
        assert!(sessions::command(self.at.hub.agents(), session, answer).is_some());
        card
    }

    pub(crate) fn settled(&self, id: &str) {
        let settled = self.at.hub.links().wait_settled(&self.key(id), WAIT);
        assert!(settled, "what becomes of {id} is decided");
    }

    /// The threads the other server's work runs in, each with how often its agent got a text.
    pub(crate) fn threads(&self) -> Vec<(String, usize)> {
        threads(&self.at.hub)
    }

    pub(crate) fn orders(&self) -> usize {
        self.makes.orders.lock_ignoring_poison().len()
    }
}

fn threads(hub: &Hub) -> Vec<(String, usize)> {
    let kept = hub.tabs().kept().workspaces;
    let is_work = |tab: &&crate::tabs::Tab| tab.key.as_deref().is_some_and(|key| key.starts_with("servers:"));
    (kept.iter().flat_map(|workspace| workspace.tabs.iter().filter(is_work)))
        .map(|tab| {
            let texts = tab.session.map_or(0, |session| {
                let thread = thread(hub.agents(), session);
                let entries = thread.entries(&Lane::Main).iter();
                entries
                    .filter(|entry| matches!(entry.kind, EntryKind::UserMessage(_)))
                    .count()
            });
            (tab.id.clone(), texts)
        })
        .collect()
}

pub(crate) const ONCE: PermissionReply = PermissionReply::Option(0);

pub(crate) fn deny() -> PermissionReply {
    PermissionReply::Deny {
        reason: None,
        stop: false,
    }
}

#[test]
fn the_card_says_what_this_server_knows_and_the_whole_text_and_work_goes_on_without_the_other_server() {
    let mut scene = Scene::new("work-card", &[Right::State, Right::Work]);
    let claim = Claim {
        by: "This Mac allows everything".into(),
        ..Claim::default()
    };
    let errand = thread_errand(&scene.at, "work on the export\nand its tests");
    assert_eq!(scene.give("w-1", errand, Some(claim)), Ok(Stage::Asked));
    assert!(scene.threads().is_empty(), "nothing before the user agreed");
    let (_, card) = scene.card();
    let title = card.title.clone().unwrap_or_default();
    let first = super::super::name_of(&scene.at.hub, &scene.from.id());
    assert!(title.starts_with(&first), "the card names the server first: {title}");
    assert!(title.contains("shop"), "{title}");
    assert_eq!(
        card.input["command"].as_str(),
        Some("work on the export\nand its tests")
    );
    let whole = format!("{title} {:?} {}", card.description, card.input);
    assert!(!whole.contains("allows everything"), "the caller's words: {whole}");
    assert_eq!(card.options.len(), 2, "nothing for good: {:?}", card.options);

    // The other server goes to sleep, and nothing of it is there any more.
    scene.inward = None;
    set_listening(&scene.from, Listen::Off);
    let (session, card) = scene.pending().expect("it still waits");
    let answer = Command::AnswerPermission {
        request: card.request_id,
        answer: ONCE,
    };
    assert!(sessions::command(scene.at.hub.agents(), session, answer).is_some());
    scene.settled("w-1");
    assert!(scene.pending().is_none(), "the question is gone");
    let [(tab, 1)] = &*scene.threads() else {
        panic!("one thread with one text: {:?}", scene.threads());
    };
    let (_, shown) = scene.at.hub.tabs().tab(tab).expect("its tab");
    let by = shown.opened_by.expect("who opened it");
    assert_eq!(
        by.linked_server(),
        Some(&*scene.from.id()),
        "both know it by the same server"
    );
    scene.inward = Some(scene.at.as_other(&scene.from));
    assert_eq!(
        scene.look("w-1"),
        Stage::Running,
        "it hears of it once it is awake again"
    );
}

#[test]
fn an_answer_that_was_lost_starts_nothing_twice() {
    let scene = Scene::new("work-lost", &[Right::Work]);
    let errand = || thread_errand(&scene.at, "work");
    scene.give("w-1", errand(), None).expect("taken");
    assert_eq!(scene.give("w-1", errand(), None), Ok(Stage::Asked), "asked once");
    scene.answer(ONCE);
    scene.settled("w-1");
    for _ in 0..2 {
        assert_eq!(scene.give("w-1", errand(), None), Ok(Stage::Running));
    }
    assert!(scene.pending().is_none());
    assert_eq!(scene.threads().len(), 1);
}

#[test]
fn work_that_was_looked_for_before_it_came_never_starts() {
    let scene = Scene::new("work-late", &[Right::Work]);
    assert_eq!(scene.look("w-1"), Stage::Missing);
    let late = scene.give("w-1", thread_errand(&scene.at, "work"), None);
    assert_eq!(late, Ok(Stage::Missing));
    assert!(scene.pending().is_none() && scene.threads().is_empty());
}

#[test]
fn work_begins_once_wherever_beginning_it_broke_off() {
    let scene = Scene::new("work-broken", &[Right::Work]);
    let errand = thread_errand(&scene.at, "work");
    scene.give("w-1", errand.clone(), None).expect("taken");
    scene.answer(ONCE);
    scene.settled("w-1");
    let before = scene.threads();
    assert_eq!(before.len(), 1);
    let key = scene.key("w-1");
    // As if the server had ended after the thread opened and got its text, before it could note that.
    let forgotten = || {
        let mut taken = scene.at.hub.links().taken().expect("kept");
        let forget = |entry: &mut ide_peering::taken::Entry| {
            entry.tab = None;
            entry.errand = Some(errand.clone());
        };
        taken.go_on((&key.0, &key.1), forget).expect("kept")
    };
    assert!(forgotten());
    assert_eq!(scene.look("w-1"), Stage::Running);
    scene.settled("w-1");
    assert_eq!(scene.threads(), before, "the same thread, with its one text");
}

/// The server `at` started again with what it had on the disk.
fn again(scene: &Scene) -> Arc<Hub> {
    let dir = scene.at.dir.path();
    let hub = Hub::new("9.9.9", |_| {});
    (hub.agents()).assume_login_environment(login(&dir.join("config")));
    hub.work().use_stand_in(crate::tools::tests::claude(dir));
    hub.keep_tabs(dir.join("server-state.json"));
    hub.network().place(dir.join("net"));
    let trust = Arc::new(ide_server_tabs::workspace_list::Remembered::default());
    ide_server_tabs::workspace_list::Trust::trust(&*trust, &dir.join("shop")).expect("kept in memory");
    hub.tabs().use_trust(trust);
    let all = rights::grantable(cfg!(target_os = "macos"), true);
    assert!(hub.links().grantable.set(all).is_ok(), "nobody asked before");
    stand_in(&hub, &dir.join("server-links"));
    hub
}

/// Notes in `hub` that the user agreed to `errand`, which did not begin yet.
fn agreed(scene: &Scene, hub: &Hub, id: &str, errand: Errand) -> Key {
    let key = scene.key(id);
    let entry = ide_peering::taken::Entry::new((&key.0, &key.1), devices::now(), &scene.at.shop, "", errand);
    let mut taken = hub.links().taken().expect("kept");
    taken.arrive(entry).expect("kept");
    (taken.go_on((&key.0, &key.1), |entry| entry.stage = Stage::Running)).expect("kept");
    key
}

fn note_tab(hub: &Hub, key: &Key, tab: &str) {
    let mut taken = hub.links().taken().expect("kept");
    let noted = taken.go_on((&key.0, &key.1), |entry| entry.tab = Some(tab.to_owned()));
    assert!(noted.expect("kept"));
}

/// Opens the tab for the work `key` and notes it, as right before its text is handed over; the tab.
fn tab_without_text(scene: &Scene, key: &Key) -> String {
    let hub = &scene.at.hub;
    let (_, place) = crate::linked::works::place_of(hub, &scene.at.shop).expect("is there");
    let opening = ide_wire::Opening::Agent {
        agent: "claude".into(),
        launch: None,
    };
    let actor = ide_thread::actor::Actor::linked(&key.0, "evo");
    let opened = crate::tab_calls::open_in(hub.work(), &place, opening, (None, None), (Some(once(key)), &actor));
    let tab = opened.expect("opened").entry.id;
    note_tab(hub, key, &tab);
    tab
}

fn gets(hub: &Hub, what: &str, tab: &str, texts: usize) {
    let wanted = [(tab.to_owned(), texts)];
    ide_core::testing::eventually(WAIT, what, || threads(hub) == wanted);
}

#[test]
fn a_text_the_user_agreed_to_outlives_a_restart_right_after_its_tab_opened_and_goes_once() {
    let scene = Scene::new("work-between", &[Right::Work]);
    let key = agreed(&scene, &scene.at.hub, "agreed", thread_errand(&scene.at, "look around"));
    let tab = tab_without_text(&scene, &key);
    scene.at.hub.tabs().flush();
    let hub = again(&scene);
    assert!(hub.links().wait_settled(&key, WAIT), "it goes on by itself");
    gets(&hub, "its text, in the same tab", &tab, 1);
    let look = |id: &str| crate::linked::works::look(&hub, &key.0, id).expect("told").stage;
    look("agreed");
    assert!(hub.links().wait_settled(&key, WAIT));
    assert_eq!(threads(&hub), [(tab.clone(), 1)], "and no second time");

    let more = Errand::Continue {
        of: "agreed".into(),
        text: "and go on".into(),
    };
    let on = agreed(&scene, &hub, "on", more);
    note_tab(&hub, &on, &tab);
    for _ in 0..2 {
        look("on");
        assert!(hub.links().wait_settled(&on, WAIT));
        gets(&hub, "the next text, once", &tab, 2);
    }
}

#[test]
fn a_text_that_an_earlier_run_kept_for_its_agent_is_not_handed_over_again() {
    let scene = Scene::new("work-kept", &[Right::Work]);
    let hub = &scene.at.hub;
    let key = agreed(&scene, hub, "agreed", thread_errand(&scene.at, "look around"));
    let tab = tab_without_text(&scene, &key);
    // As the server finds it on its disk as it starts, where it ended before it noted so.
    let prompt = ide_session::Prompt::new("look around");
    crate::agents::Host::prompt_waits(&**hub, &once(&key), &prompt);
    crate::linked::works::look(hub, &key.0, "agreed").expect("told");
    scene.settled("agreed");
    assert_eq!(threads(hub), [(tab, 0)], "the kept one goes by itself");
    let taken = hub.links().taken().expect("kept");
    assert!(!taken.get(&key.0, "agreed").expect("kept").is_unbegun());
}

#[test]
fn a_restart_ends_the_question_and_goes_on_with_what_the_user_agreed_to() {
    let scene = Scene::new("work-restart", &[Right::Work]);
    scene
        .give("asked", thread_errand(&scene.at, "work"), None)
        .expect("taken");
    scene.card();
    let key = agreed(&scene, &scene.at.hub, "agreed", thread_errand(&scene.at, "work"));
    let hub = again(&scene);
    assert!(hub.links().wait_settled(&key, WAIT), "it begins by itself");
    let begun = threads(&hub);
    assert_eq!(begun.iter().map(|(_, texts)| *texts).collect::<Vec<_>>(), [1]);
    let stage = |id: &str| crate::linked::works::look(&hub, &key.0, id).expect("told").stage;
    assert_eq!(stage("asked"), Stage::Lapsed);
    assert_eq!(stage("agreed"), Stage::Running);
    assert_eq!(threads(&hub), begun);
}

#[test]
fn what_the_user_refuses_never_starts_and_going_on_with_a_thread_is_asked_again() {
    let scene = Scene::new("work-refused", &[Right::Work]);
    scene.give("no", thread_errand(&scene.at, "work"), None).expect("taken");
    scene.answer(deny());
    scene.settled("no");
    assert_eq!(scene.look("no"), Stage::Refused);
    assert!(scene.threads().is_empty());

    scene
        .give("yes", thread_errand(&scene.at, "look around"), None)
        .expect("taken");
    scene.answer(ONCE);
    scene.settled("yes");
    let more = |of: &str| Errand::Continue {
        of: of.into(),
        text: "and now work".into(),
    };
    assert_eq!(scene.give("on", more("yes"), None), Ok(Stage::Asked));
    let card = scene.answer(ONCE);
    assert_eq!(card.input["command"].as_str(), Some("and now work"));
    scene.settled("on");
    let threads = scene.threads();
    assert_eq!(threads.len(), 1, "in the same thread");
    assert_eq!(threads[0].1, 2);
    assert!(
        scene.give("stray", more("no"), None).is_err(),
        "there is no such thread"
    );
}

#[test]
fn disconnecting_takes_the_question_away_and_halts_what_runs() {
    let scene = Scene::new("work-parted", &[Right::Work]);
    scene
        .give("runs", thread_errand(&scene.at, "work"), None)
        .expect("taken");
    scene.answer(ONCE);
    scene.settled("runs");
    scene
        .give("asked", thread_errand(&scene.at, "work"), None)
        .expect("taken");
    scene.card();
    let session = {
        let [(tab, _)] = &*scene.threads() else {
            panic!("one runs")
        };
        let (_, tab) = scene.at.hub.tabs().tab(tab).expect("its tab");
        tab.session.expect("it runs")
    };
    scene.at.unlink(&scene.from).expect("disconnected");
    scene.settled("asked");
    assert!(scene.pending().is_none(), "nothing waits any more");
    let stage = |id: &str| {
        let taken = scene.at.hub.links().taken().expect("kept");
        taken.get(&scene.from.id(), id).map(|entry| entry.stage)
    };
    assert_eq!(stage("runs"), Some(Stage::Stopped));
    assert_eq!(stage("asked"), Some(Stage::Lapsed));
    assert!(
        sessions::agent(scene.at.hub.agents(), session).is_some(),
        "the thread stays there for the user"
    );
}

#[test]
fn a_text_that_waits_behind_a_running_turn_does_not_go_once_the_servers_are_disconnected() {
    let scene = Scene::new("work-parted-queued", &[Right::Work]);
    let more = Errand::Continue {
        of: "runs".into(),
        text: "and more".into(),
    };
    for (id, errand) in [("runs", thread_errand(&scene.at, "work")), ("on", more)] {
        scene.give(id, errand, None).expect("taken");
        scene.answer(ONCE);
        scene.settled(id);
    }
    let agents = scene.at.hub.agents();
    let waits = || agents.holds_prompt(&once(&scene.key("on")));
    assert!(waits(), "the first turn still runs");
    let tab = &scene.threads()[0].0;
    let session = (scene.at.hub.tabs().tab(tab))
        .and_then(|(_, tab)| tab.session)
        .expect("it runs");
    scene.at.unlink(&scene.from).expect("disconnected");
    ide_core::testing::eventually(WAIT, "it is taken back", || !waits());
    ide_core::testing::eventually(WAIT, "its agent stops", || {
        sessions::works(agents, session) == Some(false)
    });
    assert_eq!(scene.threads()[0].1, 1, "the second text never went");
}

#[test]
fn what_runs_halts_although_the_disk_takes_nothing_and_the_user_hears_what_is_left() {
    let scene = Scene::new("work-parted-unkept", &[Right::Work, Right::Orders]);
    scene
        .give("runs", thread_errand(&scene.at, "work"), None)
        .expect("taken");
    scene.answer(ONCE);
    scene.settled("runs");
    let given = scene.give("order", order_errand(&scene.at), Some(nightly()));
    assert_eq!(given, Ok(Stage::Running));
    scene.settled("order");
    let hub = &scene.at.hub;
    let [(tab, _)] = &*scene.threads() else {
        panic!("one runs")
    };
    let session = hub.tabs().tab(tab).and_then(|(_, tab)| tab.session).expect("it runs");
    let works = || sessions::works(hub.agents(), session);
    ide_core::testing::eventually(WAIT, "its agent works", || works() == Some(true));

    for name in ["taken", "given"] {
        let file = scene.at.dir.path().join(format!("server-links-{name}.json"));
        if file.exists() {
            std::fs::remove_file(&file).expect("removed");
        }
        std::fs::create_dir(&file).expect("in its place");
    }
    let why = scene.at.unlink(&scene.from).expect_err("it could not write it down");
    assert!(why.is(refusal::FAILED) && !why.reason.is_empty(), "{why:?}");
    assert!(scene.at.known(&scene.from).is_none(), "they are disconnected");
    assert_eq!(scene.makes.halted.lock_ignoring_poison().len(), 1);
    ide_core::testing::eventually(WAIT, "its agent stops", || works() == Some(false));
    let taken = hub.links().taken().expect("kept");
    for id in ["runs", "order"] {
        let entry = taken.get(&scene.from.id(), id).expect("kept");
        assert_eq!(entry.stage, Stage::Stopped, "{id}");
    }
}

#[test]
fn an_order_runs_in_its_enclosure_without_a_service_and_is_made_once_although_the_answer_was_lost() {
    let scene = Scene::new("work-order", &[Right::Work]);
    scene.makes.forgets.store(true, Ordering::SeqCst);
    let asked = scene.give("w-1", order_errand(&scene.at), Some(nightly()));
    assert_eq!(asked, Ok(Stage::Asked), "a proposal, as nobody allowed more");
    let card = scene.answer(ONCE);
    assert_eq!(card.input["command"].as_str(), Some("Tidy\n\nRemove dead code"));
    assert_eq!(scene.orders(), 0, "not before the user agreed");
    scene.settled("w-1");
    let orders = scene.makes.orders.lock_ignoring_poison().clone();
    let [order] = &*orders else {
        panic!("one order: {orders:?}");
    };
    let services = order.services.as_deref().expect("it runs enclosed");
    assert!(services.uses.is_empty() && !services.agreed.is_empty());
    assert_eq!((order.flow, order.title.as_str()), (Flow::Single, "Tidy"));
    let origin = order.elsewhere.as_deref().expect("its origin");
    assert_eq!((origin.server.clone(), origin.id.as_str()), (scene.from.id(), "w-1"));
    assert_eq!(scene.look("w-1"), Stage::Waiting, "for the user to accept it");
    let told = scene.app().addon(SERVERS, &Ask::Look { id: "w-1".into() }, WAIT);
    let told = serde_json::to_string(&told.expect("told")).expect("json");
    assert!(!told.contains("words of its result"), "{told}");
}

#[test]
fn only_an_automations_order_goes_unasked_where_the_user_allowed_that_and_five_a_day() {
    let scene = Scene::new("work-unasked", &[Right::Work, Right::Orders]);
    let order = || order_errand(&scene.at);
    let thread = thread_errand(&scene.at, "work");
    assert_eq!(scene.give("a-thread", thread, Some(nightly())), Ok(Stage::Asked));
    scene.answer(deny());
    assert_eq!(scene.give("by-a-thread", order(), None), Ok(Stage::Asked));
    scene.answer(deny());
    scene.settled("by-a-thread");
    for place in 1..MOST_ORDERS {
        let id = format!("w-{place}");
        assert_eq!(scene.give(&id, order(), Some(nightly())), Ok(Stage::Running));
        scene.settled(&id);
    }
    assert_eq!(scene.orders(), MOST_ORDERS - 1);
    let more = scene.give("one-more", order(), Some(nightly()));
    assert_eq!(more.expect_err("too many"), TOO_MUCH);
    assert!(scene.pending().is_none(), "nor is it asked about");
    let orders = scene.makes.orders.lock_ignoring_poison().clone();
    let is_enclosed = |order: &NewOrder| order.services.as_ref().is_some_and(|services| services.uses.is_empty());
    assert!(orders.iter().all(is_enclosed));

    scene.at.unlink(&scene.from).expect("disconnected");
    assert_eq!(scene.makes.halted.lock_ignoring_poison().len(), MOST_ORDERS - 1);
}

#[test]
fn a_text_the_user_could_not_read_in_whole_is_refused_and_so_is_a_project_nobody_allowed() {
    let scene = Scene::new("work-misfit", &[Right::Work]);
    for text in ["", "do\u{202e}this", &"x".repeat(30_000)] {
        let refused = scene.give("w", thread_errand(&scene.at, text), None);
        assert!(refused.is_err(), "{refused:?}");
    }
    let diary = scene.at.hub.tabs().kept().workspaces;
    let diary = diary.iter().find(|project| project.name == "diary").expect("is there");
    let errand = Errand::Start {
        project: diary.id.clone(),
        agent: "claude".into(),
        text: "work".into(),
    };
    assert_eq!(scene.give("w", errand, None).expect_err("refused"), NOT_ALLOWED);
    let passed_on = Claim {
        from: Some("a third server".into()),
        ..nightly()
    };
    let refused = scene.give("w", order_errand(&scene.at), Some(passed_on));
    assert_eq!(refused.expect_err("refused"), NOT_ALLOWED);
    assert!(scene.pending().is_none() && scene.threads().is_empty() && scene.orders() == 0);
}

#[test]
fn a_thread_of_another_server_uses_no_service_and_leads_nobody_and_so_does_the_one_that_goes_on_with_it() {
    let scene = Scene::new("work-guest", &[Right::Work]);
    scene
        .give("w-1", thread_errand(&scene.at, "work"), None)
        .expect("taken");
    scene.answer(ONCE);
    scene.settled("w-1");
    let agents = sessions::agents(scene.at.hub.agents());
    let agent = agents.first().expect("it runs");
    let thread = agent.thread.id().to_string();
    let folder = agent.thread.cwd().to_path_buf();
    let refused = |thread: &str, tool: &str, arguments: serde_json::Value| {
        let told = crate::tools::tests::told(&scene.at.hub, (thread, &folder), tool, arguments);
        told.expect_err(tool).contains("works for another server")
    };
    assert!(refused(&thread, "find_connector_tools", json!({"query": "x"})));
    assert!(refused(&thread, "servers", json!({})));
    assert!(refused(
        &thread,
        "start_thread",
        json!({"agent": "claude", "prompt": "x"})
    ));
    assert!(crate::linked::is_from_elsewhere(&scene.at.hub, &thread));
    scene.at.hub.links().pass(&thread, "the next one");
    assert!(crate::linked::is_from_elsewhere(&scene.at.hub, "the next one"));
}
