//! What the CI screen says and offers for a branch's runs, without UIKit.

use ide_companion::{Action, CiEnd, CiJob, CiRun, CiView, Status};
use splat_i18n::t;

/// Why `view` has no runs to list, with what that means.
pub(crate) fn nothing(view: &CiView) -> Option<(&str, Option<&'static str>)> {
    match &view.reason {
        Some(reason) => Some((reason, None)),
        None if view.runs.is_empty() => Some((t("Keine Läufe"), Some(t("Für diesen Branch lief noch keine CI.")))),
        None => None,
    }
}

/// How a run or job went, in words.
pub(crate) fn text(status: Status, end: CiEnd) -> &'static str {
    match (status, end) {
        (Status::Running, _) => t("Läuft"),
        (Status::Waiting, _) => t("Wartet"),
        (Status::Failed, _) => t("Fehlgeschlagen"),
        (Status::Idle, CiEnd::Success) => t("Erfolgreich"),
        (Status::Idle, CiEnd::Cancelled) => t("Abgebrochen"),
        (Status::Idle, CiEnd::Skipped) => t("Übersprungen"),
        (Status::Idle, CiEnd::Neutral) => t("Ohne Ergebnis"),
    }
}

/// The line under a run: its commit and, by `ago`, how long ago it was.
pub(crate) fn line(run: &CiRun, ago: impl FnOnce(u64) -> String) -> String {
    match run.at {
        Some(at) => format!("{} · {}", run.commit, ago(at)),
        None => run.commit.clone(),
    }
}

/// Whether the failed jobs of `run` can run again.
pub(crate) fn repeatable(run: &CiRun) -> bool {
    run.status == Status::Failed
}

/// Whether an agent can be asked to fix `job`.
pub(crate) fn fixable(job: &CiJob) -> bool {
    job.status == Status::Failed
}

/// The job with id `id` in any run of `view`.
pub(crate) fn job<'a>(view: &'a CiView, id: &str) -> Option<&'a CiJob> {
    view.runs.iter().flat_map(|run| &run.jobs).find(|job| job.id == id)
}

pub(crate) fn fix(workspace: &str, job: &str) -> Action {
    Action::FixCi {
        workspace: workspace.to_owned(),
        job: job.to_owned(),
    }
}

pub(crate) fn repeat(workspace: &str, run: &str) -> Action {
    Action::RerunCi {
        workspace: workspace.to_owned(),
        run: run.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(status: Status, at: Option<u64>) -> CiRun {
        CiRun {
            id: "r".into(),
            title: "Build".into(),
            status,
            end: CiEnd::Neutral,
            commit: "abc".into(),
            at,
            jobs: vec![CiJob {
                id: "j".into(),
                name: "test".into(),
                status,
                end: CiEnd::Neutral,
            }],
            jobs_reason: None,
        }
    }

    #[test]
    fn an_empty_list_says_why() {
        let mut view = CiView::default();
        assert!(nothing(&view).is_some_and(|(_, more)| more.is_some()));
        view.reason = Some("no token".into());
        view.runs.push(run(Status::Idle, None));
        assert_eq!(nothing(&view), Some(("no token", None)));
        view.reason = None;
        assert_eq!(nothing(&view), None);
    }

    #[test]
    fn only_what_failed_is_repeated_or_fixed() {
        let failed = run(Status::Failed, None);
        assert!(repeatable(&failed) && fixable(&failed.jobs[0]));
        for status in [Status::Idle, Status::Running, Status::Waiting] {
            let run = run(status, None);
            assert!(!repeatable(&run) && !fixable(&run.jobs[0]));
        }
        assert!(matches!(repeat("w", "r"), Action::RerunCi { run, .. } if run == "r"));
        assert!(matches!(fix("w", "j"), Action::FixCi { job, .. } if job == "j"));
    }

    #[test]
    fn a_run_tells_its_commit_and_age_and_a_job_is_found_by_id() {
        let ago = |at: u64| format!("{at} ms");
        assert_eq!(line(&run(Status::Idle, None), ago), "abc");
        assert_eq!(line(&run(Status::Idle, Some(5)), ago), "abc · 5 ms");
        let view = CiView {
            runs: vec![run(Status::Idle, None)],
            ..CiView::default()
        };
        assert_eq!(job(&view, "j").map(|j| j.name.as_str()), Some("test"));
        assert_eq!(job(&view, "gone"), None);
    }

    #[test]
    fn a_result_other_than_success_is_not_called_one() {
        let success = text(Status::Idle, CiEnd::Success);
        for end in [CiEnd::Cancelled, CiEnd::Skipped, CiEnd::Neutral] {
            assert_ne!(text(Status::Idle, end), success);
            assert_eq!(text(Status::Failed, end), text(Status::Failed, CiEnd::Success));
        }
        assert_ne!(
            text(Status::Running, CiEnd::Success),
            text(Status::Waiting, CiEnd::Success)
        );
    }
}
