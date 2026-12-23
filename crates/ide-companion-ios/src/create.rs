//! Making a workspace on a server from the iPhone (docs/phase-25.md, E388), one step after the other: the folder,
//! picked folder by folder below the server's home folder or made new, then the workspace's name, then whether to
//! trust the folder, which Face ID or the device code confirms.

use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Action, Detail, FolderList, Want, Workspace};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIColor, UIListContentConfiguration,
    UITextField, UIViewController,
};
use splat_i18n::{t, tf};

use crate::appearance::{guarded, ns, symbol};
use crate::list::{ListController, Row, Screen, Section};
use crate::screen;

/// The server a workspace is made on.
#[derive(Clone)]
pub(crate) struct Server {
    /// The id that names the server itself, [`ide_companion::server_target`].
    pub(crate) target: String,
    pub(crate) demo: bool,
}

/// One folder of the server to pick from, its home folder for `None`.
#[derive(Clone)]
struct Pick {
    server: Server,
    folder: Option<String>,
}

/// What the steps after the folder carry on.
#[derive(Clone)]
struct Making {
    server: Server,
    folder: String,
    make_folder: bool,
    name: String,
}

/// The first step: the server's home folder to pick a folder below.
pub(crate) fn start(from: &UIViewController, server: Server) {
    let Some(navigation) = from.navigationController() else {
        return;
    };
    let pick = Pick { server, folder: None };
    navigation.pushViewController_animated(&folder_screen(from.mtm(), pick, t("Ordner wählen")), true);
}

fn folder_screen(mtm: MainThreadMarker, pick: Pick, title: &str) -> Retained<UIViewController> {
    let list = ListController::new(mtm, title, pick);
    list.into_super().into_super()
}

impl Screen for Pick {
    fn load(&self, list: &ListController) {
        let me = self.clone();
        let want = Want::Folders {
            server: self.server.target.clone(),
            folder: self.folder.clone(),
        };
        screen::load(
            list,
            list.mtm(),
            want,
            self.server.demo,
            move |list: &ListController, found| match found {
                Ok(Detail::Folders(folders)) => me.show(list, &folders),
                Ok(_) => list.fail(t("Die Antwort des Servers ließ sich nicht lesen.")),
                Err(why) => list.fail(&why),
            },
        );
    }
}

impl Pick {
    fn show(&self, list: &ListController, folders: &FolderList) {
        let mtm = list.mtm();
        list.setTitle(Some(&ns(&folders.shown)));
        let here = self.making(&folders.folder, false);
        let place = list.hold(move |list| name_step(list, here.clone()));
        list.navigationItem()
            .setRightBarButtonItem(Some(&screen::bar_item(mtm, t("Hier anlegen"), None, true, place)));
        let new = UIListContentConfiguration::cellConfiguration(mtm);
        new.setText(Some(&ns(t("Neuer Ordner …"))));
        new.textProperties().setColor(&UIColor::tintColor());
        symbol(&new, "folder.badge.plus", &UIColor::tintColor());
        let me = self.clone();
        let inside = folders.folder.clone();
        let mut new = Row::plain(new);
        new.tap = Some(std::rc::Rc::new(move |list: &ListController| {
            me.ask_folder(list, &inside)
        }));
        let rows: Vec<Row> = (folders.folders.iter())
            .map(|name| self.row(mtm, &join(&folders.folder, name), name))
            .collect();
        let footer = rows.is_empty().then(|| t("Keine Unterordner").to_owned());
        list.show(vec![
            Section {
                rows: vec![new],
                ..Section::default()
            },
            Section {
                footer,
                rows,
                ..Section::default()
            },
        ]);
    }

    fn row(&self, mtm: MainThreadMarker, path: &str, name: &str) -> Row {
        let content = UIListContentConfiguration::cellConfiguration(mtm);
        content.setText(Some(&ns(name)));
        symbol(&content, "folder.fill", &UIColor::tintColor());
        let next = Pick {
            server: self.server.clone(),
            folder: Some(path.to_owned()),
        };
        let name = name.to_owned();
        Row::opening(content, move |list| {
            Some(folder_screen(list.mtm(), next.clone(), &name))
        })
    }

    fn making(&self, folder: &str, make_folder: bool) -> Making {
        Making {
            server: self.server.clone(),
            folder: folder.to_owned(),
            make_folder,
            name: last_part(folder).to_owned(),
        }
    }

    /// Asks for the name of a new folder inside `inside`, which the workspace is made in.
    fn ask_folder(&self, list: &ListController, inside: &str) {
        let me = self.clone();
        let inside = inside.to_owned();
        let weak = Weak::from(list);
        crate::ui_helpers::ask_line(
            list,
            t("Neuer Ordner"),
            t("Der Server legt ihn an, wenn er den Arbeitsbereich anlegt."),
            t("Name"),
            t("Weiter"),
            move |name| {
                let name = name.trim();
                let Some(list) = weak.load() else { return };
                if name.is_empty() || name.contains('/') || name.starts_with('.') {
                    return screen::alert(&list, t("Nicht ausgeführt"), t("Der Name taugt nicht als Ordnername."));
                }
                name_step(&list, me.making(&join(&inside, name), true));
            },
        );
    }
}

