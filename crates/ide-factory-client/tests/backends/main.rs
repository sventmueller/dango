//! The same cases against the factory in the app, the one in a server over its socket, and the one of a remote
//! workspace, whose paths differ there: each has to answer alike (E520). Then what only a server can do: go away, come
//! back, and be one without the factory. The runtimes live on the main thread, so this test has a `main` of its own.
#![expect(clippy::unwrap_used, reason = "test support: a failure is the test's report")]

mod app;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app::{App, Services};
use ide_core::testing::Scratch;
use ide_factory::options::NewOrder;
use ide_factory::workflow::WORKFLOW_FILE;
use ide_factory::{InputKind, OrderId, RequestId};
use ide_factory_client::{Backend, Host, Local, Server, Then, workflow_file};
use ide_leitstand::model::draft::{Draft, KeptFile};
use ide_leitstand::wire::not_now;
use ide_leitstand::{Command, MainThread};
use ide_remote::path_map::PathMap;
use ide_server_client::Client;
use objc2_foundation::{NSDate, NSRunLoop};

const LIMIT: Duration = Duration::from_secs(30);

/// A setup command holds an order at its unconfirmed commands before git or an agent takes part.
const WORKFLOW: &str = "[worktree]\nsetup = \"true\"\n\n[intake]\nlabel = \"factory\"\nauthors = [\"octo\"]\n\n\
                        [[gates.command]]\nname = \"check\"\nrun = \"true\"\n";

/// Lets the main thread's jobs run until `done`.
#[track_caller]
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < LIMIT, "{what} did not happen in time");
        NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01));
    }
}

/// What `call` hands its callback, now or later.
#[track_caller]
fn heard<T: 'static>(what: &str, call: impl FnOnce(Then<T>)) -> T {
    let slot = Rc::new(RefCell::new(None));
    let into = Rc::clone(&slot);
    call(Box::new(move |value| *into.borrow_mut() = Some(value)));
    until(what, || slot.borrow().is_some());
    slot.take().unwrap()
}

/// The answer to `read` as the factory gives it now: a server's comes before that to a call made after it.
fn settled<T>(backend: &dyn Backend, read: impl Fn() -> T) -> T {
    let _ = read();
    let _ = heard("a new draft's id", |then| backend.new_draft_id(then));
    read()
}

fn project(home: &Path, name: &str) -> PathBuf {
    let root = home.join(name);
    std::fs::create_dir_all(root.join(WORKFLOW_FILE).parent().unwrap()).unwrap();
    std::fs::write(root.join(WORKFLOW_FILE), WORKFLOW).unwrap();
    for args in [
        &["init", "--quiet", "--initial-branch=main"][..],
        &["add", "--all"],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "--quiet",
            "-m",
            "start",
        ],
    ] {
        let ran = std::process::Command::new("git").args(args).current_dir(&root).status();
        assert!(ran.unwrap().success(), "git {args:?}");
    }
    root
}

fn main() {
    let mtm = MainThread::new().unwrap();
    let dir = Scratch::new("fb");
    let home = dir.path().canonicalize().unwrap();
    ide_core::paths::set_home(home.join("home"));
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    let notifier = Arc::new(ide_agent_host::notify::Logged);
    let _factory = ide_server::factory::runtime::start(&hub, notifier, Arc::new(Services), None, mtm);
    ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let connect = || Arc::new(Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap());
    let app = App::start(mtm);
    app.connect(Some(connect()));

    let (copy, there) = (home.join("copy"), project(&home, "there"));
    let _ = app.copy.set((copy.clone(), PathMap::new(&copy, &there)));
    let local_root = project(&home, "local");
    let local: Box<dyn Backend> = Box::new(Local::new(app.factory_back(), &local_root));
    let served: Box<dyn Backend> = Box::new(Server::new(app.factory_back(), &project(&home, "served")));
    let remote: Box<dyn Backend> = Box::new(Server::new(app.factory_back(), &copy));

    let expected = transcript(&*local);
    assert_eq!(
        transcript(&*served),
        expected,
        "the app's server answers as the app does"
    );
    assert_eq!(
        transcript(&*remote),
        expected,
        "a machine's server answers as the app does"
    );
    for backend in [&served, &remote] {
        until("the same rules and agents", || carried(&**backend) == carried(&*local));
    }
    windows(&*local, &*served);
    let gone = Local::new(app.factory_back(), &home.join("gone"));
    a_draft_without_its_factory_hears_so(&app, &gone);
    connection(&app, &*served, &connect);
    a_draft_typed_without_the_server_reaches_it(&app, &*served, &home, &connect);
    without_the_factory(&app, &*served, dir.path());
    without_a_host();
    workflow_file_off_the_main_thread(&home, mtm);
}

