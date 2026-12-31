mod assisting;
mod attached;
mod cards;
mod closed;
mod phone;
mod runs;
mod speaking;
mod subscriptions;
mod talking;

use std::io::{BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use ide_automations::wire::Call as AutomationCall;
use ide_automations::{Automation, Moment, Schedule, Work};
use ide_central::wire::VisibleProjects;
use ide_companion::{Report, ReportedWorkspace};
use ide_core::LockIgnoringPoison;
use ide_core::testing::Scratch;
use ide_process::framing;
use ide_server_agents::testing::{WAIT, login};
use ide_wire::capability::{AUTOMATIONS, ORDERS, PHONE, WINDOW};
use ide_wire::{
    Answered, Call as Wire, ClientKind, DeviceKind, Hello, Incoming, KnownTab, Message, NewTab, NewWorkspace, Opening,
    Reply, TabKind,
};
use serde_json::json;

use super::*;
use crate::Client as App;
use crate::origin::{Origin, Peer};

struct Served {
    hub: Arc<Hub>,
    /// A trusted project, by its id.
    project: String,
    dir: Scratch,
}

impl Served {
    fn new(name: &str) -> Served {
        let dir = Scratch::new(name);
        std::fs::create_dir_all(dir.path().join("shop")).expect("a folder");
        let hub = started(&dir);
        let project = hub.tabs().list_for_test(&dir.path().join("shop"), true);
        Served { hub, project, dir }
    }

    /// The folder of the central workspace.
    fn folder(&self) -> PathBuf {
        self.dir.path().join("data/central")
    }

    /// The ways to that folder by another spelling or a link.
    fn ways(&self) -> Vec<PathBuf> {
        let link = self.dir.path().join("link");
        if !link.exists() {
            std::os::unix::fs::symlink(self.folder(), &link).expect("a link");
        }
        let mut ways = vec![
            self.folder(),
            self.folder().join("notes"),
            self.dir.path().join("shop/../data/central"),
            link,
        ];
        if cfg!(target_os = "macos") {
            ways.push(self.dir.path().join("DATA/Central"));
        }
        ways
    }

    /// The id of the central workspace.
    fn central(&self) -> String {
        self.hub.central().book().expect("kept").central().to_owned()
    }

    fn join(&self, kind: ClientKind, origin: Origin) -> App {
        let (ours, theirs) = UnixStream::pair().expect("a pair");
        let hub = Arc::clone(&self.hub);
        std::thread::spawn(move || crate::serve::accept(&hub, theirs, origin, crate::serve::seat()));
        App::over(ours, kind, "1").expect("welcome")
    }

    fn app(&self) -> App {
        self.join(ClientKind::Mac, Origin::Local)
    }

    fn overview(&self) -> CentralOverview {
        read(&self.app(), &Call::Overview {})
    }

    fn set_automation(&self, workspace: &str) -> Result<Content, Refusal> {
        let automation = Automation {
            id: "nightly".into(),
            name: "Nightly".into(),
            workspace: workspace.to_owned(),
            work: Work::Script {
                text: "true".into(),
                again_at_limit: false,
            },
            schedule: Schedule::Day {
                at: Moment::of(3, 0),
                days: Vec::new(),
            },
            on: true,
            most_minutes: None,
        };
        let by = crate::automations::By::Agent;
        crate::automations::answer(&self.hub, AutomationCall::Set { automation }, by)
    }
}

/// A server on the data folder in `dir`, as the user's own on a Mac starts.
fn started(dir: &Scratch) -> Arc<Hub> {
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).expect("a folder");
    let hub = Hub::new("9.9.9", |_| {});
    let file = data.join("server-state.json");
    let mut environment = login(&dir.path().join("config"));
    environment.retain(|(name, _)| name != "PATH");
    environment.push(("PATH".into(), format!("{}:/usr/bin:/bin", dir.path().display())));
    hub.agents().assume_login_environment(environment);
    hub.keep_tabs(file.clone());
    start(&hub, &file, true);
    crate::automations::start(&hub, data.join("server-automations.json"));
    hub
}

