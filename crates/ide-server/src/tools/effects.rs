//! What the server does through the same commands the iPhone sends: terminals, commits, pushes, CI, orders and
//! workspaces.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_companion::{Action, Change, Detail, OrderAct, OrderView, Want};
use ide_core::explain::Explained;
use ide_mcp::catalog::Group;
use ide_mcp::link::Reason;
use ide_mcp::reading::foreign;
use ide_server_cloud::outcome::Handled;
use ide_server_cloud::{Host, direct};
use ide_server_common::origin::Asker;
use ide_thread::actor::Actor;
use ide_wire::{NewWorkspace, Reply};
use splat_i18n::{t, tf};

use super::asking;
use super::calls::{Asked, Call, Project, Who};
use super::words::{Words, arguments, whole};
use super::{automations, terminals};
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
    /// What these files hold.
    contents: String,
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
    let (target, contents) = match pushes {
        true => (direct::push_target(hub, &project.folder), Ok(String::new())),
        false => (Ok(String::new()), direct::contents_mark(hub, &project.folder)),
    };
    let told = |why: Explained| Reason::from(foreign("the error", &why.0));
    let (target, contents) = (target.map_err(told)?, contents.map_err(told)?);
    // What is not committed yet has no part in a push.
    let files = git.files.into_iter().filter(|_| !pushes);
    Ok(Shown {
        branch: git.branch,
        head: git.head,
        files: files.map(|file| (file.path, file.change)).collect(),
        contents,
        target,
    })
}

/// What the user agreed to as it was when they were asked, for which alone the answer holds.
#[derive(Debug)]
pub(super) enum Seen {
    Nothing,
    Git(Shown),
    Terminal(terminals::Target),
    Automation(Box<automations::Change>),
    Folder(PathBuf),
}

