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
    store.clear(account)?;
    // The reason is left out, as it may quote a key.
    eprintln!("companion: the stored {account} are damaged and were put aside");
    Ok(None)
}

fn write(store: &impl Store, account: &str, value: &impl Serialize) -> io::Result<()> {
    store.save(account, &serde_json::to_vec(value)?)
}

pub(super) fn servers(store: &impl Store) -> io::Result<Vec<Server>> {
    Ok(read(store, SERVERS)?.unwrap_or_default())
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