fn device(kind: DeviceKind) -> Origin {
    Origin::Device(Peer {
        id: "d".into(),
        name: "n".into(),
        kind,
    })
}

fn read<T: serde::de::DeserializeOwned>(app: &App, call: &Call) -> T {
    let answer = app.addon(CENTRAL, call, WAIT).expect("an answer").expect("a content");
    answer.read().expect("read")
}

/// A client that says and hears the protocol as it crosses the wire, to find a trace in whatever it is sent.
struct Bare {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    last: i64,
    /// Everything it was sent.
    heard: String,
}

impl Bare {
    /// An app of the user as it was before there was a central workspace.
    fn older(served: &Served) -> Bare {
        let mut hello = Hello::new(ClientKind::Mac, "1");
        hello.capabilities = hello.capabilities.without(CENTRAL);
        let (ours, theirs) = UnixStream::pair().expect("a pair");
        ours.set_read_timeout(Some(WAIT)).expect("a socket");
        let hub = Arc::clone(&served.hub);
        std::thread::spawn(move || crate::serve::accept(&hub, theirs, Origin::Local, crate::serve::seat()));
        let mut bare = Bare {
            reader: BufReader::new(ours.try_clone().expect("a socket")),
            stream: ours,
            last: 0,
            heard: String::new(),
        };
        bare.say(Wire::Hello(hello)).expect("welcome");
        bare
    }

    fn say(&mut self, call: Wire) -> Result<Content, Refusal> {
        self.last += 1;
        let frame = Message::Call { id: self.last, call }.to_frame().expect("serializes");
        self.stream.write_all(&frame).expect("sent");
        loop {
            let body = framing::read(&mut self.reader).expect("read").expect("an answer");
            self.heard.push_str(&String::from_utf8_lossy(&body));
            self.heard.push('\n');
            if let Incoming::Reply {
                id,
                reply: Answered(answer),
            } = Incoming::read(&body)
                && id == self.last
            {
                return answer;
            }
        }
    }

    fn addon(&mut self, addon: &str, call: &impl serde::Serialize) -> Result<Content, Refusal> {
        self.say(Wire::Addon {
            addon: addon.to_owned(),
            call: Content::of(call).expect("serializes"),
        })
    }
}

/// What `app` hears of the overview once it is past `known`.
fn told(app: &App, known: u64) -> Receiver<u64> {
    let (tell, heard) = channel();
    app.on_event(move |event| {
        if let Some(Told::Addon { addon, event }) = event
            && addon == CENTRAL
            && let Ok(Event::OverviewChanged { revision }) = event.read()
            && revision > known
        {
            let _ = tell.send(revision);
        }
    });
    heard
}

#[test]
fn the_app_reads_the_overview_and_hears_when_it_changes() {
    let served = Served::new("ctr-overview");
    let app = served.app();
    assert!(app.can(CENTRAL));
    let before: CentralOverview = read(&app, &Call::Overview {});
    let heard = told(&app, before.revision);
    assert_eq!((before.central.clone(), before.on), (served.central(), true));
    assert!(before.next.is_empty(), "{before:?}");
    served.set_automation(&served.project).expect("taken");
    let revision = heard.recv_timeout(WAIT).expect("news");
    let after: CentralOverview = read(&app, &Call::Overview {});
    assert!(after.revision >= revision);
    let next: Vec<_> = (after.next.iter())
        .map(|entry| (entry.title.as_str(), entry.place.workspace.as_str()))
        .collect();
    assert_eq!(next, [("Nightly", served.project.as_str())]);
    let again: CentralOverview = read(&app, &Call::Overview {});
    assert_eq!(again, after, "nothing happened, so nothing changed");
}