/// Asks the user about an effect.
pub(super) fn agree(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<Seen, Reason> {
    let (words, seen) = match call.tool.name {
        "commit" | "push" => {
            let shown = look(hub, call, who, project)?;
            (words(call, who, project, Some(&shown))?, Seen::Git(shown))
        }
        "type_in_terminal" | "close_terminal" => {
            let (words, target) = terminals::agree(hub, call, who, project)?;
            (words, Seen::Terminal(target))
        }
        "set_automation" | "run_automation" | "remove_automation" => {
            let (words, change) = automations::agree(hub, call, who, project)?;
            (words, Seen::Automation(Box::new(change)))
        }
        "open_workspace" => {
            let folder = trusted_folder(hub, call)?;
            let title = tf("Darf „{}“ einen Ordner als Arbeitsbereich öffnen?", &[&who.name]);
            let words = Words {
                title,
                detail: t("Der Ordner liegt in einem, dem du schon vertraust.").to_owned(),
                command: Some(folder.display().to_string()),
                always: None,
            };
            (words, Seen::Folder(folder))
        }
        "steer_order" => (order_words(hub, call, who, project)?, Seen::Nothing),
        _ => (words(call, who, project, None)?, Seen::Nothing),
    };
    asking::ask(hub, (who, project), call.tool.name, words, &call.cancel)?;
    Ok(seen)
}

/// The folder `call` names, which the user trusts already.
fn trusted_folder(hub: &Hub, call: &Call) -> Result<PathBuf, Reason> {
    let named = Path::new(call.text("folder"));
    if !named.is_absolute() {
        return Err("Name the folder by its absolute path.".into());
    }
    let folder = named.canonicalize().map_err(|error| error.to_string())?;
    if !folder.is_dir() {
        return Err("This is no folder.".into());
    }
    if !hub.tabs().trusts(&folder) {
        return Err(
            "The user does not trust this folder, which only they can change. Make the worktree inside a trusted project, or ask them to open the folder."
                .into(),
        );
    }
    Ok(folder)
}

fn open_workspace(hub: &Hub, call: &Call, who: &Who, seen: &Path) -> Result<String, Reason> {
    let folder = trusted_folder(hub, call)?;
    if folder != seen {
        return Err("The path leads elsewhere than when the user was asked, so nothing was done.".into());
    }
    let new = NewWorkspace {
        folder,
        name: Some(call.text("name").trim().to_owned()).filter(|name| !name.is_empty()),
        make_folder: false,
        trust: false,
    };
    call.go_on()?;
    let asker = Asker {
        actor: Actor::agent(&who.name, None),
        on_phone: false,
    };
    match hub.create_workspace(new, &asker) {
        Reply::Workspace(entry) => {
            let id = (hub.companion().identity().ids()).workspace(&entry.folder);
            Ok(format!("Workspace {id} is open for new threads and terminals."))
        }
        Reply::Refused(why) => Err(foreign("the error", &why.reason).into()),
        _ => Err("The server did not open the workspace.".into()),
    }
}

/// What `call` has an order do; what stands in for the user's judgement of a plan or a result is not among it.
fn order_act(call: &Call) -> Result<OrderAct, Reason> {
    let text = || match call.text("text").trim() {
        "" => Err(Reason::from("This needs a `text`.")),
        text => Ok(text.to_owned()),
    };
    Ok(match call.text("act") {
        "comment" => OrderAct::Comment(text()?),
        "send_back" => OrderAct::Back(text()?),
        "answer" => OrderAct::Answer {
            request: match call.text("request") {
                "" => return Err("Name the question by its `request` id.".into()),
                request => request.to_owned(),
            },
            text: text()?,
        },
        "continue" => OrderAct::Continue,
        "resume" => OrderAct::Resume,
        "abort" => OrderAct::Abort,
        _ => return Err("The server does not know this step.".into()),
    })
}

/// What a question about steering `order` shows of it: its title, and the question an answer is for. A request to allow
/// something is the user's alone.
fn order_detail(order: &OrderView, act: &OrderAct) -> Result<String, Reason> {
    let OrderAct::Answer { request, .. } = act else {
        return Ok(order.title.clone());
    };
    match order.requests.iter().find(|asked| asked.id == *request) {
        Some(asked) if asked.permission => {
            Err("This asks to allow something, which only the user does. Tell them that it waits.".into())
        }
        Some(asked) => Ok(format!("{}\n{}", order.title, asked.text)),
        None => Err("The order has no such question; `read_order` lists what waits.".into()),
    }
}

/// The question about steering an order.
fn order_words(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<Words, Reason> {
    let act = order_act(call)?;
    let session = call.text("order").to_owned();
    let Some(Detail::Order(order)) = self::act(hub, &Action::Fetch(Want::Order { session }), who)? else {
        return Err("There is no such order; `workspaces` lists them.".into());
    };
    let detail = order_detail(&order, &act)?;
    let named = [who.name.as_str(), &project.name];
    let title = match &act {
        OrderAct::Comment(_) => tf("Darf „{}“ einen Auftrag in „{}“ kommentieren?", &named),
        OrderAct::Back(_) => tf("Darf „{}“ einen Auftrag in „{}“ zurückgeben?", &named),
        OrderAct::Answer { .. } => tf(
            "Darf „{}“ für dich eine Frage eines Auftrags in „{}“ beantworten?",
            &named,
        ),
        OrderAct::Abort => tf("Darf „{}“ einen Auftrag in „{}“ abbrechen?", &named),
        _ => tf("Darf „{}“ einen Auftrag in „{}“ fortsetzen?", &named),
    };
    let text = match act {
        OrderAct::Comment(text) | OrderAct::Back(text) | OrderAct::Answer { text, .. } => Some(text),
        _ => None,
    };
    Ok(Words {
        title,
        detail,
        command: text.map(|text| whole(&text, "Shorten the text.")).transpose()?,
        always: None,
    })
}

/// The commit `asked` is about, once the working copy still is what the user agreed to.
fn agreed_head(hub: &Hub, asked: &Asked<'_>, who: &Who, project: &Project) -> Result<String, Reason> {
    let Seen::Git(shown) = &asked.seen else {
        return Err("The user was not asked about this.".into());
    };
    if look(hub, asked.call, who, project)? != *shown {
        return Err(
            "The branch, the changed files, what they hold or where the push goes changed while the user was asked, so nothing was done. Call this again to ask about what is there now."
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

pub(super) fn run(hub: &Arc<Hub>, asked: &Asked<'_>, who: &Who, project: &Project) -> Result<String, Reason> {
    debug_assert_eq!(asked.call.tool.group, Group::Effects);
    match &asked.seen {
        Seen::Terminal(target) => return terminals::run(hub, asked.call, who, target),
        Seen::Automation(change) => return automations::run(hub, asked.call, project, change),
        Seen::Folder(folder) => return open_workspace(hub, asked.call, who, folder),
        Seen::Nothing | Seen::Git(_) => {}
    }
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
        "steer_order" => (
            Action::Order {
                session: text("order"),
                act: order_act(asked.call)?,
            },
            "Done; `read_order` shows where it stands.",
        ),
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

#[cfg(test)]
mod tests {
    use ide_companion::OrderRequest;

    use super::*;

    #[test]
    fn an_answer_shows_its_question_and_never_allows_anything() {
        let request = |id: &str, permission| OrderRequest {
            id: id.into(),
            permission,
            text: "Which port?".into(),
        };
        let order = OrderView {
            title: "Checkout".into(),
            requests: vec![request("q", false), request("p", true)],
            ..OrderView::default()
        };
        let answer = |request: &str| OrderAct::Answer {
            request: request.into(),
            text: "5173".into(),
        };
        assert_eq!(order_detail(&order, &answer("q")), Ok("Checkout\nWhich port?".into()));
        assert!(order_detail(&order, &answer("p")).is_err());
        assert!(order_detail(&order, &answer("gone")).is_err());
        assert_eq!(order_detail(&order, &OrderAct::Abort), Ok("Checkout".into()));
    }
}
