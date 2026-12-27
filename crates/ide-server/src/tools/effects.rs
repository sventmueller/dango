//! What the server does through the same commands the iPhone sends: terminals, commits, pushes, CI and orders.

use ide_companion::{Action, Change, Detail, Want};
use ide_mcp::catalog::Group;
use ide_mcp::link::Reason;
use ide_mcp::reading::foreign;
use ide_server_cloud::direct;
use ide_server_cloud::outcome::Handled;
use ide_thread::actor::Actor;
use splat_i18n::{t, tf};

use super::asking;
use super::calls::{Asked, Call, Project, Who};
use super::words::{Words, arguments, whole};
use crate::hub::Hub;

/// Carries out `action` for `who`, wherever it runs.
pub(super) fn act(hub: &Hub, action: &Action, who: &Who) -> Result<Option<Detail>, Reason> {
    match direct::carry_out_for(hub, action, Actor::agent(&who.name, None)) {
        Handled::Done | Handled::Silent => Ok(None),
        Handled::Detail(detail) | Handled::DetailAsset(detail, _) => Ok(Some(detail)),
        // It may hold what Git, a hook or another server said.
        Handled::Refused(why) | Handled::NotRun(why) => Err(foreign("the error", &why).into()),
        Handled::Unclear(why) => Err(Reason::from(format!(
            "{}\nIt may have happened; look before you try again.",
            foreign("the error", &why)
        ))),
        Handled::Forward { .. } => Err("Nobody carried this out.".into()),
    }
}

/// The working copy as the user saw it when asked about a commit or a push.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Shown {
    branch: Option<String>,
    head: String,
    /// What a commit takes, each file with how it changed.
    files: Vec<(String, Change)>,
    /// Where a push goes.
    target: String,
}

fn look(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<Shown, Reason> {
    let want = Action::Fetch(Want::Git {
        workspace: project.id.clone(),
    });
    let Some(Detail::Git(git)) = act(hub, &want, who)? else {
        return Err("This project has no Git repository.".into());
    };
    if let Some(why) = git.reason {
        return Err(foreign("the error", &why).into());
    }
    let pushes = call.tool.name == "push";
    let target = if pushes {
        direct::push_target(hub, &project.folder).map_err(|why| Reason::from(foreign("the error", &why.0)))?
    } else {
        String::new()
    };
    // What is not committed yet has no part in a push.
    let files = git.files.into_iter().filter(|_| !pushes);
    Ok(Shown {
        branch: git.branch,
        head: git.head,
        files: files.map(|file| (file.path, file.change)).collect(),
        target,
    })
}

/// Asks the user about an effect; for a commit or a push the answer holds for what they were shown.
pub(super) fn agree(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<Option<Shown>, Reason> {
    let is_git = matches!(call.tool.name, "commit" | "push");
    let shown = is_git.then(|| look(hub, call, who, project)).transpose()?;
    let words = words(call, who, project, shown.as_ref())?;
    asking::ask(hub, (who, project), call.tool.name, words, &call.cancel)?;
    Ok(shown)
}

/// The commit `asked` is about, once the working copy still is what the user agreed to.
fn agreed_head(hub: &Hub, asked: &Asked<'_>, who: &Who, project: &Project) -> Result<String, Reason> {
    let shown = (asked.git.as_ref()).ok_or("The user was not asked about this.")?;
    if look(hub, asked.call, who, project)? != *shown {
        return Err(
            "The branch, the changed files or where the push goes changed while the user was asked, so nothing was done. Call this again to ask about what is there now."
                .into(),
        );
    }
    Ok(shown.head.clone())
}

fn words(call: &Call, who: &Who, project: &Project, git: Option<&Shown>) -> Result<Words, Reason> {
    let (name, project) = (&who.name, &project.name);
    let branch = git.and_then(|git| git.branch.as_deref()).unwrap_or("?");
    let (title, detail, command) = match call.tool.name {
        "run_in_terminal" => (
            tf("Darf „{}“ in „{}“ einen Befehl ausführen?", &[name, project]),
            String::new(),
            Some(whole(
                call.text("command"),
                "Write it into a script file in the project and run that.",
            )?),
        ),
        "commit" => (
            tf("Darf „{}“ in „{}“ alle Änderungen committen?", &[name, project]),
            tf(
                "Branch {}, geänderte Dateien: {}",
                &[branch, &git.map_or(0, |git| git.files.len()).to_string()],
            ),
            Some(whole(call.text("message"), "Shorten the commit message.")?),
        ),
        "push" => (
            tf("Darf „{}“ den Branch „{}“ von „{}“ pushen?", &[name, branch, project]),
            t("Die Commits werden damit für andere sichtbar.").to_owned(),
            git.map(|git| git.target.clone()),
        ),
        "rerun_ci" => (
            tf("Darf „{}“ den CI-Lauf in „{}“ wiederholen?", &[name, project]),
            t("Die gescheiterten Jobs laufen noch einmal.").to_owned(),
            None,
        ),
        _ => (
            tf("Darf „{}“ Dateien in „{}“ ändern?", &[name, project]),
            String::new(),
            Some(format!("{} {}", call.tool.name, arguments(&call.arguments))),
        ),
    };
    Ok(Words {
        title,
        detail,
        command,
        always: None,
    })
}

pub(super) fn run(hub: &Hub, asked: &Asked<'_>, who: &Who, project: &Project) -> Result<String, Reason> {
    debug_assert_eq!(asked.call.tool.group, Group::Effects);
    let workspace = project.id.clone();
    let text = |name: &str| asked.call.text(name).to_owned();
    let (action, done) = match asked.call.tool.name {
        "run_in_terminal" => (
            Action::NewTerminal {
                workspace,
                command: Some(text("command")),
            },
            "The command runs in a new terminal; `workspaces` lists it, `read_terminal` reads it.",
        ),
        "commit" => (
            Action::Commit {
                workspace,
                message: text("message"),
                head: agreed_head(hub, asked, who, project)?,
            },
            "Committed.",
        ),
        "push" => {
            let head = agreed_head(hub, asked, who, project)?;
            (Action::Push { workspace, head }, "Pushed.")
        }
        "rerun_ci" => (
            Action::RerunCi {
                workspace,
                run: text("run"),
            },
            "The failed jobs run again; follow them with `ci_status`.",
        ),
        _ => return Err("The server does not know this tool.".into()),
    };
    asked.call.go_on()?;
    act(hub, &action, who)?;
    Ok(done.to_owned())
}
