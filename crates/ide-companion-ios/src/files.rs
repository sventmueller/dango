//! The files of a workspace (E255), folder by folder without what `.gitignore` leaves out; a file opens as text,
//! markdown set. A new file can be added to a folder of a trusted local workspace (E258); the code screen changes one
//! (E263).

use ide_companion::{Action, Detail, Entry, Listing, Want, Workspace};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UIViewController};
use splat_i18n::t;

use crate::appearance::{ns, symbol};
use crate::code::CodeController;
use crate::list::{ListController, Row, Screen, Section};
use crate::preview::PreviewController;
use crate::screen::{self, size, split_path};

#[derive(Clone)]
struct Folder {
    workspace: String,
    /// The folder's path in the project, `""` for the project's folder.
    path: String,
    demo: bool,
    /// New files may be created: the Mac trusts the folder and it is no remote workspace's copy.
    writable: bool,
}

/// The top folder of `workspace`; `then` opens a path below it, folder by folder, once each is read.
pub(crate) fn controller(
    mtm: MainThreadMarker,
    workspace: &Workspace,
    demo: bool,
    then: Option<&str>,
) -> Retained<ListController> {
    let folder = Folder {
        workspace: workspace.id.clone(),
        path: String::new(),
        demo,
        writable: workspace.trusted && workspace.remote.is_none(),
    };
    open_folder(mtm, folder, then)
}

fn open_folder(mtm: MainThreadMarker, folder: Folder, then: Option<&str>) -> Retained<ListController> {
    let path = folder.path.clone();
    let title = if path.is_empty() {
        t("Dateien")
    } else {
        split_path(&path).0
    };
    let writable = folder.writable;
    let list = ListController::new(mtm, title, folder.clone());
    if writable {
        let add = list.hold(move |list| folder.ask_name(list));
        list.navigationItem().setRightBarButtonItem(Some(&screen::bar_item(
            mtm,
            t("Neue Datei"),
            Some("doc.badge.plus"),
            false,
            add,
        )));
    }
    if let Some(then) = then.filter(|t| !t.is_empty()) {
        list.then(then);
    }
    list
}

impl Screen for Folder {
    fn load(&self, list: &ListController) {
        let me = self.clone();
        let want = Want::Folder {
            workspace: self.workspace.clone(),
            path: self.path.clone(),
        };
        screen::load(
            list,
            list.mtm(),
            want,
            self.demo,
            move |list: &ListController, found| match found {
                Ok(Detail::Folder(listing)) => me.show(list, &listing),
                Ok(_) => list.fail(t("Die Antwort des Macs ließ sich nicht lesen.")),
                Err(why) => list.fail(&why),
            },
        );
    }
}

impl Folder {
    fn show(&self, list: &ListController, listing: &Listing) {
        let mtm = list.mtm();
        if let Some(reason) = &listing.reason {
            return list.nothing("folder", reason, None);
        }
        if listing.entries.is_empty() {
            return list.nothing("folder", t("Leerer Ordner"), None);
        }
        let rows = listing.entries.iter().map(|entry| self.row(mtm, entry)).collect();
        list.show(vec![Section {
            rows,
            ..Section::default()
        }]);
        let Some(then) = list.take_then() else { return };
        let (first, rest) = then
            .split_once('/')
            .map_or((then.as_str(), None), |(f, r)| (f, Some(r)));
        if let Some(entry) = listing.entries.iter().find(|e| e.name == first) {
            list.push(&self.open(mtm, entry, rest), false);
        }
    }

    fn row(&self, mtm: MainThreadMarker, entry: &Entry) -> Row {
        let content = UIListContentConfiguration::valueCellConfiguration(mtm);
        content.setText(Some(&ns(&entry.name)));
        if entry.folder {
            symbol(&content, "folder.fill", &UIColor::tintColor());
        } else {
            let name = if is_markdown(&entry.name) {
                "doc.richtext"
            } else {
                "doc.text"
            };
            symbol(&content, name, &UIColor::secondaryLabelColor());
            if let Some(bytes) = entry.size {
                content.setSecondaryText(Some(&ns(&size(bytes))));
            }
        }
        let me = self.clone();
        let entry = entry.clone();
        Row::opening(content, move |list| Some(me.open(list.mtm(), &entry, None)))
    }

    /// The screen of `entry`, a folder's opening `then` below it.
    fn open(&self, mtm: MainThreadMarker, entry: &Entry, then: Option<&str>) -> Retained<UIViewController> {
        let path = if self.path.is_empty() {
            entry.name.clone()
        } else {
            format!("{}/{}", self.path, entry.name)
        };
        if entry.folder {
            let folder = Folder { path, ..self.clone() };
            return open_folder(mtm, folder, then).into_super().into_super();
        }
        if ide_companion::previewable(&entry.name) {
            let want = Want::Preview {
                workspace: self.workspace.clone(),
                path,
            };
            return PreviewController::new(mtm, &entry.name, want, self.demo).into_super();
        }
        let want = Want::File {
            workspace: self.workspace.clone(),
            path,
        };
        CodeController::new(mtm, &entry.name, want, self.demo, Vec::new()).into_super()
    }
}

impl Folder {
    /// Asks for the new file's name, then for what it holds.
    fn ask_name(&self, list: &ListController) {
        let me = self.clone();
        let weak = objc2::rc::Weak::from(list);
        crate::ui_helpers::ask_line(
            list.as_super().as_super(),
            t("Neue Datei"),
            t("Legt die Datei in diesem Ordner an."),
            t("Dateiname"),
            t("Weiter"),
            move |name| {
                let name = name.trim().to_owned();
                let Some(list) = weak.load() else { return };
                if name.is_empty() || name.contains('/') {
                    return screen::alert(
                        list.as_super().as_super(),
                        t("Datei nicht angelegt"),
                        t("Der Name darf nicht leer sein und keinen Schrägstrich enthalten."),
                    );
                }
                me.ask_text(&list, name);
            },
        );
    }

    /// Asks for what new file `name` holds, then has the Mac create it and lists the folder again.
    fn ask_text(&self, list: &ListController, name: String) {
        let path = if self.path.is_empty() {
            name.clone()
        } else {
            format!("{}/{name}", self.path)
        };
        let workspace = self.workspace.clone();
        let demo = self.demo;
        let weak = objc2::rc::Weak::from(list);
        crate::write_sheet::present_code(
            list.as_super().as_super(),
            (&name, t("Was soll in der Datei stehen?"), t("Anlegen")),
            "",
            move |mut text| {
                let Some(list) = weak.load() else { return };
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                let action = Action::CreateFile { workspace, path, text };
                screen::perform(&*list, action, demo, |list: &ListController, ok| {
                    if ok {
                        list.reload(false);
                    }
                });
            },
        );
    }
}

fn is_markdown(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".md")
}
