//! The Git screen of a workspace (E252): its branch and upstream, the files changed in its working copy with their
//! diffs, a commit of all of them and a push after a confirmation that names the branch and the commits.

mod commit;

use ide_companion::{Detail, FileChange, GitView, Want, Workspace};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UIBarButtonItem, UIColor, UIListContentConfiguration, UIViewController};
use splat_i18n::t;

use crate::appearance::ns;
use crate::code::CodeController;
use crate::git_model::{self, Commit, Push, Then};
use crate::list::{ListController, Row, Screen, Section};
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
        list.fetch(want, self.demo, move |list, found| match found {
            Ok(Detail::Git(view)) => me.show(list, &view),
            other => {
                list.navigationItem().setRightBarButtonItem(None);
                list.set_tools(Vec::new());
                list.fail(other);
            }
        });
    }
}

impl Git {
    fn show(&self, list: &ListController, view: &GitView) {
        let mtm = list.mtm();
        if let Some(reason) = &view.reason {
            list.navigationItem().setRightBarButtonItem(None);
            list.set_tools(Vec::new());
            return list.nothing(crate::appearance::GIT_SYMBOL, reason, None);
        }
        let branch = Section {
            rows: (git_model::branch(view).iter())
                .map(|(label, text)| value(mtm, label, text))
                .collect(),
            ..Section::default()
        };
        list.show(vec![branch, self.files(mtm, view)]);
        let commit = self.clone();
        let seen = view.clone();
        let item = screen::bar_item(
            mtm,
            t("Commit"),
            None,
            false,
            list.hold(move |list| commit.commit(list, &seen)),
        );
        item.setEnabled(git_model::can_commit(view));
        list.navigationItem().setRightBarButtonItem(Some(&item));
        list.set_tools(self.push_tools(list, git_model::push(view)));
        match list.take_then().and_then(|asked| git_model::then(&asked, view)) {
            Some(Then::Commit) => self.commit(list, view),
            Some(Then::Push) => {
                if let Some(push) = git_model::push(view) {
                    self.push(list, &push);
                }
            }
            Some(Then::Diff(file)) => list.push(&self.diff(mtm, &file), false),
            None => {}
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
            footer: git_model::note(view).map(str::to_owned),
            rows,
        }
    }

    fn file_row(&self, mtm: MainThreadMarker, file: &FileChange) -> Row {
        let me = self.clone();
        let path = file.path.clone();
        Row::file(mtm, file, move |list| Some(me.diff(list.mtm(), &path)))
    }

    fn diff(&self, mtm: MainThreadMarker, file: &str) -> Retained<UIViewController> {
        let want = Want::WorkingDiff {
            workspace: self.workspace.clone(),
            file: file.to_owned(),
        };
        let title = split_path(file).0;
        CodeController::new(mtm, title, want, self.demo, Vec::new()).into_super()
    }

    fn push_tools(&self, list: &ListController, push: Option<Push>) -> Vec<Retained<UIBarButtonItem>> {
        let Some(push) = push else { return Vec::new() };
        let mtm = list.mtm();
        let (me, title, allowed) = (self.clone(), push.title.clone(), push.allowed);
        let item = screen::bar_item(mtm, &title, None, true, list.hold(move |list| me.push(list, &push)));
        item.setEnabled(allowed);
        vec![
            UIBarButtonItem::flexibleSpaceItem(mtm),
            item,
            UIBarButtonItem::flexibleSpaceItem(mtm),
        ]
    }

    fn push(&self, list: &ListController, push: &Push) {
        let action = push.action(&self.workspace);
        let demo = self.demo;
        screen::confirm(
            list,
            &push.question,
            &push.message,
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
        let commit = Commit::new(&self.workspace, view);
        commit::present(list, commit, self.demo, list.hold(|list| list.reload(false)));
    }
}

fn value(mtm: MainThreadMarker, label: &str, value: &str) -> Row {
    let content = UIListContentConfiguration::valueCellConfiguration(mtm);
    content.setText(Some(&ns(label)));
    content.setSecondaryText(Some(&ns(value)));
    Row::plain(content)
}
