//! Installing an agent on the user's word, as Dango does (E21): the question before an installation, the progress
//! meanwhile and the registry fetched on the user's request, on the main thread; where the app keeps its agents and
//! what an installation does, `ide_session::install` knows. Nothing here reaches the network unless the user asked
//! for it (E16).

use crate::parts::launcher::Launcher;
use ide_core::explain::Explained;
use std::cell::Cell;
use std::mem::{Discriminant, discriminant};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_session::install::{Installed, Plan, Progress};
use ide_ui_common::alert::{Alert, Role, first};
use objc2::MainThreadMarker;
use splat_i18n::{t, tf};

use super::source::Problem;
use super::tab::AgentTab;
use ide_ui_common::util::{main_on_run_loop, main_soon};

/// The least time between two reports of the same stage; a download reports every read, thousands for one archive.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);

/// Fetches the registry and keeps it, on the user's request; runs on a thread of its own, then `done` on the main
/// thread with the number of entries or what went wrong.
pub fn fetch_register(mtm: MainThreadMarker, done: impl FnOnce(Result<usize, Explained>) + 'static) {
    let done = MainThreadBound::new(done, mtm);
    let work = move || {
        let result = ide_session::install::fetch_register().map_err(|error| Explained(error.to_string()));
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                (done.into_inner(mtm))(result);
            }
        });
    };
    if let Err(why) = ide_ui_common::util::spawn("acp-register", work) {
        ide_core::diag::report("fetching the agent registry", &why);
    }
}

fn bytes(count: u64) -> String {
    objc2_foundation::NSByteCountFormatter::new()
        .stringFromByteCount(i64::try_from(count).unwrap_or(i64::MAX))
        .to_string()
}

/// What an installation of `name` has got to, in words.
pub fn progress_text(name: &str, progress: Progress) -> String {
    match progress {
        Progress::Checking => tf("{} wird vorbereitet …", &[name]),
        Progress::Downloading(count) => tf("{} wird geladen: {}", &[name, &bytes(count)]),
        Progress::Unpacking => tf("{} wird entpackt …", &[name]),
        Progress::Installing => tf("{} wird installiert …", &[name]),
    }
}

/// Asks before installing `plan` of `agent`; whether the user agreed.
pub fn confirm_install(mtm: MainThreadMarker, agent: &str, plan: &Plan) -> bool {
    first(
        Alert::new(mtm, &tf("{} installieren?", &[agent]))
            .informative(&plan.describe())
            .button(t("Installieren"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain)
            .run_modal(),
    )
}

/// The last stage reported and when.
type Reported = Cell<Option<(Instant, Discriminant<Progress>)>>;

/// Whether `step` at `now` is worth reporting after `last`, which it then becomes: a new stage always, the same one
/// once `PROGRESS_EVERY` passed.
fn due(last: &Reported, step: Progress, now: Instant) -> bool {
    let stage = discriminant(&step);
    if let Some((at, was)) = last.get()
        && was == stage
        && now.duration_since(at) < PROGRESS_EVERY
    {
        return false;
    }
    last.set(Some((now, stage)));
    true
}

/// What hears an installation's progress, on the main thread.
type Heard = Box<dyn Fn(String)>;

/// Installs `plan` of `name` on a thread of its own, the user having agreed; `progress` hears each stage in words and
/// `done` the result, both on the main thread.
pub fn install_plan(
    mtm: MainThreadMarker,
    plan: Plan,
    name: &str,
    progress: impl Fn(String) + 'static,
    done: impl FnOnce(Result<Installed, Explained>) + 'static,
) {
    let finish = |done: MainThreadBound<_>, result| {
        // The result may show a modal alert.
        main_on_run_loop(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let done: Box<dyn FnOnce(Result<Installed, Explained>)> = done.into_inner(mtm);
                done(result);
            }
        });
    };
    let done: Box<dyn FnOnce(Result<Installed, Explained>)> = Box::new(done);
    let done = MainThreadBound::new(done, mtm);
    let progress: Arc<MainThreadBound<Heard>> = Arc::new(MainThreadBound::new(Box::new(progress), mtm));
    let name = name.to_string();
    let work = move |done| {
        let result = install_reporting(plan, &name, |text| {
            let heard = Arc::clone(&progress);
            main_soon(move || {
                if let Some(mtm) = MainThreadMarker::new() {
                    (heard.get(mtm))(text);
                }
            });
        });
        finish(done, result);
    };
    if let Err((done, why)) = ide_ui_common::util::spawn_with("acp-install", done, work) {
        ide_core::diag::report("installing an agent", &why);
        finish(done, Err(why));
    }
}

/// Installs `plan` of `name` on the calling thread; `heard` hears each stage worth reporting, in words.
fn install_reporting(plan: Plan, name: &str, heard: impl Fn(String)) -> Result<Installed, Explained> {
    let last = Cell::new(None);
    let step = |step: Progress| {
        if due(&last, step, Instant::now()) {
            heard(progress_text(name, step));
        }
    };
    ide_session::install::install(plan, ide_ui_common::workspace_host::environment, &step)
        .map_err(|error| Explained::of(&error))
}

