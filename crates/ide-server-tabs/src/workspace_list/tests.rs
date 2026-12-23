use std::sync::Mutex;

use ide_companion::{Backing, Kind, Report, ReportedWorkspace};
use ide_core::LockIgnoringPoison;

use super::*;
use crate::Tab;
use ide_server_common::origin::Origin;

struct Setup {
    dir: ide_core::testing::Scratch,
    tabs: Tabs,
    heard: Arc<Mutex<Vec<u64>>>,
}

impl Setup {
    fn new(name: &str) -> Setup {
        let dir = ide_core::testing::Scratch::new(name);
        let tabs = Tabs::default();
        tabs.use_trust(Arc::new(Remembered::default()));
        tabs.keep_in(dir.path().join("server-state.json"));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hearing = Arc::clone(&heard);
        tabs.on_list_changed(move |revision| hearing.lock_ignoring_poison().push(revision));
        Setup { dir, tabs, heard }
    }

    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.dir.path().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::canonicalize(folder).unwrap()
    }

    fn create(&self, folder: &Path) -> WorkspaceEntry {
        let new = NewWorkspace {
            folder: folder.to_path_buf(),
            name: None,
            make_folder: false,
            trust: false,
        };
        self.tabs
            .create(new, self.dir.path(), &Origin::Local.asker())
            .unwrap()
            .0
    }
}

#[test]
fn making_a_workspace_twice_gives_the_same_one() {
    let setup = Setup::new("owned-twice");
    let app = setup.folder("app");
    let first = setup.create(&app);
    let second = setup.create(&setup.dir.path().join("app/../app"));
    assert_eq!(first, second);
    assert_eq!(first.name, "app");
    assert_eq!(first.id.len(), 32);
    assert_eq!(setup.tabs.list().workspaces, [first]);
    assert_eq!(
        *setup.heard.lock_ignoring_poison(),
        [2],
        "one change, after the migration's"
    );
}

#[test]
fn a_relative_folder_is_below_home_and_a_new_one_is_made() {
    let setup = Setup::new("owned-relative");
    let new = NewWorkspace {
        folder: "fresh".into(),
        name: Some("  Neu  ".into()),
        make_folder: true,
        trust: true,
    };
    let (made, untrusted) = setup
        .tabs
        .create(new, setup.dir.path(), &Origin::Local.asker())
        .unwrap();
    assert!(setup.dir.path().join("fresh").is_dir());
    assert_eq!(made.name, "Neu");
    assert!(made.trusted && untrusted.is_none());
    let missing = NewWorkspace {
        folder: "nowhere/deeper".into(),
        name: None,
        make_folder: true,
        trust: false,
    };
    assert!(matches!(
        setup.tabs.create(missing, setup.dir.path(), &Origin::Local.asker()),
        Err(Refusal::Refused(_))
    ));
}

#[test]
fn renaming_and_moving_name_the_revision_they_saw() {
    let setup = Setup::new("owned-revision");
    let a = setup.create(&setup.folder("a"));
    let b = setup.create(&setup.folder("b"));
    let seen = setup.tabs.list().revision;
    setup.tabs.rename(&a.id, "Erstes", seen).unwrap();
    assert_eq!(
        setup.tabs.rename(&b.id, "Zweites", seen),
        Err(Refusal::Stale(seen + 1)),
        "another client changed the list meanwhile"
    );
    let now = setup.tabs.list().revision;
    setup.tabs.move_to(&b.id, 0, now).unwrap();
    let names: Vec<String> = setup.tabs.list().workspaces.into_iter().map(|w| w.name).collect();
    assert_eq!(names, ["b", "Erstes"]);
    assert_eq!(setup.tabs.rename("unknown", "x", now), Err(Refusal::Stale(now + 1)));
    let last = setup.tabs.list().revision;
    assert_eq!(setup.tabs.rename("unknown", "x", last), Err(Refusal::Unknown));
    assert!(matches!(setup.tabs.rename(&a.id, "  ", last), Err(Refusal::Refused(_))));
}

