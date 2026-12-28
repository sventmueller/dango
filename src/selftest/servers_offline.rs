//! The `servers-offline` scenario (E385): "Server hinzufügen …" of the workspaces panel adds the server of a machine
//! no name resolves to, which the panel heads as unreachable and the app keeps; once it answers, here through the
//! self-test's own server, "Neuer Arbeitsbereich …" of its heading picks a folder there in a sheet, makes the workspace
//! and opens it as a remote one, and "Server entfernen" forgets the server.

use std::path::Path;
use std::sync::Arc;

use ide_remote::{State, Target};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_workspaces::panel::{RemoteAction, ServersHost, WorkspacesHost};
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::helpers::end_sheets;
use super::helpers::{self, wait_for, wait_until, window_of};
use super::{check, finish, give_up};
use crate::window::{Panel, WindowController, remote_of};
use ide_servers::added::Reach;

const SCENARIO: &str = "servers-offline";
/// The sheet's values: host, port, user, password and folder; `.invalid` never resolves (RFC 6761).
const MACHINE: [&str; 5] = ["server.invalid", "", "dev", "", "/srv/left/aside"];
/// How the app knows the added server.
const KEY: &str = "dev@server.invalid";

pub(super) fn run() {
    let root =
        helpers::make_project(SCENARIO, &[("main.rs", "fn main() {}\n")]).unwrap_or_else(|_| helpers::root(SCENARIO));
    crate::trust::trust(&root);
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::window::app(), mtm, root.clone());
    }
    let probe = root.clone();
    wait_until(move || window_of(&probe).is_some(), move |_| add(&root));
}

fn reach() -> Option<Reach> {
    (crate::window::app().servers().sections().into_iter())
        .find(|(key, _, _)| key == KEY)
        .map(|(_, reach, _)| reach)
}

/// Adds the server from the panel, as its "+" menu does.
fn add(root: &Path) {
    let Some(local) = window_of(root) else {
        return give_up(SCENARIO, "a folder opens in a window");
    };
    local.sidebar().activate_panel(Panel::Workspaces);
    crate::probe::panel_host(&local).add_server();
    let filled = ide_ui_remote::probe::fill_shown(crate::window::app().remotes(), Some(&MACHINE));
    check("a sheet asks for the server's machine", filled, MACHINE[0]);
    wait_until(
        || matches!(reach(), Some(Reach::Failed(_))),
        move |ok| unreachable(&local, ok),
    );
}

/// The server that cannot be reached is listed and kept, once.
fn unreachable(local: &Retained<WindowController>, ok: bool) {
    check(
        "a server whose machine does not answer is listed as unreachable",
        ok,
        format!("{:?}", reach()),
    );
    let rows = local
        .workspace()
        .panel()
        .map(|panel| ide_ui_workspaces::probe::row_texts(&panel))
        .unwrap_or_default();
    check(
        "the panel heads the server's workspaces with its account",
        rows.contains(&format!("#{KEY}")),
        format!("{rows:?}"),
    );
    check(
        "the app keeps the added server",
        crate::probe::kept_server_keys() == [KEY],
        format!("{:?}", crate::probe::kept_server_keys()),
    );
    let cx = crate::window::app();
    let again = Target {
        host: MACHINE[0].into(),
        port: None,
        user: Some(MACHINE[2].into()),
        folder: "/srv/other".into(),
    };
    crate::servers::add(&cx, again);
    check(
        "adding the same machine again adds no second server",
        cx.servers().sections().len() == 1,
        format!("{}", cx.servers().sections().len()),
    );
    unknown_rows(local);
    let local = local.clone();
    wait_for(
        || crate::window::app().server().client(),
        move |client| connected(&local, client),
    );
}

/// A row the panel no longer lists leaves every question unanswered and changes nothing.
fn unknown_rows(local: &WindowController) {
    let host = crate::probe::panel_host(local);
    let gone = WorkspaceId::new(u64::MAX);
    host.rename(gone, "Gone");
    host.move_to(gone, 0);
    host.revoke_trust(gone);
    host.remove(gone);
    host.connection(gone, RemoteAction::Reconnect);
    check(
        "a row no longer listed has no name and changes nothing",
        host.name(gone).is_none() && crate::window::app().servers().sections().len() == 1,
        format!("{:?}", host.name(gone)),
    );
}

