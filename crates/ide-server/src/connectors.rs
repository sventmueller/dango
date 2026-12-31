//! The services this server connects for its agents (docs/phase-42.md): where they are kept, and who may change them.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_connectors::desk::{Answer, Desk};
use ide_connectors::wire::Call;
use ide_secrets::SecretStore;
use ide_wire::{Content, Refusal};
use splat_i18n::{t, tf};

use crate::hub::Hub;
use crate::keeping::Reserved;
use crate::models::Models;

/// How often a server sees whether the block list is due.
const LOOK: Duration = Duration::from_secs(600);

/// Keeps the connectors of `hub` in `folder` from now on.
pub(crate) fn start(hub: &Arc<Hub>, folder: &Path) {
    drop(hub.connectors().folder.set(folder.to_owned()));
    let (swept, connectors) = (Arc::downgrade(hub), folder.to_owned());
    let agents = Arc::downgrade(hub);
    let environment = move || {
        let hub = agents.upgrade();
        hub.map(|hub| hub.agents().login_environment().to_vec())
            .unwrap_or_default()
    };
    (hub.connectors().agents).open(folder, Box::new(environment.clone()));
    ide_core::thread::detach_or_run("server-limited-leftovers", move || {
        crate::limited::leftovers::sweep();
        if let Some(hub) = swept.upgrade() {
            crate::limited::logins::sweep(&hub, &connectors);
        }
    });
    let secrets = secrets(folder);
    drop(hub.connectors().secrets.set(Arc::clone(&secrets)));
    match Models::open(folder.join("models.json"), Arc::clone(&secrets)) {
        Ok(models) => drop(hub.connectors().models.set(models)),
        Err(error) => ide_core::diag::report("reading the server's models", error),
    }
    let opened = Desk::open(folder.to_owned(), secrets, Box::new(environment));
    // Only off the Mac the user's own server has files alone.
    let opened = opened.map(|desk| {
        if cfg!(target_os = "macos") {
            desk
        } else {
            desk.lying_open()
        }
    });
    match opened {
        Ok(desk) => {
            let desk = Arc::new(desk);
            watch(&desk);
            drop(hub.connectors().desk.set(desk));
        }
        // Without its files the next change would replace what they hold.
        Err(error) => ide_core::diag::report("reading the connectors", error),
    }
}

/// Looks for the block list as long as there is `desk`; never in a test, which has no network.
fn watch(desk: &Arc<Desk>) {
    if cfg!(test) || !desk.has_block_list() || std::env::var_os(crate::HOME_VAR).is_some() {
        return;
    }
    let desk = Arc::downgrade(desk);
    let work = move || {
        while let Some(desk) = desk.upgrade() {
            desk.look_for_blocks();
            drop(desk);
            std::thread::sleep(LOOK);
        }
    };
    if let Err(unstarted) = ide_core::thread::detach("server-connectors-blocks", work) {
        ide_core::diag::report("looking for blocked connectors", unstarted.error);
    }
}

/// Keeps the connectors of `hub` in `folder` with secrets that no other program sees.
#[cfg(test)]
pub(crate) fn stand_in(hub: &Hub, folder: &Path) {
    stand_in_with(hub, folder, &Arc::default());
}

/// The same with `secrets` another server may have kept before.
#[cfg(test)]
pub(crate) fn stand_in_with(hub: &Hub, folder: &Path, secrets: &Arc<ide_secrets::Memory>) {
    stand_in_as(hub, folder, secrets, |desk| desk);
}

#[cfg(test)]
fn stand_in_as(hub: &Hub, folder: &Path, secrets: &Arc<ide_secrets::Memory>, turned: fn(Desk) -> Desk) {
    drop(hub.connectors().folder.set(folder.to_owned()));
    drop((hub.connectors().secrets).set(Arc::<ide_secrets::Memory>::clone(secrets)));
    let models = Models::open(folder.join("models.json"), Arc::<ide_secrets::Memory>::clone(secrets)).expect("opens");
    assert!(hub.connectors().models.set(models).is_ok(), "only once");
    let secrets = Arc::<ide_secrets::Memory>::clone(secrets);
    let desk = Desk::open(folder.to_owned(), secrets, Box::new(|| std::env::vars().collect())).expect("opens");
    assert!(hub.connectors().desk.set(Arc::new(turned(desk))).is_ok(), "only once");
}

/// The keychain, where this is the user's own server on a Mac: one that somebody started for another folder could
/// otherwise open what it holds with the same signature.
#[cfg(target_os = "macos")]
pub(crate) fn secrets(folder: &Path) -> Arc<dyn SecretStore> {
    let is_self_test = std::env::var_os(crate::HOME_VAR).is_some();
    if is_self_test {
        return files(folder);
    }
    if !ide_core::shell_env::account_home().is_some_and(|home| is_fixed(folder, &home)) {
        return Arc::new(ide_secrets::NotReady);
    }
    ide_secrets::debug_store().unwrap_or_else(|| Arc::new(ide_secrets::Protected::of_app()))
}

