use std::sync::Arc;

use ide_companion::{Report, ReportedWorkspace};
use ide_core::testing::Scratch;
use ide_server_common::origin::Origin;
use ide_wire::{NewWorkspace, Reply};

use super::*;
use crate::folders::browse;
use crate::workspace_list::{Refusal, Remembered, Trust};
use crate::{Inserted, Tab, Tabs, place};

/// A server whose folder `data/central` is set apart, with every way there beside it.
struct Setup {
    dir: Scratch,
    tabs: Tabs,
    trust: Arc<Remembered>,
}

impl Setup {
    fn new(name: &str) -> Setup {
        let dir = Scratch::new(name);
        std::fs::create_dir_all(dir.path().join("data/central/notes")).unwrap();
        std::fs::create_dir_all(dir.path().join("project")).unwrap();
        let link = |to: &str, name: &str| std::os::unix::fs::symlink(dir.path().join(to), dir.path().join(name));
        link("data/central", "link").unwrap();
        link("data", "above").unwrap();
        link("link", "link-to-link").unwrap();
        let (tabs, trust) = (Tabs::default(), Arc::new(Remembered::default()));
        tabs.use_trust(Arc::<Remembered>::clone(&trust));
        tabs.keep_apart(&dir.path().join("data/central"));
        Setup { dir, tabs, trust }
    }

    fn ways(&self) -> Vec<PathBuf> {
        let mut ways = vec![
            "data/central",
            "data/central/",
            "data/./central",
            "project/../data/central",
            "missing/../data/central",
            "data/central/notes",
            "data/central/not-there/yet",
            "link",
            "link/notes",
            "link/not-there",
            "above/central",
            "link-to-link",
        ];
        if cfg!(target_os = "macos") {
            ways.extend(["data/Central", "DATA/CENTRAL/notes", "above/CENTRAL/not-there"]);
        }
        ways.into_iter().map(|way| self.dir.path().join(way)).collect()
    }

    fn create(&self, folder: &Path, make_folder: bool) -> Result<(), Refusal> {
        let new = NewWorkspace {
            folder: folder.to_path_buf(),
            name: None,
            make_folder,
            trust: true,
        };
        (self.tabs.create(new, self.dir.path(), &Origin::Local.asker())).map(|_| ())
    }
}

#[test]
fn every_spelling_and_link_of_the_folder_is_known() {
    let setup = Setup::new("apart-ways");
    for way in setup.ways() {
        assert!(setup.tabs.is_apart(&way), "{}", way.display());
    }
    let others = [
        "",
        "data",
        "data/central-2",
        "data/central/../other",
        "link/../project",
        "project",
    ];
    for other in others.map(|other| setup.dir.path().join(other)) {
        assert!(!setup.tabs.is_apart(&other), "{}", other.display());
    }
    assert!(
        !Tabs::default().is_apart(&setup.dir.path().join("link")),
        "none is set apart"
    );
}

#[test]
fn the_folder_stays_apart_while_it_is_gone() {
    let setup = Setup::new("apart-gone");
    std::fs::remove_dir_all(setup.dir.path().join("data/central")).unwrap();
    for way in ["data/central", "DATA/Central/notes", "above/central"] {
        assert!(setup.tabs.is_apart(&setup.dir.path().join(way)), "{way}");
    }
}

#[test]
fn no_way_makes_a_workspace_of_it_or_trusts_it() {
    let setup = Setup::new("apart-create");
    for way in setup.ways() {
        for make_folder in [false, true] {
            assert_eq!(
                setup.create(&way, make_folder),
                Err(Refusal::Refused(set_apart().to_owned())),
                "{}",
                way.display()
            );
        }
        setup.trust.trust(&way).unwrap();
        assert!(!setup.tabs.trusts(&way), "{}", way.display());
    }
    assert!(
        !setup.dir.path().join("data/central/not-there").exists(),
        "nothing was made in it"
    );
    assert!(setup.tabs.list().workspaces.is_empty());
    assert_eq!(setup.create(&setup.dir.path().join("project"), false), Ok(()));
}