/// The rules and agents a draft checks against, without the fields of the rules a server keeps to itself.
fn carried(backend: &dyn Backend) -> serde_json::Value {
    serde_json::to_value(backend.draft_context()).unwrap()
}

/// What a folder's factory says to one user's way through it, without what differs from run to run.
fn transcript(factory: &dyn Backend) -> Vec<String> {
    let mut said = Vec::new();
    let mut say = |what: &str, value: &dyn std::fmt::Debug| said.push(format!("{what}: {value:?}"));
    say("loaded before", &settled(factory, || factory.loaded()));
    say("board before", &settled(factory, || factory.board()));
    factory.attach();
    until("the factory", || factory.loaded());
    until("the workflow file's loosening", || {
        !factory.notices().loosenings.is_empty()
    });
    say("notices", &factory.notices());
    until("the setup", || factory.setup().is_some());
    until("the look for agents", || {
        format!("{:?}", factory.draft_context()).contains("NotInstalled")
    });
    drafts(factory, &mut say);

    let none = OrderId("o-none".into());
    say("tick", &heard("a refusal", |then| factory.send(InputKind::Tick, then)));
    say(
        "unknown order",
        &heard("a refusal", |then| factory.send(InputKind::Approve(none.clone()), then)),
    );
    let request = RequestId("r-none".into());
    say(
        "unknown request",
        &heard("a refusal", |then| factory.decide(&none, &request, true, then)),
    );
    let order = NewOrder {
        title: "CSV export".into(),
        goal: "Export the table as CSV.".into(),
        criteria: "- exports CSV\n".into(),
        ..NewOrder::default()
    };
    let id = heard("a new order", |then| factory.new_order(order, then)).unwrap();
    let detail = |read: &dyn Fn(&ide_leitstand::model::detail::Detail) -> String| {
        factory.order(&id).map(|detail| read(&detail)).unwrap_or_default()
    };
    until("the order", || !detail(&|d| d.title().into()).is_empty());
    let waits = detail(&|d| d.condition().into());
    say("title", &detail(&|d| d.title().into()));
    say("condition", &waits);
    say("criteria", &detail(&|d| format!("{:?}", d.criteria())));
    say("spec", &settled(factory, || factory.spec(&id)));
    say("files", &settled(factory, || factory.review_files(&id)));
    say("activity", &settled(factory, || factory.activity()));
    say("working", &settled(factory, || factory.working_in()));
    say("worktree", &heard("a worktree", |then| factory.worktree(&id, then)));
    let tab = heard("a session", |then| factory.order_tab(&id, then));
    say("session", &tab.map(|tab| tab.title));
    until("the panel's order", || {
        factory.panel().is_some_and(|p| p != Default::default())
    });
    until("the board's order", || {
        factory.board().is_some_and(|board| board.rows().len() == 1)
    });
    say("fleet", &settled(factory, || factory.fleet().is_some()));
    say(
        "abort",
        &heard("aborting", |then| factory.command(Command::Abort(id.clone()), then)),
    );
    until("the order's end", || detail(&|d| d.condition().into()) != waits);
    say("ended", &detail(&|d| d.condition().into()));
    said
}

