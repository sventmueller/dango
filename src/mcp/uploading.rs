//! What an agent's browser may give to a page: files of its project or of the browser's own folder, and to a site
//! beyond this Mac only when the user agrees, each time.

use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use ide_mcp::link::Reason;
use ide_mcp::policy::is_this_mac;
use ide_mcp::wire::{ANSWERING, Call as Wire};
use ide_server::AskError;
use ide_ui_browser::agent::{self, Action, Caller};
use ide_wire::capability;

use super::browsing::{BEYOND, failed, paged};
use super::errands::{Call, Job, path};
use crate::window::AppContext;

/// The most files of one upload.
const MOST: usize = 20;

/// Names of files that hold keys or logins, beside the hidden ones.
const SECRET_NAMES: [&str; 6] = [
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "credentials",
    "credentials.json",
];
const SECRET_KINDS: [&str; 9] = [
    "env",
    "pem",
    "key",
    "p8",
    "p12",
    "pfx",
    "jks",
    "keystore",
    "mobileprovision",
];

pub(super) fn run(cx: &Rc<AppContext>, call: Call, job: &Job, caller: &Caller) {
    let agents = cx.browser().agents();
    let (kept, origin) = match agent::uploads_from(agents, &caller.who) {
        Ok(from) => from,
        Err(fault) => return failed(call, &fault),
    };
    let named = call.arguments["paths"].as_array().into_iter().flatten();
    let paths: Vec<PathBuf> = named.filter_map(|named| Some(path(job, named.as_str()?))).collect();
    if paths.len() > MOST {
        return call.fail(format!("At most {MOST} files can be uploaded at once."));
    }
    let roots = [job.cwd.clone(), job.project.clone(), kept];
    let (back, job, caller) = (cx.back(), job.clone(), caller.clone());
    let is_remote = job.is_remote();
    let site = origin.clone();
    let give = crate::server_agents::on_main(move |checked: Result<Vec<PathBuf>, Reason>| {
        let paths = match checked {
            Ok(_) if call.cancel.is_cancelled() => return call.fail("Cancelled."),
            Ok(paths) => paths,
            Err(why) => return call.fail(why),
        };
        let element = call.text("element").to_owned();
        let action = Action::Upload { element, origin, paths };
        back.with(|cx| {
            agent::act(cx.browser().agents(), &caller, action, move |page| {
                paged(call, page, is_remote);
            });
        });
    });
    let (client, who, errand) = (Arc::clone(&job.client), job.who.agent.clone(), job.errand.clone());
    crate::server_agents::off_main(move || {
        give(agreed(&paths, &roots, |files| {
            if is_this_mac(&site) {
                return Ok(());
            }
            let asked = Wire::Upload {
                agent: who,
                origin: site,
                files,
                errand,
            };
            match client.addon(capability::TOOLS, &asked, ANSWERING + BEYOND) {
                Ok(Some(answer)) if answer.read::<bool>().unwrap_or_default() => Ok(()),
                Ok(_) => Err("The server did not say that the user allows this, so nothing was uploaded.".into()),
                Err(AskError::Refused(why)) => Err(Reason::from(why.to_string())),
                Err(AskError::Unsupported(_)) => Err(
                    "The server of this project is older than this app and cannot ask the user about uploads, so \
                     nothing was uploaded. Ask the user to update it."
                        .into(),
                ),
                Err(why) => Err(Reason::from(format!("Nothing was uploaded: {why}."))),
            }
        }));
    });
}

/// The real paths of `paths` if they may leave `roots` and `ask` agrees to their names; what changed while it was asked
/// does not count as agreed to.
fn agreed(
    paths: &[PathBuf],
    roots: &[PathBuf],
    ask: impl FnOnce(Vec<String>) -> Result<(), Reason>,
) -> Result<Vec<PathBuf>, Reason> {
    let check = || -> Result<Vec<Checked>, Reason> { paths.iter().map(|path| checked(path, roots)).collect() };
    let before = check()?;
    ask(before.iter().map(|file| file.name.clone()).collect())?;
    if check()? != before {
        return Err("The files changed while the user was asked, so nothing was uploaded.".into());
    }
    Ok(before.into_iter().map(|file| file.real).collect())
}