#[test]
fn nothing_starts_in_it_and_no_tab_goes_into_it() {
    let setup = Setup::new("apart-start");
    for way in setup.ways() {
        assert!(!place::may_run_in(&setup.tabs, &way), "{}", way.display());
        for here in [true, false] {
            assert_eq!(
                place::trusted(&setup.tabs, &way, here),
                Err(set_apart()),
                "{}",
                way.display()
            );
        }
        let tab = Tab::kept_new(ide_companion::Kind::Terminal, "shell", None, None);
        assert!(setup.tabs.insert(&way, tab, None).is_err(), "{}", way.display());
    }
    assert!(setup.tabs.kept().workspaces.is_empty());
    let tab = Tab::kept_new(ide_companion::Kind::Terminal, "shell", None, None);
    let inserted = setup.tabs.insert(&setup.dir.path().join("project"), tab, None);
    assert!(matches!(inserted, Ok(Inserted::New(_))));
}

#[test]
fn a_window_that_shows_it_reports_nothing_of_it() {
    let setup = Setup::new("apart-report");
    let shown = |folder: PathBuf| ReportedWorkspace {
        folder,
        trusted: true,
        ..ReportedWorkspace::default()
    };
    let mut workspaces: Vec<_> = setup.ways().into_iter().map(shown).collect();
    workspaces.push(shown(setup.dir.path().join("project")));
    setup.tabs.report(
        1,
        Report {
            workspaces,
            companion: true,
            accounts: None,
        },
    );
    let kept = setup.tabs.kept();
    let folders: Vec<_> = kept.workspaces.iter().map(|workspace| &workspace.folder).collect();
    assert_eq!(folders, [&setup.dir.path().join("project")]);
}

#[test]
fn a_kept_state_that_names_it_loses_it_whenever_it_is_read() {
    let setup = Setup::new("apart-restore");
    let file = setup.dir.path().join("server-state.json");
    let entry = |id: &str, folder: &str| {
        serde_json::json!({
            "id": id, "folder": setup.dir.path().join(folder), "name": id, "path": folder,
            "remote": null, "trusted": true, "runs_untrusted": true, "orders": true, "tabs": [],
        })
    };
    let state = serde_json::json!({
        "version": crate::kept::VERSION,
        "workspaces": [entry("a", "link"), entry("b", "project"), entry("c", "data/central/notes")],
    });
    let ids = |tabs: &Tabs| -> Vec<String> { tabs.list().workspaces.into_iter().map(|w| w.id).collect() };
    std::fs::write(&file, state.to_string()).unwrap();
    setup.tabs.keep_in(file.clone());
    assert_eq!(ids(&setup.tabs), ["b"], "set apart before the state is read");

    std::fs::write(&file, state.to_string()).unwrap();
    let later = Tabs::default();
    later.use_trust(Arc::new(Remembered::default()));
    later.keep_in(file.clone());
    later.keep_apart(&setup.dir.path().join("data/central"));
    assert_eq!(ids(&later), ["b"], "and after");
    assert!(
        later
            .kept()
            .order_folders()
            .iter()
            .all(|folder| !later.is_apart(folder))
    );

    let again = Tabs::default();
    again.keep_in(file);
    assert_eq!(ids(&again), ["b"], "the file lost it as well");
}

#[test]
fn a_client_that_picks_a_folder_does_not_find_it() {
    let setup = Setup::new("apart-browse");
    let home = setup.dir.path();
    let Reply::Folders(data) = browse(&setup.tabs, home, Some(Path::new("data"))) else {
        panic!("no folders");
    };
    assert!(data.folders.is_empty(), "{:?}", data.folders);
    let Reply::Folders(top) = browse(&setup.tabs, home, None) else {
        panic!("no folders");
    };
    assert_eq!(top.folders, ["above", "data", "project"], "nor the links to it");
    for way in setup.ways() {
        assert!(
            matches!(browse(&setup.tabs, home, Some(&way)), Reply::Refused(_)),
            "{}",
            way.display()
        );
    }
}