fn drafts(factory: &dyn Backend, say: &mut dyn FnMut(&str, &dyn std::fmt::Debug)) {
    until("the drafts", || factory.drafts().is_some());
    say("drafts before", &factory.drafts());
    let id = heard("a draft's id", |then| factory.new_draft_id(then)).unwrap();
    say("a draft's id", &id.starts_with("d-"));
    factory.save_draft(Draft::new(&id, 1));
    until("the draft", || factory.drafts().is_some_and(|drafts| drafts.len() == 1));
    let picture = KeptFile::Picture {
        name: "a.png".into(),
        data: vec![1, 2, 3],
    };
    let kept = heard("the copy", |then| factory.keep_file(&id, picture, then)).unwrap();
    say("the copy", &std::fs::read(&kept).unwrap());
    factory.discard_draft(&id);
    until("the discarded draft", || {
        factory.drafts().is_some_and(|drafts| drafts.is_empty())
    });
}

/// Without a window the app's orders pause and the server's run on.
fn windows(local: &dyn Backend, served: &dyn Backend) {
    for factory in [local, served] {
        assert!(factory.would_pause(true).is_empty() && factory.would_pause(false).is_empty());
        factory.folder_closed(true);
        factory.trust_changed();
        assert!(settled(factory, || factory.loaded()));
    }
}

/// The tab of a draft hears that its start did not run in a folder the app has no factory for.
fn a_draft_without_its_factory_hears_so(app: &App, gone: &dyn Backend) {
    app.starts.take();
    gone.start_draft(Draft::new("d-9", 1));
    until("the draft's outcome", || !app.starts.borrow().is_empty());
    let starts = app.starts.take();
    assert!(
        matches!(&starts[..], [(id, Some(why))] if id == "d-9" && !why.is_empty()),
        "{starts:?}"
    );
}

/// A server that goes away shows as unreachable and refuses, and shows the same orders once it is back.
fn connection(app: &App, served: &dyn Backend, connect: &dyn Fn() -> Arc<Client>) {
    let before = settled(served, || served.board().map(|board| board.rows().len()));
    app.connect(None);
    assert!(
        !served.notices().unreachable,
        "nothing is known before the first answer"
    );
    assert!(served.notices().unreachable);
    assert_eq!(served.drafts(), None);
    let id = heard("no draft's id", |then| served.new_draft_id(then));
    assert_eq!(
        id, None,
        "a draft without an id would be kept in the folder of all drafts"
    );
    served.start_draft(Draft::new("d-1", 1));
    let starts = app.starts.take();
    assert!(
        matches!(&starts[..], [(id, Some(why))] if id == "d-1" && !why.is_empty()),
        "a start that never went out does not leave its tab waiting: {starts:?}"
    );
    let none = OrderId("o-none".into());
    let refused = heard("a refusal", |then| served.send(InputKind::Approve(none.clone()), then));
    assert_eq!(refused, not_now());
    let refused = heard("a refusal", |then| served.new_order(NewOrder::default(), then));
    assert_eq!(refused, Err(not_now()));
    assert!(heard("no worktree", |then| served.worktree(&none, then)).is_none());
    served.attach();

    let told = app.told.get();
    app.connect(Some(connect()));
    until("the orders of before", || {
        served.board().map(|board| board.rows().len()) == before
    });
    assert!(!settled(served, || served.notices()).unreachable);
    assert!(app.told.get() > told, "the views look again once an answer came");

    app.blocked.replace(Some("update it".into()));
    assert_eq!(served.notices().blocked.as_deref(), Some("update it"));
    app.blocked.replace(None);
}

fn without_the_factory(app: &App, served: &dyn Backend, dir: &Path) {
    let endpoint = ide_wire::Endpoint::new(&dir.join("s2"), &dir.join("f2"));
    ide_server::serve(endpoint.listen().unwrap(), ide_server::Hub::new("9.9.9", |_| {})).unwrap();
    let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    app.connect(Some(Arc::new(client)));
    assert!(served.notices().blocked.is_some(), "it says to update the server");
    let refused = heard("a refusal", |then| served.send(InputKind::Resume(None), then));
    assert_eq!(refused, not_now());
    app.connect(None);
}

