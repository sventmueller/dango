//! The list of servers the iPhone knows, and what may change in it: a server is its certificate (docs/phase-32.md,
//! E465), so a name, an address or the prefix of its ids never puts one in another's place.

use std::io;

use ide_companion::{Grant, KeyGrant, handed_only};
#[cfg(not(target_os = "ios"))]
use ide_wire_net::dial::Keyring;
use ide_wire_net::{Credentials, Fingerprint, Key};
use splat_i18n::{t, tf};

use super::Server;
use super::identity::{Identity, Standing};
use crate::words::pairings_lost;

/// `saved` with the servers of `grants`, the texts of the records in iCloud, that it lacks, at the addresses a hand-over
/// may name. One it has takes over their addresses, and their credentials only where it is among `refused` and a Mac
/// registered this iPhone there anew.
/// `None` when nothing is new; a text that is no grant is passed over.
pub(super) fn with_grants(
    saved: &[Server],
    grants: &[&str],
    identity: &Identity,
    refused: &[Fingerprint],
) -> Option<Vec<Server>> {
    let mut servers = saved.to_vec();
    let mut changed = false;
    for granted in grants.iter().filter_map(|grant| server_of(grant, identity)) {
        let known = (servers.iter_mut()).find(|known| known.fingerprint() == granted.fingerprint());
        match known {
            None if granted.addresses.is_empty() => {}
            None => {
                servers.push(granted);
                changed = true;
            }
            Some(known) => {
                let addresses = with_addresses(&known.addresses, granted.addresses);
                if addresses != known.addresses {
                    known.addresses = addresses;
                    changed = true;
                }
                if refused.contains(&known.fingerprint()) && known.credentials.device != granted.credentials.device {
                    known.credentials = granted.credentials;
                    changed = true;
                }
            }
        }
    }
    changed.then_some(servers)
}

/// `granted` and then the names among `known` that only the user can have given; all of `known` where a Mac handed on
/// none, as one without Tailscale does.
fn with_addresses(known: &[String], granted: Vec<String>) -> Vec<String> {
    if granted.is_empty() {
        return known.to_vec();
    }
    let handed = handed_only(known.to_vec());
    let own = known.iter().filter(|address| !handed.contains(address)).cloned();
    granted.iter().cloned().chain(own).collect()
}

/// The server `grant` hands this iPhone, with its own key pair or with the key the server made.
fn server_of(grant: &str, identity: &Identity) -> Option<Server> {
    if let Some(grant) = ide_companion::from_json::<KeyGrant>(grant) {
        let fingerprint = Fingerprint::from_hex(&grant.fingerprint)?;
        return Some(Server {
            name: grant.name,
            addresses: handed_only(grant.addresses),
            credentials: identity.granted(&grant.phones, fingerprint)?,
            prefix: None,
        });
    }
    let grant = ide_companion::from_json::<Grant>(grant)?;
    let (key, fingerprint) = (
        Key::from_hex(&grant.credentials.key)?,
        Fingerprint::from_hex(&grant.credentials.fingerprint)?,
    );
    Some(Server {
        name: grant.name,
        addresses: handed_only(grant.addresses),
        credentials: Credentials::shared(grant.credentials.device, key, fingerprint),
        prefix: None,
    })
}

/// `servers` with the credentials `after` in place of `before`, `None` when those are not there any more.
pub(super) fn with_credentials(servers: &[Server], before: &Credentials, after: &Credentials) -> Option<Vec<Server>> {
    let mut servers = servers.to_vec();
    servers
        .iter_mut()
        .find(|server| server.credentials == *before)?
        .credentials = after.clone();
    Some(servers)
}

/// `servers` with `prefix` as the one of the server `fingerprint`, and of no other; `None` when that is so.
pub(super) fn with_prefix(servers: &[Server], fingerprint: Fingerprint, prefix: &str) -> Option<Vec<Server>> {
    let mut changed = servers.to_vec();
    for server in &mut changed {
        if server.fingerprint() == fingerprint {
            server.prefix = Some(prefix.to_owned());
        } else if server.prefix.as_deref() == Some(prefix) {
            server.prefix = None;
        }
    }
    (changed != servers).then_some(changed)
}