#[test]
fn what_the_user_chose_holds_over_a_restart() {
    let served = Served::new("ctr-restart");
    served.set_automation(&served.project).expect("taken");
    let app = served.app();
    let seen: CentralSettings = read(&app, &Call::CentralSettings {});
    let choice = seen.choices.first().expect("the project");
    assert_eq!(served.overview().projects, 1);
    assert_eq!((&choice.workspace, choice.visible), (&served.project, true));
    let except = VisibleProjects::All {
        except: vec![served.project.clone()],
    };
    let chosen: CentralSettings = read(
        &app,
        &Call::ChooseProjects {
            projects: except.clone(),
        },
    );
    assert_eq!((&chosen.visible, chosen.choices[0].visible), (&except, false));
    let shown = served.overview();
    assert!(
        shown.next.is_empty() && shown.projects == 0,
        "it sees the project no more"
    );

    let central = served.central();
    let Served { hub, project, dir } = served;
    drop((app, hub));
    let hub = started(&dir);
    let again = Served { hub, project, dir };
    let kept: CentralSettings = read(&again.app(), &Call::CentralSettings {});
    assert_eq!((kept.central, kept.visible), (central, except));
}

#[test]
fn switched_off_it_shows_nothing_and_its_folder_stays() {
    let served = Served::new("ctr-off");
    served.set_automation(&served.project).expect("taken");
    std::fs::write(served.folder().join("note.md"), "x").expect("written");
    let app = served.app();
    assert_eq!(served.overview().next.len(), 1);
    let off: CentralSettings = read(&app, &Call::SwitchCentral { on: false });
    assert!(!off.on);
    let shown = served.overview();
    assert!(!shown.on && shown.next.is_empty(), "{shown:?}");
    assert!(served.folder().join("note.md").exists());
    let refused = create(&app, &served.folder());
    assert!(refused.is_err(), "the folder is no project then either");
    let on: CentralSettings = read(&app, &Call::SwitchCentral { on: true });
    assert!(on.on);
    assert_eq!(served.overview().next.len(), 1);
}

fn create(app: &App, folder: &Path) -> Result<Reply, crate::AskError> {
    let new = NewWorkspace {
        folder: folder.to_path_buf(),
        name: None,
        make_folder: false,
        trust: true,
    };
    app.ask(Wire::CreateWorkspace(new), WAIT)
}

/// Every call that would change the workspace of `id` or open something in it.
fn touching(id: &str) -> Vec<Wire> {
    let id = || id.to_owned();
    vec![
        Wire::RenameWorkspace {
            id: id(),
            name: "Mine".into(),
            revision: 1 << 40,
        },
        Wire::MoveWorkspace {
            id: id(),
            to: 0,
            revision: 1 << 40,
        },
        Wire::RemoveWorkspace { id: id(), stop: true },
        Wire::TrustWorkspace {
            id: id(),
            trusted: true,
        },
        Wire::Tabs { workspace: Some(id()) },
        Wire::OpenTab(NewTab {
            once: format!("open {}", id()),
            workspace: id(),
            opening: Opening::Terminal { spec: None },
            title: None,
            at: None,
        }),
        Wire::RegisterTab(KnownTab {
            workspace: id(),
            kind: TabKind::Terminal,
            title: "shell".into(),
            agent: None,
            conversation: None,
            session: None,
            terminal: None,
            launch: None,
            opened_once: None,
        }),
    ]
}

#[test]
fn no_client_changes_it_by_its_id_also_not_the_app_or_the_command_line() {
    let served = Served::new("ctr-by-id");
    let central = served.central();
    let clients = [
        served.app(),
        served.join(ClientKind::Cli, Origin::Local),
        served.join(ClientKind::Bridge, Origin::Local),
        served.join(ClientKind::Mac, device(DeviceKind::Mac)),
    ];
    for app in clients {
        for call in touching(&central) {
            let said = format!("{call:?}");
            let answer = app.ask(call, WAIT);
            assert!(answer.is_err(), "{said}: {answer:?}");
        }
    }
    let refused = served.set_automation(&central);
    assert!(refused.is_err_and(|why| why.is(refusal::GONE)));
    assert_eq!(served.hub.tabs().list().workspaces.len(), 1);
    assert!(served.hub.terminals().list().is_empty());
    assert_eq!(served.central(), central);
}