/// Once the app is gone, a call still hears an outcome, and both say the same.
fn without_a_host() {
    let nowhere = ide_factory_client::Back::nowhere;
    let root = Path::new("/no/such/folder");
    let factories: [Box<dyn Backend>; 2] = [
        Box::new(Local::new(nowhere(), root)),
        Box::new(Server::new(nowhere(), root)),
    ];
    for factory in &factories {
        let refused = heard("a refusal", |then| factory.send(InputKind::Resume(None), then));
        assert_eq!(refused, not_now());
        assert_eq!(factory.panel(), None);
        assert_eq!(factory.drafts(), None);
        assert_eq!(heard("no draft's id", |then| factory.new_draft_id(then)), None);
        let tab = heard("no session", |then| factory.order_tab(&OrderId("o-1".into()), then));
        assert!(tab.is_none());
    }
}

/// Saving returns before a slow store answered, and its outcome comes on the main thread.
fn workflow_file_off_the_main_thread(home: &Path, mtm: MainThread) {
    let root = project(home, "saved");
    let opened = workflow_file::Opened::read(&root);
    std::fs::write(root.join(WORKFLOW_FILE), "# theirs\n").unwrap();
    let save = |on_change, text: &str| {
        let opened = (opened.clone(), text.to_string());
        heard("the save", |then| {
            let held = Rc::new(RefCell::new(false));
            let returned = Rc::clone(&held);
            let then: Then<_> = Box::new(move |saved| {
                assert!(*returned.borrow(), "the caller goes on before the file is written");
                then(saved);
            });
            workflow_file::save(&root, None, opened, on_change, mtm, then);
            *held.borrow_mut() = true;
        })
    };
    let refused = save(workflow_file::OnChange::Refuse, "# mine\n");
    assert_eq!(refused, Err(workflow_file::Unsaved::Changed));
    assert_eq!(save(workflow_file::OnChange::Overwrite, "# mine\n"), Ok(()));
    assert_eq!(std::fs::read_to_string(root.join(WORKFLOW_FILE)).unwrap(), "# mine\n");
    std::fs::write(root.join(WORKFLOW_FILE), b"\xff\xfe").unwrap();
    let unread = workflow_file::Opened::read(&root);
    for on_change in [workflow_file::OnChange::Refuse, workflow_file::OnChange::Overwrite] {
        let file = (unread.clone(), "# mine\n".to_owned());
        let saved = heard("the refusal", |then| {
            workflow_file::save(&root, None, file, on_change, mtm, then);
        });
        assert!(matches!(saved, Err(workflow_file::Unsaved::Failed(_))));
    }
    assert_eq!(std::fs::read(root.join(WORKFLOW_FILE)).unwrap(), b"\xff\xfe");
}

/// What is typed into a draft while the server is away reaches it once it is back.
fn a_draft_typed_without_the_server_reaches_it(
    app: &App,
    served: &dyn Backend,
    home: &Path,
    connect: &dyn Fn() -> Arc<Client>,
) {
    let id = heard("a draft's id", |then| served.new_draft_id(then)).unwrap();
    let mut draft = Draft::new(&id, 1);
    draft.set_texts("Export", "First line");
    served.save_draft(draft.clone());
    assert_eq!(settled(served, || served.drafts()), Some(vec![draft.clone()]));
    app.connect(None);
    draft.set_texts("Export", "First line and a second");
    served.save_draft(draft.clone());
    app.connect(Some(connect()));
    until("the drafts", || served.drafts().is_some());
    assert_eq!(settled(served, || served.drafts()), Some(vec![draft]));
    let kept = || {
        let folder = folder_named(home, &id)?;
        std::fs::read_to_string(folder.join("draft.json")).ok()
    };
    until("the server's copy of the draft", || {
        kept().is_some_and(|draft| draft.contains("and a second"))
    });
    app.connect(None);
    served.discard_draft(&id);
    app.connect(Some(connect()));
    until("the drafts", || served.drafts().is_some());
    assert_eq!(settled(served, || served.drafts()), Some(vec![]));
    until("the discarded draft's end", || kept().is_none());
}

/// The folder called `name` somewhere below `dir`.
fn folder_named(dir: &Path, name: &str) -> Option<PathBuf> {
    let folders = std::fs::read_dir(dir).ok()?.flatten().map(|entry| entry.path());
    let mut folders = folders.filter(|path| path.is_dir() && !path.is_symlink());
    folders.find_map(|path| {
        if path.file_name().is_some_and(|found| found == name) {
            return Some(path);
        }
        folder_named(&path, name)
    })
}