/// The second step: the workspace's name, the folder's at first.
fn name_step(from: &UIViewController, making: Making) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Name des Arbeitsbereichs"))),
        Some(&ns(&tf(
            "Die Geräte zeigen den Arbeitsbereich in {} unter diesem Namen.",
            &[&making.folder],
        ))),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    let name = making.name.clone();
    let setup = RcBlock::new(move |field: NonNull<UITextField>| {
        // SAFETY: UIKit passes the alert's new text field, valid for the call.
        let field = unsafe { field.as_ref() };
        field.setText(Some(&ns(&name)));
        field.setClearButtonMode(objc2_ui_kit::UITextFieldViewMode::WhileEditing);
    });
    alert.addTextFieldWithConfigurationHandler(Some(&setup));
    let weak_alert = Weak::from(&*alert);
    let weak_from = Weak::from(from);
    let next = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        let typed = (weak_alert.load())
            .and_then(|alert| alert.textFields())
            .and_then(|fields| fields.firstObject())
            .and_then(|field| field.text())
            .map(|text| text.to_string().trim().to_owned())
            .unwrap_or_default();
        let Some(from) = weak_from.load() else { return };
        let mut making = making.clone();
        if !typed.is_empty() {
            making.name = typed;
        }
        guarded((), || trust_step(&from, making));
    });
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Abbrechen"))),
        UIAlertActionStyle::Cancel,
        None,
        mtm,
    ));
    let go = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Weiter"))),
        UIAlertActionStyle::Default,
        Some(&next),
        mtm,
    );
    alert.addAction(&go);
    alert.setPreferredAction(Some(&go));
    from.presentViewController_animated_completion(&alert, true, None);
}

/// What agents and the Software Factory may do in a trusted folder, which the trust question explains.
pub(crate) fn trust_text() -> &'static str {
    t(
        "Agenten und die Software Factory führen dann Code des Projekts auf dem Server aus, etwa Builds, Tests und Hooks. Vertraue nur Ordnern, deren Inhalt du kennst.",
    )
}

/// The third step: whether to trust the folder, confirmed by the owner, then the workspace is made.
fn trust_step(from: &UIViewController, making: Making) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Diesem Ordner vertrauen?"))),
        Some(&ns(trust_text())),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    let weak = Weak::from(from);
    let choice = |trust: bool| {
        let weak = weak.clone();
        let making = making.clone();
        RcBlock::new(move |_: NonNull<UIAlertAction>| {
            let Some(from) = weak.load() else { return };
            let making = making.clone();
            guarded((), || {
                if trust {
                    let demo = making.server.demo;
                    confirm_owner(&*from, demo, move |from| create(from, making, true));
                } else {
                    create(&from, making, false);
                }
            });
        })
    };
    let trusted = choice(true);
    let untrusted = choice(false);
    let trust = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Vertrauen"))),
        UIAlertActionStyle::Default,
        Some(&trusted),
        mtm,
    );
    alert.addAction(&trust);
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Ohne Vertrauen anlegen"))),
        UIAlertActionStyle::Default,
        Some(&untrusted),
        mtm,
    ));
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Abbrechen"))),
        UIAlertActionStyle::Cancel,
        None,
        mtm,
    ));
    alert.setPreferredAction(Some(&trust));
    from.presentViewController_animated_completion(&alert, true, None);
}

/// Has the owner confirm with Face ID, Touch ID or the device code that a server may run a project's code, then runs
/// `then` with `from`; the demo needs no confirmation.
pub(crate) fn confirm_owner<C: objc2::Message + AsRef<UIViewController> + 'static>(
    from: &C,
    demo: bool,
    then: impl FnOnce(&C) + 'static,
) {
    if demo {
        return then(from);
    }
    let weak = Weak::from(from);
    crate::auth::confirm(
        from.as_ref().mtm(),
        t("Code des Projekts auf dem Server ausführen lassen"),
        move |_, done| {
            let Some(from) = weak.load() else { return };
            match done {
                Ok(()) => then(&from),
                Err(crate::auth::Unconfirmed::CalledOff) => {}
                Err(crate::auth::Unconfirmed::Failed(why)) => screen::alert(from.as_ref(), t("Nicht bestätigt"), &why),
            }
        },
    );
}

/// Has the server make the workspace, and goes back to the list of workspaces, which reads it again.
fn create(from: &UIViewController, making: Making, trust: bool) {
    let action = Action::CreateWorkspace {
        server: making.server.target.clone(),
        folder: making.folder.clone(),
        name: Some(making.name.clone()),
        make_folder: making.make_folder,
        trust,
    };
    screen::perform(from, action, making.server.demo, |from, done| {
        if !done {
            return;
        }
        crate::signals::announce();
        if let Some(navigation) = from.navigationController() {
            navigation.popToRootViewControllerAnimated(true);
        }
    });
}

fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

fn last_part(folder: &str) -> &str {
    folder.trim_end_matches('/').rsplit('/').next().unwrap_or(folder)
}

/// Asks whether to trust `workspace`'s folder and has the owner confirm it, then has its server trust it.
pub(crate) fn ask_trust(from: &UIViewController, workspace: &Workspace, demo: bool) {
    let shown = workspace.clone();
    let weak = Weak::from(from);
    let alert_title = tf("„{}“ vertrauen?", &[&workspace.name]);
    screen::confirm(from, &alert_title, trust_text(), t("Vertrauen"), false, move || {
        let Some(from) = weak.load() else { return };
        let shown = shown.clone();
        confirm_owner(&*from, demo, move |from| {
            let action = Action::TrustWorkspace {
                workspace: shown.id.clone(),
                trusted: true,
            };
            screen::perform(from, action, demo, |_, done| {
                if done {
                    crate::signals::announce();
                }
            });
        });
    });
}