/// The server answers: its heading offers a new workspace, whose folder a sheet picks.
fn connected(local: &Retained<WindowController>, client: Option<Arc<ide_server::Client>>) {
    let Some(client) = client else {
        return give_up(SCENARIO, "the self-test's own server answers");
    };
    crate::probe::connect_server_through(&crate::window::app(), KEY, client);
    let local = local.clone();
    wait_until(
        || reach() == Some(Reach::Connected),
        move |ok| {
            check(
                "a server that answers is listed as connected",
                ok,
                format!("{:?}", reach()),
            );
            crate::probe::panel_host(&local).create_on(KEY);
            wait_for(
                || crate::probe::server_folder_browser(&crate::window::app()),
                move |browser| choose(&local, browser),
            );
        },
    );
}

/// Takes the folder the sheet shows first, the server's home folder, which reads as `~` only where it is the user's.
fn choose(local: &Retained<WindowController>, browser: Option<Retained<ide_ui_workspaces::browse::FolderBrowser>>) {
    let Some(browser) = browser else {
        return give_up(SCENARIO, "a sheet shows the server's folders");
    };
    let folders = ide_ui_workspaces::probe::browser_folders(&browser);
    check(
        "the sheet shows the server's home folder",
        folders.parent.is_none() && (folders.shown == "~" || folders.shown == folders.folder.to_string_lossy()),
        format!("{folders:?}"),
    );
    let home = std::fs::canonicalize(&folders.folder).unwrap_or(folders.folder);
    ide_ui_workspaces::probe::press_browser_choose(&browser);
    drop(browser);
    let (probe, local) = (home.clone(), local.clone());
    wait_until(move || made(&probe).is_some(), move |_| opened(&local, &home));
}

/// The remote workspace of the server's folder `home` and the list entry of it there.
fn made(home: &Path) -> Option<Retained<WindowController>> {
    let listed = (crate::window::app().servers().sections().into_iter())
        .any(|(key, _, entries)| key == KEY && entries.iter().any(|entry| entry.folder == home));
    let shown = crate::probe::open_windows()
        .into_iter()
        .find(|w| remote_of(w).is_some_and(|r| r.target().host == MACHINE[0] && Path::new(&r.target().folder) == home));
    shown.filter(|_| listed)
}

/// The new workspace opened as a remote one; removing the server forgets it and its workspaces' rows.
fn opened(local: &Retained<WindowController>, home: &Path) {
    let Some(remote) = made(home) else {
        return give_up(SCENARIO, "the workspace made on the server opens as a remote one");
    };
    check(
        "the folder sheet is gone once a folder is chosen",
        crate::probe::server_folder_browser(&crate::window::app()).is_none(),
        "",
    );
    let local = local.clone();
    super::servers_kept::run(KEY, (remote.clone(), local.clone()), move || removed(&local, remote));
}

fn removed(local: &Retained<WindowController>, remote: Retained<WindowController>) {
    crate::probe::panel_host(local).remove_server(KEY);
    check(
        "removing the server forgets it and closes its window",
        reach().is_none()
            && crate::probe::kept_server_keys().is_empty()
            && ide_ui_settings::probe::kept_window(KEY).is_none(),
        format!("{:?}", crate::probe::kept_server_keys()),
    );
    let probe = remote.clone();
    wait_until(
        move || failed_with_sheet(&probe),
        move |_| {
            end_sheets(&remote);
            finish(SCENARIO);
        },
    );
}

/// The remote workspace's machine did not answer, which a sheet of its window says; a sheet that comes after the quit
/// began would keep the app open.
fn failed_with_sheet(controller: &WindowController) -> bool {
    remote_of(controller).is_some_and(|remote| matches!(remote.state(), State::Failed(_)))
        && controller.window().is_some_and(|w| w.attachedSheet().is_some())
}
