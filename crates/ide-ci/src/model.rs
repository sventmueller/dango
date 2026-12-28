//! Runs, jobs and steps as both services report them, in one shape.

use crate::forge::Kind;

/// How far a run, job or step got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// Waiting to start, for a runner, a resource or an approval.
    Queued,
    Running,
    /// Finished and passed.
    Success,
    /// Finished and failed, timed out or could not start.
    Failed,
    /// Stopped by someone.
    Cancelled,
    /// Left out by its conditions.
    Skipped,
    /// Waits for someone to start it by hand.
    Manual,
    /// Finished without a verdict, such as GitHub's `neutral`.
    Neutral,
}

impl State {
    /// Whether it may still change by itself, so its view is worth reading again.
    pub fn is_active(self) -> bool {
        matches!(self, State::Queued | State::Running)
    }

    /// The state a list of states adds up to: failed wins, then running, then queued, then success.
    pub fn summary(states: impl IntoIterator<Item = State>) -> Option<State> {
        let states: Vec<State> = states.into_iter().collect();
        [
            State::Failed,
            State::Running,
            State::Queued,
            State::Success,
            State::Cancelled,
            State::Manual,
        ]
        .into_iter()
        .find(|wanted| states.contains(wanted))
        .or_else(|| states.first().copied())
    }
}

/// A workflow run on GitHub, a pipeline on GitLab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The service's number for it.
    pub id: u64,
    /// The workflow's name, or the pipeline's name, else `Pipeline`.
    pub name: String,
    pub state: State,
    /// Its page.
    pub url: String,
    /// The branch or tag it ran for.
    pub branch: Option<String>,
    /// The commit it ran for.
    pub sha: String,
    /// What started it, such as `push`.
    pub event: Option<String>,
    /// The number GitHub shows, such as 12 in `CI #12`; the id on GitLab.
    pub number: u64,
    /// When it was created, in seconds since 1970.
    pub created: Option<i64>,
    /// When it last changed, in seconds since 1970.
    pub updated: Option<i64>,
}

impl Run {
    /// Where the runs of `runs` stand now: each workflow counts with its newest run only, so an older failure that a
    /// later run of the same workflow put right no longer shows.
    pub fn current_state<'a>(runs: impl IntoIterator<Item = &'a Run>) -> Option<State> {
        let mut newest: Vec<&Run> = Vec::new();
        for run in runs {
            match newest.iter_mut().find(|n| n.name == run.name) {
                Some(n) if (run.created, run.number) > (n.created, n.number) => *n = run,
                Some(_) => {}
                None => newest.push(run),
            }
        }
        State::summary(newest.into_iter().map(|r| r.state))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// The service's number for it.
    pub id: u64,
    pub run: u64,
    pub name: String,
    /// GitLab's stage; `None` on GitHub.
    pub stage: Option<String>,
    pub state: State,
    /// Its page.
    pub url: String,
    /// When it started, in seconds since 1970.
    pub started: Option<i64>,
    /// When it finished, in seconds since 1970.
    pub finished: Option<i64>,
    /// Its steps; GitHub lists them, GitLab's come from the sections of its log.
    pub steps: Vec<Step>,
}

impl Job {
    /// How long it ran, or has run until `now`.
    pub fn seconds(&self, now: i64) -> Option<i64> {
        let started = self.started?;
        Some((self.finished.unwrap_or(now) - started).max(0))
    }
}

/// A GitLab stage with its jobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage<'a> {
    pub name: &'a str,
    /// Its jobs, in the order the pipeline has them.
    pub(crate) jobs: Vec<&'a Job>,
}

impl Stage<'_> {
    /// How far its jobs got, together.
    pub fn state(&self) -> State {
        State::summary(self.jobs.iter().map(|j| j.state)).unwrap_or(State::Neutral)
    }
}

/// The stages of `jobs`, which come in the order the pipeline runs them; none if a job has no stage, as on GitHub.
pub fn stages(jobs: &[Job]) -> Vec<Stage<'_>> {
    let mut stages: Vec<Stage<'_>> = Vec::new();
    for job in jobs {
        let Some(name) = job.stage.as_deref() else {
            return Vec::new();
        };
        match stages.iter_mut().find(|s| s.name == name) {
            Some(stage) => stage.jobs.push(job),
            None => stages.push(Stage { name, jobs: vec![job] }),
        }
    }
    stages
}

/// An open merge request (a pull request on GitHub) or issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The number the project shows, such as 12 in `!12` or `#12`.
    pub number: u64,
    pub title: String,
    /// Who opened it.
    pub author: Option<String>,
    /// Its page.
    pub url: String,
    /// When it last changed, in seconds since 1970.
    pub updated: Option<i64>,
    /// Whether it is marked as a draft; issues never are.
    pub draft: bool,
    /// The branch a merge request brings in; `None` for issues.
    pub branch: Option<String>,
}

/// An issue with its text and labels, for taking it in as a work order. Comments are never read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub(crate) number: u64,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) labels: Vec<String>,
    pub(crate) author: Option<String>,
    pub(crate) url: String,
    pub(crate) created: Option<i64>,
    pub(crate) updated: Option<i64>,
    pub(crate) open: bool,
}

