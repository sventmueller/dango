//! The Git screen of a workspace (E252): its branch and upstream, the files changed in its working copy with their
//! diffs, a commit of all of them and a push after a confirmation that names the branch and the commits.

mod commit;

use ide_companion::{Detail, FileChange, GitView, Want, Workspace};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UIBarButtonItem, UIColor, UIListContentConfiguration, UIViewController};
use splat_i18n::{t, tf};

use crate::code::CodeController;
use crate::list::{ListController, Row, Screen, Section};
use crate::look::ns;
use crate::screen::{self, split_path};

#[derive(Clone)]
struct Git {
    workspace: String,
    demo: bool,
}

/// The Git screen of `workspace`; `then` opens `commit`, `push` or a file's diff once the branch is read.
pub(crate) fn controller(
    mtm: MainThreadMarker,
    workspace: &Workspace,
    demo: bool,
    then: Option<&str>,
) -> Retained<ListController> {
    let git = Git {
        workspace: workspace.id.clone(),
        demo,
    };
    let list = ListController::new(mtm, t("Git"), git);
    if let Some(then) = then {
        list.then(then);
    }
    list
}

impl Screen for Git {
    fn load(&self, list: &ListController) {
        let me = self.clone();
        let want = Want::Git {
            workspace: self.workspace.clone(),
        };
        screen::load(
            list,
            list.mtm(),
            want,
            self.demo,
            move |list: &ListController, found| match found {
                Ok(Detail::Git(view)) => me.show(list, &view),
                Ok(_) => list.fail(t("Die Antwort des Macs ließ sich nicht lesen.")),
                Err(why) => {
                    list.navigationItem().setRightBarButtonItem(None);
                    list.set_tools(Vec::new());
                    list.fail(&why);
                }
            },
        );
    }
}

impl Git {
    fn show(&self, list: &ListController, view: &GitView) {
        let mtm = list.mtm();
        if let Some(reason) = &view.reason {
            list.navigationItem().setRightBarButtonItem(None);
            list.set_tools(Vec::new());
            return list.nothing(crate::look::GIT_SYMBOL, reason, None);
        }
        list.show(vec![self.branch(mtm, view), self.files(mtm, view)]);
        let commit = self.clone();
        let seen = view.clone();
        let item = screen::bar_item(
            mtm,
            t("Commit"),
            None,
            false,
            list.hold(move |list| commit.commit(list, &seen)),
        );
        item.setEnabled(view.trusted && !view.files.is_empty());
        list.navigationItem().setRightBarButtonItem(Some(&item));
        list.set_tools(self.push_tools(list, view));
        match list.take_then().as_deref() {
            Some("commit") => {
                if item.isEnabled() {
                    self.commit(list, view);
                }
            }
            Some("push") => {
                if view.trusted && view.ahead > 0 {
                    self.push(list, view);
                }
            }
            Some(file) => {
                if let Some(next) = self.diff(mtm, file) {
                    list.push(&next, false);
                }
            }
            None => {}
        }
    }

    fn branch(&self, mtm: MainThreadMarker, view: &GitView) -> Section {
        let mut rows = vec![value(
            mtm,
            t("Branch"),
            view.branch.as_deref().unwrap_or(t("Losgelöster HEAD")),
        )];
        if let Some(upstream) = &view.upstream {
            rows.push(value(mtm, t("Upstream"), upstream));
            let distance = if view.ahead == 0 && view.behind == 0 {
                t("Auf dem Stand").to_owned()
            } else {
                tf(
                    "{} voraus · {} zurück",
                    &[&view.ahead.to_string(), &view.behind.to_string()],
                )
            };
            rows.push(value(mtm, t("Commits"), &distance));
        }
        Section {
            rows,
            ..Section::default()
        }
    }

