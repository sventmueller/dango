//! The `servers-offline` scenario (E385): "Server hinzufügen …" of the workspaces panel adds the server of a machine
//! no name resolves to, which the panel heads as unreachable and the app keeps; once it answers, here through the
//! self-test's own server, "Neuer Arbeitsbereich …" of its heading picks a folder there in a sheet, makes the workspace
//! and opens it as a remote one, and "Server entfernen" forgets the server.

use std::path::Path;
use std::sync::Arc;

use ide_remote::{State, Target};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_workspaces::panel::{Host, RemoteAction};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};

use super::helpers::{self, wait_for, wait_until, window_of};
use super::{check, finish, give_up};
use crate::servers::Reach;
use crate::window::{self, Panel, WindowController, remote_of, workspaces};

const SCENARIO: &str = "servers-offline";
/// The sheet's values: host, port, user, password and folder; `.invalid` never resolves (RFC 6761).
const MACHINE: [&str; 5] = ["server.invalid", "", "dev", "", "/srv/left/aside"];
/// How the app knows the added server.
const KEY: &str = "dev@server.invalid";

pub(super) fn run() {
    let root =
        helpers::make_project(SCENARIO, &[("main.rs", "fn main() {}\n")]).unwrap_or_else(|_| helpers::root(SCENARIO));
    crate::project::trust(&root);
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, root.clone());
    }
    let probe = root.clone();
    wait_until(move || window_of(&probe).is_some(), move |_| add(&root));
}

fn reach() -> Option<Reach> {
    (crate::context::app().servers().sections().into_iter())
        .find(|(key, _, _)| key == KEY)
        .map(|(_, reach, _)| reach)
}

/// Adds the server from the panel, as its "+" menu does.
fn add(root: &Path) {
    let Some(local) = window_of(root) else {
        return give_up(SCENARIO, "a folder opens in a window");
    };
    local.sidebar().activate_panel(Panel::Workspaces);
    workspaces::panel_host(&local).add_server();
    let filled = crate::context::app().remotes().fill_shown(Some(&MACHINE));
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
        .map(|panel| panel.row_texts())
        .unwrap_or_default();
    check(
        "the panel heads the server's workspaces with its account",
        rows.contains(&format!("#{KEY}")),
        format!("{rows:?}"),
    );
    check(
        "the app keeps the added server",
        crate::servers::kept_keys() == [KEY],
        format!("{:?}", crate::servers::kept_keys()),
    );
    let cx = crate::context::app();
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
        || crate::context::app().server().client(),
        move |client| connected(&local, client),
    );
}

/// A row the panel no longer lists leaves every question unanswered and changes nothing.
fn unknown_rows(local: &WindowController) {
    let host = workspaces::panel_host(local);
    let gone = WorkspaceId::new(u64::MAX);
    host.rename(gone, "Gone");
    host.move_to(gone, 0);
    host.revoke_trust(gone);
    host.remove(gone);
    host.connection(gone, RemoteAction::Reconnect);
    check(
        "a row no longer listed has no name and changes nothing",
        host.name(gone).is_none() && crate::context::app().servers().sections().len() == 1,
        format!("{:?}", host.name(gone)),
    );
}

/// The server answers: its heading offers a new workspace, whose folder a sheet picks.
fn connected(local: &Retained<WindowController>, client: Option<Arc<ide_server::Client>>) {
    let Some(client) = client else {
        return give_up(SCENARIO, "the self-test's own server answers");
    };
    crate::servers::connect_through(&crate::context::app(), KEY, client);
    let local = local.clone();
    wait_until(
        || reach() == Some(Reach::Connected),
        move |ok| {
            check(
                "a server that answers is listed as connected",
                ok,
                format!("{:?}", reach()),
            );
            workspaces::panel_host(&local).create_on(KEY);
            wait_for(
                || crate::servers::browsing(&crate::context::app()),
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
    let folders = browser.folders();
    check(
        "the sheet shows the server's home folder",
        folders.parent.is_none() && (folders.shown == "~" || folders.shown == folders.folder.to_string_lossy()),
        format!("{folders:?}"),
    );
    let home = std::fs::canonicalize(&folders.folder).unwrap_or(folders.folder);
    // SAFETY: The browser answers `ideBrowseChoose:` with any sender, as its button does.
    let _: () = unsafe { msg_send![&*browser, ideBrowseChoose: None::<&AnyObject>] };
    drop(browser);
    let (probe, local) = (home.clone(), local.clone());
    wait_until(move || made(&probe).is_some(), move |_| opened(&local, &home));
}

/// The remote workspace of the server's folder `home` and the list entry of it there.
fn made(home: &Path) -> Option<Retained<WindowController>> {
    let listed = (crate::context::app().servers().sections().into_iter())
        .any(|(key, _, entries)| key == KEY && entries.iter().any(|entry| entry.folder == home));
    let shown = window::open_windows()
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
        crate::servers::browsing(&crate::context::app()).is_none(),
        "",
    );
    workspaces::panel_host(local).remove_server(KEY);
    check(
        "removing the server forgets it",
        reach().is_none() && crate::servers::kept_keys().is_empty(),
        format!("{:?}", crate::servers::kept_keys()),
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

fn end_sheets(controller: &WindowController) {
    if let Some(window) = controller.window()
        && let Some(sheet) = window.attachedSheet()
    {
        window.endSheet(&sheet);
    }
}
