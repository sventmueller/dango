//! The CI screen of a workspace (E252): the runs of its branch with their jobs, a job's log on a tap, failed jobs run
//! again and a failed job handed to an agent, which the Mac opens as a thread with the log's end.

use ide_companion::{CiJob, CiRun, CiView, Detail, Want, Workspace};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UIViewController};
use splat_i18n::t;

use crate::appearance::{ns, symbol};
use crate::ci_model::{self, fixable, repeatable};
use crate::code::{CodeController, Tool};
use crate::list::{ListController, Row, Screen, Section};
use crate::screen::{self, ago, ci_symbol};

#[derive(Clone)]
struct Ci {
    workspace: String,
    demo: bool,
}

/// The CI screen of `workspace`; `then` opens a job's log by its id once the runs are read.
pub(crate) fn controller(
    mtm: MainThreadMarker,
    workspace: &Workspace,
    demo: bool,
    then: Option<&str>,
) -> Retained<ListController> {
    let ci = Ci {
        workspace: workspace.id.clone(),
        demo,
    };
    let list = ListController::new(mtm, t("CI"), ci);
    if let Some(then) = then {
        list.then(then);
    }
    list
}

impl Screen for Ci {
    fn load(&self, list: &ListController) {
        let me = self.clone();
        let want = Want::Ci {
            workspace: self.workspace.clone(),
        };
        list.fetch(want, self.demo, move |list, found| match found {
            Ok(Detail::Ci(view)) => me.show(list, &view),
            other => list.fail(other),
        });
    }
}

impl Ci {
    fn show(&self, list: &ListController, view: &CiView) {
        let mtm = list.mtm();
        screen::subtitle(
            &list.navigationItem(),
            Some(&view.branch).filter(|b| !b.is_empty()).map(String::as_str),
        );
        if let Some((text, more)) = ci_model::nothing(view) {
            return list.nothing("gearshape.2", text, more);
        }
        list.show(view.runs.iter().map(|run| self.run(mtm, list, run)).collect());
        if let Some(job) = list.take_then()
            && let Some(job) = ci_model::job(view, &job)
        {
            list.push(&self.log(mtm, job), false);
        }
    }

    fn run(&self, mtm: MainThreadMarker, list: &ListController, run: &CiRun) -> Section {
        let failed = repeatable(run);
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        content.setText(Some(&ns(ci_model::text(run.status, run.end))));
        let (name, tint) = ci_symbol(run.status, run.end);
        content.textProperties().setColor(&tint);
        content.setSecondaryText(Some(&ns(&ci_model::line(run, ago))));
        symbol(&content, name, &tint);
        let mut summary = Row::plain(content);
        let mut rows = Vec::new();
        if failed {
            let me = self.clone();
            let id = run.id.clone();
            let rerun = list.hold(move |list| me.rerun(list, &id));
            summary.swipes = vec![screen::swipe(
                mtm,
                t("Erneut ausführen"),
                "arrow.clockwise",
                &UIColor::systemBlueColor(),
                rerun,
            )];
            let me = self.clone();
            let id = run.id.clone();
            summary.menu = vec![screen::action(
                mtm,
                t("Fehlgeschlagene Jobs wiederholen"),
                Some("arrow.clockwise"),
                list.hold(move |list| me.rerun(list, &id)),
            )];
        }
        rows.push(summary);
        rows.extend(run.jobs.iter().map(|job| self.job(mtm, list, job)));
        if failed {
            let content = UIListContentConfiguration::cellConfiguration(mtm);
            content.setText(Some(&ns(t("Fehlgeschlagene Jobs wiederholen"))));
            content.textProperties().setColor(&UIColor::tintColor());
            symbol(&content, "arrow.clockwise", &UIColor::tintColor());
            let me = self.clone();
            let id = run.id.clone();
            rows.push(Row {
                tap: Some(std::rc::Rc::new(move |list: &ListController| me.rerun(list, &id))),
                ..Row::plain(content)
            });
        }
        Section {
            header: Some(run.title.clone()),
            footer: run.jobs_reason.clone(),
            rows,
        }
    }

    fn job(&self, mtm: MainThreadMarker, list: &ListController, job: &CiJob) -> Row {
        let content = UIListContentConfiguration::valueCellConfiguration(mtm);
        content.setText(Some(&ns(&job.name)));
        content.setSecondaryText(Some(&ns(&crate::appearance::lowercase_first(ci_model::text(
            job.status, job.end,
        )))));
        let (name, tint) = ci_symbol(job.status, job.end);
        symbol(&content, name, &tint);
        let me = self.clone();
        let shown = job.clone();
        let mut row = Row::opening(content, move |list| Some(me.log(list.mtm(), &shown)));
        let me = self.clone();
        let open = job.clone();
        row.menu.push(screen::action(
            mtm,
            t("Log ansehen"),
            Some("doc.text"),
            list.hold(move |list| list.push(&me.log(list.mtm(), &open), true)),
        ));
        if fixable(job) {
            let me = self.clone();
            let id = job.id.clone();
            let fix = list.hold(move |list| me.fix(list, &id));
            row.swipes.push(screen::swipe(
                mtm,
                t("Beheben"),
                "sparkle",
                &UIColor::systemIndigoColor(),
                fix,
            ));
            let me = self.clone();
            let id = job.id.clone();
            row.menu.push(screen::action(
                mtm,
                t("Agent soll es beheben"),
                Some("sparkle"),
                list.hold(move |list| me.fix(list, &id)),
            ));
        }
        row
    }

    fn log(&self, mtm: MainThreadMarker, job: &CiJob) -> Retained<UIViewController> {
        let want = Want::JobLog {
            workspace: self.workspace.clone(),
            job: job.id.clone(),
        };
        let tools = if fixable(job) {
            vec![Tool {
                title: t("Agent soll es beheben").to_owned(),
                action: ci_model::fix(&self.workspace, &job.id),
                prominent: true,
                done: Some(t("Ein neuer Agent-Thread öffnet sich mit dem Ende des Logs.").to_owned()),
            }]
        } else {
            Vec::new()
        };
        CodeController::new(mtm, &job.name, want, self.demo, tools).into_super()
    }

    fn fix(&self, list: &ListController, job: &str) {
        screen::perform(
            list,
            ci_model::fix(&self.workspace, job),
            self.demo,
            |list: &ListController, ok| {
                if ok {
                    screen::alert(
                        list,
                        t("Erledigt"),
                        t("Ein neuer Agent-Thread öffnet sich mit dem Ende des Logs."),
                    );
                }
            },
        );
    }

    fn rerun(&self, list: &ListController, run: &str) {
        let action = ci_model::repeat(&self.workspace, run);
        screen::perform(list, action, self.demo, |list: &ListController, ok| {
            if ok {
                list.reload(false);
            }
        });
    }
}
