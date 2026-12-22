//! A remote workspace on its host's server (E304, docs/phase-25.md E385): after each connect the Mac has that server
//! list the workspace, trusted there once the user let it run programs there (E209), notes the id the server shows it
//! to the iPhone by, so the iPhone lists it once, and hands the iPhone the server.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_core::settings::{Settings, State, StateKey};
use ide_ui_remote::Remote;
use ide_wire::{Call, NewWorkspace, Reply};

use crate::context::AppContext;

/// How long the host's server may take for a call.
const ASK: Duration = Duration::from_secs(20);

/// The connection of `remote` was made, or it was looked up whether it may run programs there: its host's server lists
/// it, trusted there once this Mac's user let it (E209).
pub(crate) fn connected(cx: &AppContext, remote: &Rc<Remote>) {
    let Some(bin) = ide_remote::registry::bin_for(&remote.base) else {
        return;
    };
    let store = Some(cx.secrets().connections());
    let iphone = super::entitled() && Settings::load_user().get(&super::ENABLED);
    let runs = remote.runs_there();
    let target = remote.target();
    let place = place_of(&target);
    let given = State::load_user().get(&GIVEN).remove(&place);
    let home = remote.home_there();
    let mut new = NewWorkspace {
        folder: PathBuf::from(folder_there(&target.folder)),
        name: None,
        make_folder: false,
        trust: false,
    };
    let (base, connection) = (remote.base.clone(), remote.connection());
    let called = target.account();
    let back = cx.back();
    ide_core::thread::detach_or_run("listing a remote workspace on its server", move || {
        let Ok((client, pinned)) = crate::server_agents::connect_host_pinned(&bin, store.as_ref()) else {
            return;
        };
        let certificate = super::grant::Own::certificate(&client, pinned.as_deref()).unwrap_or_default();
        new.trust = is_unsent(runs, given.as_deref(), &certificate);
        let gives = new.trust;
        let entry = match client.call(Call::CreateWorkspace(new), ASK) {
            Ok(Reply::Workspace(entry)) => entry,
            other => {
                ide_core::diag::report("listing a remote workspace on its server", format!("{other:?}"));
                return;
            }
        };
        let (listed, workspace, then) = (base.clone(), entry.id.clone(), back.clone());
        ide_core::main_thread::main_soon(move || {
            then.with(|cx| crate::server_tabs::listed_there(cx, &listed, target, workspace));
        });
        let mut arrived = gives;
        if gives && !entry.trusted {
            let trust = Call::TrustWorkspace {
                id: entry.id.clone(),
                trusted: true,
            };
            let answer = client.call(trust, ASK);
            arrived = matches!(answer, Ok(Reply::Done));
            if !arrived {
                ide_core::diag::report("trusting a remote workspace on its server", format!("{answer:?}"));
            }
        }
        if arrived {
            ide_core::main_thread::main_soon(move || keep_given(&mut State::load_user(), &place, Some(certificate)));
        }
        // A server never counts a whole home folder as trusted, though it runs what the user let it (E209).
        let whole_home = home.is_some_and(|home| ide_project::trust::too_broad(&entry.folder, Path::new(&home)));
        if runs && (arrived || entry.trusted || whole_home) {
            // Tabs there that waited for it start now (E441).
            let (back, base) = (back.clone(), base.clone());
            ide_core::main_thread::main_soon(move || {
                let _ = back.with(|cx| crate::server_tabs::trust_changed(cx, &base));
                ide_ui_agent::resume_in(&base);
            });
        }
        if !iphone {
            return;
        }
        // This Mac's own ids are no other machine's, whatever that one says.
        let this_macs = ide_ui_companion::host_id();
        // Without an answer the id it had stays.
        let id = super::server::bridge_of(&client).ok().map(|prefix| {
            prefix
                .filter(|prefix| this_macs.as_ref().is_none_or(|mac| !prefix.starts_with(mac)))
                .map(|prefix| ide_server::cloud::shown_id(&prefix, &entry.folder))
        });
        let own = super::grant::Own::of(&client, called, pinned);
        drop(client);
        if let Some(id) = id {
            ide_core::main_thread::main_soon(move || served(&base, id));
        }
        if let Some(own) = own {
            super::grant::remote(&back, &connection, own);
        }
    });
}

/// The folder as the host's server takes it: one below the home folder there is relative.
fn folder_there(folder: &str) -> &str {
    match folder.strip_prefix("~/") {
        Some(rest) => rest,
        None if folder == "~" => "",
        None => folder,
    }
}

