//! Fetch, pull and push, with progress and cancel: a pull that cannot fast-forward asks how to join the branches, and
//! a pull that a commit asked for is followed by a push.

use ide_git::{Error, PullMode, PullOptions, Repository};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::back::Back;
use objc2::MainThreadOnly;
use objc2_app_kit::NSWindow;
use splat_i18n::t;

use super::model::Task;
use super::panel::GitPanel;
use super::parts::Remote;
use super::text::Problem;
use super::{access, sheets, work};
use model::Next;

impl Remote {
    /// Fetches, pulls or pushes; with the feature `secrets` a push checks the commits it would send first.
    pub(crate) fn run(&self, panel: &GitPanel, task: Task) {
        #[cfg(feature = "secrets")]
        if task == Task::Push {
            return super::secrets::before_push(panel);
        }
        self.start(panel, task, PullMode::default());
    }

    /// Pushes without another check.
    #[cfg(feature = "secrets")]
    pub(crate) fn push(&self, panel: &GitPanel) {
        self.start(panel, Task::Push, PullMode::default());
    }

    /// What follows a commit: a push for `Task::Push`, a pull and then a push for `Task::Pull`.
    pub(crate) fn after_commit(&self, panel: &GitPanel, task: Task) {
        self.push_after_pull.set(task == Task::Pull);
        self.run(panel, task);
    }

    /// Runs `task`, which talks to the remote; a pull joins diverged branches as `mode` says.
    fn start(&self, panel: &GitPanel, task: Task, mode: PullMode) {
        let Some(repo) = panel.repo() else { return };
        let forwarding = self
            .forward_agent
            .take()
            .then(|| access::at(repo.policy(), repo.root()));
        let cancel = ide_git::Cancel::new();
        if !panel.begin(task, Some(cancel.clone())) {
            return;
        }
        let handle = panel.handle();
        let upstream = panel.read().branch.upstream.clone();
        let has_upstream = upstream.is_some();
        // Only git on this Mac asks; a server's git never gets this Mac's credentials.
        let here = forwarding.is_none() && matches!(crate::host::host().place(repo.root()), ide_git::Where::Here);
        let Some(app) = panel.app() else { return panel.end() };
        let asking = here
            .then(|| crate::askpass::open(&app.shared.prompts, panel, &cancel))
            .flatten();
        let token = asking.as_ref().map(crate::askpass::Asking::token);
        let back = Back::new(&app, panel.mtm());
        let progress_goes = handle.clone();
        work::long(
            move || {
                let repo = match (forwarding, &asking) {
                    (Some(at), _) => at
                        .git(repo.root())?
                        .forwarding_agent()
                        .discover(repo.root(), at.policy)?,
                    (None, Some(asking)) => {
                        let url = model::remote_url(&repo.remotes()?, task, upstream.as_deref());
                        asking.repository(&repo, url.as_deref())
                    }
                    (None, None) => repo,
                };
                let mut progress = super::progress::sink(progress_goes);
                match task {
                    Task::Fetch => repo.fetch(&ide_git::FetchOptions::default(), &mut progress, &cancel),
                    Task::Pull => {
                        let options = PullOptions {
                            mode,
                            ..PullOptions::default()
                        };
                        repo.pull(&options, &mut progress, &cancel)
                    }
                    _ => push(&repo, has_upstream, &mut progress, &cancel),
                }
            },
            move |result| {
                if let Some(token) = token {
                    let refused = matches!(result, Some(Err(Error::AuthFailed { .. })));
                    back.with(|app| crate::askpass::finished(&app.shared.prompts, &token, !refused));
                }
                handle.with(|panel| panel.remote().pull_done(panel, task, result));
            },
        );
    }

    /// A pull that cannot fast-forward asks how to join the branches instead of only saying so.
    fn pull_done(&self, panel: &GitPanel, task: Task, result: Option<ide_git::Result<()>>) {
        let next = model::next(task, result.as_ref());
        let window = panel.controller().and_then(|c| c.window());
        if let (Next::AskAgent, Some(Err(error)), Some(window)) = (next, &result, &window) {
            panel.end();
            self.push_after_pull.set(false);
            return ask_agent(window, panel, task, error);
        }
        let (Next::AskMode, Some(window)) = (next, window) else {
            self.done(panel, result);
            return;
        };
        panel.end();
        let handle = panel.handle();
        sheets::pull_mode(&window, move |mode| {
            handle.with(|panel| match mode {
                Some(mode) => panel.remote().start(panel, Task::Pull, mode),
                None => {
                    panel.remote().push_after_pull.set(false);
                    panel.start_refresh();
                }
            });
        });
    }

    /// A git command that may take minutes is over: a pull that a commit asked for is followed by its push; else the
    /// problem shows, if any, and git is read again.
    pub(crate) fn done(&self, panel: &GitPanel, result: Option<ide_git::Result<()>>) {
        panel.end();
        let push = self.push_after_pull.take();
        if model::push_follows(push, result.as_ref()) {
            self.run(panel, Task::Push);
            return;
        }
        match result {
            Some(Ok(())) | Some(Err(Error::Cancelled)) => {}
            Some(Err(error)) => panel.report(&error),
            None => panel.set_problem(Some(Problem::plain(t("Git ist unerwartet abgebrochen.")))),
        }
        panel.start_refresh();
    }
}

/// Says that the server has no credentials for the remote and offers `task` again with this Mac's ssh agent forwarded
/// for it alone, which the user has to choose.
fn ask_agent(window: &NSWindow, panel: &GitPanel, task: Task, error: &Error) {
    let handle = panel.handle();
    Alert::new(window.mtm(), &super::text::problem(error).message)
        .warning()
        .informative(t(
            "Mit Agent-Weiterleitung nutzt der Server für diesen einen Vorgang die SSH-Schlüssel dieses Macs. Wer auf dem Server Root-Rechte hat, kann sie währenddessen ebenfalls nutzen.",
        ))
        .button(t("Mit Agent-Weiterleitung erneut versuchen"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .sheet(window, move |response| {
            handle.with(|panel| {
                if ide_ui_common::alert::first(response) {
                    panel.remote().forward_agent.set(true);
                    panel.remote().start(panel, task, PullMode::default());
                } else {
                    panel.start_refresh();
                }
            });
        });
}

/// Pushes the branch; one without an upstream goes to `origin`, or the only remote, and gets it as its upstream.
fn push(
    repo: &Repository,
    has_upstream: bool,
    progress: &mut dyn FnMut(&ide_git::Progress),
    cancel: &ide_git::Cancel,
) -> ide_git::Result<()> {
    let mut options = ide_git::PushOptions::default();
    if !has_upstream {
        let remotes = repo.remotes()?;
        let names: Vec<&str> = remotes.iter().map(|r| r.name.as_str()).collect();
        let remote = model::push_remote(&names).ok_or_else(|| Error::NoUpstream { output: String::new() })?;
        options = ide_git::PushOptions {
            remote: Some(remote.to_string()),
            refspec: Some("HEAD".into()),
            set_upstream: true,
        };
    }
    repo.push(&options, progress, cancel).map(drop)
}

mod model;