#[derive(PartialEq)]
struct Checked {
    /// Where the file really lies.
    real: PathBuf,
    /// What the user reads for it.
    name: String,
    changed: Option<SystemTime>,
}

/// The file `named`, if it may go to a page.
fn checked(named: &Path, roots: &[PathBuf]) -> Result<Checked, Reason> {
    ide_core::main_guard::blocking("checking the files of an upload");
    let shown = named.display();
    let real = (named.canonicalize()).map_err(|_| format!("There is no file {shown}."))?;
    if !real.is_file() {
        return Err(Reason::from(format!("{shown} is no regular file.")));
    }
    let inside = (roots.iter())
        .filter_map(|root| root.canonicalize().ok())
        .find_map(|root| real.strip_prefix(root).ok().map(Path::to_path_buf));
    let Some(inside) = inside else {
        return Err(Reason::from(format!(
            "{shown} is outside your project and your browser's folder."
        )));
    };
    if is_secret(&inside) {
        return Err(Reason::from(format!(
            "{shown} is hidden or may hold keys or passwords, so it is not uploaded. The user can do it in a tab of \
             their own."
        )));
    }
    let about = real
        .metadata()
        .map_err(|error| format!("{shown} cannot be read: {error}."))?;
    // The user has to read the name as it is, not one that writes over the rest of the question.
    let turns = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}');
    let name = inside
        .to_string_lossy()
        .replace(|c: char| c.is_control() || turns(c), "?");
    Ok(Checked {
        name: format!("{name} ({} KB)", about.len().div_ceil(1000)),
        changed: about.modified().ok(),
        real,
    })
}

fn is_secret(inside: &Path) -> bool {
    let is_hidden = |part: Component| part.as_os_str().to_string_lossy().starts_with('.');
    let lower = |text: Option<&std::ffi::OsStr>| text.map(|text| text.to_string_lossy().to_lowercase());
    inside.components().any(is_hidden)
        || lower(inside.file_name()).is_some_and(|name| SECRET_NAMES.contains(&&*name))
        || lower(inside.extension()).is_some_and(|kind| SECRET_KINDS.contains(&&*kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_files_of_the_project_leave_it_and_only_as_the_user_saw_them() {
        let folder = std::env::temp_dir().join(format!("upload-{}", std::process::id()));
        let project = folder.join("project");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        for file in [
            "project/a.png",
            "project/.env",
            "project/.git/config",
            "project/server.PEM",
            "outside.txt",
        ] {
            std::fs::write(folder.join(file), "x").unwrap();
        }
        std::os::unix::fs::symlink(folder.join("outside.txt"), project.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(project.join(".env"), project.join("plain.txt")).unwrap();
        let roots = [project.clone()];
        let ask = |name: &str| agreed(&[project.join(name)], &roots, |_| Ok(()));

        assert_eq!(ask("a.png").unwrap(), [project.join("a.png").canonicalize().unwrap()]);
        for name in [
            ".env",
            ".git/config",
            "server.PEM",
            "link.txt",
            "plain.txt",
            "../outside.txt",
            ".",
            "none",
        ] {
            assert!(ask(name).is_err(), "{name}");
        }
        assert!(agreed(&[project.join("a.png")], &roots, |_| Err("no".into())).is_err());
        let grown = agreed(&[project.join("a.png")], &roots, |names| {
            assert!(names[0].starts_with("a.png ("), "{names:?}");
            std::fs::write(project.join("a.png"), "x".repeat(5000)).unwrap();
            Ok(())
        });
        assert!(grown.is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
