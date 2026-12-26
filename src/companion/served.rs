//! A remote workspace on its host's server (E304, docs/phase-25.md E385): after each connect the Mac has that server
//! list the workspace, trusted there once the user let it run programs there (E209), notes the id the server shows it
//! to the iPhone by, so the iPhone lists it once, and hands the iPhone the server.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::settings::{Settings, State};
use ide_grant::remote::{folder_there, is_unsent, keep_given, place_of};
use ide_ui_remote::Remote;
use ide_wire::{Call, NewWorkspace, Reply};

use crate::window::AppContext;

/// How long the host's server may take for a call.
const ASK: Duration = Duration::from_secs(20);

/// The connection of `remote` was made, or it was looked up whether it may run programs there: its host's server lists
/// it, trusted there once this Mac's user let it.
pub(crate) fn connected(cx: &AppContext, remote: &Rc<Remote>) {
    let Some(bin) = ide_remote::registry::bin_for(&remote.base) else {
        return;
    };
    let store = Some(cx.secrets().connections());
    let iphone = super::entitled() && Settings::load_user().get(&super::ENABLED);
    let runs = remote.runs_there();
    let target = remote.target();
    let place = place_of(&target);
    let given = ide_grant::remote::given(&place);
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
        let (client, pinned) = match crate::server_agents::connect_host_pinned(&bin, store.as_ref()) {
            Ok(reached) => reached,
            Err(why) => {
                let why = why.map_or_else(|| "no answer".to_string(), |why| why.0);
                ide_core::diag::report("reaching a remote workspace's server", why);
                return;
            }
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
        // A server never counts a whole home folder as trusted, though it runs what the user let it.
        let whole_home = home.is_some_and(|home| ide_project::trust::too_broad(&entry.folder, Path::new(&home)));
        if runs && (arrived || entry.trusted || whole_home) {
            // Tabs there that waited for it start now.
            let (back, base) = (back.clone(), base.clone());
            ide_core::main_thread::main_soon(move || {
                back.with(|cx| {
                    crate::server_tabs::trust_changed(cx, &base);
                    ide_ui_agent::resume_in(cx.agent(), &base);
                });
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
            let back = back.clone();
            ide_core::main_thread::main_soon(move || {
                back.with(|cx| served(cx, &base, id));
            });
        }
        if let Some(own) = own {
            super::grant::remote(&back, &connection, own);
        }
    });
}

fn served(cx: &AppContext, base: &Path, id: Option<String>) {
    if let Some(remote) = ide_ui_remote::remote_of(base)
        && remote.served() != id
    {
        remote.set_served(id);
        ide_ui_companion::changed(cx.companion());
    }
}

/// The user let `remote` run programs there just now, which its server is to hear once, however often it heard it
/// before.
pub(crate) fn allowed(remote: &Remote) {
    keep_given(&mut State::load_user(), &place_of(&remote.target()), None);
}
