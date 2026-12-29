//! The threads and orders of every visible project as the groups of a list, those that wait for the user first
//! (docs/phase-43.md, E622).

use splat_i18n::t;

use super::{Group, GroupKind, Line, Offer, Page, Tone, When, source};
use crate::wire::{TaskLine, TaskState, Tasks};

/// The groups of `tasks`, `None` while the server is away; `named` names an agent by its id.
pub fn page(tasks: Option<&Tasks>, named: impl Fn(&str) -> String) -> Page {
    let Some(tasks) = tasks else {
        return Page::Unreachable;
    };
    let kinds = [
        GroupKind::Waiting,
        GroupKind::Failed,
        GroupKind::Running,
        GroupKind::Rest,
    ];
    let groups: Vec<Group> = kinds
        .into_iter()
        .map(|kind| {
            let of_kind = tasks.tasks.iter().filter(|task| self::kind(task.state) == kind);
            let lines = of_kind.map(|task| line(task, &named)).collect();
            Group { kind, lines }
        })
        .filter(|group: &Group| !group.lines.is_empty())
        .collect();
    if groups.is_empty() {
        Page::Empty
    } else {
        Page::Groups(groups)
    }
}

fn kind(state: TaskState) -> GroupKind {
    match state {
        TaskState::Waits => GroupKind::Waiting,
        TaskState::Failed => GroupKind::Failed,
        TaskState::Running => GroupKind::Running,
        TaskState::Done | TaskState::Closed | TaskState::Unknown => GroupKind::Rest,
    }
}

fn line(task: &TaskLine, named: &dyn Fn(&str) -> String) -> Line {
    let fails = task.state == TaskState::Failed;
    let is_order = task.place.order.is_some();
    let symbol = match (task.state, is_order) {
        (TaskState::Failed, _) => "exclamationmark.triangle",
        (_, true) => "hammer",
        (_, false) => "sparkles",
    };
    let by = source(&task.place, task.agent.as_ref(), named);
    let given = task.given.then(|| t("von der Zentrale gegeben").to_owned());
    let state: Vec<String> = [Some(by), given].into_iter().flatten().collect();
    Line {
        id: task.id.clone(),
        symbol,
        state: state.join(" · "),
        tone: match task.state {
            TaskState::Waits => Tone::Asks,
            TaskState::Failed => Tone::Fails,
            TaskState::Running => Tone::Works,
            _ => Tone::Quiet,
        },
        title: task.title.clone(),
        project: task.place.project.clone(),
        detail: task.line.clone(),
        when: task.since.map(|since| match task.state {
            TaskState::Running => When::Since(since),
            _ if fails => When::At(since),
            _ => When::Ago(since),
        }),
        offer: Some(Offer::Open),
        place: task.place.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{EntryPlace, RunningKind};

    fn task(id: &str, state: TaskState, given: bool) -> TaskLine {
        TaskLine {
            id: id.into(),
            what: RunningKind::Thread,
            title: id.to_uppercase(),
            line: "last words".into(),
            agent: Some("codex".into()),
            state,
            since: None,
            given,
            place: EntryPlace {
                workspace: "w".into(),
                project: "App".into(),
                ..EntryPlace::default()
            },
        }
    }

    fn of(tasks: Vec<TaskLine>) -> Page {
        page(Some(&Tasks { tasks }), str::to_uppercase)
    }

    #[test]
    fn what_waits_stands_first_and_what_is_through_last() {
        let shown = of(vec![
            task("a", TaskState::Closed, false),
            task("b", TaskState::Running, false),
            task("c", TaskState::Waits, true),
            task("d", TaskState::Failed, false),
        ]);
        let Page::Groups(groups) = shown else {
            panic!("there are tasks");
        };
        let ids: Vec<_> = (groups.iter())
            .map(|group| (group.kind, group.lines[0].id.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                (GroupKind::Waiting, "c"),
                (GroupKind::Failed, "d"),
                (GroupKind::Running, "b"),
                (GroupKind::Rest, "a")
            ]
        );
        assert_eq!(groups[1].lines[0].tone, Tone::Fails);
        let given = format!("CODEX · {}", t("von der Zentrale gegeben"));
        assert_eq!(groups[0].lines[0].state, given);
        assert_eq!(groups[3].lines[0].state, "CODEX");
    }

    #[test]
    fn without_tasks_or_a_server_the_page_says_so() {
        assert_eq!(of(Vec::new()), Page::Empty);
        assert_eq!(page(None, str::to_owned), Page::Unreachable);
    }
}
