use ide_wire::FolderList;

use super::*;

fn picker(cx: std::rc::Weak<AppContext>) -> Picker {
    Picker {
        cx,
        key: "dev@one".into(),
        way: Way::Workspace(Weak::default()),
    }
}

#[test]
fn the_sheet_shows_the_folders_the_server_gave() {
    let list = FolderList {
        folder: PathBuf::from("/home/dev"),
        shown: "~".into(),
        parent: None,
        folders: vec!["src".into(), "work".into()],
    };
    assert_eq!(
        folders(Ok(Reply::Folders(list))),
        Some(Folders {
            folder: PathBuf::from("/home/dev"),
            shown: "~".into(),
            parent: None,
            folders: vec!["src".into(), "work".into()],
        })
    );
}

#[test]
fn without_the_servers_folders_the_sheet_shows_none() {
    assert!(folders(Ok(Reply::Done)).is_none(), "an answer of another call");
    assert!(folders(Err(Failure::Refused("no".into()))).is_none());
}

#[test]
fn a_sheet_outliving_the_app_asks_and_makes_nothing() {
    let picker = picker(std::rc::Weak::new());
    let asked = Rc::new(std::cell::Cell::new(false));
    let heard = Rc::clone(&asked);
    picker.load(None, Box::new(move |_| heard.set(true)));
    assert!(!asked.get());
    picker.chosen(PathBuf::from("/srv/new"), true);
    picker.closed();
}

#[test]
fn closing_a_sheet_the_app_no_longer_keeps_changes_nothing() {
    let cx = Rc::new(AppContext::default());
    picker(Rc::downgrade(&cx)).closed();
    assert!(cx.server_browsing().0.borrow().is_none());
}