impl Issue {
    /// The number the project shows, such as 12 in `#12`.
    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// Its description as written, Markdown; empty when it has none.
    pub fn body(&self) -> &str {
        &self.body
    }

    pub fn labels(&self) -> &[String] {
        &self.labels
    }

    /// Who opened it.
    pub fn author(&self) -> Option<&str> {
        self.author.as_deref()
    }

    /// Its page.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// When it was opened, in seconds since 1970.
    pub fn created(&self) -> Option<i64> {
        self.created
    }

    /// When it last changed, in seconds since 1970.
    pub fn updated(&self) -> Option<i64> {
        self.updated
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
}

/// A workflow of the checkout that may be started by hand, since it names `workflow_dispatch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workflow {
    /// Its file name below its workflow folder, which the API takes as its id.
    pub file: String,
    /// Its `name:`, else the file name.
    pub name: String,
}

/// The folders where `kind` looks for workflows, of which it takes the first that is there.
fn workflow_folders(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::GitHub => &[".github/workflows"],
        Kind::GitLab => &[],
        Kind::Forgejo => &[".forgejo/workflows", ".gitea/workflows", ".github/workflows"],
        Kind::Gitea => &[".gitea/workflows", ".github/workflows"],
    }
}

/// The workflows of the checkout at `root` that may be started by hand on `kind`, by name; none where it has no folder
/// for them. A file that cannot be read is reported and left out.
pub fn manual_workflows(root: &std::path::Path, kind: Kind) -> std::io::Result<Vec<Workflow>> {
    let mut entries = None;
    for folder in workflow_folders(kind) {
        match std::fs::read_dir(root.join(folder)) {
            Ok(found) => {
                entries = Some(found);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let mut workflows = Vec::new();
    for entry in entries.into_iter().flatten() {
        let entry = entry?;
        let file = entry.file_name().to_string_lossy().into_owned();
        if !(file.ends_with(".yml") || file.ends_with(".yaml")) {
            continue;
        }
        let path = entry.path();
        // A link to a pipe or a device such as `/dev/zero` would block the CI lane or fill the memory.
        if !std::fs::metadata(&path).is_ok_and(|meta| meta.is_file()) {
            continue;
        }
        let text = ide_core::diag::unless_missing("reading a workflow file", &path, std::fs::read_to_string(&path));
        workflows.extend(text.and_then(|text| workflow(&file, &text)));
    }
    workflows.sort_by_key(|w: &Workflow| w.name.to_lowercase());
    Ok(workflows)
}

fn workflow(file: &str, text: &str) -> Option<Workflow> {
    let lines = text.lines().map(|line| line.split(" #").next().unwrap_or(line));
    let mut dispatch = false;
    let mut name = None;
    for line in lines.filter(|l| !l.trim_start().starts_with('#')) {
        dispatch |= line.contains("workflow_dispatch");
        if name.is_none()
            && let Some(value) = line.strip_prefix("name:")
        {
            name = Some(value.trim().trim_matches(['"', '\'']).to_string());
        }
    }
    dispatch.then(|| Workflow {
        file: file.to_string(),
        name: name.filter(|n| !n.is_empty()).unwrap_or_else(|| file.to_string()),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Its position, from 1.
    pub number: u32,
    pub name: String,
    pub state: State,
}

/// Seconds since 1970 of an RFC 3339 time such as `2026-11-09T12:34:56.789+01:00`.
pub fn seconds(text: &str) -> Option<i64> {
    let text = text.trim();
    let number = |range: std::ops::Range<usize>| -> Option<i64> { text.get(range)?.parse().ok() };
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if text.get(4..5) != Some("-") || !matches!(text.get(10..11), Some("T" | "t" | " ")) {
        return None;
    }
    let rest = text.get(19..)?;
    let zone = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone {
        "Z" | "z" | "" => 0,
        _ => {
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let hours: i64 = zone.get(1..3)?.parse().ok()?;
            let minutes: i64 = zone.get(4..6)?.parse().ok()?;
            sign * (hours * 3600 + minutes * 60)
        }
    };
    Some(days_since_epoch(year, month, day)? * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

/// Days from 1970-01-01 to the date, in the proleptic Gregorian calendar.
fn days_since_epoch(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let shifted = (month + 9) % 12;
    let of_year = (153 * shifted + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    Some(era * 146_097 + of_era_days - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_from_both_services_read_as_seconds() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2026-11-09T12:00:00Z"), Some(1_794_225_600));
        assert_eq!(seconds("2026-11-09T13:00:00.123+01:00"), Some(1_794_225_600));
        assert_eq!(seconds("2024-02-29T00:00:00.000Z"), Some(1_709_164_800));
        assert_eq!(seconds("not a time"), None);
        assert_eq!(seconds("2026-13-01T00:00:00Z"), None);
    }

    fn job(id: u64, stage: Option<&str>, state: State) -> Job {
        Job {
            id,
            run: 1,
            name: format!("job-{id}"),
            stage: stage.map(str::to_string),
            state,
            url: String::new(),
            started: None,
            finished: None,
            steps: Vec::new(),
        }
    }

    #[test]
    fn stages_come_in_the_order_of_their_jobs() {
        let jobs = [
            job(20, Some("build"), State::Success),
            job(5, Some("test"), State::Success),
            job(7, Some("test"), State::Failed),
            job(9, Some("deploy"), State::Queued),
        ];
        let stages = stages(&jobs);
        let seen: Vec<_> = stages
            .iter()
            .map(|s| (s.name, s.jobs.iter().map(|j| j.id).collect::<Vec<_>>(), s.state()))
            .collect();
        assert_eq!(
            seen,
            [
                ("build", vec![20], State::Success),
                ("test", vec![5, 7], State::Failed),
                ("deploy", vec![9], State::Queued),
            ]
        );
        assert!(super::stages(&[job(1, None, State::Success), job(2, Some("x"), State::Success)]).is_empty());
    }

    #[test]
    fn only_workflows_that_name_workflow_dispatch_may_be_started_by_hand() {
        let manual = "name: \"Release\"\non:\n  push:\n  workflow_dispatch:\n    inputs: {}\njobs: {}\n";
        assert_eq!(
            workflow("release.yml", manual),
            Some(Workflow {
                file: "release.yml".into(),
                name: "Release".into()
            })
        );
        let commented = "on:\n  push: # not workflow_dispatch\n# workflow_dispatch:\njobs: {}\n";
        assert_eq!(workflow("ci.yml", commented), None);
        let unnamed = "on: [push, workflow_dispatch]\njobs:\n  build:\n    name: Build\n";
        assert_eq!(workflow("ci.yml", unnamed).map(|w| w.name), Some("ci.yml".into()));
    }

    #[test]
    fn a_service_takes_its_own_workflow_folder_before_githubs() {
        let root = ide_core::testing::scratch("ci-workflow-folders");
        let add = |folder: &str, file: &str| {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join(file), "on: workflow_dispatch\n").unwrap();
        };
        let files = |kind| -> Vec<String> {
            let found = manual_workflows(&root, kind).unwrap();
            found.into_iter().map(|w| w.file).collect()
        };
        assert!(files(Kind::Forgejo).is_empty(), "no folder is no failure");
        add(".github/workflows", "hub.yml");
        assert_eq!(files(Kind::Forgejo), ["hub.yml"]);
        add(".gitea/workflows", "tea.yml");
        add(".forgejo/workflows", "jo.yml");
        assert_eq!(files(Kind::GitHub), ["hub.yml"]);
        assert_eq!(files(Kind::Gitea), ["tea.yml"]);
        assert_eq!(files(Kind::Forgejo), ["jo.yml"]);
        assert!(files(Kind::GitLab).is_empty());
    }

    #[test]
    fn an_unreadable_workflow_folder_is_a_failure_and_an_unreadable_file_leaves_the_others() {
        let root = ide_core::testing::scratch("ci-workflows-unreadable");
        let folder = root.join(".github/workflows");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("good.yml"), "on: workflow_dispatch\n").unwrap();
        std::fs::write(folder.join("latin.yml"), b"name: Gr\xfc\xdfe\non: workflow_dispatch\n").unwrap();
        let found = manual_workflows(&root, Kind::GitHub).unwrap();
        assert_eq!(found.iter().map(|w| w.file.as_str()).collect::<Vec<_>>(), ["good.yml"]);

        let other = ide_core::testing::scratch("ci-workflows-no-folder");
        std::fs::create_dir_all(other.join(".github")).unwrap();
        std::fs::write(other.join(".github/workflows"), "a file").unwrap();
        assert!(manual_workflows(&other, Kind::GitHub).is_err());
    }

    #[test]
    fn a_failure_outweighs_everything_and_running_outweighs_success() {
        assert_eq!(
            State::summary([State::Success, State::Running, State::Failed]),
            Some(State::Failed)
        );
        assert_eq!(State::summary([State::Success, State::Queued]), Some(State::Queued));
        assert_eq!(State::summary([State::Skipped]), Some(State::Skipped));
        assert_eq!(State::summary([]), None);
        assert!(State::Queued.is_active() && !State::Failed.is_active());
    }

    #[test]
    fn only_the_newest_run_of_each_workflow_counts() {
        let run = |name: &str, number: u64, created: i64, state: State| Run {
            id: number,
            name: name.into(),
            state,
            url: String::new(),
            branch: Some("main".into()),
            sha: String::new(),
            event: None,
            number,
            created: Some(created),
            updated: None,
        };
        let runs = [
            run("CI", 46, 300, State::Success),
            run("Nightly", 36, 200, State::Success),
            run("Nightly", 35, 100, State::Failed),
        ];
        assert_eq!(Run::current_state(&runs), Some(State::Success));
        let broken = [
            run("Nightly", 35, 100, State::Failed),
            run("CI", 46, 300, State::Failed),
        ];
        assert_eq!(Run::current_state(&broken), Some(State::Failed));
        assert_eq!(Run::current_state(&[]), None);
    }
}