#[test]
fn trust_is_the_servers_and_changes_the_list() {
    let setup = Setup::new("owned-trust");
    let app = setup.create(&setup.folder("app"));
    assert!(!app.trusted);
    let before = setup.tabs.list().revision;
    setup.tabs.set_trusted(&app.id, true, &Origin::Local.asker()).unwrap();
    let list = setup.tabs.list();
    assert!(list.workspaces[0].trusted && !list.workspaces[0].trusted_on_phone());
    assert_eq!(list.revision, before + 1);
    assert_eq!(setup.tabs.kept().order_folders(), std::slice::from_ref(&app.folder));
    setup
        .tabs
        .set_trusted(
            &app.id,
            true,
            &Asker::phone(ide_thread::actor::Actor::of(ide_thread::actor::PHONE)),
        )
        .unwrap();
    let list = setup.tabs.list();
    assert!(
        list.workspaces[0].trusted_on_phone(),
        "the Mac sees that the iPhone trusted it"
    );
    assert_eq!(list.revision, before + 2);
    setup.tabs.set_trusted(&app.id, false, &Origin::Local.asker()).unwrap();
    let entry = &setup.tabs.list().workspaces[0];
    assert!(!entry.trusted && !entry.trusted_on_phone());
    assert_eq!(
        setup.tabs.set_trusted("unknown", true, &Origin::Local.asker()),
        Err(Refusal::Unknown)
    );
}

#[test]
fn a_home_folder_is_never_trusted_but_runs_new_work_once_the_user_says_so() {
    let setup = Setup::new("owned-home");
    let home = std::fs::canonicalize(ide_core::home()).unwrap();
    let entry = setup.create(&home);
    let runs = || setup.tabs.find(&entry.id).unwrap().runs();
    assert!(!runs());
    let before = setup.tabs.list().revision;
    setup.tabs.set_trusted(&entry.id, true, &Origin::Local.asker()).unwrap();
    assert!(runs());
    assert!(
        !setup.tabs.list().workspaces[0].trusted,
        "its hooks and settings stay without trust (E22)"
    );
    assert_eq!(setup.tabs.list().revision, before + 1, "the clients hear of it");
    let again = Tabs::default();
    again.use_trust(Arc::new(Remembered::default()));
    again.keep_in(setup.dir.path().join("server-state.json"));
    assert!(again.find(&entry.id).unwrap().runs(), "also after a restart");
    setup
        .tabs
        .set_trusted(&entry.id, false, &Origin::Local.asker())
        .unwrap();
    assert!(!runs());
    let new = NewWorkspace {
        folder: home,
        name: None,
        make_folder: false,
        trust: true,
    };
    let (_, untrusted) = setup
        .tabs
        .create(
            new,
            setup.dir.path(),
            &Asker::phone(ide_thread::actor::Actor::of(ide_thread::actor::PHONE)),
        )
        .unwrap();
    assert_eq!(untrusted, None);
    assert!(runs(), "as each client allows it");
}

#[test]
fn a_workspace_of_the_list_stays_without_client_tabs_or_orders_until_it_is_removed() {
    let setup = Setup::new("owned-stays");
    let app = setup.create(&setup.folder("app"));
    setup.tabs.client_gone(1);
    setup.tabs.prune(|_| false);
    assert_eq!(setup.tabs.list().workspaces.len(), 1);
    setup.tabs.remove(&app.id).unwrap();
    assert!(setup.tabs.list().workspaces.is_empty());
    assert!(
        setup.tabs.kept().workspaces.is_empty(),
        "nothing showed it, so nothing passing stays"
    );
    assert_eq!(setup.tabs.remove(&app.id), Err(Refusal::Unknown));
}

