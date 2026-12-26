//! A workspace's folders and files for the iPhone while no Mac client has it open (stage 6d, E301): listing, reading
//! and previewing them in the folder on this machine, and creating and saving files in one the user trusts (E22).

use ide_agent_host::files;
use ide_agent_host::git::Here;
use ide_companion::{Action, Detail, MAX_FILE_BYTES, Want, relative_path};
use ide_core::explain::Explained;
use ide_server_agents::sessions::Agent;
use ide_server_tabs::place::not_trusted;
use splat_i18n::t;

use super::Host;
use super::commands::{Handled, refused};
use super::companion::Identity;
use super::git::in_git;
use super::open::place;

/// What the server does with `action` about a workspace's files, `None` for any other action.
pub(crate) fn carry_out(hub: &dyn Host, identity: &Identity, agents: &[Agent], action: &Action) -> Option<Handled> {
    let (workspace, path) = match action {
        Action::Fetch(
            Want::Folder { workspace, path } | Want::File { workspace, path } | Want::Preview { workspace, path },
        )
        | Action::CreateFile { workspace, path, .. }
        | Action::SaveFile { workspace, path, .. } => (workspace, path),
        _ => return None,
    };
    let place = match place(hub, identity, agents, workspace) {
        Ok(place) => place,
        Err(why) => return Some(refused(why)),
    };
    let Some(path) = relative_path(path).filter(|path| !in_git(std::path::Path::new(path))) else {
        return Some(Handled::Refused(files::outside()));
    };
    let root = place.folder;
    Some(match action {
        Action::Fetch(Want::Folder { .. }) => detail(files::listing(&root, path)),
        Action::Fetch(Want::File { .. }) => detail(files::file_text(&root, &path, place.trusted, Here::Server)),
        Action::Fetch(Want::Preview { .. }) => match files::prepared(&root, &path, Here::Server) {
            Ok((preview, Some(file))) => Handled::DetailAsset(Detail::Preview(preview), file),
            Ok((preview, None)) => Handled::Detail(Detail::Preview(preview)),
            Err(why) => Handled::Refused(why.0),
        },
        _ if !place.trusted => refused(not_trusted()),
        Action::CreateFile { text, .. } | Action::SaveFile { text, .. } if text.len() > MAX_FILE_BYTES => {
            refused(t("Der Text ist zu lang für eine Datei vom iPhone."))
        }
        Action::CreateFile { text, .. } => written(files::write_new(&root, &path, text.as_bytes(), Here::Server)),
        Action::SaveFile { text, revision, .. } => {
            written(files::write_over(&root, &path, text.as_bytes(), revision, Here::Server))
        }
        _ => return None,
    })
}

fn detail(result: Result<Detail, Explained>) -> Handled {
    match result {
        Ok(detail) => Handled::Detail(detail),
        Err(why) => Handled::Refused(why.0),
    }
}

fn written(result: Result<(), Explained>) -> Handled {
    match result {
        Ok(()) => Handled::Done,
        Err(why) => Handled::Refused(why.0),
    }
}

#[cfg(test)]
mod tests;