impl Launcher {
    /// Installs the agent after the user agreed, showing the progress, then starts it.
    pub(crate) fn install_agent(&self, tab: &AgentTab) {
        let (Some(agent), Some(Problem::Missing(Some(plan)))) =
            (tab.identity.agent().acp_agent(), tab.state.borrow().problem().cloned())
        else {
            return;
        };
        if !confirm_install(tab.mtm, agent.name(), &plan) {
            return;
        }
        let key = tab.key;
        tab.set_problem(Some(Problem::Installing(progress_text(
            agent.name(),
            Progress::Checking,
        ))));
        let (tabs, finished) = (tab.identity.agents().clone(), tab.identity.agents().clone());
        let progress = move |text: String| {
            if let Some(tab) = tabs.upgrade().and_then(|tabs| tabs.tab(key)) {
                tab.launcher.install_went(&tab, text);
            }
        };
        install_plan(tab.mtm, *plan, agent.name(), progress, move |result| {
            let Some(tab) = finished.upgrade().and_then(|tabs| tabs.tab(key)) else {
                return;
            };
            match result {
                Ok(_) => tab.launcher.start(&tab),
                Err(why) => tab.set_problem(Some(Problem::Start(why.0))),
            }
        });
    }

    /// Shows how far the installation got in the line of its overlay; the tab and the overlay are built again only as
    /// it starts and ends.
    fn install_went(&self, tab: &AgentTab, text: String) {
        if went(tab.state.borrow_mut().problem_mut(), &text) && !tab.views.show_progress(&text) {
            tab.refresh();
        }
    }
}

/// Takes the report that an installation got to `text` into `problem`, while that says the agent installs; whether
/// it did.
fn went(problem: &mut Option<Problem>, text: &str) -> bool {
    match problem {
        Some(Problem::Installing(shown)) => {
            text.clone_into(shown);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_session::install::Availability;

    #[test]
    fn a_long_installation_builds_the_tab_as_it_starts_only_and_then_sets_its_line() {
        let mut problem = Some(Problem::Installing(progress_text("Gemini", Progress::Checking)));
        let mut built = 1;
        for read in 0..1500u64 {
            if !went(
                &mut problem,
                &progress_text("Gemini", Progress::Downloading(read * 16_384)),
            ) {
                built += 1;
            }
        }
        assert_eq!(built, 1, "the overlay stays, only its line changes");
        assert_eq!(
            problem,
            Some(Problem::Installing(progress_text(
                "Gemini",
                Progress::Downloading(1499 * 16_384)
            )))
        );
        let mut ended = Some(Problem::Start("no network".into()));
        assert!(!went(&mut ended, "late"), "a report after the end changes nothing");
        assert_eq!(ended, Some(Problem::Start("no network".into())));
    }

    #[test]
    fn a_download_reports_a_few_times_a_second_and_each_new_stage_at_once() {
        let last = Cell::new(None);
        let start = Instant::now();
        let reported = (0..10_000u64)
            .filter(|read| due(&last, Progress::Downloading(read * 16_384), start))
            .count();
        assert_eq!(reported, 1);
        assert!(due(&last, Progress::Unpacking, start));
        assert!(!due(&last, Progress::Unpacking, start + PROGRESS_EVERY / 2));
        assert!(due(&last, Progress::Unpacking, start + PROGRESS_EVERY));
        assert!(due(&last, Progress::Installing, start + PROGRESS_EVERY));
    }

    #[test]
    fn an_installation_says_it_prepares_and_why_it_cannot_go_on() {
        let scratch = ide_core::testing::scratch("ui-agent-install");
        ide_session::stand_in::set_test_installs(scratch.to_path_buf(), Vec::new());
        let gemini = crate::AcpAgent::find("gemini").expect("the preset");
        let env = [("PATH".to_string(), "/nonexistent".to_string())];
        let Availability::Installable(plan) = ide_session::install::availability(&gemini, &env, &scratch) else {
            panic!("a preset that is not there can be installed");
        };
        let heard = std::cell::RefCell::new(Vec::new());
        let result = install_reporting(plan, "Gemini", |text| heard.borrow_mut().push(text));
        assert!(result.is_err(), "no npm on the self-test's PATH");
        assert_eq!(heard.into_inner(), ["Gemini wird vorbereitet …"]);
    }

    #[test]
    fn the_progress_of_an_installation_is_worded() {
        assert_eq!(progress_text("Codex", Progress::Checking), "Codex wird vorbereitet …");
        assert_eq!(progress_text("Codex", Progress::Installing), "Codex wird installiert …");
        assert!(progress_text("Codex", Progress::Downloading(2_000_000)).starts_with("Codex wird geladen: "));
    }
}
