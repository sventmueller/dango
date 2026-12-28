//! The steps of the `servers-offline` scenario for what an added server keeps: its window lists the accounts there
//! (E574, E575), and an automation set up in the tab of a workspace runs on its server, whose panel and tab say how it
//! went: in the remote workspace nobody trusted it does not start (E22), in the trusted one of this Mac it does (E592,
//! E593).

use ide_ui_settings::probe;
use objc2::rc::Retained;
use splat_i18n::t;

use super::check;
use super::helpers::wait_until;
use super::snapshot;
use crate::automation as panel;
use crate::window::{Panel, WindowController};

const NAME: &str = "Nightly build";

fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|text| text.contains(words))
}

type Workspaces = (Retained<WindowController>, Retained<WindowController>);

/// Shows the window of `server`, then runs an automation in the workspaces `remote` and `local`, and goes on with
/// `then`.
pub(super) fn run(server: &'static str, (remote, local): Workspaces, then: impl FnOnce() + 'static) {
    crate::probe::show_kept(server);
    wait_until(
        move || has(&probe::kept_texts(server), t("Abo am Limit automatisch wechseln")),
        move |ok| {
            check(
                "the window of a server shows its accounts",
                ok,
                format!("{:?}", probe::kept_texts(server)),
            );
            if let Some(window) = probe::kept_window(server) {
                snapshot(&window, "server-accounts");
            }
            let untrusted = t("Dem Ordner ist noch nicht vertraut.");
            listed(remote, untrusted, move || {
                crate::window::workspaces::show(&local);
                listed(local, t("Fertig"), then);
            });
        },
    );
}

/// Sets up an automation in the workspace `remote` and runs it, which its tab tells in `ends`.
fn listed(remote: Retained<WindowController>, ends: &'static str, then: impl FnOnce() + 'static) {
    remote.sidebar().activate_panel(Panel::Automation);
    let probe = remote.clone();
    wait_until(
        move || has(&panel::panel_texts(&probe), t("Keine Automation")),
        move |ok| {
            check(
                "the Automation panel of a workspace asks its server",
                ok,
                format!("{:?}", panel::panel_texts(&remote)),
            );
            panel::add(&remote);
            let probe = remote.clone();
            wait_until(move || panel::is_filled(&probe), move |_| fill(remote, ends, then));
        },
    );
}

fn fill(remote: Retained<WindowController>, ends: &'static str, then: impl FnOnce() + 'static) {
    let filled = panel::fill_script(&remote, NAME, "echo built in \"$PWD\"");
    picture(&remote, "automation-new");
    panel::save(&remote);
    let probe = remote.clone();
    wait_until(
        move || {
            let texts = panel::panel_texts(&probe);
            has(&texts, NAME) && has(&texts, "08:00")
        },
        move |ok| {
            check(
                "an automation saved in its tab is listed in the panel with its next time",
                ok && filled,
                format!("{:?}", panel::panel_texts(&remote)),
            );
            panel::run_now(&remote);
            let probe = remote.clone();
            wait_until(
                move || has(&panel::tab_texts(&probe), ends),
                move |ok| ran(&remote, ok, then),
            );
        },
    );
}

fn ran(remote: &Retained<WindowController>, ok: bool, then: impl FnOnce()) {
    check(
        "an automation run now says in its tab how it went",
        ok,
        format!("{:?}", panel::tab_texts(remote)),
    );
    picture(remote, "automation-ran");
    then();
}

fn picture(remote: &WindowController, name: &str) {
    if let Some(window) = remote.window() {
        snapshot(&window, name);
    }
}
