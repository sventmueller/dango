//! The files of a workspace (E255), folder by folder without what `.gitignore` leaves out; a file opens as text,
//! markdown set. A new file can be added to a folder of a trusted local workspace (E258); the code screen changes one
//! (E263).

use std::cell::RefCell;
use std::rc::Rc;

use ide_companion::{Detail, Entry, Listing, Workspace};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UIViewController};
use splat_i18n::t;

use crate::appearance::{ns, symbol};
use crate::code::CodeController;
use crate::files_model::{self, Folder, Opens, Refused};
use crate::list::{ListController, Row, Screen, Section};
use crate::preview::{Origin, PreviewController};
use crate::screen::{self, size};

#[derive(Clone)]
struct Files {
    folder: Folder,
    demo: bool,
    refused: Rc<RefCell<Refused>>,
}

/// The top folder of `workspace`; `then` opens a path below it, folder by folder, once each is read.
pub(crate) fn controller(
    mtm: MainThreadMarker,
    workspace: &Workspace,
    demo: bool,
    then: Option<&str>,
) -> Retained<ListController> {
    open_folder(mtm, Folder::top(workspace), demo, then)
}

fn open_folder(mtm: MainThreadMarker, folder: Folder, demo: bool, then: Option<&str>) -> Retained<ListController> {
    let files = Files {
        folder,
        demo,
        refused: Rc::default(),
    };
    let list = ListController::new(mtm, files.folder.title(), files.clone());
    if files.folder.writable() {
        let add = list.hold(move |list| files.ask_name(list));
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

impl Screen for Files {
    fn load(&self, list: &ListController) {
        let me = self.clone();
        list.fetch(self.folder.want(), self.demo, move |list, found| match found {
            Ok(Detail::Folder(listing)) => me.show(list, &listing),
            other => list.fail(other),
        });
    }
}

impl Files {
    fn show(&self, list: &ListController, listing: &Listing) {
        let mtm = list.mtm();
        if let Some(why) = files_model::nothing(listing) {
            return list.nothing("folder", why, None);
        }
        let rows = listing.entries.iter().map(|entry| self.row(mtm, entry)).collect();
        list.show(vec![Section {
            rows,
            ..Section::default()
        }]);
        let Some(then) = list.take_then() else { return };
        if let Some((entry, rest)) = files_model::step(listing, &then) {
            list.push(&self.open(mtm, entry, rest), false);
        }
    }

    fn row(&self, mtm: MainThreadMarker, entry: &Entry) -> Row {
        let content = UIListContentConfiguration::valueCellConfiguration(mtm);
        content.setText(Some(&ns(&entry.name)));
        if entry.folder {
            symbol(&content, "folder.fill", &UIColor::tintColor());
        } else {
            symbol(
                &content,
                files_model::symbol(&entry.name),
                &UIColor::secondaryLabelColor(),
            );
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
        match self.folder.opens(entry) {
            Opens::Folder(folder) => open_folder(mtm, folder, self.demo, then).into_super().into_super(),
            Opens::Preview(want) => {
                PreviewController::new(mtm, &entry.name, Origin::Project(want, self.demo)).into_super()
            }
            Opens::Text(want) => CodeController::new(mtm, &entry.name, want, self.demo, Vec::new()).into_super(),
        }
    }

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
                let Some(list) = weak.load() else { return };
                let Some(name) = files_model::new_name(&name) else {
                    return screen::alert(
                        list.as_super().as_super(),
                        t("Datei nicht angelegt"),
                        t("Der Name darf nicht leer sein und keinen Schrägstrich enthalten."),
                    );
                };
                me.ask_text(&list, name.to_owned());
            },
        );
    }

    /// Asks for what new file `name` holds, then has the Mac create it and lists the folder again.
    fn ask_text(&self, list: &ListController, name: String) {
        let me = self.clone();
        let weak = objc2::rc::Weak::from(list);
        let writing = self.refused.borrow().writing(&name);
        let title = name.clone();
        crate::write_sheet::present_code(
            list.as_super().as_super(),
            (&title, t("Was soll in der Datei stehen?"), t("Anlegen")),
            writing,
            move |text| {
                let Some(list) = weak.load() else { return };
                let action = me.folder.create(&name, &text);
                screen::perform(&*list, action, me.demo, move |list: &ListController, created| {
                    me.refused.borrow_mut().answered(name, text, created);
                    if created {
                        list.reload(false);
                    }
                });
            },
        );
    }
}