#[test]
fn a_report_updates_the_list_but_never_adds_to_it() {
    let setup = Setup::new("owned-report");
    let app = setup.create(&setup.folder("app"));
    let reported = |workspace: Option<&str>, folder: &Path, remote: Option<&str>| ReportedWorkspace {
        client: "local-1".into(),
        workspace: workspace.map(str::to_owned),
        folder: folder.to_path_buf(),
        name: "Anders".into(),
        remote: remote.map(str::to_owned),
        unsaved: vec![folder.join("a.rs")],
        ..ReportedWorkspace::default()
    };
    let report = Report {
        workspaces: vec![
            reported(Some(&app.id), &app.folder, None),
            reported(Some("gone"), Path::new("/w/gone"), None),
            reported(None, Path::new("/copies/remote"), Some("host")),
        ],
        companion: true,
        accounts: None,
    };
    let before = setup.tabs.list().revision;
    setup.tabs.report(1, report);
    let list = setup.tabs.list();
    assert_eq!(list.revision, before, "a report changes no name and adds nothing");
    assert_eq!(list.workspaces[0].name, "app");
    assert_eq!(setup.tabs.unsaved(&app.folder), Some(vec![app.folder.join("a.rs")]));
    let kept = setup.tabs.kept();
    let folders: Vec<&Path> = kept.workspaces.iter().map(|w| w.folder.as_path()).collect();
    assert_eq!(folders, [app.folder.as_path(), Path::new("/copies/remote")]);
    setup.tabs.client_gone(1);
    assert_eq!(
        setup.tabs.kept().workspaces.len(),
        1,
        "the passing remote entry went with its client"
    );
}

#[test]
fn a_tab_the_iphone_opens_lands_in_the_workspace_of_the_list() {
    let setup = Setup::new("owned-opened");
    let app = setup.create(&setup.folder("app"));
    let tab = Tab::new(Kind::Terminal, "zsh", Backing::Terminal(4), None, None);
    setup.tabs.opened(&app.folder, tab);
    let kept = setup.tabs.kept();
    assert_eq!(kept.workspaces.len(), 1);
    assert_eq!(kept.workspaces[0].tabs.len(), 1);
}

#[test]
fn an_older_file_gets_ids_once_per_folder_and_keeps_a_copy() {
    let dir = ide_core::testing::Scratch::new("owned-migrate");
    let file = dir.path().join("server-state.json");
    let older = r#"{"workspaces":[
        {"folder":"/w/app","name":"app","path":"/w/app","remote":null,"trusted":true,"runs_untrusted":false,"tabs":[]},
        {"folder":"/w/app","name":"twice","path":"/w/app","remote":null,"trusted":true,"runs_untrusted":false,"tabs":[]},
        {"folder":"/w/held","name":"held","path":"/w/held","remote":null,"trusted":false,"runs_untrusted":false,"held":["Mac"],"tabs":[]},
        {"folder":"/copies/r","name":"r","path":"r","remote":"host","trusted":true,"runs_untrusted":false,"tabs":[]}
    ],"companion":true}"#;
    std::fs::write(&file, older).unwrap();
    let tabs = Tabs::default();
    tabs.use_trust(Arc::new(Remembered::default()));
    tabs.keep_in(file.clone());
    let list = tabs.list();
    let names: Vec<&str> = list.workspaces.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["app", "held"]);
    assert!(list.workspaces.iter().all(|w| w.id.len() == 32));
    assert!(dir.path().join("server-state.v0.json").exists());

    let again = Tabs::default();
    again.use_trust(Arc::new(Remembered::default()));
    again.keep_in(file);
    assert_eq!(again.list(), list, "read back with the same ids, migrated once");
}

#[test]
fn a_damaged_file_is_put_aside_and_the_last_good_one_read() {
    let dir = ide_core::testing::Scratch::new("owned-damaged");
    let file = dir.path().join("server-state.json");
    let setup_tabs = Tabs::default();
    setup_tabs.use_trust(Arc::new(Remembered::default()));
    setup_tabs.keep_in(file.clone());
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).unwrap();
    let new = NewWorkspace {
        folder,
        name: None,
        make_folder: false,
        trust: false,
    };
    setup_tabs.create(new, dir.path(), &Origin::Local.asker()).unwrap();
    let good = Tabs::default();
    good.use_trust(Arc::new(Remembered::default()));
    good.keep_in(file.clone());
    let list = good.list();
    assert_eq!(list.workspaces.len(), 1);

    std::fs::write(&file, b"{\"version\":2,\"workspaces\":[").unwrap();
    let after = Tabs::default();
    after.use_trust(Arc::new(Remembered::default()));
    after.keep_in(file);
    assert_eq!(after.list(), list, "the backup of the last good start");
    let aside = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .any(|entry| entry.file_name().to_string_lossy().contains("damaged"));
    assert!(aside, "the damaged file is kept for a look");
}