fn served(base: &Path, id: Option<String>) {
    if let Some(remote) = ide_ui_remote::remote_of(base)
        && remote.served() != id
    {
        remote.set_served(id);
        ide_ui_companion::changed();
    }
}

/// Runs `script` on the host through `connection`, writing `input` to it, and gives what it printed.
pub(super) fn run(connection: &ide_remote::Connection, script: &str, input: &str) -> Result<String, Explained> {
    let (finished, cut_short) = connection
        .run(script, "ide-server", input.as_bytes().to_vec(), ASK)
        .map_err(|failure| Explained(failure.to_string()))?;
    match cut_short {
        _ if !finished.succeeded() => Err(Explained(format!("ended with {:?}", finished.ending))),
        Some(error) => Err(Explained(error.to_string())),
        None => Ok(String::from_utf8_lossy(&finished.stdout).into_owned()),
    }
}

/// The servers that heard this Mac's yes to a remote workspace, by [`place_of`] it, each with its certificate.
const GIVEN: StateKey<BTreeMap<String, String>> = StateKey::new("remoteTrustGiven", BTreeMap::new);

/// The user let `remote` run programs there just now, which its server is to hear once, however often it heard it
/// before.
pub(crate) fn allowed(remote: &Remote) {
    keep_given(&mut State::load_user(), &place_of(&remote.target()), None);
}

/// What tells the remote workspace of `target` from the others.
fn place_of(target: &ide_remote::Target) -> String {
    format!("{}:{}", target.account(), target.folder)
}

/// Keeps that the server with `certificate` heard the yes to `place`, or with `None` that none did.
fn keep_given(state: &mut State, place: &str, certificate: Option<String>) {
    let mut given = state.get(&GIVEN);
    let before = given.clone();
    match certificate {
        Some(certificate) => drop(given.insert(place.to_owned(), certificate)),
        None => drop(given.remove(place)),
    }
    if given != before
        && let Err(error) = state.set(&GIVEN, &given)
    {
        ide_core::diag::report("keeping which server heard that it may run programs", error);
    }
}

/// Whether the server with `certificate` still has to hear the user's yes, where this Mac `runs` programs there and the
/// one with the certificate `given` heard it. It hears it once, so a trust the user took back on the iPhone stays
/// taken back (R141).
fn is_unsent(runs: bool, given: Option<&str>, certificate: &str) -> bool {
    runs && given.is_none_or(|given| !given.is_empty() && !certificate.is_empty() && given != certificate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_below_home_there_goes_to_the_server_relative() {
        assert_eq!(folder_there("~/src/app"), "src/app");
        assert_eq!(folder_there("~"), "");
        assert_eq!(folder_there("/opt/app"), "/opt/app");
        assert_eq!(folder_there("src/app"), "src/app");
    }

    /// A connection whose ssh reads no configuration and has no master to go through, so it fails at once.
    #[test]
    fn a_host_ssh_cannot_reach_gives_nothing() {
        let dir = ide_core::testing::Scratch::new("served-unreachable");
        let target = ide_remote::Target {
            host: "box".into(),
            port: None,
            user: None,
            folder: String::new(),
        };
        let options = vec!["-F".to_owned(), "/dev/null".to_owned()];
        let connection = ide_remote::Connection::with_options(target, dir.path().join("c"), Vec::new(), options, None);
        assert!(run(&connection, "ide-server version", "").is_err());
    }

    #[test]
    fn a_server_hears_the_yes_once_and_a_mere_connection_brings_no_trust_back() {
        assert!(is_unsent(true, None, "aa"), "it was out of reach when the user said so");
        assert!(!is_unsent(true, Some("aa"), "aa"), "it may have been taken back there");
        assert!(is_unsent(true, Some("aa"), "bb"), "another server never heard it");
        assert!(!is_unsent(true, Some("aa"), ""), "it does not say which it is");
        assert!(!is_unsent(true, Some(""), "aa"));
        assert!(!is_unsent(false, None, "aa"), "nobody said yes");
    }

    #[test]
    fn a_new_yes_is_sent_again_though_the_server_heard_one() {
        let dir = ide_core::testing::Scratch::new("served-given");
        let state = || State::load(dir.path().join("state.json"));
        let given = || state().get(&GIVEN).remove("me@box:app");
        keep_given(&mut state(), "me@box:app", Some("aa".into()));
        assert!(!is_unsent(true, given().as_deref(), "aa"), "also after a restart");
        keep_given(&mut state(), "me@box:app", None);
        assert!(is_unsent(true, given().as_deref(), "aa"));
    }
}
