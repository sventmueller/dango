//! What the iPhone keeps of its servers in its keychain, read and changed so that nothing unread is taken for nothing:
//! while the keychain cannot be read every call fails, and what it holds damaged is put aside before anything new
//! takes its place.

use std::io;

use ide_wire_net::Fingerprint;
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::Server;
use super::identity::Identity;
use super::ids::Ids;

const SERVERS: &str = "servers";
const IDENTITY: &str = "identity";
const IDS: &str = "ids";
/// There while the user still has to hear that paired servers were lost with damaged data.
const LOST: &str = "servers-lost";

/// Where the items lie, each under its account.
pub(super) trait Store {
    /// What lies under `account`, `None` when nothing does; an error while that cannot be told.
    fn load(&self, account: &str) -> io::Result<Option<Vec<u8>>>;
    /// Puts `data` in place of what lies there, in one step.
    fn save(&self, account: &str, data: &[u8]) -> io::Result<()>;
    fn clear(&self, account: &str) -> io::Result<()>;
}

/// Where what `account` held damaged is put aside.
fn aside(account: &str) -> String {
    format!("{account}-damaged")
}

fn read<T: DeserializeOwned>(store: &impl Store, account: &str) -> io::Result<Option<T>> {
    let Some(data) = store.load(account)? else {
        return Ok(None);
    };
    if let Ok(read) = serde_json::from_slice(&data) {
        return Ok(Some(read));
    }
    store.save(&aside(account), &data)?;
    if account == SERVERS {
        store.save(LOST, b"1")?;
    }
    store.clear(account)?;
    // The parser's reason is left out, as it may quote a key.
    crate::diag::failed(
        "reading what the keychain holds",
        &format!("{account} are damaged and were put aside"),
    );
    Ok(None)
}

fn write(store: &impl Store, account: &str, value: &impl Serialize) -> io::Result<()> {
    store.save(account, &serde_json::to_vec(value)?)
}

pub(super) fn servers(store: &impl Store) -> io::Result<Vec<Server>> {
    Ok(read(store, SERVERS)?.unwrap_or_default())
}

/// The paired servers as the keychain has them.
pub(crate) struct Pairings {
    pub(crate) servers: Vec<Server>,
    /// Others were lost with damaged data, and the user has not heard of it or not paired again since.
    pub(crate) lost: bool,
}

pub(super) fn pairings(store: &impl Store) -> io::Result<Pairings> {
    // Reading the servers finds the damage.
    let servers = servers(store)?;
    let lost = store.load(LOST)?.is_some();
    Ok(Pairings { servers, lost })
}

/// The user read that servers were lost, or `paired` one again by hand; whether that settles it. While no server is
/// known, only pairing one does.
pub(super) fn heard(store: &impl Store, paired: bool) -> io::Result<bool> {
    let settled = paired || !servers(store)?.is_empty();
    if settled {
        store.clear(LOST)?;
    }
    Ok(settled)
}

/// Keeps what `change` makes of the stored servers, unless that is `None`; whether it made anything.
pub(super) fn change(store: &impl Store, change: impl FnOnce(&[Server]) -> Option<Vec<Server>>) -> io::Result<bool> {
    let Some(servers) = change(&servers(store)?) else {
        return Ok(false);
    };
    write(store, SERVERS, &servers)?;
    Ok(true)
}

pub(super) fn ids(store: &impl Store) -> io::Result<Ids> {
    Ok(read(store, IDS)?.unwrap_or_default())
}

/// Keeps what `change` makes of the stored [`ids`], and gives them if that is something new.
pub(super) fn change_ids(store: &impl Store, change: impl FnOnce(&Ids) -> Ids) -> io::Result<Option<Ids>> {
    let before = ids(store)?;
    let after = change(&before);
    if after == before {
        return Ok(None);
    }
    write(store, IDS, &after)?;
    Ok(Some(after))
}

/// This iPhone's identity, made where there is none and with a new key pair where that is due at `now` or a server among
/// `refused` refused the newest, kept before anyone hears of it.
pub(super) fn identity(store: &impl Store, now: u64, refused: &[Fingerprint]) -> io::Result<Identity> {
    let devices: Vec<String> = (servers(store)?.into_iter())
        .filter(|server| refused.contains(&server.credentials.fingerprint))
        .map(|server| server.credentials.device)
        .collect();
    let newer = match read::<Identity>(store, IDENTITY)? {
        Some(kept) => match kept.renewed(now, &devices)? {
            Some(newer) => newer,
            None => return Ok(kept),
        },
        None => Identity::new(now)?,
    };
    write(store, IDENTITY, &newer)?;
    Ok(newer)
}

#[cfg(test)]
mod tests;
