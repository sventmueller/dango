//! The CI of a workspace's branch for the iPhone: runs and jobs, a job's log, rerunning and handing a failure to an
//! agent (E252). Only for a folder the user trusts, as the CI panel talks to the service only there.

use std::rc::Rc;

use ide_ci::{Client, FolderCi, Unavailable};
use ide_core::explain::{Explain, Explained};
use ide_server::cloud::ci as shared;
use splat_i18n::t;

use ide_ui_companion::{Answer, At, Off, no_workspace, not_trusted};

use super::find_controller;
use crate::window::AppContext;

/// A workspace's CI as found on the main thread: the panel's client if it read one, and the repository.
struct Ci {
    client: Option<Client>,
    remote: bool,
    at: At,
}

impl Ci {
    fn of(cx: &AppContext, prefix: &str, workspace: &str) -> Result<Ci, Explained> {
        let controller = find_controller(cx, prefix, workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
        if !controller.folder().is_trusted() {
            return Err(Explained(not_trusted().to_owned()));
        }
        Ok(Ci {
            client: crate::ci_panel::client_of(&controller),
            remote: crate::window::remote_of(&controller).is_some(),
            at: At::of(cx.companion(), prefix, workspace)?,
        })
    }

    /// The client of the folder's service; blocks on the network.
    fn client(&self) -> Result<Client, Explained> {
        if let Some(client) = &self.client {
            return Ok(client.clone());
        }
        if self.remote {
            return Err(Explained(
                t("Der Mac hat die CI dieses Arbeitsbereichs noch nicht gelesen. Öffne ihr Panel auf dem Mac.")
                    .to_owned(),
            ));
        }
        crate::ci_panel::client(self.at.root()).map_err(|e| Explained(crate::ci_panel::problem(&e)))
    }

    /// The branch and HEAD commit; blocks.
    fn head(&self) -> Result<(Option<String>, String), Explained> {
        let repo = self.at.repo()?;
        let unread = |error: ide_git::Error| Explained(error.explain());
        let sha = (repo.head().map_err(unread)?)
            .ok_or_else(|| Explained(t("Das Repository hat noch keinen Commit.").to_owned()))?;
        Ok((repo.current_branch().map_err(unread)?, sha.to_string()))
    }

    /// The CI of the branch the folder has checked out; blocks on the network.
    fn folder(&self) -> Result<FolderCi, Explained> {
        let client = self.client()?;
        let (branch, sha) = self.head()?;
        Ok(FolderCi::with(client, branch, sha))
    }
}

/// Why a folder's CI cannot be shown, in the words of the CI panel.
fn words(why: &Unavailable) -> String {
    match why {
        Unavailable::Failed(error) => crate::ci_panel::problem(error),
        Unavailable::Gone(_) => shared::gone().to_owned(),
        Unavailable::Unknown(_) | Unavailable::SignIn { .. } => why.to_string(),
    }
}

pub(super) fn runs(cx: &AppContext, prefix: &str, workspace: &str, answer: Answer) {
    let ci = match Ci::of(cx, prefix, workspace) {
        Ok(ci) => ci,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Thread("companion-ci"), move || shared::runs(&ci.folder()?, words));
}

pub(super) fn log(cx: &AppContext, prefix: &str, workspace: &str, job: &str, answer: Answer) {
    let job = match shared::job_ids(job) {
        Ok(job) => job,
        Err(why) => return answer.done(Err(why)),
    };
    let ci = match Ci::of(cx, prefix, workspace) {
        Ok(ci) => ci,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Thread("companion-ci"), move || {
        shared::log(&ci.folder()?, job, words)
    });
}

pub(super) fn rerun(cx: &AppContext, prefix: &str, workspace: &str, run: &str, answer: Answer) {
    let run = match shared::run_id(run) {
        Ok(run) => run,
        Err(why) => return answer.done(Err(why)),
    };
    let ci = match Ci::of(cx, prefix, workspace) {
        Ok(ci) => ci,
        Err(why) => return answer.done(Err(why)),
    };
    let work = move || shared::rerun(&ci.folder()?, run, words);
    answer.after(Off::Thread("companion-ci"), work, |_, result, answer| {
        answer.done(result)
    });
}

pub(super) fn fix(cx: &AppContext, prefix: &str, workspace: &str, job: &str, answer: Answer) {
    let job = match shared::job_ids(job) {
        Ok(job) => job,
        Err(why) => return answer.done(Err(why)),
    };
    let ci = match Ci::of(cx, prefix, workspace) {
        Ok(ci) => ci,
        Err(why) => return answer.done(Err(why)),
    };
    let root = ci.at.root().to_path_buf();
    let work = move || shared::failure(&ci.folder()?, job, words);
    let (prefix, workspace) = (prefix.to_owned(), workspace.to_owned());
    let back = cx.back();
    answer.after(Off::Thread("companion-ci"), work, move |_, read, answer| {
        let Some(cx) = back.with(Rc::clone) else {
            return answer.refuse(no_workspace());
        };
        let cx = &cx;
        let result = read.and_then(|failure| {
            let controller =
                find_controller(cx, &prefix, &workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
            // The window keeps its id when the user opens another folder in it.
            if controller.folder().project_root().as_ref() != Some(&root) {
                return Err(Explained(no_workspace().to_owned()));
            }
            if !controller.folder().is_trusted() {
                return Err(Explained(not_trusted().to_owned()));
            }
            let tab = crate::ci_panel::open_agent(&controller)
                .ok_or_else(|| Explained(t("Der Mac konnte den Thread nicht öffnen.").to_owned()))?;
            Ok((tab, failure))
        });
        match result {
            Ok((tab, failure)) => ide_ui_companion::prompt(&tab, &failure.draft, vec![failure.log], answer),
            Err(why) => answer.done(Err(why)),
        }
    });
}

#[cfg(test)]
mod tests;
