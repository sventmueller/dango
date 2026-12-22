//! What an agent changed (E250): the checkpoints of its thread, newest first, with the files changed since each, a
//! file's diff on a tap, and going back to a checkpoint after a confirmation that names it. Only this screen offers
//! that; neither a notification nor the voice does.

use ide_companion::{Action, Changes, Checkpoint, Detail, Want};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{NSObjectUIAccessibility, UIBarButtonItem, UIColor, UIListContentConfiguration, UIViewController};
use splat_i18n::{t, tf};

use crate::appearance::{ns, symbol};
use crate::code::CodeController;
use crate::list::{ListController, Row, Screen, Section};
use crate::screen::{self, ago, split_path};

#[derive(Clone)]
struct ThreadChanges {
    session: String,
    demo: bool,
}

/// The navigation bar button of `thread` that opens its changes.
pub(crate) fn item(thread: &UIViewController, session: &str, demo: bool) -> Retained<UIBarButtonItem> {
    let mtm = thread.mtm();
    let weak = Weak::from(thread);
    let session = session.to_owned();
    let item = screen::bar_item(
        mtm,
        t("Änderungen"),
        Some("plus.forwardslash.minus"),
        false,
        move || {
            if let Some(thread) = weak.load()
                && let Some(navigation) = thread.navigationController()
            {
                navigation.pushViewController_animated(&controller(thread.mtm(), &session, demo, None), true);
            }
        },
    );
    item.setAccessibilityLabel(Some(&ns(t("Änderungen"))), mtm);
    item
}

/// The changes of agent thread `session`; `then` opens a file of the newest checkpoint, or `restore` asks to go back
/// to it, once the checkpoints are read.
pub(crate) fn controller(
    mtm: MainThreadMarker,
    session: &str,
    demo: bool,
    then: Option<&str>,
) -> Retained<ListController> {
    let changes = ThreadChanges {
        session: session.to_owned(),
        demo,
    };
    let list = ListController::new(mtm, t("Änderungen"), changes);
    if let Some(then) = then {
        list.then(then);
    }
    list
}

impl Screen for ThreadChanges {
    fn load(&self, list: &ListController) {
        let me = self.clone();
        let want = Want::Changes {
            session: self.session.clone(),
        };
        screen::load(
            list,
            list.mtm(),
            want,
            self.demo,
            move |list: &ListController, found| match found {
                Ok(Detail::Changes(changes)) => me.show(list, &changes),
                Ok(_) => list.fail(t("Die Antwort des Macs ließ sich nicht lesen.")),
                Err(why) => list.fail(&why),
            },
        );
    }
}

impl ThreadChanges {
    fn show(&self, list: &ListController, changes: &Changes) {
        let mtm = list.mtm();
        if let Some(reason) = &changes.reason {
            return list.nothing("clock.arrow.circlepath", reason, None);
        }
        if changes.checkpoints.is_empty() {
            return list.nothing(
                "clock.arrow.circlepath",
                t("Keine Checkpoints"),
                Some(t("Vor jedem Prompt wird der Stand des Projekts festgehalten.")),
            );
        }
        list.show(
            changes
                .checkpoints
                .iter()
                .map(|c| self.checkpoint(mtm, list, c, &changes.head))
                .collect(),
        );
        let Some(then) = list.take_then() else { return };
        let Some(newest) = changes.checkpoints.first() else {
            return;
        };
        if then == "restore" {
            self.restore(list, newest, &changes.head);
        } else if newest.files.iter().any(|f| f.path == then) {
            list.push(&self.diff(mtm, newest, &then), false);
        }
    }

    fn checkpoint(&self, mtm: MainThreadMarker, list: &ListController, checkpoint: &Checkpoint, head: &str) -> Section {
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        content.setText(Some(&ns(&checkpoint.title)));
        content.textProperties().setNumberOfLines(3);
        let files = match checkpoint.files.len() {
            1 => t("1 Datei geändert").to_owned(),
            n => tf("{} Dateien geändert", &[&n.to_string()]),
        };
        content.setSecondaryText(Some(&ns(&files)));
        content
            .secondaryTextProperties()
            .setColor(&UIColor::secondaryLabelColor());
        symbol(&content, "clock.arrow.circlepath", &UIColor::secondaryLabelColor());
        let mut row = Row::plain(content);
        let (me, seen, head_seen) = (self.clone(), checkpoint.clone(), head.to_owned());
        row.swipes.push(screen::swipe(
            mtm,
            t("Zurücksetzen"),
            "arrow.uturn.backward",
            &UIColor::systemRedColor(),
            list.hold(move |list| me.restore(list, &seen, &head_seen)),
        ));
        let (me, seen, head_seen) = (self.clone(), checkpoint.clone(), head.to_owned());
        row.menu.push(screen::destructive(
            mtm,
            t("Auf diesen Stand zurücksetzen"),
            "arrow.uturn.backward",
            list.hold(move |list| me.restore(list, &seen, &head_seen)),
        ));
        let mut rows = vec![row];
        for file in &checkpoint.files {
            let (me, seen, path) = (self.clone(), checkpoint.clone(), file.path.clone());
            rows.push(Row::file(mtm, file, move |list| {
                Some(me.diff(list.mtm(), &seen, &path))
            }));
        }
        Section {
            header: checkpoint.at.map(ago),
            footer: None,
            rows,
        }
    }

    fn diff(&self, mtm: MainThreadMarker, checkpoint: &Checkpoint, file: &str) -> Retained<UIViewController> {
        let want = Want::CheckpointDiff {
            session: self.session.clone(),
            checkpoint: checkpoint.id.clone(),
            file: file.to_owned(),
        };
        CodeController::new(mtm, split_path(file).0, want, self.demo, Vec::new()).into_super()
    }

    fn restore(&self, list: &ListController, checkpoint: &Checkpoint, head: &str) {
        let action = Action::Restore {
            session: self.session.clone(),
            checkpoint: checkpoint.id.clone(),
            head: head.to_owned(),
        };
        let demo = self.demo;
        screen::confirm(
            list,
            t("Auf diesen Stand zurücksetzen?"),
            &tf(
                "Das Projekt kehrt zum Stand vor „{}“ zurück. Was danach geändert wurde, geht verloren.",
                &[&checkpoint.title],
            ),
            t("Zurücksetzen"),
            true,
            list.hold(move |list| {
                screen::perform(list, action.clone(), demo, |list: &ListController, ok| {
                    if ok {
                        list.reload(false);
                    }
                });
            }),
        );
    }
}