#[test]
fn no_way_to_its_folder_makes_it_a_project_or_starts_something_there() {
    let served = Served::new("ctr-by-folder");
    std::fs::create_dir_all(served.folder().join("notes")).expect("a folder");
    let app = served.app();
    for folder in served.ways() {
        let way = folder.display().to_string();
        let created = create(&app, &folder);
        assert!(created.is_err(), "{way}: {created:?}");
        let browsed = app.ask(
            Wire::BrowseFolders {
                folder: Some(folder.clone()),
            },
            WAIT,
        );
        assert!(browsed.is_err(), "{way}: {browsed:?}");
        let opened = app.ask(
            Wire::OpenTerminal {
                spec: crate::tab_calls::login_shell(&folder),
                once: format!("o {way}"),
            },
            WAIT,
        );
        assert!(opened.is_err(), "{way}: {opened:?}");
        let mut launch = ide_session::Launch::new(
            ide_session::AgentPath::claude("/usr/bin/false"),
            folder.clone(),
            Vec::new(),
            ide_session::UserChoices::default(),
        );
        launch.trusted = true;
        let launch = Content::of(&launch.portable().expect("crosses")).expect("serializes");
        let once = format!("s {way}");
        let started = app.ask(Wire::StartSession { launch, once }, WAIT);
        assert!(started.is_err(), "{way}: {started:?}");
    }
    assert!(served.hub.terminals().list().is_empty());
    assert_eq!(served.hub.tabs().list().workspaces.len(), 1);
}

/// A factory that must hear of no call.
struct Unasked;

impl crate::factory::Factory for Unasked {
    fn call(&self, call: ide_leitstand::wire::Call, _: crate::factory::Answer) {
        panic!("the factory heard {call:?}");
    }

    fn client_left(&self, _: u64) {}
}

#[test]
fn no_order_is_made_or_read_in_its_folder() {
    let served = Served::new("ctr-orders");
    served.hub.set_factory(Arc::new(Unasked));
    let app = served.app();
    for folder in served.ways() {
        let calls = [
            ide_leitstand::wire::Call::Attach(folder.clone()),
            ide_leitstand::wire::Call::TrustChanged(folder.clone()),
            ide_leitstand::wire::Call::Panel(folder.clone()),
        ];
        for call in calls {
            let answer = app.addon(ORDERS, &call, WAIT);
            assert!(
                matches!(answer, Err(crate::AskError::Refused(_))),
                "{call:?}: {answer:?}"
            );
        }
    }
}

#[test]
fn a_window_that_reports_its_folder_puts_it_on_no_list() {
    let served = Served::new("ctr-report");
    let app = served.app();
    let shown = |folder: PathBuf| ReportedWorkspace {
        folder,
        trusted: true,
        ..ReportedWorkspace::default()
    };
    let report = Report {
        workspaces: served.ways().into_iter().map(shown).collect(),
        companion: true,
        accounts: None,
    };
    let call = ide_companion::wire::WindowCall::Report(report);
    app.addon(WINDOW, &call, WAIT).expect("taken");
    assert!(served.hub.tabs().kept().workspaces.iter().all(|kept| {
        let is_apart = served.hub.tabs().is_apart(&kept.folder);
        !is_apart
    }));
    let phone = snapshot_of(&served);
    assert!(!phone.to_lowercase().contains("central"), "{phone}");
}

/// What the user's iPhone and iCloud get.
fn snapshot_of(served: &Served) -> String {
    let agents = crate::sessions::running(served.hub.agents()).expect("an answer");
    let identity = served.hub.companion().identity();
    let shown = ide_server_cloud::snapshot::snapshot(&*served.hub, &agents, &identity);
    serde_json::to_string(&shown).expect("serializes")
}