/// Whether `folder` is the one place where the server of the user with `home` keeps its connectors.
pub(crate) fn is_fixed(folder: &Path, home: &Path) -> bool {
    folder.parent() == Some(&*ide_core::identity::identity().data_dir(home))
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn secrets(folder: &Path) -> Arc<dyn SecretStore> {
    files(folder)
}

fn files(folder: &Path) -> Arc<dyn SecretStore> {
    Arc::new(ide_connectors::vault::Vault::new(folder.join("secrets")))
}

/// Carries out `call` of a client, whose right to it the caller checked.
pub(crate) fn answer(hub: &Hub, call: Call) -> Result<Content, Refusal> {
    let desk = (hub.connectors().desk()).ok_or_else(|| crate::calls::no_addon(ide_wire::capability::CONNECTORS))?;
    let _reserved = reserve(hub, desk, &call)?;
    if let Some(answer) = hub.connectors().models.get().and_then(|models| models.answer(&call)) {
        let mut answer = answer.map_err(|why| Refusal::from(why.to_string()))?;
        if matches!(call, Call::Agents {}) {
            answer.agents = crate::limited::offers::agents(hub);
        }
        return Content::of(&answer).map_err(|error| Refusal::from(error.to_string()));
    }
    if let Call::Follow { from, to } = &call {
        hub.links().pass(from, to);
    }
    let before = desk.outline();
    let mut answer = desk.answer(call).map_err(Refusal::from)?;
    if let Answer::Connected(looked) = &mut answer {
        for server in looked.permits.iter_mut().filter_map(|permit| permit.server.as_mut()) {
            server.name = crate::linked::name_of(hub, &server.id);
        }
    }
    // Only where it matters, as an agent that lists its tools again pays for its whole context once more.
    if desk.outline() != before {
        hub.tool_server().tell_changes();
    }
    Content::of(&answer).map_err(|error| Refusal::from(error.to_string()))
}

/// Whether secrets lie where every program of the user reads them, or are about to.
fn exposes(hub: &Hub, desk: &Desk) -> bool {
    // Models whose list could not be read may have keys all the same.
    let holds_keys = || (hub.connectors().models.get()).is_none_or(Models::holds_keys);
    desk.exposes() || (desk.lies_open() && holds_keys())
}

/// Whether an order may start now whose agent reads every file of the user.
pub(crate) fn lets_in(hub: &Hub) -> bool {
    let connectors = hub.connectors();
    let Some(desk) = connectors.desk() else { return true };
    !desk.lies_open() || connectors.keeping.lets_in(&|| exposes(hub, desk))
}

/// Keeps such orders out while `call` may keep a secret in a file, and refuses it while one runs.
fn reserve<'a>(hub: &'a Hub, desk: &Desk, call: &Call) -> Result<Option<Reserved<'a>>, Refusal> {
    let wants = match call {
        // One the user did not confirm keeps nothing but beside other secrets, which keep the orders out as well. The
        // answer of a browser counts only while its sign-in waits, which does the same.
        Call::Connect { confirmed, .. } | Call::Again { confirmed, .. } => Some(*confirmed),
        Call::Returned { .. } => Some(false),
        Call::SetModel { key, .. } if key.as_deref().is_some_and(|key| !key.trim().is_empty()) => Some(true),
        _ => None,
    };
    let Some(looks) = wants.filter(|_| desk.lies_open()) else {
        return Ok(None);
    };
    let reserved = hub.connectors().keeping.reserve();
    if looks && !exposes(hub, desk) {
        no_order_runs(hub, matches!(call, Call::SetModel { .. }))?;
    }
    Ok(Some(reserved))
}

/// Refuses while an order runs, whose agent could read what is about to be kept.
pub(crate) fn no_order_runs(hub: &Hub, is_key: bool) -> Result<(), Refusal> {
    let running = hub.running_or_open_orders();
    match running.filter(|orders| !(orders.is_empty() && hub.connectors().keeping.let_in_lately())) {
        Some(orders) if orders.is_empty() => Ok(()),
        Some(orders) if is_key => Err(tf(
            "Auf diesem Server läuft gerade {}. Speichere den Schlüssel, wenn der Auftrag fertig ist.",
            &[&orders.join(", ")],
        )
        .into()),
        Some(orders) => Err(tf(
            "Auf diesem Server läuft gerade {}. Verbinde den Dienst, wenn der Auftrag fertig ist.",
            &[&orders.join(", ")],
        )
        .into()),
        None => {
            Err(t("Der Server konnte nicht feststellen, ob gerade Aufträge laufen. Versuche es noch einmal.").into())
        }
    }
}

/// Whether the program at `stream` is the user's own app. On a Mac its signature shows it wherever this server has one
/// itself, which one built for development has not; elsewhere nothing can.
pub(crate) fn is_the_app(stream: &UnixStream) -> bool {
    #[cfg(target_os = "macos")]
    {
        let team = ide_product::TEAM_ID;
        let ours = format!("anchor apple generic and certificate leaf[subject.OU] = \"{team}\"");
        if !ide_wire::is_signed(&ours) {
            return true;
        }
        // Not any program of the same team, as one that hands messages on would lend its signature.
        let app = &ide_core::identity::identity().bundle_id;
        let requirement = format!("identifier \"{app}\" and {ours}");
        ide_wire::peer_is_signed(stream, &requirement).unwrap_or_else(|error| {
            ide_core::diag::report("checking the signature of a client", error);
            false
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = stream;
        true
    }
}

#[cfg(test)]
mod order_tests;

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn only_the_fixed_folder_opens_the_keychain() {
        let home = Path::new("/Users/me");
        let data = |home: &Path| ide_core::identity::identity().data_dir(home).join("connectors");
        assert!(is_fixed(&data(home), home));
        for other in ["/Users/me/other", "/Users/me/..", "/tmp"] {
            assert!(!is_fixed(&data(Path::new(other)), home), "{other}");
        }
    }
}
