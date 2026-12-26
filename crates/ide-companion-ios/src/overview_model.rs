//! What the leads at the top of the first screen say, across every Mac, and the widget that shows the same.

use ide_companion::{Attention, Kind, Source, Status, WIDGET_ROWS, WidgetRow, WidgetState, attention, working};
use splat_i18n::{t, tf};

use crate::words;

/// The name of `item`: its session's, else that of the workspace's pipeline.
pub(crate) fn title(item: &Attention) -> String {
    match &item.session {
        Some(session) => words::session_name(session),
        None => match item.workspace.git.as_ref().and_then(|g| g.branch.as_deref()) {
            Some(branch) => tf("Pipeline auf {}", &[branch]),
            None => t("Pipeline").to_owned(),
        },
    }
}

/// Where `item` stands and what it is about; an order's own detail says where it stands.
pub(crate) fn about(item: &Attention) -> String {
    let status = words::status_word(item.status());
    let detail = match &item.session {
        Some(session) => words::session_detail(session),
        None => item.workspace.ci.as_ref().map_or("", |ci| ci.text.as_str()),
    };
    let is_order = item.session.as_ref().is_some_and(|s| s.kind == Kind::Order);
    if detail.is_empty() {
        status
    } else if is_order {
        detail.to_owned()
    } else {
        format!("{status} · {detail}")
    }
}

/// The workspace of `item` and its Mac.
pub(crate) fn place(item: &Attention) -> String {
    format!("{} · {}", item.workspace.name, item.workspace.mac)
}

/// What the widget shows of `source`, read `at` milliseconds since 1970: what needs the user, then what works.
pub(crate) fn widget(source: &dyn Source, at: u64) -> WidgetState {
    let needs = attention(source);
    let works = working(source);
    let waiting = needs.iter().filter(|item| item.status() == Status::Waiting).count();
    WidgetState {
        at,
        waiting,
        working: works.len(),
        waiting_text: words::waiting(waiting).unwrap_or_default(),
        working_text: words::working(works.len()).unwrap_or_default(),
        quiet_text: t("Nichts wartet, nichts arbeitet").to_owned(),
        rows: needs.iter().chain(&works).take(WIDGET_ROWS).map(row).collect(),
    }
}

fn row(item: &Attention) -> WidgetRow {
    WidgetRow {
        title: title(item),
        about: about(item),
        place: place(item),
        status: item.status(),
        open: match &item.session {
            Some(session) => format!("{}/{}", item.workspace.id, session.id),
            None => item.workspace.id.clone(),
        },
    }
}

/// Whether the widget that got `last` shows `state` already, whenever that was read.
pub(crate) fn shows(last: Option<&WidgetState>, state: &WidgetState) -> bool {
    last.is_some_and(|last| {
        let last = WidgetState {
            at: state.at,
            ..last.clone()
        };
        last == *state
    })
}

#[cfg(test)]
mod tests {
    use ide_companion::{Demo, Snapshots};

    use super::*;
    use crate::workspaces_model::samples::{machine, session, shown, workspace};

    fn lead(status: Status, change: impl FnOnce(&mut Attention)) -> Attention {
        let mut item = Attention {
            workspace: workspace("shop"),
            session: Some(session("shop", "fix", status)),
        };
        change(&mut item);
        item
    }

    #[test]
    fn a_lead_says_where_its_session_stands_and_what_it_is_about() {
        let bare = lead(Status::Waiting, |_| {});
        assert_eq!(title(&bare), "fix");
        assert_eq!(about(&bare), words::status_word(Status::Waiting));
        let detailed = lead(Status::Failed, |item| {
            item.session.as_mut().expect("a session").detail = "no network".into();
        });
        let expected = format!("{} · no network", words::status_word(Status::Failed));
        assert_eq!(about(&detailed), expected);
        let order = lead(Status::Waiting, |item| {
            let session = item.session.as_mut().expect("a session");
            session.kind = Kind::Order;
            session.detail = "waits for approval".into();
        });
        assert_eq!(about(&order), "waits for approval", "an order's detail says it already");
    }

    #[test]
    fn a_pipeline_goes_by_its_branch() {
        let mut pipeline = lead(Status::Failed, |item| item.session = None);
        assert_eq!(about(&pipeline), words::status_word(Status::Failed));
        pipeline.workspace.git = None;
        assert_eq!(title(&pipeline), t("Pipeline"));
        let demo = Demo.workspaces().into_iter().find(|w| w.git.is_some());
        pipeline.workspace = demo.expect("a workspace under Git");
        let branch = pipeline.workspace.git.as_ref().and_then(|g| g.branch.clone());
        assert_eq!(title(&pipeline), tf("Pipeline auf {}", &[&branch.expect("a branch")]));
        assert!(place(&pipeline).ends_with(&pipeline.workspace.mac));
    }

    #[test]
    fn the_widget_shows_what_waits_before_what_works_and_what_each_row_opens() {
        let sessions = vec![
            session("a-1", "a-1-1", Status::Running),
            session("a-1", "a-1-2", Status::Waiting),
            session("a-1", "a-1-3", Status::Idle),
        ];
        let state = widget(&shown(&[machine("a", 1.0, vec![workspace("a-1")], sessions)]), 5);
        assert_eq!((state.at, state.waiting, state.working), (5, 1, 1));
        let opens: Vec<&str> = state.rows.iter().map(|row| row.open.as_str()).collect();
        assert_eq!(opens, ["a-1/a-1-2", "a-1/a-1-1"]);
        assert_eq!(Some(state.waiting_text), words::waiting(1));

        let quiet = widget(&Snapshots::default(), 5);
        assert!(quiet.rows.is_empty() && quiet.waiting_text.is_empty() && quiet.working_text.is_empty());
        assert!(widget(&Demo, 5).rows.len() <= WIDGET_ROWS);
    }

    #[test]
    fn the_widget_draws_itself_anew_only_when_something_changed() {
        let state = widget(&Demo, 5);
        assert!(!shows(None, &state));
        assert!(shows(Some(&widget(&Demo, 1)), &state), "only read later");
        assert!(!shows(Some(&widget(&Snapshots::default(), 5)), &state));
    }
}