#[test]
fn an_older_app_finds_no_trace_of_it() {
    let served = Served::new("ctr-older");
    let central = served.central();
    let app = served.app();
    let known: CentralOverview = read(&app, &Call::Overview {});
    let heard = told(&app, known.revision);
    let mut older = Bare::older(&served);
    for call in [
        Wire::Status,
        Wire::Workspaces,
        Wire::Tabs { workspace: None },
        Wire::SessionList,
        Wire::Terminals,
        Wire::Devices,
    ] {
        older.say(call).expect("answered");
    }
    let list = AutomationCall::List {};
    older.addon(AUTOMATIONS, &list).expect("answered");
    let snapshot = ide_companion::wire::PhoneCall::Snapshot;
    older.addon(PHONE, &snapshot).expect("answered");
    served.set_automation(&served.project).expect("taken");
    heard.recv_timeout(WAIT).expect("the newer app hears of it");
    older.say(Wire::Ping).expect("answered");
    let heard = older.heard.to_lowercase();
    assert!(heard.contains(&served.project), "it hears of the project");
    assert!(!heard.contains("central") && !heard.contains(&central), "{heard}");

    let strange = older
        .addon("strange", &json!({"method": "overview"}))
        .expect_err("unknown");
    let refused = older.addon(CENTRAL, &Call::Overview {}).expect_err("refused");
    assert_eq!(refused.code, strange.code, "as of an add-on nobody has");
    for (known, unknown) in touching(&central).into_iter().zip(touching("nobody")) {
        let said = format!("{known:?}");
        let (known, unknown) = (older.say(known), older.say(unknown));
        let (known, unknown) = (known.expect_err("refused"), unknown.expect_err("refused"));
        let words = known.reason.replace(&central, "nobody");
        assert_eq!(
            (known.code, words),
            (unknown.code, unknown.reason),
            "as of an id nobody has: {said}"
        );
    }
}

#[test]
fn beside_an_iphone_only_the_proven_app_on_this_machine_reaches_it() {
    let served = Served::new("ctr-others");
    let others = [
        ("the command line", ClientKind::Cli, Origin::Local),
        ("a bridge", ClientKind::Bridge, Origin::Local),
        ("another Mac", ClientKind::Mac, device(DeviceKind::Mac)),
        (
            "a Mac that says it is an iPhone",
            ClientKind::Phone,
            device(DeviceKind::Mac),
        ),
        ("a Mac paired with a code", ClientKind::Mac, device(DeviceKind::Phone)),
        ("a program that says it is an iPhone", ClientKind::Phone, Origin::Local),
    ];
    for (who, kind, origin) in others {
        let client = served.join(kind, origin);
        assert!(!client.can(CENTRAL), "{who} is not told");
        let call = Content::of(&Call::Overview {}).expect("serializes");
        let own = Wire::Addon {
            addon: CENTRAL.into(),
            call,
        };
        assert!(client.ask(own, WAIT).is_err(), "{who}");
    }
    assert!(listeners(&served.hub).is_empty());

    let app = served.app();
    assert_eq!(listeners(&served.hub).len(), 1);
    if !cfg!(target_os = "macos") {
        // Elsewhere no signature tells the app from another program of the user.
        return;
    }
    for known in served.hub.tool_server().apps.0.lock_ignoring_poison().iter_mut() {
        known.proven = false;
    }
    let refused = app.addon(CENTRAL, &Call::Overview {}, WAIT);
    assert!(
        matches!(&refused, Err(crate::AskError::Unsupported(why)) if why.is(refusal::UNKNOWN)),
        "a program that only says it is the app: {refused:?}"
    );
    assert!(listeners(&served.hub).is_empty(), "nor does it hear of a change");
}

#[test]
fn a_server_without_one_names_none_and_yet_keeps_the_folder_apart() {
    let dir = Scratch::new("ctr-none");
    let hub = Hub::new("9.9.9", |_| {});
    hub.keep_tabs(dir.path().join("server-state.json"));
    assert!(!hub.offers().can(CENTRAL));
    assert!(hub.tabs().is_apart(&dir.path().join("central")));
}

#[test]
fn a_folder_that_leads_elsewhere_is_not_taken_for_it() {
    let dir = Scratch::new("ctr-linked");
    std::fs::create_dir_all(dir.path().join("shop")).expect("a folder");
    std::os::unix::fs::symlink(dir.path().join("shop"), dir.path().join("central")).expect("a link");
    let hub = Hub::new("9.9.9", |_| {});
    start(&hub, &dir.path().join("server-state.json"), true);
    assert!(!hub.offers().can(CENTRAL));
    assert!(!hub.tabs().is_apart(&dir.path().join("shop")));
}