/// `servers` with `server`, in place of the one with the same certificate if it is there already.
pub(super) fn with_server(servers: &[Server], server: &Server) -> Vec<Server> {
    let mut servers = servers.to_vec();
    match (servers.iter_mut()).find(|known| known.fingerprint() == server.fingerprint()) {
        Some(known) => {
            let prefix = known.prefix.take();
            *known = server.clone();
            known.prefix = prefix;
        }
        None => servers.push(server.clone()),
    }
    servers
}

/// Whether `server`, which answered at `address`, may answer under ids whose prefix `holders` have: not under another
/// one's, unless it answered at an address of that one, whose machine then has a new certificate.
pub(super) fn may_answer_as<'a>(mut holders: impl Iterator<Item = &'a Server>, server: &Server, address: &str) -> bool {
    holders.all(|holder| {
        holder.fingerprint() == server.fingerprint() || holder.addresses.iter().any(|known| known == address)
    })
}

/// What the app calls `server` among `servers`: its name, with its first address where another has the same name, and
/// the start of its certificate's fingerprint where that is the same as well.
pub(crate) fn title(server: &Server, servers: &[Server]) -> String {
    let twins =
        || (servers.iter()).filter(|other| other.name == server.name && other.fingerprint() != server.fingerprint());
    if twins().next().is_none() {
        return server.name.clone();
    }
    let fingerprint = || server.fingerprint().to_hex().chars().take(8).collect::<String>();
    let apart = (server.addresses.first())
        .filter(|address| twins().all(|other| other.addresses.first() != Some(address)))
        .cloned()
        .unwrap_or_else(fingerprint);
    format!("{} ({apart})", server.name)
}

/// Why paired servers are missing from the servers' sheet.
#[derive(Debug, Clone, Copy)]
pub(super) enum Missing<'a> {
    /// The keychain does not tell them now.
    Unread(&'a io::Error),
    /// They were lost with damaged data.
    Lost,
}

/// What the servers' sheet says: what it is for, why paired servers are missing from it, if any are, whether a Mac
/// still has to let this iPhone in, and the code that Mac shows.
pub(super) fn explanation(own: Option<&Standing>, missing: Option<Missing>) -> String {
    let mut parts = vec![
        t("Über Tailscale oder einen Tunnel erreicht das iPhone einen Server ohne den Umweg über iCloud.").to_owned(),
    ];
    match missing {
        Some(Missing::Unread(why)) => parts.push(tf(
            "Die gekoppelten Server lassen sich gerade nicht lesen: {}",
            &[&why.to_string()],
        )),
        Some(Missing::Lost) => parts.push(pairings_lost().to_owned()),
        None => {}
    }
    if own.is_some_and(|own| own.waits) {
        parts.push(
            t("Dein Mac muss diesem iPhone den direkten Zugang noch erlauben. Bis dahin läuft alles über iCloud.")
                .to_owned(),
        );
    }
    if let Some(own) = own {
        parts.push(tf("Code dieses iPhones: {}", &[&own.mark]));
    }
    parts.join("\n\n")
}

/// `servers` without the one with certificate `fingerprint`.
pub(super) fn without(servers: &[Server], fingerprint: Fingerprint) -> Vec<Server> {
    (servers.iter())
        .filter(|known| known.fingerprint() != fingerprint)
        .cloned()
        .collect()
}

/// Credentials that stay as they are, for the tests on the Mac, which has no keychain of the iPhone's.
#[cfg(not(target_os = "ios"))]
pub(super) struct Fixed(pub(super) Credentials);

#[cfg(not(target_os = "ios"))]
impl Keyring for Fixed {
    fn read(&self) -> Option<Credentials> {
        Some(self.0.clone())
    }

    fn replace(&self, _before: &Credentials, _after: &Credentials) -> std::io::Result<bool> {
        Ok(false)
    }
}

#[cfg(test)]
mod tests;
