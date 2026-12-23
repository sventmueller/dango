//! `ide-server workspace`: the server's list of workspaces from the command line (docs/phase-25.md, E390), through
//! the same calls the apps use, so a Linux server gets its first workspace without any app.

use ide_server::{CallError, Client};
use ide_wire::{Call, Endpoint, NewWorkspace, Refusal, Reply, WorkspaceEntry, WorkspaceList, refusal};

use crate::cli_error::CliError;
use crate::reach::{ASK, connect_or_start};
use crate::service;

const USAGE: &str = "usage: ide-server workspace list | add <folder> [--name <name>] [--new] [--trust] | remove <id> [--stop] | rename <id> <name> | trust <id> on|off";

/// Runs `workspace` with the words after it, starting the server where none runs.
pub(crate) fn workspace(endpoint: &Endpoint, rest: &[String]) -> Result<(), CliError> {
    let words: Vec<&str> = rest.iter().map(String::as_str).collect();
    let call = match words.as_slice() {
        ["list"] => Call::Workspaces,
        ["add", folder, options @ ..] => Call::CreateWorkspace(new_workspace(folder, options)?),
        ["remove", id] => remove(id, false),
        ["remove", id, "--stop"] => remove(id, true),
        ["rename", id, name] => {
            let client = started(endpoint)?;
            let revision = list(&client)?.revision;
            return done(&client, rename(id, name, revision));
        }
        ["trust", id, on @ ("on" | "off")] => Call::TrustWorkspace {
            id: (*id).to_owned(),
            trusted: *on == "on",
        },
        _ => return Err(CliError::Usage(USAGE)),
    };
    done(&started(endpoint)?, call)
}

fn remove(id: &str, stop: bool) -> Call {
    Call::RemoveWorkspace {
        id: id.to_owned(),
        stop,
    }
}

fn rename(id: &str, name: &str, revision: u64) -> Call {
    Call::RenameWorkspace {
        id: id.to_owned(),
        name: name.to_owned(),
        revision,
    }
}

/// The workspace `add` asks for, `folder` resolved against the current folder.
fn new_workspace(folder: &str, options: &[&str]) -> Result<NewWorkspace, CliError> {
    let mut new = NewWorkspace {
        folder: std::path::absolute(folder)?,
        name: None,
        make_folder: false,
        trust: false,
    };
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match *option {
            "--name" => new.name = Some((*options.next().ok_or(CliError::Usage(USAGE))?).to_owned()),
            "--new" => new.make_folder = true,
            "--trust" => new.trust = true,
            _ => return Err(CliError::Usage(USAGE)),
        }
    }
    Ok(new)
}

fn started(endpoint: &Endpoint) -> Result<Client, CliError> {
    connect_or_start(endpoint, service::start)
}

fn list(client: &Client) -> Result<WorkspaceList, CliError> {
    match client.call(Call::Workspaces, ASK)? {
        Reply::Workspaces(list) => Ok(list),
        _ => Err(CliError::Unexpected),
    }
}

/// Makes `call` and prints what came of it.
fn done(client: &Client, call: Call) -> Result<(), CliError> {
    let reply = client.call(call, ASK).map_err(|error| match error {
        CallError::Refused(why) => CliError::Refused(refused(&why)),
        error => CliError::Call(error),
    })?;
    match reply {
        Reply::Workspaces(list) => {
            for workspace in &list.workspaces {
                println!("{}", line(workspace));
            }
            Ok(())
        }
        Reply::Workspace(workspace) => {
            println!("{}", line(&workspace));
            Ok(())
        }
        Reply::Done => Ok(()),
        _ => Err(CliError::Unexpected),
    }
}

/// Why the server did not change its list, with what to do about it.
fn refused(why: &Refusal) -> String {
    let advice = match why.code.as_str() {
        refusal::IN_USE => "; add --stop to end it",
        refusal::OUTDATED => "; try again",
        _ => "",
    };
    format!("{why}{advice}")
}

/// One workspace as `list` prints it: id, name, trust and folder, separated by tabs.
fn line(workspace: &WorkspaceEntry) -> String {
    let trust = if workspace.trusted { "trusted" } else { "untrusted" };
    format!(
        "{}\t{}\t{trust}\t{}",
        workspace.id,
        workspace.name,
        workspace.folder.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn add_takes_its_options_and_refuses_others() {
        let new = new_workspace("/w/app", &["--name", "App", "--new", "--trust"]).unwrap();
        assert_eq!(new.folder, std::path::PathBuf::from("/w/app"));
        assert_eq!(new.name.as_deref(), Some("App"));
        assert!(new.make_folder && new.trust);
        let relative = new_workspace("app", &[]).unwrap();
        assert!(relative.folder.is_absolute(), "resolved against the current folder");
        assert!(matches!(new_workspace("/w/app", &["--name"]), Err(CliError::Usage(_))));
        assert!(matches!(new_workspace("/w/app", &["--force"]), Err(CliError::Usage(_))));
    }

    #[test]
    fn unknown_words_print_how_to_use_it() {
        let nowhere = std::path::Path::new("/nonexistent/socket");
        let endpoint = Endpoint::new(nowhere, nowhere);
        for line in ["", "list all", "trust w maybe", "remove"] {
            let rest = if line.is_empty() { Vec::new() } else { words(line) };
            assert!(matches!(workspace(&endpoint, &rest), Err(CliError::Usage(_))), "{line}");
        }
    }

    #[test]
    fn a_workspace_prints_on_one_line() {
        let entry = WorkspaceEntry {
            id: "ab12".into(),
            folder: "/home/dev/app".into(),
            name: "app".into(),
            shown: "~/app".into(),
            trusted: true,
            trusted_by: None,
        };
        assert_eq!(line(&entry), "ab12\tapp\ttrusted\t/home/dev/app");
    }
}
