//! What an agent changed (E250): the checkpoints of its thread, newest first, with the files changed since each, a
//! file's diff on a tap, and going back to a checkpoint after a confirmation that names it. Only this screen offers
//! that; neither a notification nor the voice does.

use ide_companion::{Changes, Checkpoint, Detail, Want};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{NSObjectUIAccessibility, UIBarButtonItem, UIColor, UIListContentConfiguration, UIViewController};
use splat_i18n::t;

use crate::appearance::{ns, symbol};
use crate::changes_model::{self, Then};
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
        list.fetch(want, self.demo, move |list, found| match found {
            Ok(Detail::Changes(changes)) => me.show(list, &changes),
            other => list.fail(other),
        });
    }
}

impl ThreadChanges {
    fn show(&self, list: &ListController, changes: &Changes) {
        let mtm = list.mtm();
        if let Some((text, more)) = changes_model::nothing(changes) {
            return list.nothing("clock.arrow.circlepath", text, more);
        }
        list.show(
            changes
                .checkpoints
                .iter()
                .map(|c| self.checkpoint(mtm, list, c, &changes.head))
                .collect(),
        );
        let asked = list.take_then();
        match asked.and_then(|asked| changes_model::then(&asked, changes)) {
            Some(Then::Restore(newest)) => self.restore(list, newest, &changes.head),
            Some(Then::Diff(newest, file)) => list.push(&self.diff(mtm, newest, file), false),
            None => {}
        }
    }

    fn checkpoint(&self, mtm: MainThreadMarker, list: &ListController, checkpoint: &Checkpoint, head: &str) -> Section {
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        content.setText(Some(&ns(&checkpoint.title)));
        content.textProperties().setNumberOfLines(3);
        content.setSecondaryText(Some(&ns(&changes_model::files(checkpoint))));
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
        let want = changes_model::diff(&self.session, checkpoint, file);
        CodeController::new(mtm, split_path(file).0, want, self.demo, Vec::new()).into_super()
    }

    fn restore(&self, list: &ListController, checkpoint: &Checkpoint, head: &str) {
        let action = changes_model::restore(&self.session, checkpoint, head);
        let demo = self.demo;
        screen::confirm(
            list,
            t("Auf diesen Stand zurücksetzen?"),
            &changes_model::warning(checkpoint),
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