    fn files(&self, mtm: MainThreadMarker, view: &GitView) -> Section {
        let mut rows: Vec<Row> = view.files.iter().map(|file| self.file_row(mtm, file)).collect();
        if rows.is_empty() {
            let content = UIListContentConfiguration::cellConfiguration(mtm);
            content.setText(Some(&ns(t("Keine Änderungen"))));
            content.textProperties().setColor(&UIColor::secondaryLabelColor());
            rows.push(Row::plain(content));
        }
        Section {
            header: Some(t("Änderungen").to_owned()),
            footer: (!view.trusted)
                .then(|| t("Commit und Push gehen nur in einem Ordner, dem du auf dem Mac vertraust.").to_owned()),
            rows,
        }
    }

    fn file_row(&self, mtm: MainThreadMarker, file: &FileChange) -> Row {
        let me = self.clone();
        let path = file.path.clone();
        Row::file(mtm, file, move |list| me.diff(list.mtm(), &path))
    }

    fn diff(&self, mtm: MainThreadMarker, file: &str) -> Option<Retained<UIViewController>> {
        let want = Want::WorkingDiff {
            workspace: self.workspace.clone(),
            file: file.to_owned(),
        };
        let title = split_path(file).0;
        Some(CodeController::new(mtm, title, want, self.demo, Vec::new()).into_super())
    }

    fn push_tools(&self, list: &ListController, view: &GitView) -> Vec<Retained<UIBarButtonItem>> {
        if view.ahead == 0 || view.upstream.is_none() {
            return Vec::new();
        }
        let mtm = list.mtm();
        let title = if view.ahead == 1 {
            t("1 Commit pushen").to_owned()
        } else {
            tf("{} Commits pushen", &[&view.ahead.to_string()])
        };
        let me = self.clone();
        let seen = view.clone();
        let push = screen::bar_item(mtm, &title, None, true, list.hold(move |list| me.push(list, &seen)));
        push.setEnabled(view.trusted);
        vec![
            UIBarButtonItem::flexibleSpaceItem(mtm),
            push,
            UIBarButtonItem::flexibleSpaceItem(mtm),
        ]
    }

    fn push(&self, list: &ListController, view: &GitView) {
        let branch = view.branch.as_deref().unwrap_or("HEAD");
        let upstream = view.upstream.as_deref().unwrap_or("");
        let message = if view.ahead == 1 {
            tf("1 Commit von „{}“ geht nach {}.", &[branch, upstream])
        } else {
            tf(
                "{} Commits von „{}“ gehen nach {}.",
                &[&view.ahead.to_string(), branch, upstream],
            )
        };
        let action = ide_companion::Action::Push {
            workspace: self.workspace.clone(),
            head: view.head.clone(),
        };
        let demo = self.demo;
        screen::confirm(
            list,
            &tf("„{}“ pushen?", &[branch]),
            &message,
            t("Pushen"),
            false,
            list.hold(move |list| {
                screen::perform(list, action.clone(), demo, |list: &ListController, ok| {
                    if ok {
                        list.reload(false);
                    }
                });
            }),
        );
    }

    fn commit(&self, list: &ListController, view: &GitView) {
        let files = view.files.len();
        let summary = match (&view.branch, files) {
            (Some(branch), 1) => tf("1 Änderung auf {}", &[branch]),
            (Some(branch), n) => tf("{} Änderungen auf {}", &[&n.to_string(), branch]),
            (None, 1) => t("1 Änderung").to_owned(),
            (None, n) => tf("{} Änderungen", &[&n.to_string()]),
        };
        let action = commit::Draft {
            workspace: self.workspace.clone(),
            head: view.head.clone(),
            summary,
            demo: self.demo,
        };
        commit::present(list, action, list.hold(|list| list.reload(false)));
    }
}

fn value(mtm: MainThreadMarker, label: &str, value: &str) -> Row {
    let content = UIListContentConfiguration::valueCellConfiguration(mtm);
    content.setText(Some(&ns(label)));
    content.setSecondaryText(Some(&ns(value)));
    Row::plain(content)
}
